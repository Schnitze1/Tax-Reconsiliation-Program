use std::{env, future::Future, net::IpAddr};

use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tax_auth::{AuthError, SessionService};
use tokio::sync::Mutex;
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
const TEST_DATABASE_PREFIX: &str = "tax_auth_test_";
const BOOTSTRAP_SQL: &str = include_str!("../../../db/bootstrap.sql");

static TEST_DATABASE_LOCK: Mutex<()> = Mutex::const_new(());

struct TestContext {
    admin: PgPool,
    auth: PgPool,
    user_id: Uuid,
}

struct TestLogin {
    name: String,
    password: String,
}

#[tokio::test]
async fn issue_validate_touch_and_revoke_store_only_hashes() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = service(&context.auth, 3_600, 900);
        let issued = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let raw_session = issued.session_token().to_string();
        let raw_csrf = issued.csrf_token().to_string();
        assert_opaque_session_token(&raw_session, issued.session().session_id);
        assert_opaque_secret(&raw_csrf);
        assert_ne!(secret_part(&raw_session), raw_csrf);

        let stored: (
            Uuid,
            Uuid,
            String,
            Option<String>,
            DateTime<Utc>,
            DateTime<Utc>,
        ) = sqlx::query_as(
            "SELECT id, user_id, token_hash, csrf_token_hash, expires_at, idle_expires_at \
                 FROM public.sessions WHERE id = $1",
        )
        .bind(issued.session().session_id)
        .fetch_one(&context.admin)
        .await?;
        assert_eq!(stored.0, issued.session().session_id);
        assert_eq!(stored.1, context.user_id);
        assert_eq!(stored.2, secret_hash(secret_part(&raw_session)));
        assert_eq!(stored.3.as_deref(), Some(secret_hash(&raw_csrf).as_str()));
        assert!(!stored.2.contains(secret_part(&raw_session)));
        assert!(stored.4 > stored.5);

        let validated = service.validate_session(&raw_session).await?;
        assert_eq!(validated, issued.session().clone());
        assert_eq!(
            service.validate_csrf(&raw_session, &raw_csrf).await?,
            validated
        );

        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        let touched = service.touch_session(&raw_session, &raw_csrf).await?;
        assert!(touched.idle_expires_at > validated.idle_expires_at);
        assert_eq!(touched.expires_at, validated.expires_at);

        let second = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let second_csrf = second.csrf_token().to_string();
        assert_invalid(
            service.revoke_session(&raw_session, &second_csrf).await,
            "cross-session CSRF must not revoke a session",
        );
        assert!(service.validate_session(&raw_session).await.is_ok());
        assert_invalid(
            service.revoke_session(&raw_session, "").await,
            "CSRF is mandatory for revocation",
        );

        service.revoke_session(&raw_session, &raw_csrf).await?;
        assert_invalid(
            service.validate_session(&raw_session).await,
            "revoked session",
        );
        assert_invalid(
            service.validate_csrf(&raw_session, &raw_csrf).await,
            "CSRF on a revoked session",
        );
        assert_invalid(
            service.touch_session(&raw_session, &raw_csrf).await,
            "touch on a revoked session",
        );

        for debug in [
            format!("{issued:?}"),
            format!("{:?}", issued.session_token()),
            format!("{:?}", issued.csrf_token()),
        ] {
            assert!(!debug.contains(&raw_session));
            assert!(!debug.contains(&raw_csrf));
            assert!(!debug.contains(secret_part(&raw_session)));
        }

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn malformed_unknown_and_wrong_session_secrets_fail_closed_without_leaks() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = service(&context.auth, 3_600, 900);
        let issued = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let other = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let raw = issued.session_token().to_string();
        let csrf = issued.csrf_token().to_string();
        let other_secret = secret_part(&other.session_token().to_string()).to_string();
        let wrong_secret = replace_secret(&raw, &other_secret);
        let unknown = replace_session_id(&raw, Uuid::new_v4());

        for malformed in [
            String::new(),
            "not-a-token".to_string(),
            format!("{}.short", Uuid::new_v4()),
            format!("{}.{}", Uuid::new_v4(), Uuid::new_v4()),
            format!("not-a-uuid.{}", secret_part(&raw)),
            format!("{raw}.extra"),
            format!("{}.{}", Uuid::new_v4(), "a".repeat(43)),
        ] {
            assert_invalid(
                service.validate_session(&malformed).await,
                "malformed session token",
            );
        }

        for invalid in [wrong_secret, unknown] {
            let error = service
                .validate_session(&invalid)
                .await
                .expect_err("unknown or wrong-secret sessions must fail");
            let rendered = format!("{error} {error:?}");
            assert!(!rendered.contains(&invalid));
            assert!(!rendered.contains(secret_part(&invalid)));
            assert_invalid(
                service.touch_session(&invalid, &csrf).await,
                "touch with invalid session credentials",
            );
            assert_invalid(
                service.revoke_session(&invalid, &csrf).await,
                "revoke with invalid session credentials",
            );
        }

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn csrf_is_required_and_bound_to_the_exact_live_session() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = service(&context.auth, 3_600, 900);
        let first = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let second = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let first_raw = first.session_token().to_string();
        let second_raw = second.session_token().to_string();
        let first_csrf = first.csrf_token().to_string();
        let second_csrf = second.csrf_token().to_string();
        let original_idle = first.session().idle_expires_at;

        for wrong in ["", "not-a-csrf-secret", second_csrf.as_str()] {
            assert_invalid(
                service.validate_csrf(&first_raw, wrong).await,
                "missing, malformed, or cross-session CSRF",
            );
            assert_invalid(
                service.touch_session(&first_raw, wrong).await,
                "state change without the session's CSRF token",
            );
            assert_invalid(
                service.revoke_session(&first_raw, wrong).await,
                "revocation without the session's CSRF token",
            );
        }

        assert_eq!(
            service.validate_csrf(&first_raw, &first_csrf).await?,
            first.session().clone()
        );
        assert_eq!(
            service.validate_csrf(&second_raw, &second_csrf).await?,
            second.session().clone()
        );
        let error = service
            .validate_csrf(&first_raw, &second_csrf)
            .await
            .expect_err("cross-session CSRF must fail");
        let rendered = format!("{error} {error:?}");
        assert!(!rendered.contains(&second_csrf));

        let stored_idle: DateTime<Utc> =
            sqlx::query_scalar("SELECT idle_expires_at FROM public.sessions WHERE id = $1")
                .bind(first.session().session_id)
                .fetch_one(&context.admin)
                .await?;
        assert_eq!(
            stored_idle, original_idle,
            "failed touches must not mutate idle expiry"
        );

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn absolute_expiry_fails_every_validation_and_state_change() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = service(&context.auth, 1, 3_600);
        let issued = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let raw = issued.session_token().to_string();
        let csrf = issued.csrf_token().to_string();
        assert!(service.validate_session(&raw).await.is_ok());
        tokio::time::sleep(std::time::Duration::from_millis(1_250)).await;

        assert_invalid(service.validate_session(&raw).await, "absolute expiry");
        assert_invalid(
            service.validate_csrf(&raw, &csrf).await,
            "CSRF after absolute expiry",
        );
        assert_invalid(
            service.touch_session(&raw, &csrf).await,
            "touch after absolute expiry",
        );
        assert_invalid(
            service.revoke_session(&raw, &csrf).await,
            "revoke after absolute expiry",
        );

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn idle_expiry_fails_every_validation_and_state_change() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = service(&context.auth, 3_600, 1);
        let issued = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let raw = issued.session_token().to_string();
        let csrf = issued.csrf_token().to_string();
        assert!(service.validate_session(&raw).await.is_ok());
        tokio::time::sleep(std::time::Duration::from_millis(1_250)).await;

        assert_invalid(service.validate_session(&raw).await, "idle expiry");
        assert_invalid(
            service.validate_csrf(&raw, &csrf).await,
            "CSRF after idle expiry",
        );
        assert_invalid(
            service.touch_session(&raw, &csrf).await,
            "touch after idle expiry",
        );
        assert_invalid(
            service.revoke_session(&raw, &csrf).await,
            "revoke after idle expiry",
        );

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn tax_auth_is_nologin_and_cannot_access_engagement_or_audit_data() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let role: (bool, bool, bool, bool, bool, bool) = sqlx::query_as(
            "SELECT rolcanlogin, rolsuper, rolbypassrls, rolinherit, rolcreatedb, rolcreaterole \
             FROM pg_roles WHERE rolname = 'tax_auth'",
        )
        .fetch_one(&context.admin)
        .await?;
        assert_eq!(role, (false, false, false, true, false, false));

        let grants: Vec<(String, String)> = sqlx::query_as(
            "SELECT table_name::text, privilege_type::text \
             FROM information_schema.role_table_grants \
             WHERE table_schema = 'public' AND grantee = 'tax_auth' \
             ORDER BY table_name, privilege_type",
        )
        .fetch_all(&context.admin)
        .await?;
        let expected = [
            ("oidc_flows", "SELECT"),
            ("oidc_identities", "INSERT"),
            ("oidc_identities", "SELECT"),
            ("oidc_identities", "UPDATE"),
            ("sessions", "SELECT"),
            ("users", "SELECT"),
        ]
        .into_iter()
        .map(|(table, privilege)| (table.to_string(), privilege.to_string()))
        .collect::<Vec<_>>();
        assert_eq!(grants, expected);

        let column_grants: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT column_grant.table_name::text, column_grant.column_name::text, \
                    column_grant.privilege_type::text \
             FROM information_schema.column_privileges AS column_grant \
             WHERE column_grant.table_schema = 'public' \
               AND column_grant.grantee = 'tax_auth' \
               AND NOT EXISTS ( \
                   SELECT FROM information_schema.role_table_grants AS table_grant \
                   WHERE table_grant.table_schema = column_grant.table_schema \
                     AND table_grant.table_name = column_grant.table_name \
                     AND table_grant.grantee = column_grant.grantee \
                     AND table_grant.privilege_type = column_grant.privilege_type \
               ) \
             ORDER BY column_grant.table_name, column_grant.column_name, \
                      column_grant.privilege_type",
        )
        .fetch_all(&context.admin)
        .await?;
        let expected_columns = [
            ("oidc_flows", "browser_binding_hash", "INSERT"),
            ("oidc_flows", "consumed_at", "UPDATE"),
            ("oidc_flows", "expires_at", "INSERT"),
            ("oidc_flows", "nonce", "INSERT"),
            ("oidc_flows", "pkce_verifier", "INSERT"),
            ("oidc_flows", "state_hash", "INSERT"),
            ("sessions", "amr", "INSERT"),
            ("sessions", "auth_time", "INSERT"),
            ("sessions", "csrf_token_hash", "INSERT"),
            ("sessions", "csrf_token_hash", "UPDATE"),
            ("sessions", "expires_at", "INSERT"),
            ("sessions", "id", "INSERT"),
            ("sessions", "idle_expires_at", "INSERT"),
            ("sessions", "idle_expires_at", "UPDATE"),
            ("sessions", "mfa_satisfied_at", "INSERT"),
            ("sessions", "revoked_at", "UPDATE"),
            ("sessions", "token_hash", "INSERT"),
            ("sessions", "updated_at", "UPDATE"),
            ("sessions", "user_id", "INSERT"),
        ]
        .into_iter()
        .map(|(table, column, privilege)| {
            (table.to_string(), column.to_string(), privilege.to_string())
        })
        .collect::<Vec<_>>();
        assert_eq!(column_grants, expected_columns);

        let organisation = Uuid::new_v4();
        let auditor = Uuid::new_v4();
        let engagement = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO public.organisations (id, name, organisation_kind) VALUES \
             ($1, 'Auth isolation client', 'client'), ($2, 'Auth isolation auditor', 'auditor')",
        )
        .bind(organisation)
        .bind(auditor)
        .execute(&context.admin)
        .await?;
        sqlx::query(
            "INSERT INTO public.engagements (id, client_organisation_id, name, created_by) \
             VALUES ($1, $2, 'Auth isolation engagement', $3)",
        )
        .bind(engagement)
        .bind(organisation)
        .bind(context.user_id)
        .execute(&context.admin)
        .await?;
        sqlx::query(
            "INSERT INTO public.engagement_grants \
             (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
             VALUES ($1, $2, now(), now() + interval '1 hour', $3)",
        )
        .bind(engagement)
        .bind(auditor)
        .bind(context.user_id)
        .execute(&context.admin)
        .await?;
        sqlx::query(
            "INSERT INTO public.audit_events (engagement_id, actor_user_id, event_type) \
             VALUES ($1, $2, 'auth.isolation.test')",
        )
        .bind(engagement)
        .bind(context.user_id)
        .execute(&context.admin)
        .await?;

        for table in [
            "organisations",
            "organisation_memberships",
            "engagements",
            "engagement_grants",
            "audit_events",
        ] {
            let error = sqlx::query(&format!("SELECT * FROM public.{table}"))
                .execute(&context.auth)
                .await
                .expect_err("tax_auth must not read engagement/authorization/audit data");
            assert_sqlstate(&error, "42501");
        }
        let error = sqlx::query("UPDATE public.users SET display_name = 'forbidden'")
            .execute(&context.auth)
            .await
            .expect_err("tax_auth needs only SELECT on users");
        assert_sqlstate(&error, "42501");
        let visible_users: i64 = sqlx::query_scalar("SELECT count(*) FROM public.users")
            .fetch_one(&context.auth)
            .await?;
        assert_eq!(visible_users, 1);

        let flow: Uuid = sqlx::query_scalar(
            "INSERT INTO public.oidc_flows \
             (state_hash, nonce, pkce_verifier, expires_at) \
             VALUES ($1, 'test-nonce', 'test-pkce-verifier', \
                     statement_timestamp() + interval '5 minutes') RETURNING id",
        )
        .bind("ab".repeat(32))
        .fetch_one(&context.auth)
        .await?;
        let consumed: DateTime<Utc> = sqlx::query_scalar(
            "UPDATE public.oidc_flows SET consumed_at = statement_timestamp() \
             WHERE id = $1 AND consumed_at IS NULL RETURNING consumed_at",
        )
        .bind(flow)
        .fetch_one(&context.auth)
        .await?;
        assert!(consumed <= Utc::now() + Duration::seconds(1));
        let error = sqlx::query(
            "UPDATE public.oidc_flows SET consumed_at = statement_timestamp() WHERE id = $1",
        )
        .bind(flow)
        .execute(&context.auth)
        .await
        .expect_err("an OIDC flow must be consumable only once");
        assert!(error.to_string().contains("already been consumed"));

        let (rls_enabled, rls_forced): (bool, bool) = sqlx::query_as(
            "SELECT relrowsecurity, relforcerowsecurity \
             FROM pg_class WHERE oid = 'public.oidc_flows'::regclass",
        )
        .fetch_one(&context.admin)
        .await?;
        assert!(rls_enabled && rls_forced);
        let policy_roles: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT unnest(policy.roles)::text FROM pg_policies AS policy \
             WHERE policy.schemaname = 'public' AND policy.tablename = 'oidc_flows'",
        )
        .fetch_all(&context.admin)
        .await?;
        assert_eq!(policy_roles, vec!["tax_auth".to_string()]);

        let app = create_application_login(&context.admin, &admin_url, &database).await?;
        let error = sqlx::query("SELECT * FROM public.oidc_flows")
            .execute(&app)
            .await
            .expect_err("OIDC flows must not be visible to tax_app");
        assert_sqlstate(&error, "42501");
        app.close().await;

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn recent_mfa_requires_live_session_otp_and_fresh_provider_auth_time() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = service(&context.auth, 3_600, 900);
        let issued = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let raw = issued.session_token().to_string();
        let csrf = issued.csrf_token().to_string();

        for (amr, auth_time, mfa_satisfied_at, scenario) in [
            (json!([]), None, None, "missing assurance"),
            (
                json!(["pwd"]),
                Some(Utc::now()),
                Some(Utc::now()),
                "password-only AMR",
            ),
            (
                json!(["pwd", "otp"]),
                Some(Utc::now() - Duration::minutes(11)),
                Some(Utc::now()),
                "stale provider auth_time with recent mfa_satisfied_at",
            ),
            (
                json!(["otp"]),
                Some(Utc::now() + Duration::minutes(1)),
                Some(Utc::now() + Duration::minutes(2)),
                "future provider auth_time",
            ),
        ] {
            sqlx::query(
                "UPDATE public.sessions SET amr = $2, auth_time = $3, mfa_satisfied_at = $4 \
                 WHERE id = $1",
            )
            .bind(issued.session().session_id)
            .bind(amr)
            .bind(auth_time)
            .bind(mfa_satisfied_at)
            .execute(&context.admin)
            .await?;
            let error = service.require_recent_mfa(&raw).await.expect_err(scenario);
            assert!(
                matches!(error, AuthError::InsufficientAssurance),
                "{scenario}"
            );
        }

        sqlx::query(
            "UPDATE public.sessions SET amr = $2, auth_time = $3, mfa_satisfied_at = $4 \
             WHERE id = $1",
        )
        .bind(issued.session().session_id)
        .bind(json!(["pwd", "otp"]))
        .bind(Utc::now() - Duration::minutes(5))
        .bind(Utc::now())
        .execute(&context.admin)
        .await?;
        let validated = service.require_recent_mfa(&raw).await?;
        assert_eq!(validated.session_id, issued.session().session_id);

        let other = service
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let wrong_secret = replace_secret(&raw, secret_part(&other.session_token().to_string()));
        let unknown = replace_session_id(&raw, Uuid::new_v4());
        for invalid in [wrong_secret, unknown] {
            let error = service
                .require_recent_mfa(&invalid)
                .await
                .expect_err("wrong or unknown session credentials must fail");
            assert!(matches!(error, AuthError::InvalidSession));
        }
        let error = service
            .require_recent_mfa("not-a-session")
            .await
            .expect_err("malformed session must fail");
        assert!(matches!(error, AuthError::InvalidSession));

        service.revoke_session(&raw, &csrf).await?;
        let error = service
            .require_recent_mfa(&raw)
            .await
            .expect_err("revoked session must fail");
        assert!(matches!(error, AuthError::InvalidSession));

        close(context).await;
        Ok(())
    })
    .await
}

