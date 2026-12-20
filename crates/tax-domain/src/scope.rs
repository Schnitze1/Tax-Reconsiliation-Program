use crate::company_rules::company_rule_pack;
use chrono::NaiveDate;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    PrivateCompany,
    PublicCompany,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStatus {
    Standalone,
    TaxConsolidated,
    Consolidated,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Aud,
    Usd,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IncomePeriod {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl IncomePeriod {
    pub fn new(start: NaiveDate, end: NaiveDate) -> Self {
        Self { start, end }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngagementScopeInput {
    pub entity_kind: EntityKind,
    pub group_status: GroupStatus,
    pub period: IncomePeriod,
    pub currency: Currency,
}

impl EngagementScopeInput {
    pub fn standalone_private_company(
        start: NaiveDate,
        end: NaiveDate,
        currency: Currency,
    ) -> Self {
        Self {
            entity_kind: EntityKind::PrivateCompany,
            group_status: GroupStatus::Standalone,
            period: IncomePeriod::new(start, end),
            currency,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ScopeError {
    #[error("unsupported Release 1 scope: {0}")]
    Unsupported(&'static str),
}

#[derive(Debug)]
pub struct ReleaseOneScope;

impl ReleaseOneScope {
    pub fn validate(input: EngagementScopeInput) -> Result<(), ScopeError> {
        if input.entity_kind != EntityKind::PrivateCompany {
            return Err(ScopeError::Unsupported("public companies"));
        }

        match input.group_status {
            GroupStatus::Standalone => {}
            GroupStatus::TaxConsolidated => {
                return Err(ScopeError::Unsupported("tax-consolidated groups"));
            }
            GroupStatus::Consolidated => {
                return Err(ScopeError::Unsupported("consolidated groups"));
            }
            GroupStatus::Global => {
                return Err(ScopeError::Unsupported("global groups"));
            }
        }

        if input.currency != Currency::Aud {
            return Err(ScopeError::Unsupported("non-AUD currencies"));
        }

        if company_rule_pack(input.period).is_none() {
            return Err(ScopeError::Unsupported(
                "income period has no registered company rule pack",
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn valid_scope_input() -> EngagementScopeInput {
        EngagementScopeInput::standalone_private_company(
            date(2025, 7, 1),
            date(2026, 6, 30),
            Currency::Aud,
        )
    }

    #[test]
    fn accepts_both_exact_standard_periods() {
        for (start, end) in [
            (date(2024, 7, 1), date(2025, 6, 30)),
            (date(2025, 7, 1), date(2026, 6, 30)),
        ] {
            let input = EngagementScopeInput::standalone_private_company(start, end, Currency::Aud);

            assert!(ReleaseOneScope::validate(input).is_ok());
        }
    }

    #[test]
    fn rejects_public_companies_as_unsupported() {
        let mut input = valid_scope_input();
        input.entity_kind = EntityKind::PublicCompany;

        assert_eq!(
            ReleaseOneScope::validate(input),
            Err(ScopeError::Unsupported("public companies"))
        );
    }

    #[test]
    fn rejects_tax_consolidated_group_as_unsupported() {
        let mut input = valid_scope_input();
        input.group_status = GroupStatus::TaxConsolidated;

        assert_eq!(
            ReleaseOneScope::validate(input),
            Err(ScopeError::Unsupported("tax-consolidated groups"))
        );
    }

    #[test]
    fn rejects_consolidated_group_as_unsupported() {
        let mut input = valid_scope_input();
        input.group_status = GroupStatus::Consolidated;

        assert_eq!(
            ReleaseOneScope::validate(input),
            Err(ScopeError::Unsupported("consolidated groups"))
        );
    }

    #[test]
    fn rejects_global_group_as_unsupported() {
        let mut input = valid_scope_input();
        input.group_status = GroupStatus::Global;

        assert_eq!(
            ReleaseOneScope::validate(input),
            Err(ScopeError::Unsupported("global groups"))
        );
    }

    #[test]
    fn rejects_non_aud_and_non_standard_periods() {
        let mut non_aud = valid_scope_input();
        non_aud.currency = Currency::Usd;
        assert_eq!(
            ReleaseOneScope::validate(non_aud),
            Err(ScopeError::Unsupported("non-AUD currencies"))
        );

        let unsupported_periods = [
            (date(2024, 7, 2), date(2025, 6, 30)),
            (date(2024, 7, 1), date(2025, 6, 29)),
            (date(2025, 7, 2), date(2026, 6, 30)),
            (date(2025, 7, 1), date(2026, 6, 29)),
            (date(2025, 1, 1), date(2025, 12, 31)),
            (date(2023, 7, 1), date(2024, 6, 30)),
            (date(2026, 7, 1), date(2027, 6, 30)),
        ];

        for (start, end) in unsupported_periods {
            let input = EngagementScopeInput::standalone_private_company(start, end, Currency::Aud);
            assert_eq!(
                ReleaseOneScope::validate(input),
                Err(ScopeError::Unsupported(
                    "income period has no registered company rule pack"
                ))
            );
        }
    }
}
