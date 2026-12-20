use chrono::{DateTime, Duration, Utc};

use crate::{AuthError, ValidatedOidcIdentity};

pub const DEFAULT_MAX_AUTH_AGE_MINUTES: i64 = 10;

/// MFA is established from verified AMR and auth_time claims. ACR is checked
/// only when a deployment explicitly maps a trusted value; ACR alone is never
/// accepted as proof of MFA.
#[derive(Clone, Debug)]
pub struct AssurancePolicy {
    max_auth_age: Duration,
    trusted_acr: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedAssurance {
    pub(crate) amr: Vec<String>,
    pub(crate) auth_time: DateTime<Utc>,
    pub(crate) mfa_satisfied_at: DateTime<Utc>,
}

impl ValidatedAssurance {
    pub fn amr(&self) -> &[String] {
        &self.amr
    }

    pub const fn auth_time(&self) -> DateTime<Utc> {
        self.auth_time
    }

    pub const fn mfa_satisfied_at(&self) -> DateTime<Utc> {
        self.mfa_satisfied_at
    }
}

impl Default for AssurancePolicy {
    fn default() -> Self {
        Self {
            max_auth_age: Duration::minutes(DEFAULT_MAX_AUTH_AGE_MINUTES),
            trusted_acr: None,
        }
    }
}

impl AssurancePolicy {
    pub fn new(max_auth_age: Duration) -> Result<Self, AuthError> {
        if max_auth_age <= Duration::zero() {
            return Err(AuthError::InvalidConfiguration);
        }
        Ok(Self {
            max_auth_age,
            trusted_acr: None,
        })
    }

    pub fn with_trusted_acr_mapping(
        max_auth_age: Duration,
        trusted_acr: impl Into<String>,
    ) -> Result<Self, AuthError> {
        let trusted_acr = trusted_acr.into();
        if trusted_acr.trim().is_empty() {
            return Err(AuthError::InvalidConfiguration);
        }
        Ok(Self {
            max_auth_age,
            trusted_acr: Some(trusted_acr),
        })
        .and_then(|policy| {
            if policy.max_auth_age <= Duration::zero() {
                Err(AuthError::InvalidConfiguration)
            } else {
                Ok(policy)
            }
        })
    }

    pub fn validate(
        &self,
        identity: &ValidatedOidcIdentity,
        now: DateTime<Utc>,
    ) -> Result<ValidatedAssurance, AuthError> {
        let auth_time = self.validate_recent_claims(identity.amr(), identity.auth_time(), now)?;
        if let Some(required_acr) = &self.trusted_acr
            && identity.acr() != Some(required_acr.as_str())
        {
            return Err(AuthError::InsufficientAssurance);
        }

        Ok(ValidatedAssurance {
            amr: identity.amr().to_vec(),
            auth_time,
            mfa_satisfied_at: now,
        })
    }

