/// Authentication failures intentionally contain no session or CSRF secrets.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid session credentials")]
    InvalidSession,
    #[error("invalid CSRF token")]
    InvalidCsrf,
    #[error("session lifetimes must be positive")]
    InvalidConfiguration,
    #[error("invalid OIDC configuration")]
    InvalidOidcConfiguration,
    #[error("OIDC provider operation failed")]
    OidcProvider,
    #[error("OIDC flow is invalid, expired, or already consumed")]
    InvalidOidcFlow,
    #[error("OIDC identity token validation failed")]
    InvalidIdToken,
    #[error("MFA assurance requirements were not met")]
    InsufficientAssurance,
    #[error("authentication database operation failed")]
    Database(#[from] sqlx::Error),
}
