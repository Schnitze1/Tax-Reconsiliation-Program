use crate::bre::{BreAssessment, BreStatus};
use crate::company_rules::{CompanyRulePack, FY2025_26_RULE_PACK};
use crate::exact_arithmetic;
use crate::money::Money;
use crate::reconciliation::ApprovedReconciliation;
use rust_decimal::Decimal;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorporateRate {
    BaseRateEntity,
    StandardCorporate,
}

impl CorporateRate {
    pub fn rate(self) -> Decimal {
        self.rate_for(&FY2025_26_RULE_PACK)
    }

    fn rate_for(self, rule_pack: &CompanyRulePack) -> Decimal {
        match self {
            Self::BaseRateEntity => rule_pack.base_rate_entity_rate(),
            Self::StandardCorporate => rule_pack.standard_corporate_rate(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PrimaFacieError {
    #[error("prima facie amount is not exactly representable as Decimal without rescaling")]
    CalculationOverflow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimaFacieComparison {
    source_approved: ApprovedReconciliation,
    bre_status: BreStatus,
    bre_rule_version: &'static str,
    corporate_rate: Option<CorporateRate>,
    corporate_rule_pack: &'static CompanyRulePack,
    prima_facie_amount: Option<Money>,
}

impl PrimaFacieComparison {
    pub fn new(
        source_approved: &ApprovedReconciliation,
        bre: &BreAssessment,
    ) -> Result<Self, PrimaFacieError> {
        Self::new_with_rule_pack(source_approved, bre, &FY2025_26_RULE_PACK)
    }

    pub fn new_with_rule_pack(
        source_approved: &ApprovedReconciliation,
        bre: &BreAssessment,
        rule_pack: &'static CompanyRulePack,
    ) -> Result<Self, PrimaFacieError> {
        let corporate_rate = match bre.status {
            BreStatus::Eligible => Some(CorporateRate::BaseRateEntity),
            BreStatus::Ineligible => Some(CorporateRate::StandardCorporate),
            BreStatus::InsufficientEvidence | BreStatus::Unsupported => None,
        };
        let taxable_income = source_approved.taxable_income_before_losses().amount();
        let prima_facie_amount = match corporate_rate {
            Some(rate) if taxable_income >= Decimal::ZERO => Some(checked_prima_facie_amount(
                taxable_income,
                rate.rate_for(rule_pack),
            )?),
            _ => None,
        };

        Ok(Self {
            source_approved: source_approved.clone(),
            bre_status: bre.status,
            bre_rule_version: bre.rule_version,
            corporate_rate,
            corporate_rule_pack: rule_pack,
            prima_facie_amount,
        })
    }

    pub fn source_approved(&self) -> &ApprovedReconciliation {
        &self.source_approved
    }

    pub fn bre_status(&self) -> BreStatus {
        self.bre_status
    }

    pub fn bre_rule_version(&self) -> &'static str {
        self.bre_rule_version
    }

    pub fn corporate_rate(&self) -> Option<CorporateRate> {
        self.corporate_rate
    }

    pub fn corporate_rate_percentage(&self) -> Option<Decimal> {
        self.corporate_rate
            .map(|rate| rate.rate_for(self.corporate_rule_pack))
    }

    pub fn prima_facie_amount(&self) -> Option<Money> {
        self.prima_facie_amount
    }

    pub fn not_final_tax_payable(&self) -> bool {
        true
    }

    pub fn losses_applied(&self) -> bool {
        false
    }

    pub fn offsets_applied(&self) -> bool {
        false
    }

    pub fn is_stale(
        &self,
        current_approved: &ApprovedReconciliation,
        current_bre: &BreAssessment,
    ) -> bool {
        !self
            .source_approved
            .has_same_reviewed_snapshot(current_approved)
            || self.bre_status != current_bre.status
            || self.bre_rule_version != current_bre.rule_version
    }
}

fn checked_prima_facie_amount(
    taxable_income: Decimal,
    rate: Decimal,
) -> Result<Money, PrimaFacieError> {
    exact_arithmetic::mul(taxable_income, rate)
        .map(Money::aud)
        .map_err(|_| PrimaFacieError::CalculationOverflow)
}

#[cfg(test)]
mod tests {
    use super::{CorporateRate, PrimaFacieComparison, PrimaFacieError, checked_prima_facie_amount};
    use crate::adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ValueOrigin,
    };
    use crate::bre::{BRE_2025_26_RULE_VERSION, BreAssessment, BreStatus};
    use crate::company_rules::FY2024_25_RULE_PACK;
    use crate::reconciliation::{ApprovedReconciliation, Reconciliation};
    use crate::trial_balance::{AccountDisposition, GstBasis, TrialBalance};
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn assessment(status: BreStatus) -> BreAssessment {
        BreAssessment {
            rule_version: BRE_2025_26_RULE_VERSION,
            status,
            reasons: vec!["test assessment".to_owned()],
            missing_fields: Vec::new(),
            passive_ratio: None,
        }
    }

    fn component(
        key: &str,
        amount: Decimal,
        direction: AdjustmentDirection,
        classification: DifferenceClassification,
    ) -> AdjustmentComponent {
        AdjustmentComponent::new(
            key,
            AdjustmentKind::OtherAdjustment,
            amount,
            direction,
            classification,
            ComponentProvenance::new(
                ValueOrigin::Manual,
                CalculationStatus::ManualEvidenceLinked,
                Some(format!("evidence-{key}")),
            )
            .expect("valid provenance"),
        )
        .expect("valid component")
    }

    fn accepted_group(
        key: &str,
        revision: u64,
        components: Vec<AdjustmentComponent>,
    ) -> AdjustmentGroup {
        let mut group = AdjustmentGroup::new(
            key,
            DependencyRevision::new(format!("source:{key}"), revision),
            components,
        )
        .expect("valid group");
        group.accept();
        group
    }

    fn approved_with_groups(
        accounting_profit: Decimal,
        groups: Vec<AdjustmentGroup>,
    ) -> ApprovedReconciliation {
        let (account_code, section, amount) = if accounting_profit.is_sign_negative() {
            ("5000", "expense", -accounting_profit)
        } else {
            ("4000", "income", accounting_profit)
        };
        let csv = format!(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             {account_code},Test,{section},{amount},,dollars,\n"
        );
        let mut trial_balance =
            TrialBalance::from_csv(&csv, GstBasis::Exclusive).expect("valid trial balance");
        trial_balance
            .set_disposition(
                account_code,
                AccountDisposition::included(format!("canonical.{account_code}"))
                    .expect("valid mapping"),
            )
            .expect("known account");
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        for group in groups {
            reconciliation.add_group(group).expect("unique group");
        }
        reconciliation.approve().expect("approved reconciliation")
    }

    fn approved(accounting_profit: Decimal) -> ApprovedReconciliation {
        approved_with_groups(accounting_profit, Vec::new())
    }

    #[test]
    fn eligible_bre_uses_25_percent_and_retains_the_reviewed_source_snapshot() {
        let approved = approved(dec!(100000));
        let bre = assessment(BreStatus::Eligible);

        let comparison = PrimaFacieComparison::new(&approved, &bre).expect("valid comparison");

        assert_eq!(
            comparison.corporate_rate(),
            Some(CorporateRate::BaseRateEntity)
        );
        assert_eq!(
            comparison
                .prima_facie_amount()
                .expect("numeric prima facie amount")
                .amount(),
            dec!(25000)
        );
        assert_eq!(comparison.source_approved(), &approved);
        assert_eq!(comparison.bre_status(), BreStatus::Eligible);
        assert_eq!(comparison.bre_rule_version(), BRE_2025_26_RULE_VERSION);
    }

    #[test]
    fn ineligible_bre_uses_30_percent() {
        let comparison =
            PrimaFacieComparison::new(&approved(dec!(100000)), &assessment(BreStatus::Ineligible))
                .expect("valid comparison");

        assert_eq!(
            comparison.corporate_rate(),
            Some(CorporateRate::StandardCorporate)
        );
        assert_eq!(
            comparison
                .prima_facie_amount()
                .expect("numeric prima facie amount")
                .amount(),
            dec!(30000)
        );
    }

    #[test]
    fn fy2024_25_uses_pack_rates_and_preserves_unresolved_behavior() {
        let approved = approved(dec!(100000));
        for (status, expected_rate, expected_percentage, expected_amount) in [
            (
                BreStatus::Eligible,
                CorporateRate::BaseRateEntity,
                dec!(0.25),
                dec!(25000),
            ),
            (
                BreStatus::Ineligible,
                CorporateRate::StandardCorporate,
                dec!(0.30),
                dec!(30000),
            ),
        ] {
            let mut bre = assessment(status);
            bre.rule_version = "au-bre-2024-25-draft";
            let comparison =
                PrimaFacieComparison::new_with_rule_pack(&approved, &bre, &FY2024_25_RULE_PACK)
                    .expect("valid FY2024-25 comparison");

            assert_eq!(comparison.corporate_rate(), Some(expected_rate));
            assert_eq!(
                comparison.corporate_rate_percentage(),
                Some(expected_percentage)
            );
            assert_eq!(
                comparison
                    .prima_facie_amount()
                    .expect("numeric FY2024-25 prima facie")
                    .amount(),
                expected_amount
            );
            assert_eq!(comparison.bre_rule_version(), "au-bre-2024-25-draft");
            assert!(comparison.not_final_tax_payable());
            assert!(!comparison.losses_applied());
            assert!(!comparison.offsets_applied());
        }

        for status in [BreStatus::InsufficientEvidence, BreStatus::Unsupported] {
            let mut bre = assessment(status);
            bre.rule_version = "au-bre-2024-25-draft";
            let comparison =
                PrimaFacieComparison::new_with_rule_pack(&approved, &bre, &FY2024_25_RULE_PACK)
                    .expect("unresolved FY2024-25 status context");

            assert_eq!(comparison.corporate_rate(), None);
            assert_eq!(comparison.corporate_rate_percentage(), None);
            assert_eq!(comparison.prima_facie_amount(), None);
            assert!(comparison.not_final_tax_payable());
        }
    }

    #[test]
    fn unresolved_bre_statuses_have_no_numeric_rate_or_prima_facie_conclusion() {
        for status in [BreStatus::InsufficientEvidence, BreStatus::Unsupported] {
            let comparison =
                PrimaFacieComparison::new(&approved(dec!(100000)), &assessment(status))
                    .expect("status context remains comparable");

            assert_eq!(comparison.bre_status(), status);
            assert_eq!(comparison.corporate_rate(), None);
            assert_eq!(comparison.prima_facie_amount(), None);
        }
    }

    #[test]
    fn negative_taxable_income_has_no_refund_figure_but_retains_rate_context() {
        let comparison =
            PrimaFacieComparison::new(&approved(dec!(-100000)), &assessment(BreStatus::Eligible))
                .expect("negative income is not a calculation error");

        assert_eq!(comparison.prima_facie_amount(), None);
        assert_eq!(
            comparison.corporate_rate(),
            Some(CorporateRate::BaseRateEntity)
        );
        assert_eq!(comparison.bre_status(), BreStatus::Eligible);
        assert_eq!(
            comparison
                .source_approved()
                .taxable_income_before_losses()
                .amount(),
            dec!(-100000)
        );
    }

    #[test]
    fn comparison_metadata_never_claims_final_tax_losses_or_offsets() {
        for status in [
            BreStatus::Eligible,
            BreStatus::Ineligible,
            BreStatus::InsufficientEvidence,
            BreStatus::Unsupported,
        ] {
            let comparison =
                PrimaFacieComparison::new(&approved(dec!(100000)), &assessment(status))
                    .expect("valid comparison");

            assert!(comparison.not_final_tax_payable());
            assert!(!comparison.losses_applied());
            assert!(!comparison.offsets_applied());
        }
    }

    #[test]
    fn prima_facie_multiplication_reports_checked_decimal_overflow() {
        assert_eq!(
            checked_prima_facie_amount(Decimal::MAX, Decimal::from(2)),
            Err(PrimaFacieError::CalculationOverflow)
        );
    }

    #[test]
    fn prima_facie_rejects_max_quarter_that_requires_rescaling() {
        let error =
            PrimaFacieComparison::new(&approved(Decimal::MAX), &assessment(BreStatus::Eligible))
                .expect_err("MAX * 0.25 must not round away its exact fractional part");
        assert_eq!(error, PrimaFacieError::CalculationOverflow);
        assert!(error.to_string().contains("not exactly representable"));
    }

    #[test]
    fn prima_facie_rejects_tiny_rate_result_instead_of_rounding_to_zero() {
        let error = PrimaFacieComparison::new(
            &approved(Decimal::new(1, 28)),
            &assessment(BreStatus::Ineligible),
        )
        .expect_err("1e-28 * 0.30 must not round to zero");
        assert_eq!(error, PrimaFacieError::CalculationOverflow);
        assert!(error.to_string().contains("not exactly representable"));
    }

    #[test]
    fn classification_only_changes_stale_the_comparison_snapshot() {
        let permanent = approved_with_groups(
            dec!(1000),
            vec![accepted_group(
                "classification",
                1,
                vec![component(
                    "classified-add-back",
                    dec!(100),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::Permanent,
                )],
            )],
        );
        let timing = approved_with_groups(
            dec!(1000),
            vec![accepted_group(
                "classification",
                1,
                vec![component(
                    "classified-add-back",
                    dec!(100),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::Timing,
                )],
            )],
        );
        assert_eq!(
            permanent.taxable_income_before_losses(),
            timing.taxable_income_before_losses()
        );
        assert_eq!(
            permanent.accepted_groups()[0].accepted_dependency(),
            timing.accepted_groups()[0].accepted_dependency()
        );
        let bre = assessment(BreStatus::Eligible);
        let comparison = PrimaFacieComparison::new(&permanent, &bre).expect("valid comparison");

        assert!(comparison.is_stale(&timing, &bre));
    }

    #[test]
    fn all_four_difference_subtotals_reconcile_to_the_approved_bridge() {
        let group = accepted_group(
            "differences",
            7,
            vec![
                component(
                    "permanent-add-back",
                    dec!(100),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::Permanent,
                ),
                component(
                    "permanent-deduction",
                    dec!(30),
                    AdjustmentDirection::Deduction,
                    DifferenceClassification::Permanent,
                ),
                component(
                    "timing-add-back",
                    dec!(50),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::Timing,
                ),
                component(
                    "timing-deduction",
                    dec!(80),
                    AdjustmentDirection::Deduction,
                    DifferenceClassification::Timing,
                ),
                component(
                    "capital-add-back",
                    dec!(200),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::Capital,
                ),
                component(
                    "capital-deduction",
                    dec!(50),
                    AdjustmentDirection::Deduction,
                    DifferenceClassification::Capital,
                ),
                component(
                    "non-assessable-add-back",
                    dec!(20),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::NonAssessable,
                ),
                component(
                    "non-assessable-deduction",
                    dec!(70),
                    AdjustmentDirection::Deduction,
                    DifferenceClassification::NonAssessable,
                ),
            ],
        );
        let approved = approved_with_groups(dec!(1000), vec![group]);
        let summary = approved.difference_summary();

        assert_eq!(summary.permanent().amount(), dec!(70));
        assert_eq!(summary.timing().amount(), dec!(-30));
        assert_eq!(summary.capital().amount(), dec!(150));
        assert_eq!(summary.non_assessable().amount(), dec!(-50));
        assert_eq!(summary.net_effect().amount(), dec!(140));
        assert_eq!(approved.add_backs().amount(), dec!(370));
        assert_eq!(approved.deductions().amount(), dec!(230));
        assert_eq!(approved.accounting_profit().amount(), dec!(1000));
        assert_eq!(approved.taxable_income_before_losses().amount(), dec!(1140));

        let four_subtotals = summary
            .permanent()
            .amount()
            .checked_add(summary.timing().amount())
            .and_then(|subtotal| subtotal.checked_add(summary.capital().amount()))
            .and_then(|subtotal| subtotal.checked_add(summary.non_assessable().amount()))
            .expect("small test subtotals cannot overflow");
        let bridge_effect = approved
            .add_backs()
            .amount()
            .checked_sub(approved.deductions().amount())
            .expect("small test bridge cannot overflow");
        assert_eq!(four_subtotals, bridge_effect);
        assert_eq!(summary.net_effect().amount(), bridge_effect);

        let accepted = approved.accepted_groups();
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].key(), "differences");
        assert_eq!(
            accepted[0].accepted_dependency(),
            &DependencyRevision::new("source:differences", 7)
        );
    }

    #[test]
    fn same_snapshot_and_unrelated_evidence_are_not_stale() {
        let group = accepted_group(
            "fines",
            1,
            vec![component(
                "fines-add-back",
                dec!(100),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Permanent,
            )],
        );
        let source = approved_with_groups(dec!(1000), vec![group.clone()]);
        let bre = assessment(BreStatus::Eligible);
        let comparison = PrimaFacieComparison::new(&source, &bre).expect("valid comparison");

        assert!(!comparison.is_stale(&source, &bre));

        let mut current_group = group;
        assert!(
            !current_group.apply_dependency_revision(DependencyRevision::new(
                "evidence:unrelated-upload",
                99,
            ))
        );
        let current = approved_with_groups(dec!(1000), vec![current_group]);
        assert!(!comparison.is_stale(&current, &bre));
    }

    #[test]
    fn totals_or_accepted_group_dependency_changes_are_stale() {
        let group = |revision| {
            accepted_group(
                "fines",
                revision,
                vec![component(
                    "fines-add-back",
                    dec!(100),
                    AdjustmentDirection::AddBack,
                    DifferenceClassification::Permanent,
                )],
            )
        };
        let source = approved_with_groups(dec!(1000), vec![group(1)]);
        let bre = assessment(BreStatus::Eligible);
        let comparison = PrimaFacieComparison::new(&source, &bre).expect("valid comparison");

        let changed_totals = approved_with_groups(dec!(1001), vec![group(1)]);
        assert!(comparison.is_stale(&changed_totals, &bre));

        let changed_dependency = approved_with_groups(dec!(1000), vec![group(2)]);
        assert!(comparison.is_stale(&changed_dependency, &bre));
    }

    #[test]
    fn accepted_group_order_does_not_stale_but_real_changes_do() {
        let group = |key: &str, revision: u64, classification| {
            accepted_group(
                key,
                revision,
                vec![component(
                    &format!("{key}-component"),
                    dec!(100),
                    AdjustmentDirection::AddBack,
                    classification,
                )],
            )
        };
        let source = approved_with_groups(
            dec!(1000),
            vec![
                group("a", 1, DifferenceClassification::Permanent),
                group("b", 1, DifferenceClassification::Permanent),
            ],
        );
        let bre = assessment(BreStatus::Eligible);
        let comparison = PrimaFacieComparison::new(&source, &bre).expect("valid comparison");
        let reordered = approved_with_groups(
            dec!(1000),
            vec![
                group("b", 1, DifferenceClassification::Permanent),
                group("a", 1, DifferenceClassification::Permanent),
            ],
        );

        assert!(!comparison.is_stale(&reordered, &bre));

        let changed_dependency = approved_with_groups(
            dec!(1000),
            vec![
                group("b", 2, DifferenceClassification::Permanent),
                group("a", 1, DifferenceClassification::Permanent),
            ],
        );
        assert!(comparison.is_stale(&changed_dependency, &bre));

        let changed_classification = approved_with_groups(
            dec!(1000),
            vec![
                group("b", 1, DifferenceClassification::Timing),
                group("a", 1, DifferenceClassification::Permanent),
            ],
        );
        assert!(comparison.is_stale(&changed_classification, &bre));
    }

    #[test]
    fn bre_status_or_rule_version_changes_are_stale() {
        let approved = approved(dec!(100000));
        let bre = assessment(BreStatus::Eligible);
        let comparison = PrimaFacieComparison::new(&approved, &bre).expect("valid comparison");

        let changed_status = assessment(BreStatus::Ineligible);
        assert!(comparison.is_stale(&approved, &changed_status));

        let mut changed_rule = assessment(BreStatus::Eligible);
        changed_rule.rule_version = "au-bre-2025-26-next";
        assert!(comparison.is_stale(&approved, &changed_rule));
    }

    #[test]
    fn irrelevant_bre_narrative_and_missing_field_changes_are_not_stale() {
        let approved = approved(dec!(100000));
        let bre = assessment(BreStatus::Eligible);
        let comparison = PrimaFacieComparison::new(&approved, &bre).expect("valid comparison");
        let mut current_bre = bre;
        current_bre.reasons = vec!["editorially revised explanation".to_owned()];
        current_bre.missing_fields = vec!["display-only historical note".to_owned()];
        current_bre.passive_ratio = Some(dec!(0.5));

        assert!(!comparison.is_stale(&approved, &current_bre));
    }
}
