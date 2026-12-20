use std::fmt;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountDisposition {
    Included { canonical_account_code: String },
    Excluded { reason: String },
    Unresolved,
}

impl AccountDisposition {
    pub fn included(canonical_account_code: impl Into<String>) -> Result<Self, DispositionError> {
        let canonical_account_code = canonical_account_code.into().trim().to_owned();
        if canonical_account_code.is_empty() {
            return Err(DispositionError::EmptyCanonicalAccountCode);
        }
        Ok(Self::Included {
            canonical_account_code,
        })
    }

    pub fn excluded(reason: impl Into<String>) -> Result<Self, DispositionError> {
        let reason = reason.into().trim().to_owned();
        if reason.is_empty() {
            return Err(DispositionError::EmptyExclusionReason);
        }
        Ok(Self::Excluded { reason })
    }

    pub fn validate(&self) -> Result<(), DispositionError> {
        match self {
            Self::Included {
                canonical_account_code,
            } if canonical_account_code.trim().is_empty() => {
                Err(DispositionError::EmptyCanonicalAccountCode)
            }
            Self::Excluded { reason } if reason.trim().is_empty() => {
                Err(DispositionError::EmptyExclusionReason)
            }
            _ => Ok(()),
        }
    }

    pub fn canonical_account_code(&self) -> Option<&str> {
        match self {
            Self::Included {
                canonical_account_code,
            } => Some(canonical_account_code),
            Self::Excluded { .. } | Self::Unresolved => None,
        }
    }

    pub fn exclusion_reason(&self) -> Option<&str> {
        match self {
            Self::Excluded { reason } => Some(reason),
            Self::Included { .. } | Self::Unresolved => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DispositionError {
    #[error("an included disposition requires a non-empty canonical account code")]
    EmptyCanonicalAccountCode,
    #[error("an excluded disposition requires a non-empty reason")]
    EmptyExclusionReason,
    #[error("unknown source account code `{0}`")]
    UnknownAccountCode(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletenessReport {
    pub(crate) included_count: usize,
    pub(crate) excluded_count: usize,
    pub(crate) unresolved_account_codes: Vec<String>,
}

impl CompletenessReport {
    pub(crate) fn new(
        included_count: usize,
        excluded_count: usize,
        unresolved_account_codes: Vec<String>,
    ) -> Self {
        Self {
            included_count,
            excluded_count,
            unresolved_account_codes,
        }
    }

    pub fn included_count(&self) -> usize {
        self.included_count
    }

    pub fn excluded_count(&self) -> usize {
        self.excluded_count
    }

    pub fn unresolved_account_codes(&self) -> &[String] {
        &self.unresolved_account_codes
    }

    pub fn is_complete(&self) -> bool {
        self.unresolved_account_codes.is_empty()
    }
}

impl fmt::Display for CompletenessReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_complete() {
            return write!(formatter, "all account dispositions are complete");
        }

        write!(
            formatter,
            "unresolved account dispositions block the final result: {}",
            self.unresolved_account_codes.join(", ")
        )
    }
}

impl std::error::Error for CompletenessReport {}