#[test]
fn test_admin_url_rejects_non_loopback_and_wrong_port_before_mutation() {
    for url in [
        "postgres://tax_admin:password@192.0.2.1:55432/tax_reconciliation",
        "postgres://tax_admin:password@127.0.0.1:55433/tax_reconciliation",
    ] {
        let error = validate_test_admin_url(url).expect_err("unsafe URL must be rejected");
        assert!(error.to_string().contains("loopback"));
    }
}

fn service(pool: &PgPool, absolute_seconds: i64, idle_seconds: i64) -> SessionService {
    SessionService::new(
        pool.clone(),
        Duration::seconds(absolute_seconds),
        Duration::seconds(idle_seconds),
    )
    .expect("positive test lifetimes")
}

fn assert_opaque_session_token(token: &str, expected_id: Uuid) {
    let (id, secret) = token.split_once('.').expect("session token contains a dot");
    assert_eq!(id, expected_id.to_string());
    assert_eq!(
        Uuid::parse_str(id).expect("session ID is a UUID"),
        expected_id
    );
    assert_opaque_secret(secret);
    assert!(
        Uuid::parse_str(secret).is_err(),
        "token secret must not be a UUID"
    );
}

fn assert_opaque_secret(secret: &str) {
    let decoded = URL_SAFE_NO_PAD
        .decode(secret)
        .expect("secret is unpadded base64url");
    assert_eq!(decoded.len(), 32, "secret must contain 32 random bytes");
    assert_eq!(secret.len(), 43);
    assert!(!secret.contains('='));
}

