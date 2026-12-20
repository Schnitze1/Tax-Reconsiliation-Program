use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, types::Json};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{
    AssurancePolicy, AuthError, CsrfToken, IssuedSession, SessionToken, ValidatedAssurance,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedSession {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub idle_expires_at: DateTime<Utc>,
    pub amr: Vec<String>,
    pub auth_time: Option<DateTime<Utc>>,
    pub mfa_satisfied_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct SessionRecord {
    user_id: Uuid,
    token_hash: String,
    csrf_token_hash: Option<String>,
    expires_at: DateTime<Utc>,
    idle_expires_at: DateTime<Utc>,
    amr: Option<Json<Vec<String>>>,
    auth_time: Option<DateTime<Utc>>,
    mfa_satisfied_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    absolute_valid: bool,
    idle_valid: bool,
}

pub struct SessionService {
    pool: PgPool,
    absolute_lifetime: Duration,
    idle_lifetime: Duration,
}

impl SessionService {
    pub fn new(
        pool: PgPool,
        absolute_lifetime: Duration,
        idle_lifetime: Duration,
    ) -> Result<Self, AuthError> {
        if absolute_lifetime <= Duration::zero() || idle_lifetime <= Duration::zero() {
            return Err(AuthError::InvalidConfiguration);
        }
        Ok(Self {
            pool,
            absolute_lifetime,
            idle_lifetime,
        })
    }

    /// Issues an MFA-assured session through the caller's tax_auth-only pool.
    /// Only hashes of the independently generated secrets cross the database
    /// boundary; assurance comes from verified provider claims.
    pub async fn issue_session(
        &self,
        user_id: Uuid,
        assurance: ValidatedAssurance,
    ) -> Result<IssuedSession, AuthError> {
        self.insert_session(user_id, Some(assurance), None).await
    }

    /// Issues a replacement session and revokes the previous browser session in
    /// the same transaction. The previous CSRF secret is deliberately unnecessary.
    pub async fn issue_session_replacing(
        &self,
        user_id: Uuid,
        assurance: ValidatedAssurance,
        previous_token: Option<&str>,
    ) -> Result<IssuedSession, AuthError> {
        self.insert_session(user_id, Some(assurance), previous_token)
            .await
    }

    /// Creates an unassured session for local route-fixture tests only. Its NULL
    /// assurance metadata cannot satisfy MFA-sensitive actions.
    #[doc(hidden)]
    pub async fn issue_password_only_session_for_test(
        &self,
        user_id: Uuid,
    ) -> Result<IssuedSession, AuthError> {
        self.insert_session(user_id, None, None).await
    }

    async fn insert_session(
        &self,
        user_id: Uuid,
        assurance: Option<ValidatedAssurance>,
        previous_token: Option<&str>,
    ) -> Result<IssuedSession, AuthError> {
        let session_id = Uuid::new_v4();
        let token = SessionToken::generate(session_id);
        let csrf_token = CsrfToken::generate();
        let amr = assurance
            .as_ref()
            .map(|assurance| Json(assurance.amr.clone()));
        let session_amr = amr
            .as_ref()
            .map(|methods| methods.0.clone())
            .unwrap_or_default();
        let auth_time = assurance.as_ref().map(|assurance| assurance.auth_time);
        let mfa_satisfied_at = assurance
            .as_ref()
            .map(|assurance| assurance.mfa_satisfied_at);
        let previous_token = previous_token.and_then(|raw| SessionToken::parse(raw).ok());
        let mut transaction = self.pool.begin().await?;
        let (expires_at, idle_expires_at): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
            "INSERT INTO public.sessions \
             (id, user_id, token_hash, csrf_token_hash, expires_at, idle_expires_at, \
              amr, auth_time, mfa_satisfied_at) \
             VALUES ( \
                 $1, $2, $3, $4, \
                 statement_timestamp() + $5, \
                 LEAST(statement_timestamp() + $5, statement_timestamp() + $6), \
                 $7, $8, $9 \
             ) \
             RETURNING expires_at, idle_expires_at",
        )
        .bind(session_id)
        .bind(user_id)
        .bind(token.hash())
        .bind(csrf_token.hash())
        .bind(self.absolute_lifetime)
        .bind(self.idle_lifetime)
        .bind(amr)
        .bind(auth_time)
        .bind(mfa_satisfied_at)
        .fetch_one(&mut *transaction)
        .await?;
        if let Some(previous_token) = previous_token {
            sqlx::query(
                "UPDATE public.sessions \
                 SET revoked_at = statement_timestamp(), updated_at = statement_timestamp() \
                 WHERE id = $1 AND token_hash = $2 AND revoked_at IS NULL",
            )
            .bind(previous_token.session_id())
            .bind(previous_token.hash())
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;

        Ok(IssuedSession {
            session: ValidatedSession {
                session_id,
                user_id,
                expires_at,
                idle_expires_at,
                amr: session_amr,
                auth_time,
                mfa_satisfied_at,
            },
            token,
            csrf_token,
        })
    }

    pub async fn validate_session(&self, token: &str) -> Result<ValidatedSession, AuthError> {
        let token = SessionToken::parse(token)?;
        let (session, _) = self.load_validated(&token).await?;
        Ok(session)
    }

    /// Requires a live session whose stored provider claims prove recent OTP.
    /// The local validation timestamp is never substituted for provider auth_time.
    pub async fn require_recent_mfa(&self, token: &str) -> Result<ValidatedSession, AuthError> {
        let token = SessionToken::parse(token)?;
        let (session, _) = self.load_validated(&token).await?;
        AssurancePolicy::default().validate_recent_claims(
            &session.amr,
            session.auth_time,
            Utc::now(),
        )?;
        Ok(session)
    }

    pub async fn validate_csrf(
        &self,
        token: &str,
        csrf_token: &str,
    ) -> Result<ValidatedSession, AuthError> {
        let token = SessionToken::parse(token)?;
        let csrf_token = CsrfToken::parse(csrf_token)?;
        let (session, record) = self.load_validated(&token).await?;
        validate_csrf_hash(&csrf_token, &record)?;
        Ok(session)
    }

    /// Rotates the CSRF secret for a live session and returns only the new raw
    /// secret to the caller. PostgreSQL continues to receive hashes only.
    pub async fn rotate_csrf_token(
        &self,
        token: &str,
    ) -> Result<(ValidatedSession, CsrfToken), AuthError> {
        let token = SessionToken::parse(token)?;
        let csrf_token = CsrfToken::generate();
        type RotatedSession = (
            Uuid,
            DateTime<Utc>,
            DateTime<Utc>,
            Option<Json<Vec<String>>>,
            Option<DateTime<Utc>>,
            Option<DateTime<Utc>>,
        );
        let rotated: Option<RotatedSession> = sqlx::query_as(
            "UPDATE public.sessions \
             SET csrf_token_hash = $2, updated_at = statement_timestamp() \
             WHERE id = $1 \
               AND token_hash = $3 \
               AND revoked_at IS NULL \
               AND expires_at > statement_timestamp() \
               AND idle_expires_at > statement_timestamp() \
             RETURNING user_id, expires_at, idle_expires_at, amr, auth_time, mfa_satisfied_at",
        )
        .bind(token.session_id())
        .bind(csrf_token.hash())
        .bind(token.hash())
        .fetch_optional(&self.pool)
        .await?;
        let (user_id, expires_at, idle_expires_at, amr, auth_time, mfa_satisfied_at) =
            rotated.ok_or(AuthError::InvalidSession)?;
        Ok((
            ValidatedSession {
                session_id: token.session_id(),
                user_id,
                expires_at,
                idle_expires_at,
                amr: amr.map(|methods| methods.0).unwrap_or_default(),
                auth_time,
                mfa_satisfied_at,
            },
            csrf_token,
        ))
    }

    /// Extends idle expiry without ever extending the absolute expiry. The
    /// UPDATE repeats all credential and statement-time checks atomically.
    pub async fn touch_session(
        &self,
        token: &str,
        csrf_token: &str,
    ) -> Result<ValidatedSession, AuthError> {
        let token = SessionToken::parse(token)?;
        let csrf_token = CsrfToken::parse(csrf_token)?;
        let (_, record) = self.load_validated(&token).await?;
        validate_csrf_hash(&csrf_token, &record)?;
        let session_id = token.session_id();
        let touched: Option<(Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
            "UPDATE public.sessions \
             SET idle_expires_at = LEAST(expires_at, statement_timestamp() + $4), \
                 updated_at = statement_timestamp() \
             WHERE id = $1 \
               AND token_hash = $2 \
               AND csrf_token_hash = $3 \
               AND revoked_at IS NULL \
               AND expires_at > statement_timestamp() \
               AND idle_expires_at > statement_timestamp() \
             RETURNING user_id, expires_at, idle_expires_at",
        )
        .bind(session_id)
        .bind(token.hash())
        .bind(csrf_token.hash())
        .bind(self.idle_lifetime)
        .fetch_optional(&self.pool)
        .await?;
        let (user_id, expires_at, idle_expires_at) = touched.ok_or(AuthError::InvalidSession)?;
        Ok(ValidatedSession {
            session_id,
            user_id,
            expires_at,
            idle_expires_at,
            amr: record.amr.map(|methods| methods.0).unwrap_or_default(),
            auth_time: record.auth_time,
            mfa_satisfied_at: record.mfa_satisfied_at,
        })
    }

    pub async fn revoke_session(&self, token: &str, csrf_token: &str) -> Result<(), AuthError> {
        let token = SessionToken::parse(token)?;
        let csrf_token = CsrfToken::parse(csrf_token)?;
        let (_, record) = self.load_validated(&token).await?;
        validate_csrf_hash(&csrf_token, &record)?;
        let revoked = sqlx::query(
            "UPDATE public.sessions \
             SET revoked_at = statement_timestamp(), updated_at = statement_timestamp() \
             WHERE id = $1 \
               AND token_hash = $2 \
               AND csrf_token_hash = $3 \
               AND revoked_at IS NULL \
               AND expires_at > statement_timestamp() \
               AND idle_expires_at > statement_timestamp()",
        )
        .bind(token.session_id())
        .bind(token.hash())
        .bind(csrf_token.hash())
        .execute(&self.pool)
        .await?;
        if revoked.rows_affected() != 1 {
            return Err(AuthError::InvalidSession);
        }
        Ok(())
    }

    async fn load_validated(
        &self,
        token: &SessionToken,
    ) -> Result<(ValidatedSession, SessionRecord), AuthError> {
        let record = sqlx::query_as::<_, SessionRecord>(
            "SELECT user_id, token_hash, csrf_token_hash, expires_at, idle_expires_at, \
                    amr, auth_time, mfa_satisfied_at, revoked_at, \
                    expires_at > statement_timestamp() AS absolute_valid, \
                    idle_expires_at > statement_timestamp() AS idle_valid \
             FROM public.sessions WHERE id = $1",
        )
        .bind(token.session_id())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(AuthError::InvalidSession)?;

        let expected_hash = token.hash();
        let token_matches = hashes_match(&expected_hash, &record.token_hash);
        if !token_matches
            || record.revoked_at.is_some()
            || !record.absolute_valid
            || !record.idle_valid
        {
            return Err(AuthError::InvalidSession);
        }

        Ok((
            ValidatedSession {
                session_id: token.session_id(),
                user_id: record.user_id,
                expires_at: record.expires_at,
                idle_expires_at: record.idle_expires_at,
                amr: record
                    .amr
                    .as_ref()
                    .map(|methods| methods.0.clone())
                    .unwrap_or_default(),
                auth_time: record.auth_time,
                mfa_satisfied_at: record.mfa_satisfied_at,
            },
            record,
        ))
    }
}

fn validate_csrf_hash(csrf_token: &CsrfToken, record: &SessionRecord) -> Result<(), AuthError> {
    let expected_hash = csrf_token.hash();
    let valid = record
        .csrf_token_hash
        .as_deref()
        .is_some_and(|stored_hash| hashes_match(&expected_hash, stored_hash));
    if !valid {
        return Err(AuthError::InvalidCsrf);
    }
    Ok(())
}

fn hashes_match(expected: &str, stored: &str) -> bool {
    expected.as_bytes().ct_eq(stored.as_bytes()).into()
}
