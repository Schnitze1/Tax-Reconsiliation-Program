use crate::company_rules::{
    CompanyRulePack, FY2025_26_RULE_PACK, company_rule_pack, company_rule_packs,
};
use crate::scope::{GroupStatus, IncomePeriod};
use num_bigint::BigInt;
use rust_decimal::Decimal;
use thiserror::Error;

pub const BRE_2025_26_RULE_VERSION: &str = FY2025_26_RULE_PACK.bre_rule_version();

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreInput {
    pub aggregated_turnover: Option<Decimal>,
    pub assessable_income: Option<Decimal>,
    pub bre_passive_income: Option<Decimal>,
    pub corporate_tax_entity_confirmed: Option<bool>,
    pub aggregation_complete: Option<bool>,
    pub passive_income_classification_complete: Option<bool>,
    pub period: IncomePeriod,
    pub group_status: GroupStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreStatus {
    Eligible,
    Ineligible,
    InsufficientEvidence,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreAssessment {
    pub rule_version: &'static str,
    pub status: BreStatus,
    pub reasons: Vec<String>,
    pub missing_fields: Vec<String>,
    /// Display metadata only; the legal threshold decision uses exact checked cross-products.
    pub passive_ratio: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BreError {
    #[error("{field} must not be negative; correct the statutory input before assessing BRE")]
    NegativeStatutoryInput { field: &'static str },
    #[error(
        "bre_passive_income must not exceed assessable_income; reconcile the statutory inputs before assessing BRE"
    )]
    PassiveIncomeExceedsAssessableIncome,
}

#[derive(Debug)]
pub struct Bre2025_26;

pub fn evaluate(input: &BreInput) -> Result<BreAssessment, BreError> {
    let Some(rule_pack) = company_rule_pack(input.period) else {
        let supported_periods = company_rule_packs()
            .iter()
            .map(|rule_pack| {
                let period = rule_pack.period();
                format!("{} to {}", period.start, period.end)
            })
            .collect::<Vec<_>>()
            .join(", ");
        return Ok(assessment(
            &FY2025_26_RULE_PACK,
            BreStatus::Unsupported,
            vec![format!(
                "only these income periods are supported by draft company rules: {supported_periods}"
            )],
            Vec::new(),
            None,
        ));
    };

    evaluate_with_rule_pack(input, rule_pack)
}

impl Bre2025_26 {
    pub fn evaluate(input: &BreInput) -> Result<BreAssessment, BreError> {
        evaluate(input)
    }
}

fn evaluate_with_rule_pack(
    input: &BreInput,
    rule_pack: &CompanyRulePack,
) -> Result<BreAssessment, BreError> {
    if input.group_status != GroupStatus::Standalone {
        return Ok(assessment(
                rule_pack,
                BreStatus::Unsupported,
                vec![
                    "only standalone scope is supported; consolidated, global, and tax-consolidated groups are unsupported"
                        .to_owned(),
                ],
                Vec::new(),
                None,
            ));
    }

    for (field, value) in [
        ("aggregated_turnover", input.aggregated_turnover),
        ("assessable_income", input.assessable_income),
        ("bre_passive_income", input.bre_passive_income),
    ] {
        if value.is_some_and(|amount| amount < Decimal::ZERO) {
            return Err(BreError::NegativeStatutoryInput { field });
        }
    }

    if let (Some(passive), Some(assessable)) = (input.bre_passive_income, input.assessable_income)
        && passive > assessable
    {
        return Err(BreError::PassiveIncomeExceedsAssessableIncome);
    }

    if input
        .aggregated_turnover
        .is_some_and(|turnover| turnover >= rule_pack.aggregated_turnover_threshold())
    {
        return Ok(assessment(
            rule_pack,
            BreStatus::Ineligible,
            vec!["aggregated turnover is $50,000,000 or more".to_owned()],
            Vec::new(),
            None,
        ));
    }

    if input.corporate_tax_entity_confirmed == Some(false) {
        return Ok(assessment(
            rule_pack,
            BreStatus::Ineligible,
            vec!["the entity is not confirmed as a corporate tax entity".to_owned()],
            Vec::new(),
            None,
        ));
    }

    let (passive_ratio, passive_over_threshold) =
        match (input.bre_passive_income, input.assessable_income) {
            (Some(_), Some(assessable)) if assessable.is_zero() => (None, false),
            (Some(passive), Some(assessable)) => (
                passive.checked_div(assessable),
                exact_passive_over_threshold(passive, assessable, rule_pack),
            ),
            _ => (None, false),
        };

    if passive_over_threshold {
        return Ok(assessment(
            rule_pack,
            BreStatus::Ineligible,
            vec!["BRE passive income is more than 80% of assessable income".to_owned()],
            Vec::new(),
            passive_ratio,
        ));
    }

    let mut missing_fields = Vec::new();
    let mut reasons = Vec::new();

    if input.aggregated_turnover.is_none() {
        missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "aggregated_turnover",
            "aggregated_turnover is required to assess the less-than-$50,000,000 threshold",
        );
    }
    if input.assessable_income.is_none() {
        missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "assessable_income",
            "assessable_income is required to calculate the BRE passive-income ratio",
        );
    }
    if input.bre_passive_income.is_none() {
        missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "bre_passive_income",
            "bre_passive_income is required to calculate the BRE passive-income ratio",
        );
    }
    if input.corporate_tax_entity_confirmed.is_none() {
        missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "corporate_tax_entity_confirmed",
            "corporate_tax_entity_confirmed is required to confirm corporate-tax-entity status",
        );
    }
    match input.aggregation_complete {
        None => missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "aggregation_complete",
            "aggregation_complete must confirm that aggregated turnover includes every required connected or affiliated entity",
        ),
        Some(false) => missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "aggregation_complete",
            "aggregation_complete is false; aggregated-turnover evidence is incomplete",
        ),
        Some(true) => {}
    }
    match input.passive_income_classification_complete {
        None => missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "passive_income_classification_complete",
            "passive_income_classification_complete must confirm that BRE passive-income classification is complete",
        ),
        Some(false) => missing_evidence(
            &mut missing_fields,
            &mut reasons,
            "passive_income_classification_complete",
            "passive_income_classification_complete is false; BRE passive-income classification is incomplete",
        ),
        Some(true) => {}
    }

    if input.assessable_income == Some(Decimal::ZERO) {
        reasons.push(
                "assessable_income is zero; the passive-income ratio is insufficient evidence pending Tax Rule Owner treatment"
                    .to_owned(),
            );
    }

    if !missing_fields.is_empty() || !reasons.is_empty() {
        return Ok(assessment(
            rule_pack,
            BreStatus::InsufficientEvidence,
            reasons,
            missing_fields,
            passive_ratio,
        ));
    }

    Ok(assessment(
            rule_pack,
            BreStatus::Eligible,
            vec![
                "aggregated turnover is below $50,000,000 and BRE passive income is no more than 80% of assessable income"
                    .to_owned(),
            ],
            Vec::new(),
            passive_ratio,
        ))
}