fn secret_part(token: &str) -> &str {
    token
        .split_once('.')
        .expect("session token contains a dot")
        .1
}

fn secret_hash(secret: &str) -> String {
    let decoded = URL_SAFE_NO_PAD.decode(secret).expect("valid test secret");
    hex::encode(Sha256::digest(decoded))
}

fn replace_secret(token: &str, replacement: &str) -> String {
    let id = token.split_once('.').expect("session token").0;
    format!("{id}.{replacement}")
}

fn replace_session_id(token: &str, replacement: Uuid) -> String {
    format!("{replacement}.{}", secret_part(token))
}

fn assert_invalid<T: std::fmt::Debug>(result: Result<T, AuthError>, context: &str) {
    assert!(
        matches!(
            result,
            Err(AuthError::InvalidSession | AuthError::InvalidCsrf)
        ),
        "{context}: {result:?}"
    );
}

async fn run_isolated<F, Fut>(scenario: F) -> Result<()>
where
    F: FnOnce(String, String) -> Fut + 'static,
    Fut: Future<Output = Result<()>> + 'static,
{
    let _guard = TEST_DATABASE_LOCK.lock().await;
    let admin_url = env::var("TAX_TEST_ADMIN_URL").unwrap_or_else(|_| DEFAULT_ADMIN_URL.into());
    let admin_url = validate_test_admin_url(&admin_url)?;
    let database = format!("{TEST_DATABASE_PREFIX}{}", Uuid::new_v4().simple());
    let admin = PgPool::connect(&admin_url).await?;
    sqlx::query(&format!("CREATE DATABASE {database}"))
        .execute(&admin)
        .await?;
    admin.close().await;

    let scenario = scenario(admin_url.clone(), database.clone());
    let scenario = tokio::task::LocalSet::new()
        .run_until(async move { tokio::task::spawn_local(scenario).await })
        .await;
    let cleanup = cleanup_test_database(&admin_url, &database).await;
    match scenario {
        Ok(Ok(())) => cleanup,
        Ok(Err(error)) => {
            if let Err(cleanup_error) = cleanup {
                return Err(error.context(format!("cleanup also failed: {cleanup_error:#}")));
            }
            Err(error)
        }
        Err(join_error) => {
            cleanup?;
            std::panic::resume_unwind(join_error.into_panic());
        }
    }
}

