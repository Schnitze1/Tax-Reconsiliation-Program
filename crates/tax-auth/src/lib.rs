//! Opaque database-backed session and CSRF authentication.
//!
//! Raw session, CSRF, and OIDC browser-binding secrets are returned only for
//! transport to the caller. PostgreSQL receives and stores their SHA-256 hashes,
//! never the raw secrets.

mod assurance;
mod error;
mod oidc;
mod service;
mod token;

pub use assurance::{AssurancePolicy, DEFAULT_MAX_AUTH_AGE_MINUTES, ValidatedAssurance};
pub use error::AuthError;
pub use oidc::{
    ConsumedOidcFlow, OidcAuthorizationRequest, OidcConfig, OidcService, ValidatedOidcIdentity,
};
pub use service::{SessionService, ValidatedSession};
pub use token::{CsrfToken, SessionToken};

use std::fmt;

/// A newly issued session and the two secrets that must be sent separately to
/// the client. Its `Debug` implementation deliberately redacts both secrets.
pub struct IssuedSession {
    pub(crate) session: ValidatedSession,
    pub(crate) token: SessionToken,
    pub(crate) csrf_token: CsrfToken,
}

impl IssuedSession {
    pub const fn session(&self) -> &ValidatedSession {
        &self.session
    }

    pub const fn session_token(&self) -> &SessionToken {
        &self.token
    }

    pub const fn csrf_token(&self) -> &CsrfToken {
        &self.csrf_token
    }
}

impl fmt::Debug for IssuedSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IssuedSession")
            .field("session", &self.session)
            .field("session_token", &"[REDACTED]")
            .field("csrf_token", &"[REDACTED]")
            .finish()
    }
}