fn exact_passive_over_threshold(
    passive: Decimal,
    assessable: Decimal,
    rule_pack: &CompanyRulePack,
) -> bool {
    let passive_cross_product = BigInt::from(rule_pack.passive_income_threshold_denominator())
        * BigInt::from(passive.mantissa())
        * power_of_ten(assessable.scale());
    let assessable_cross_product = BigInt::from(rule_pack.passive_income_threshold_numerator())
        * BigInt::from(assessable.mantissa())
        * power_of_ten(passive.scale());

    passive_cross_product > assessable_cross_product
}

fn power_of_ten(exponent: u32) -> BigInt {
    BigInt::from(10u8).pow(exponent)
}

fn missing_evidence(
    missing_fields: &mut Vec<String>,
    reasons: &mut Vec<String>,
    field: &'static str,
    reason: &str,
) {
    missing_fields.push(field.to_owned());
    reasons.push(reason.to_owned());
}

fn assessment(
    rule_pack: &CompanyRulePack,
    status: BreStatus,
    reasons: Vec<String>,
    missing_fields: Vec<String>,
    passive_ratio: Option<Decimal>,
) -> BreAssessment {
    BreAssessment {
        rule_version: rule_pack.bre_rule_version(),
        status,
        reasons,
        missing_fields,
        passive_ratio,
    }
}