async fn setup(admin_url: &str, database: &str) -> Result<TestContext> {
    let database_url = database_url(admin_url, database)?;
    let admin = PgPool::connect(&database_url).await?;
    let mut connection = admin.acquire().await?;
    sqlx::query(BOOTSTRAP_SQL).execute(&mut *connection).await?;
    sqlx::query(&format!(
        "GRANT CONNECT ON DATABASE {} TO tax_migrator",
        quote_identifier(database)
    ))
    .execute(&mut *connection)
    .await?;
    sqlx::query("REVOKE CREATE ON SCHEMA public FROM PUBLIC")
        .execute(&mut *connection)
        .await?;
    sqlx::query("GRANT USAGE ON SCHEMA public TO tax_app")
        .execute(&mut *connection)
        .await?;
    sqlx::query("GRANT USAGE, CREATE ON SCHEMA public TO tax_migrator WITH GRANT OPTION")
        .execute(&mut *connection)
        .await?;

    let migration_result: Result<()> = async {
        sqlx::query("SET ROLE tax_migrator")
            .execute(&mut *connection)
            .await?;
        sqlx::migrate!("../tax-persistence/migrations")
            .run(&mut *connection)
            .await
            .context("run real SQL migrations as tax_migrator")?;
        Ok(())
    }
    .await;
    let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
    migration_result?;
    reset_result?;
    drop(connection);

    let user_id = Uuid::new_v4();
    sqlx::query("INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, 'Auth Test')")
        .bind(user_id)
        .bind(format!("{user_id}@auth.test"))
        .execute(&admin)
        .await?;
    let login = create_login(&admin, database, "auth", "tax_auth").await?;
    let auth = PgPool::connect(&login_database_url(&database_url, &login)?).await?;
    let current_user: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&auth)
        .await?;
    assert_eq!(current_user, login.name);
    Ok(TestContext {
        admin,
        auth,
        user_id,
    })
}

