use crate::scope::IncomePeriod;
use chrono::NaiveDate;
use rust_decimal::Decimal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompanyRulePack {
    period: IncomePeriod,
    display_name: &'static str,
    bre_rule_version: &'static str,
    aggregated_turnover_threshold_dollars: i64,
    passive_income_threshold_numerator: u8,
    passive_income_threshold_denominator: u8,
    base_rate_entity_percentage: i64,
    standard_corporate_percentage: i64,
}

impl CompanyRulePack {
    pub const fn period(&self) -> IncomePeriod {
        self.period
    }

    pub const fn display_name(&self) -> &'static str {
        self.display_name
    }

    pub const fn bre_rule_version(&self) -> &'static str {
        self.bre_rule_version
    }

    pub(crate) fn aggregated_turnover_threshold(&self) -> Decimal {
        Decimal::from(self.aggregated_turnover_threshold_dollars)
    }

    pub(crate) const fn passive_income_threshold_numerator(&self) -> u8 {
        self.passive_income_threshold_numerator
    }

    pub(crate) const fn passive_income_threshold_denominator(&self) -> u8 {
        self.passive_income_threshold_denominator
    }

    pub fn base_rate_entity_rate(&self) -> Decimal {
        Decimal::new(self.base_rate_entity_percentage, 2)
    }

    pub fn standard_corporate_rate(&self) -> Decimal {
        Decimal::new(self.standard_corporate_percentage, 2)
    }
}

const fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    match NaiveDate::from_ymd_opt(year, month, day) {
        Some(date) => date,
        None => panic!("invalid company rule-pack date"),
    }
}

pub const FY2024_25_PERIOD: IncomePeriod = IncomePeriod {
    start: date(2024, 7, 1),
    end: date(2025, 6, 30),
};

pub static FY2024_25_RULE_PACK: CompanyRulePack = CompanyRulePack {
    period: FY2024_25_PERIOD,
    display_name: "2024-25",
    bre_rule_version: "au-bre-2024-25-draft",
    aggregated_turnover_threshold_dollars: 50_000_000,
    passive_income_threshold_numerator: 4,
    passive_income_threshold_denominator: 5,
    base_rate_entity_percentage: 25,
    standard_corporate_percentage: 30,
};

pub const FY2025_26_PERIOD: IncomePeriod = IncomePeriod {
    start: date(2025, 7, 1),
    end: date(2026, 6, 30),
};

pub static FY2025_26_RULE_PACK: CompanyRulePack = CompanyRulePack {
    period: FY2025_26_PERIOD,
    display_name: "2025-26",
    bre_rule_version: "au-bre-2025-26-draft",
    aggregated_turnover_threshold_dollars: 50_000_000,
    passive_income_threshold_numerator: 4,
    passive_income_threshold_denominator: 5,
    base_rate_entity_percentage: 25,
    standard_corporate_percentage: 30,
};

static COMPANY_RULE_PACKS: &[CompanyRulePack] = &[FY2024_25_RULE_PACK, FY2025_26_RULE_PACK];

pub fn company_rule_packs() -> &'static [CompanyRulePack] {
    COMPANY_RULE_PACKS
}

pub fn company_rule_pack(period: IncomePeriod) -> Option<&'static CompanyRulePack> {
    COMPANY_RULE_PACKS
        .iter()
        .find(|rule_pack| rule_pack.period == period)
}

#[cfg(test)]
mod tests {
    use super::company_rule_pack;
    use crate::scope::IncomePeriod;
    use chrono::NaiveDate;
    use rust_decimal_macros::dec;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    #[test]
    fn selects_both_years_only_by_exact_standard_period() {
        for (start, end, display_name, rule_version) in [
            (
                date(2024, 7, 1),
                date(2025, 6, 30),
                "2024-25",
                "au-bre-2024-25-draft",
            ),
            (
                date(2025, 7, 1),
                date(2026, 6, 30),
                "2025-26",
                "au-bre-2025-26-draft",
            ),
        ] {
            let pack = company_rule_pack(IncomePeriod::new(start, end))
                .unwrap_or_else(|| panic!("{display_name} must have a company rule pack"));

            assert_eq!(pack.period(), IncomePeriod::new(start, end));
            assert_eq!(pack.display_name(), display_name);
            assert_eq!(pack.bre_rule_version(), rule_version);
            assert_eq!(pack.base_rate_entity_rate(), dec!(0.25));
            assert_eq!(pack.standard_corporate_rate(), dec!(0.30));
        }

        for unsupported in [
            IncomePeriod::new(date(2024, 7, 2), date(2025, 6, 30)),
            IncomePeriod::new(date(2024, 7, 1), date(2025, 6, 29)),
            IncomePeriod::new(date(2025, 7, 2), date(2026, 6, 30)),
            IncomePeriod::new(date(2025, 7, 1), date(2026, 6, 29)),
            IncomePeriod::new(date(2023, 7, 1), date(2024, 6, 30)),
            IncomePeriod::new(date(2026, 7, 1), date(2027, 6, 30)),
        ] {
            assert!(company_rule_pack(unsupported).is_none());
        }
    }
}