#[cfg(test)]
mod tests {
    use super::{Bre2025_26, BreError, BreInput, BreStatus};
    use crate::scope::{GroupStatus, IncomePeriod};
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    fn empty_input() -> BreInput {
        BreInput {
            aggregated_turnover: None,
            assessable_income: None,
            bre_passive_income: None,
            corporate_tax_entity_confirmed: None,
            aggregation_complete: None,
            passive_income_classification_complete: None,
            period: IncomePeriod::new(date(2025, 7, 1), date(2026, 6, 30)),
            group_status: GroupStatus::Standalone,
        }
    }

    fn valid_input() -> BreInput {
        BreInput {
            aggregated_turnover: Some(dec!(1000000)),
            assessable_income: Some(dec!(1000000)),
            bre_passive_income: Some(dec!(200000)),
            corporate_tax_entity_confirmed: Some(true),
            aggregation_complete: Some(true),
            passive_income_classification_complete: Some(true),
            ..empty_input()
        }
    }

    fn valid_fy2024_25_input() -> BreInput {
        BreInput {
            period: IncomePeriod::new(date(2024, 7, 1), date(2025, 6, 30)),
            ..valid_input()
        }
    }

    fn evaluate(input: &BreInput) -> Result<super::BreAssessment, BreError> {
        Bre2025_26::evaluate(input)
    }

    fn assert_missing(input: BreInput, expected_field: &str) {
        let assessment = evaluate(&input).expect("missing evidence is not an input error");
        assert_eq!(assessment.status, BreStatus::InsufficientEvidence);
        assert_eq!(assessment.missing_fields, vec![expected_field.to_owned()]);
        assert!(
            assessment
                .reasons
                .iter()
                .any(|reason| reason.contains(expected_field)),
            "reason must identify {expected_field}: {:?}",
            assessment.reasons
        );
    }