async fn create_application_login(
    admin: &PgPool,
    admin_url: &str,
    database: &str,
) -> Result<PgPool> {
    let database_url = database_url(admin_url, database)?;
    let login = create_login(admin, database, "app", "tax_app").await?;
    Ok(PgPool::connect(&login_database_url(&database_url, &login)?).await?)
}

async fn create_login(
    admin: &PgPool,
    database: &str,
    suffix: &str,
    parent_role: &str,
) -> Result<TestLogin> {
    let login = TestLogin {
        name: format!("{database}_{suffix}"),
        password: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };
    sqlx::query(&format!(
        "CREATE ROLE {} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE \
         NOBYPASSRLS INHERIT PASSWORD '{}'",
        login.name, login.password
    ))
    .execute(admin)
    .await?;
    sqlx::query(&format!("GRANT {parent_role} TO {}", login.name))
        .execute(admin)
        .await?;
    Ok(login)
}

async fn close(context: TestContext) {
    context.auth.close().await;
    context.admin.close().await;
}

async fn cleanup_test_database(admin_url: &str, database: &str) -> Result<()> {
    if !database.starts_with(TEST_DATABASE_PREFIX) || database == "tax_reconciliation" {
        bail!("refusing to drop a non-test database: {database}");
    }
    let admin = PgPool::connect(admin_url).await?;
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = $1 AND pid <> pg_backend_pid()",
    )
    .bind(database)
    .execute(&admin)
    .await?;
    let drop_result = sqlx::query(&format!("DROP DATABASE {database}"))
        .execute(&admin)
        .await;
    let auth_role_result = sqlx::query(&format!("DROP ROLE IF EXISTS {database}_auth"))
        .execute(&admin)
        .await;
    let app_role_result = sqlx::query(&format!("DROP ROLE IF EXISTS {database}_app"))
        .execute(&admin)
        .await;
    admin.close().await;
    drop_result?;
    auth_role_result?;
    app_role_result?;
    Ok(())
}