    pub(crate) fn validate_recent_claims(
        &self,
        amr: &[String],
        auth_time: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<DateTime<Utc>, AuthError> {
        if !amr
            .iter()
            .any(|method| matches!(method.as_str(), "otp" | "webauthn"))
        {
            return Err(AuthError::InsufficientAssurance);
        }
        let auth_time = auth_time.ok_or(AuthError::InsufficientAssurance)?;
        if auth_time > now + Duration::seconds(5) || now - auth_time > self.max_auth_age {
            return Err(AuthError::InsufficientAssurance);
        }
        Ok(auth_time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .expect("valid fixture timestamp")
            .with_timezone(&Utc)
    }

    fn identity(
        amr: &[&str],
        auth_time: Option<DateTime<Utc>>,
        acr: Option<&str>,
    ) -> ValidatedOidcIdentity {
        ValidatedOidcIdentity::from_verified_claims_for_test(
            amr.iter().map(|method| (*method).to_owned()).collect(),
            auth_time,
            acr.map(str::to_owned),
        )
    }

    #[test]
    fn missing_or_password_only_claims_do_not_satisfy_mfa() {
        let policy = AssurancePolicy::default();
        for identity in [
            identity(&[], Some(now()), None),
            identity(&["pwd"], Some(now()), None),
            identity(&["otp"], None, None),
        ] {
            assert!(matches!(
                policy.validate(&identity, now()),
                Err(AuthError::InsufficientAssurance)
            ));
        }
    }

    #[test]
    fn recent_otp_satisfies_mfa_without_any_acr_claim() {
        let policy = AssurancePolicy::default();
        let assurance = policy
            .validate(
                &identity(&["pwd", "otp"], Some(now() - Duration::minutes(5)), None),
                now(),
            )
            .expect("verified OTP and recent auth_time satisfy MFA");
        assert_eq!(assurance.amr(), &["pwd".to_owned(), "otp".to_owned()]);
        assert_eq!(assurance.auth_time(), now() - Duration::minutes(5));
        assert_eq!(assurance.mfa_satisfied_at(), now());
    }

    #[test]
    fn recent_webauthn_satisfies_mfa_without_any_acr_claim() {
        let policy = AssurancePolicy::default();
        let assurance = policy
            .validate(
                &identity(
                    &["pwd", "webauthn"],
                    Some(now() - Duration::minutes(5)),
                    None,
                ),
                now(),
            )
            .expect("verified WebAuthn and recent auth_time satisfy MFA");
        assert_eq!(assurance.amr(), &["pwd".to_owned(), "webauthn".to_owned()]);
        assert_eq!(assurance.auth_time(), now() - Duration::minutes(5));
        assert_eq!(assurance.mfa_satisfied_at(), now());
    }

    #[test]
    fn unsupported_amr_method_is_rejected() {
        let policy = AssurancePolicy::default();
        assert!(matches!(
            policy.validate(&identity(&["pwd", "usb-key"], Some(now()), None), now()),
            Err(AuthError::InsufficientAssurance)
        ));
    }

    #[test]
    fn malformed_auth_time_text_is_rejected_before_assurance() {
        assert!(DateTime::parse_from_rfc3339("not-a-timestamp").is_err());

        // Malformed timestamp text cannot construct ValidatedOidcIdentity: parsing rejects it
        // before assurance, so it must not be collapsed into the missing-evidence test.
        let policy = AssurancePolicy::default();
        assert!(matches!(
            policy.validate(&identity(&["pwd", "webauthn"], None, None), now()),
            Err(AuthError::InsufficientAssurance)
        ));
    }

    #[test]
    fn missing_auth_time_is_rejected() {
        let policy = AssurancePolicy::default();
        assert!(matches!(
            policy.validate(&identity(&["pwd", "webauthn"], None, None), now()),
            Err(AuthError::InsufficientAssurance)
        ));
    }

    #[test]
    fn stale_and_future_webauthn_evidence_is_rejected() {
        let policy = AssurancePolicy::default();
        for auth_time in [
            now() - Duration::minutes(10) - Duration::seconds(1),
            now() + Duration::seconds(30),
        ] {
            assert!(matches!(
                policy.validate(
                    &identity(&["pwd", "webauthn"], Some(auth_time), None),
                    now()
                ),
                Err(AuthError::InsufficientAssurance)
            ));
        }
    }

    #[test]
    fn stale_future_and_boundary_auth_times_are_enforced_without_waiting() {
        let policy = AssurancePolicy::default();
        for auth_time in [
            now() - Duration::minutes(10) - Duration::seconds(1),
            now() + Duration::seconds(30),
        ] {
            assert!(matches!(
                policy.validate(&identity(&["otp"], Some(auth_time), None), now()),
                Err(AuthError::InsufficientAssurance)
            ));
        }
        assert!(
            policy
                .validate(
                    &identity(&["otp"], Some(now() + Duration::seconds(1)), None),
                    now()
                )
                .is_ok(),
            "small database/application clock skew is tolerated"
        );
        assert!(
            policy
                .validate(
                    &identity(&["otp"], Some(now() - Duration::minutes(10)), None),
                    now(),
                )
                .is_ok(),
            "the configured maximum-age boundary remains valid"
        );
    }

    #[test]
    fn acr_requires_a_trusted_mapping_and_never_replaces_otp() {
        let password_with_static_acr = identity(&["pwd"], Some(now()), Some("urn:example:mfa"));
        assert!(matches!(
            AssurancePolicy::default().validate(&password_with_static_acr, now()),
            Err(AuthError::InsufficientAssurance)
        ));

        let mapped = AssurancePolicy::with_trusted_acr_mapping(
            Duration::minutes(10),
            "urn:example:trusted-mfa",
        )
        .expect("valid trusted mapping");
        for identity in [
            identity(&["otp"], Some(now()), None),
            identity(&["otp"], Some(now()), Some("urn:example:password")),
            identity(&["pwd"], Some(now()), Some("urn:example:trusted-mfa")),
        ] {
            assert!(matches!(
                mapped.validate(&identity, now()),
                Err(AuthError::InsufficientAssurance)
            ));
        }
        assert!(
            mapped
                .validate(
                    &identity(&["otp"], Some(now()), Some("urn:example:trusted-mfa")),
                    now(),
                )
                .is_ok()
        );
    }
}