    #[test]
    fn eligible_at_turnover_and_passive_ratio_boundaries() {
        let input = BreInput {
            aggregated_turnover: Some(dec!(49999999.99)),
            assessable_income: Some(dec!(1000000)),
            bre_passive_income: Some(dec!(800000)),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("valid statutory inputs");

        assert_eq!(assessment.status, BreStatus::Eligible);
        assert_eq!(assessment.passive_ratio, Some(dec!(0.8)));
        assert!(assessment.missing_fields.is_empty());
        assert!(!assessment.reasons.is_empty());
    }

    #[test]
    fn turnover_exactly_50m_is_ineligible() {
        let input = BreInput {
            aggregated_turnover: Some(dec!(50000000)),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("valid statutory inputs");

        assert_eq!(assessment.status, BreStatus::Ineligible);
        assert!(assessment.missing_fields.is_empty());
        assert!(
            assessment
                .reasons
                .iter()
                .any(|reason| reason.contains("50,000,000"))
        );
    }

    #[test]
    fn passive_ratio_above_80_percent_is_ineligible() {
        let input = BreInput {
            assessable_income: Some(dec!(1000000)),
            bre_passive_income: Some(dec!(800001)),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("valid statutory inputs");

        assert_eq!(assessment.status, BreStatus::Ineligible);
        assert_eq!(assessment.passive_ratio, Some(dec!(0.800001)));
        assert!(
            assessment
                .reasons
                .iter()
                .any(|reason| reason.contains("80%"))
        );
    }

    #[test]
    fn exact_passive_threshold_does_not_use_rounded_display_ratio() {
        let input = BreInput {
            assessable_income: Some(dec!(5)),
            bre_passive_income: Some(dec!(4.0000000000000000000000000001)),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("valid high-precision statutory inputs");

        assert_eq!(assessment.status, BreStatus::Ineligible);
        assert_eq!(assessment.passive_ratio, Some(dec!(0.8)));
    }

    #[test]
    fn exact_threshold_extreme_decimals_are_mathematically_correct() {
        let tiny_ratio = evaluate(&BreInput {
            assessable_income: Some(Decimal::MAX),
            bre_passive_income: Some(Decimal::ONE),
            ..valid_input()
        })
        .expect("extreme Decimals must not panic or overflow");
        assert_eq!(tiny_ratio.status, BreStatus::Eligible);

        let quarter_max = Decimal::MAX / Decimal::from(4);
        let unit_ratio = evaluate(&BreInput {
            assessable_income: Some(quarter_max),
            bre_passive_income: Some(quarter_max),
            ..valid_input()
        })
        .expect("extreme Decimals must not panic or overflow");
        assert_eq!(unit_ratio.status, BreStatus::Ineligible);
    }

    #[test]
    fn fy2024_25_boundaries_use_the_same_exact_thresholds() {
        let eligible = evaluate(&BreInput {
            aggregated_turnover: Some(dec!(49999999.99)),
            assessable_income: Some(dec!(1000000)),
            bre_passive_income: Some(dec!(800000)),
            ..valid_fy2024_25_input()
        })
        .expect("eligible FY2024-25 boundary inputs");
        assert_eq!(eligible.status, BreStatus::Eligible);
        assert_eq!(eligible.rule_version, "au-bre-2024-25-draft");
        assert_eq!(eligible.passive_ratio, Some(dec!(0.8)));

        let turnover = evaluate(&BreInput {
            aggregated_turnover: Some(dec!(50000000)),
            ..valid_fy2024_25_input()
        })
        .expect("FY2024-25 turnover boundary");
        assert_eq!(turnover.status, BreStatus::Ineligible);
        assert_eq!(turnover.rule_version, "au-bre-2024-25-draft");

        let passive = evaluate(&BreInput {
            assessable_income: Some(dec!(5)),
            bre_passive_income: Some(dec!(4.0000000000000000000000000001)),
            ..valid_fy2024_25_input()
        })
        .expect("FY2024-25 high-precision passive boundary");
        assert_eq!(passive.status, BreStatus::Ineligible);
        assert_eq!(passive.rule_version, "au-bre-2024-25-draft");
        assert_eq!(passive.passive_ratio, Some(dec!(0.8)));
    }

    #[test]
    fn fy2024_25_preserves_insufficient_and_unsupported_group_behavior() {
        let insufficient = evaluate(&BreInput {
            aggregated_turnover: None,
            ..valid_fy2024_25_input()
        })
        .expect("FY2024-25 missing evidence");
        assert_eq!(insufficient.status, BreStatus::InsufficientEvidence);
        assert_eq!(insufficient.rule_version, "au-bre-2024-25-draft");
        assert_eq!(insufficient.missing_fields, vec!["aggregated_turnover"]);
        assert!(
            insufficient
                .reasons
                .iter()
                .any(|reason| reason.contains("aggregated_turnover"))
        );

        let unsupported = evaluate(&BreInput {
            group_status: GroupStatus::Global,
            ..valid_fy2024_25_input()
        })
        .expect("FY2024-25 unsupported group");
        assert_eq!(unsupported.status, BreStatus::Unsupported);
        assert_eq!(unsupported.rule_version, "au-bre-2024-25-draft");
        assert!(unsupported.missing_fields.is_empty());
        assert_eq!(unsupported.passive_ratio, None);
        assert!(
            unsupported
                .reasons
                .iter()
                .any(|reason| reason.contains("standalone"))
        );
    }

    #[test]
    fn decisive_turnover_failure_is_not_hidden_by_missing_fields() {
        let input = BreInput {
            aggregated_turnover: Some(dec!(50000000)),
            ..empty_input()
        };

        let assessment = evaluate(&input).expect("decisive turnover failure");

        assert_eq!(assessment.status, BreStatus::Ineligible);
        assert!(assessment.missing_fields.is_empty());
    }

    #[test]
    fn decisive_passive_ratio_failure_is_not_hidden_by_missing_turnover() {
        let input = BreInput {
            aggregated_turnover: None,
            assessable_income: Some(dec!(1000000)),
            bre_passive_income: Some(dec!(800001)),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("decisive passive-ratio failure");

        assert_eq!(assessment.status, BreStatus::Ineligible);
        assert_eq!(assessment.passive_ratio, Some(dec!(0.800001)));
        assert!(assessment.missing_fields.is_empty());
    }

    #[test]
    fn each_missing_required_field_returns_named_insufficient_evidence() {
        let mut input = valid_input();
        input.aggregated_turnover = None;
        assert_missing(input, "aggregated_turnover");

        let mut input = valid_input();
        input.assessable_income = None;
        assert_missing(input, "assessable_income");

        let mut input = valid_input();
        input.bre_passive_income = None;
        assert_missing(input, "bre_passive_income");

        let mut input = valid_input();
        input.corporate_tax_entity_confirmed = None;
        assert_missing(input, "corporate_tax_entity_confirmed");

        let mut input = valid_input();
        input.aggregation_complete = None;
        assert_missing(input, "aggregation_complete");

        let mut input = valid_input();
        input.passive_income_classification_complete = None;
        assert_missing(input, "passive_income_classification_complete");
    }

    #[test]
    fn empty_input_lists_all_required_missing_fields() {
        let assessment = evaluate(&empty_input()).expect("empty evidence is not an input error");

        assert_eq!(assessment.status, BreStatus::InsufficientEvidence);
        assert_eq!(
            assessment.missing_fields,
            vec![
                "aggregated_turnover",
                "assessable_income",
                "bre_passive_income",
                "corporate_tax_entity_confirmed",
                "aggregation_complete",
                "passive_income_classification_complete",
            ]
        );
        assert_eq!(assessment.reasons.len(), 6);
        assert_eq!(assessment.passive_ratio, None);
    }

    #[test]
    fn false_corporate_entity_confirmation_is_ineligible() {
        let input = BreInput {
            corporate_tax_entity_confirmed: Some(false),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("decisive entity-status failure");

        assert_eq!(assessment.status, BreStatus::Ineligible);
        assert!(assessment.missing_fields.is_empty());
        assert!(
            assessment
                .reasons
                .iter()
                .any(|reason| reason.contains("corporate tax entity"))
        );
    }

    #[test]
    fn incomplete_aggregation_and_classification_confirmations_are_insufficient() {
        let aggregation = evaluate(&BreInput {
            aggregation_complete: Some(false),
            ..valid_input()
        })
        .expect("incomplete aggregation is an evidence outcome");
        assert_eq!(aggregation.status, BreStatus::InsufficientEvidence);
        assert_eq!(aggregation.missing_fields, vec!["aggregation_complete"]);
        assert!(
            aggregation
                .reasons
                .iter()
                .any(|reason| reason.contains("aggregation_complete"))
        );

        let classification = evaluate(&BreInput {
            passive_income_classification_complete: Some(false),
            ..valid_input()
        })
        .expect("incomplete classification is an evidence outcome");
        assert_eq!(classification.status, BreStatus::InsufficientEvidence);
        assert_eq!(
            classification.missing_fields,
            vec!["passive_income_classification_complete"]
        );
        assert!(
            classification
                .reasons
                .iter()
                .any(|reason| reason.contains("passive_income_classification_complete"))
        );
    }

    #[test]
    fn zero_assessable_income_returns_insufficient_without_a_ratio() {
        let input = BreInput {
            assessable_income: Some(dec!(0)),
            bre_passive_income: Some(dec!(0)),
            ..valid_input()
        };

        let assessment = evaluate(&input).expect("zero denominator must not panic");

        assert_eq!(assessment.status, BreStatus::InsufficientEvidence);
        assert_eq!(assessment.passive_ratio, None);
        assert!(assessment.missing_fields.is_empty());
        assert!(
            assessment
                .reasons
                .iter()
                .any(|reason| reason.contains("zero") && reason.contains("assessable_income"))
        );
    }

    #[test]
    fn negative_statutory_inputs_return_actionable_errors() {
        let cases = [
            (
                "aggregated_turnover",
                BreInput {
                    aggregated_turnover: Some(dec!(-0.01)),
                    ..valid_input()
                },
            ),
            (
                "assessable_income",
                BreInput {
                    assessable_income: Some(dec!(-0.01)),
                    ..valid_input()
                },
            ),
            (
                "bre_passive_income",
                BreInput {
                    bre_passive_income: Some(dec!(-0.01)),
                    ..valid_input()
                },
            ),
        ];

        for (field, input) in cases {
            assert_eq!(
                evaluate(&input),
                Err(BreError::NegativeStatutoryInput { field })
            );
        }
    }

    #[test]
    fn passive_income_above_assessable_income_returns_input_error() {
        let input = BreInput {
            assessable_income: Some(dec!(100)),
            bre_passive_income: Some(dec!(100.01)),
            ..valid_input()
        };

        assert_eq!(
            evaluate(&input),
            Err(BreError::PassiveIncomeExceedsAssessableIncome)
        );
    }

    #[test]
    fn unsupported_period_returns_unsupported_not_ineligible() {
        for (start, end) in [
            (date(2024, 7, 2), date(2025, 6, 30)),
            (date(2024, 7, 1), date(2025, 6, 29)),
            (date(2025, 7, 2), date(2026, 6, 30)),
            (date(2025, 7, 1), date(2026, 6, 29)),
            (date(2023, 7, 1), date(2024, 6, 30)),
            (date(2026, 7, 1), date(2027, 6, 30)),
        ] {
            let input = BreInput {
                period: IncomePeriod::new(start, end),
                ..valid_input()
            };

            let assessment = evaluate(&input).expect("unsupported period is not an input error");
            assert_eq!(assessment.status, BreStatus::Unsupported);
            assert_eq!(assessment.rule_version, "au-bre-2025-26-draft");
            assert!(assessment.missing_fields.is_empty());
            assert_eq!(assessment.passive_ratio, None);
            assert!(assessment.reasons.iter().any(|reason| {
                reason.contains("2024-07-01")
                    && reason.contains("2025-06-30")
                    && reason.contains("2025-07-01")
                    && reason.contains("2026-06-30")
            }));
        }
    }

    #[test]
    fn unsupported_group_statuses_return_unsupported_not_ineligible() {
        for group_status in [
            GroupStatus::Consolidated,
            GroupStatus::Global,
            GroupStatus::TaxConsolidated,
        ] {
            let input = BreInput {
                group_status,
                ..valid_input()
            };

            let assessment = evaluate(&input).expect("unsupported group is not an input error");
            assert_eq!(assessment.status, BreStatus::Unsupported);
            assert!(assessment.missing_fields.is_empty());
            assert_eq!(assessment.passive_ratio, None);
            assert!(
                assessment
                    .reasons
                    .iter()
                    .any(|reason| reason.contains("standalone"))
            );
        }
    }

    #[test]
    fn every_outcome_carries_draft_rule_metadata() {
        let eligible = evaluate(&valid_input()).expect("eligible assessment");
        let ineligible = evaluate(&BreInput {
            aggregated_turnover: Some(dec!(50000000)),
            ..valid_input()
        })
        .expect("ineligible assessment");
        let insufficient = evaluate(&empty_input()).expect("insufficient-evidence assessment");
        let unsupported = evaluate(&BreInput {
            group_status: GroupStatus::Global,
            ..valid_input()
        })
        .expect("unsupported assessment");

        for (assessment, expected_status) in [
            (eligible, BreStatus::Eligible),
            (ineligible, BreStatus::Ineligible),
            (insufficient, BreStatus::InsufficientEvidence),
            (unsupported, BreStatus::Unsupported),
        ] {
            assert_eq!(assessment.rule_version, "au-bre-2025-26-draft");
            assert_eq!(assessment.status, expected_status);
            assert!(!assessment.reasons.is_empty());
        }
    }
}