fn validate_test_admin_url(admin_url: &str) -> Result<String> {
    let url = Url::parse(admin_url)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(domain)) => {
            domain.eq_ignore_ascii_case("localhost")
                || domain
                    .parse::<IpAddr>()
                    .is_ok_and(|address| address.is_loopback())
        }
        _ => false,
    };
    if !loopback || url.port() != Some(55_432) {
        bail!("TAX_TEST_ADMIN_URL must use a loopback host and explicit port 55432");
    }
    Ok(url.into())
}

fn database_url(admin_url: &str, database: &str) -> Result<String> {
    let mut url = Url::parse(admin_url)?;
    url.set_path(database);
    Ok(url.into())
}

fn login_database_url(database_url: &str, login: &TestLogin) -> Result<String> {
    let mut url = Url::parse(database_url)?;
    url.set_username(&login.name)
        .map_err(|_| anyhow::anyhow!("could not set test username"))?;
    url.set_password(Some(&login.password))
        .map_err(|_| anyhow::anyhow!("could not set test password"))?;
    Ok(url.into())
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

fn assert_sqlstate(error: &sqlx::Error, expected: &str) {
    let actual = error
        .as_database_error()
        .and_then(|database_error| database_error.code());
    assert_eq!(
        actual.as_deref(),
        Some(expected),
        "unexpected database error: {error:#}"
    );
}
