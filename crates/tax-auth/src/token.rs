use std::fmt;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::AuthError;

const SECRET_BYTES: usize = 32;
const ENCODED_SECRET_BYTES: usize = 43;

type Secret = [u8; SECRET_BYTES];

/// The raw cookie value is available only through explicit `Display` usage.
pub struct SessionToken {
    session_id: Uuid,
    secret: Secret,
}

impl SessionToken {
    pub(crate) fn generate(session_id: Uuid) -> Self {
        Self {
            session_id,
            secret: random_secret(),
        }
    }

    pub(crate) fn parse(token: &str) -> Result<Self, AuthError> {
        let (raw_session_id, secret) = token.split_once('.').ok_or(AuthError::InvalidSession)?;
        if secret.contains('.') {
            return Err(AuthError::InvalidSession);
        }
        let session_id = Uuid::parse_str(raw_session_id).map_err(|_| AuthError::InvalidSession)?;
        if session_id.to_string() != raw_session_id {
            return Err(AuthError::InvalidSession);
        }
        Ok(Self {
            session_id,
            secret: decode_secret(secret).ok_or(AuthError::InvalidSession)?,
        })
    }

    pub const fn session_id(&self) -> Uuid {
        self.session_id
    }

    pub(crate) fn hash(&self) -> String {
        hash_secret(&self.secret)
    }
}

impl fmt::Display for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}.{}",
            self.session_id,
            URL_SAFE_NO_PAD.encode(self.secret)
        )
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionToken")
            .field("session_id", &self.session_id)
            .field("secret", &"[REDACTED]")
            .finish()
    }
}

/// The raw CSRF value is available only through explicit `Display` usage.
pub struct CsrfToken {
    secret: Secret,
}

impl CsrfToken {
    pub(crate) fn generate() -> Self {
        Self {
            secret: random_secret(),
        }
    }

    pub(crate) fn parse(token: &str) -> Result<Self, AuthError> {
        Ok(Self {
            secret: decode_secret(token).ok_or(AuthError::InvalidCsrf)?,
        })
    }

    pub(crate) fn hash(&self) -> String {
        hash_secret(&self.secret)
    }
}

impl fmt::Display for CsrfToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&URL_SAFE_NO_PAD.encode(self.secret))
    }
}

impl fmt::Debug for CsrfToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CsrfToken([REDACTED])")
    }
}

fn random_secret() -> Secret {
    let mut secret = [0_u8; SECRET_BYTES];
    OsRng.fill_bytes(&mut secret);
    secret
}

fn decode_secret(encoded: &str) -> Option<Secret> {
    if encoded.len() != ENCODED_SECRET_BYTES {
        return None;
    }
    let decoded = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    let secret = Secret::try_from(decoded.as_slice()).ok()?;
    if URL_SAFE_NO_PAD.encode(secret) != encoded {
        return None;
    }
    Some(secret)
}

fn hash_secret(secret: &Secret) -> String {
    hex::encode(Sha256::digest(secret))
}
