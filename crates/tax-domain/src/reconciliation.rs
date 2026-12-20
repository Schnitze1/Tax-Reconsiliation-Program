use crate::adjustment::{
    AdjustmentDirection, AdjustmentError, AdjustmentGroup, DependencyRevision,
    DifferenceClassification, ReviewState,
};
use crate::exact_arithmetic;
use crate::money::Money;
use crate::trial_balance::{TrialBalance, TrialBalanceError};
use crate::validation::CompletenessReport;
use rust_decimal::Decimal;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconciliationOperation {
    AddBacks,
    Deductions,
    AccountingProfitPlusAddBacks,
    TaxableIncomeBeforeLosses,
    Difference(DifferenceClassification),
    DifferenceBridge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconciliationValidationError {
    IncompleteAccountDisposition {
        unresolved_account_codes: Vec<String>,
    },
    InvalidAdjustmentGroup {
        group_key: String,
        errors: Vec<AdjustmentError>,
    },
    ReviewRequirementsUnmet {
        group_key: String,
        state: ReviewState,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReconciliationError {
    #[error(
        "Decimal result is not exactly representable without rescaling while calculating {operation:?}"
    )]
    CalculationOverflow { operation: ReconciliationOperation },
    #[error("reconciliation approval is blocked: {0:?}")]
    ApprovalBlocked(Vec<ReconciliationValidationError>),
    #[error("duplicate adjustment group key `{group_key}` in reconciliation")]
    DuplicateGroupKey { group_key: String },
    #[error("accepted adjustment group `{group_key}` has no accepted dependency revision")]
    MissingAcceptedDependency { group_key: String },
    #[error("difference subtotals do not reconcile to add-backs minus deductions")]
    DifferenceBridgeMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciliation {
    accounting_profit: Money,
    completeness: CompletenessReport,
    groups: Vec<AdjustmentGroup>,
}

impl Reconciliation {
    pub fn from_trial_balance(trial_balance: &TrialBalance) -> Result<Self, TrialBalanceError> {
        Ok(Self {
            accounting_profit: trial_balance.accounting_profit()?,
            completeness: trial_balance.completeness_report(),
            groups: Vec::new(),
        })
    }

    pub fn add_group(&mut self, group: AdjustmentGroup) -> Result<(), ReconciliationError> {
        if self
            .groups
            .iter()
            .any(|existing| existing.key() == group.key())
        {
            return Err(ReconciliationError::DuplicateGroupKey {
                group_key: group.key().to_owned(),
            });
        }

        self.groups.push(group);
        Ok(())
    }

    pub fn groups(&self) -> &[AdjustmentGroup] {
        &self.groups
    }

    pub fn component(
        &self,
        group_key: &str,
        component_key: &str,
    ) -> Option<&crate::adjustment::AdjustmentComponent> {
        self.groups
            .iter()
            .find(|group| group.key() == group_key)?
            .components()
            .iter()
            .find(|component| component.key() == component_key)
    }

    pub fn draft(&self) -> Result<ReconciliationDraft, ReconciliationError> {
        Ok(ReconciliationDraft {
            totals: self.calculate_totals()?,
            validation_errors: self.validation_errors(),
        })
    }

    pub fn approve(&self) -> Result<ApprovedReconciliation, ReconciliationError> {
        let totals = self.calculate_totals()?;
        let validation_errors = self.validation_errors();
        if !validation_errors.is_empty() {
            return Err(ReconciliationError::ApprovalBlocked(validation_errors));
        }
        let difference_summary = DifferenceSummary::calculate(
            &self.groups,
            totals.add_backs.amount(),
            totals.deductions.amount(),
        )?;
        let mut accepted_groups = self
            .groups
            .iter()
            .map(|group| {
                let accepted_dependency =
                    group.accepted_dependency().cloned().ok_or_else(|| {
                        ReconciliationError::MissingAcceptedDependency {
                            group_key: group.key().to_owned(),
                        }
                    })?;
                Ok(AcceptedGroupSnapshot {
                    key: group.key().to_owned(),
                    accepted_dependency,
                })
            })
            .collect::<Result<Vec<_>, ReconciliationError>>()?;
        accepted_groups.sort_by(|left, right| left.key.cmp(&right.key));

        Ok(ApprovedReconciliation {
            totals,
            accepted_groups,
            difference_summary,
        })
    }

    fn calculate_totals(&self) -> Result<BridgeTotals, ReconciliationError> {
        let add_backs = exact_arithmetic::exact_sum(
            self.groups
                .iter()
                .flat_map(AdjustmentGroup::components)
                .filter(|component| component.direction() == AdjustmentDirection::AddBack)
                .map(|component| component.amount()),
        )
        .map_err(|_| ReconciliationError::CalculationOverflow {
            operation: ReconciliationOperation::AddBacks,
        })?;
        let deductions = exact_arithmetic::exact_sum(
            self.groups
                .iter()
                .flat_map(AdjustmentGroup::components)
                .filter(|component| component.direction() == AdjustmentDirection::Deduction)
                .map(|component| component.amount()),
        )
        .map_err(|_| ReconciliationError::CalculationOverflow {
            operation: ReconciliationOperation::Deductions,
        })?;
        let taxable_income_before_losses = exact_arithmetic::exact_sum(
            std::iter::once(self.accounting_profit.amount()).chain(
                self.groups
                    .iter()
                    .flat_map(AdjustmentGroup::components)
                    .map(|component| component.signed_effect()),
            ),
        )
        .map_err(|_| ReconciliationError::CalculationOverflow {
            operation: ReconciliationOperation::TaxableIncomeBeforeLosses,
        })?;

        Ok(BridgeTotals {
            accounting_profit: self.accounting_profit,
            add_backs: Money::aud(add_backs),
            deductions: Money::aud(deductions),
            taxable_income_before_losses: Money::aud(taxable_income_before_losses),
        })
    }

    fn validation_errors(&self) -> Vec<ReconciliationValidationError> {
        let mut errors = Vec::new();
        if !self.completeness.is_complete() {
            errors.push(
                ReconciliationValidationError::IncompleteAccountDisposition {
                    unresolved_account_codes: self.completeness.unresolved_account_codes().to_vec(),
                },
            );
        }
        for group in &self.groups {
            let group_errors = group.validation_errors();
            if !group_errors.is_empty() {
                errors.push(ReconciliationValidationError::InvalidAdjustmentGroup {
                    group_key: group.key().to_owned(),
                    errors: group_errors,
                });
            }
            if group.review_state() != ReviewState::Accepted {
                errors.push(ReconciliationValidationError::ReviewRequirementsUnmet {
                    group_key: group.key().to_owned(),
                    state: group.review_state(),
                });
            }
        }
        errors
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BridgeTotals {
    accounting_profit: Money,
    add_backs: Money,
    deductions: Money,
    taxable_income_before_losses: Money,
}

impl BridgeTotals {
    fn accounting_profit(&self) -> Money {
        self.accounting_profit
    }

    fn add_backs(&self) -> Money {
        self.add_backs
    }

    fn deductions(&self) -> Money {
        self.deductions
    }

    fn taxable_income_before_losses(&self) -> Money {
        self.taxable_income_before_losses
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciliationDraft {
    totals: BridgeTotals,
    validation_errors: Vec<ReconciliationValidationError>,
}

impl ReconciliationDraft {
    pub fn accounting_profit(&self) -> Money {
        self.totals.accounting_profit()
    }

    pub fn add_backs(&self) -> Money {
        self.totals.add_backs()
    }

    pub fn deductions(&self) -> Money {
        self.totals.deductions()
    }

    pub fn taxable_income_before_losses(&self) -> Money {
        self.totals.taxable_income_before_losses()
    }

    pub fn validation_errors(&self) -> &[ReconciliationValidationError] {
        &self.validation_errors
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DifferenceSummary {
    permanent: Money,
    timing: Money,
    capital: Money,
    non_assessable: Money,
    net_effect: Money,
}

impl DifferenceSummary {
    fn calculate(
        groups: &[AdjustmentGroup],
        add_backs: Decimal,
        deductions: Decimal,
    ) -> Result<Self, ReconciliationError> {
        let classification_total = |classification| {
            exact_arithmetic::exact_sum(
                groups
                    .iter()
                    .flat_map(AdjustmentGroup::components)
                    .filter(|component| component.classification() == classification)
                    .map(|component| component.signed_effect()),
            )
            .map_err(|_| ReconciliationError::CalculationOverflow {
                operation: ReconciliationOperation::Difference(classification),
            })
        };
        let permanent = classification_total(DifferenceClassification::Permanent)?;
        let timing = classification_total(DifferenceClassification::Timing)?;
        let capital = classification_total(DifferenceClassification::Capital)?;
        let non_assessable = classification_total(DifferenceClassification::NonAssessable)?;

        let classified_effect =
            exact_arithmetic::exact_sum([permanent, timing, capital, non_assessable]).map_err(
                |_| ReconciliationError::CalculationOverflow {
                    operation: ReconciliationOperation::DifferenceBridge,
                },
            )?;
        let bridge_effect =
            exact_arithmetic::exact_sum([add_backs, -deductions]).map_err(|_| {
                ReconciliationError::CalculationOverflow {
                    operation: ReconciliationOperation::DifferenceBridge,
                }
            })?;
        if classified_effect != bridge_effect {
            return Err(ReconciliationError::DifferenceBridgeMismatch);
        }

        Ok(Self {
            permanent: Money::aud(permanent),
            timing: Money::aud(timing),
            capital: Money::aud(capital),
            non_assessable: Money::aud(non_assessable),
            net_effect: Money::aud(bridge_effect),
        })
    }

    pub fn permanent(&self) -> Money {
        self.permanent
    }

    pub fn timing(&self) -> Money {
        self.timing
    }

    pub fn capital(&self) -> Money {
        self.capital
    }

    pub fn non_assessable(&self) -> Money {
        self.non_assessable
    }

    pub fn net_effect(&self) -> Money {
        self.net_effect
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedGroupSnapshot {
    key: String,
    accepted_dependency: DependencyRevision,
}

impl AcceptedGroupSnapshot {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn accepted_dependency(&self) -> &DependencyRevision {
        &self.accepted_dependency
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovedReconciliation {
    totals: BridgeTotals,
    accepted_groups: Vec<AcceptedGroupSnapshot>,
    difference_summary: DifferenceSummary,
}

impl ApprovedReconciliation {
    pub fn accounting_profit(&self) -> Money {
        self.totals.accounting_profit()
    }

    pub fn add_backs(&self) -> Money {
        self.totals.add_backs()
    }

    pub fn deductions(&self) -> Money {
        self.totals.deductions()
    }

    pub fn taxable_income_before_losses(&self) -> Money {
        self.totals.taxable_income_before_losses()
    }

    pub fn difference_summary(&self) -> &DifferenceSummary {
        &self.difference_summary
    }

    pub fn accepted_groups(&self) -> &[AcceptedGroupSnapshot] {
        &self.accepted_groups
    }

    pub(crate) fn has_same_reviewed_snapshot(&self, other: &Self) -> bool {
        self == other
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DifferenceSummary, Reconciliation, ReconciliationError, ReconciliationOperation,
        ReconciliationValidationError,
    };
    use crate::adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentError, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ReviewState, ValueOrigin,
    };
    use crate::trial_balance::{AccountDisposition, GstBasis, TrialBalance};
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn trial_balance(csv: &str) -> TrialBalance {
        TrialBalance::from_csv(csv, GstBasis::Exclusive).expect("valid trial balance")
    }

    fn resolve_all(trial_balance: &mut TrialBalance) {
        let account_codes = trial_balance
            .rows()
            .iter()
            .map(|row| row.account_code().to_owned())
            .collect::<Vec<_>>();
        for account_code in account_codes {
            trial_balance
                .set_disposition(
                    &account_code,
                    AccountDisposition::included(format!("canonical.{account_code}"))
                        .expect("valid mapping"),
                )
                .expect("known account");
        }
    }

    fn component(
        key: &str,
        kind: AdjustmentKind,
        amount: Decimal,
        direction: AdjustmentDirection,
    ) -> AdjustmentComponent {
        AdjustmentComponent::new(
            key,
            kind,
            amount,
            direction,
            DifferenceClassification::Timing,
            ComponentProvenance::new(
                ValueOrigin::Manual,
                CalculationStatus::ManualEvidenceLinked,
                Some(format!("evidence-{key}")),
            )
            .expect("valid provenance"),
        )
        .expect("valid component")
    }

    fn accepted_group(key: &str, components: Vec<AdjustmentComponent>) -> AdjustmentGroup {
        let mut group = AdjustmentGroup::new(
            key,
            DependencyRevision::new(format!("source:{key}"), 1),
            components,
        )
        .expect("valid group keys");
        group.accept();
        group
    }

    #[test]
    fn worked_example_computes_exact_taxable_income_before_losses() {
        let mut trial_balance = trial_balance(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000000,,dollars,\n\
             5000,Expenses,expense,470000,,dollars,\n",
        );
        resolve_all(&mut trial_balance);
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        reconciliation
            .add_group(accepted_group(
                "depreciation",
                vec![
                    component(
                        "accounting-depreciation",
                        AdjustmentKind::AccountingDepreciation,
                        dec!(40000),
                        AdjustmentDirection::AddBack,
                    ),
                    component(
                        "tax-depreciation",
                        AdjustmentKind::TaxDepreciation,
                        dec!(55000),
                        AdjustmentDirection::Deduction,
                    ),
                ],
            ))
            .expect("unique depreciation group");
        reconciliation
            .add_group(accepted_group(
                "fines",
                vec![component(
                    "fines-add-back",
                    AdjustmentKind::FinesAndPenalties,
                    dec!(5000),
                    AdjustmentDirection::AddBack,
                )],
            ))
            .expect("unique fines group");

        let draft = reconciliation.draft().expect("valid draft bridge");
        assert_eq!(draft.accounting_profit().amount(), dec!(530000));
        assert_eq!(draft.add_backs().amount(), dec!(45000));
        assert_eq!(draft.deductions().amount(), dec!(55000));
        assert_eq!(draft.taxable_income_before_losses().amount(), dec!(520000));
        assert!(draft.validation_errors().is_empty());

        let approved = reconciliation.approve().expect("complete reviewed bridge");
        assert_eq!(
            approved.taxable_income_before_losses().amount(),
            dec!(520000)
        );
    }

    #[test]
    fn incomplete_mandatory_group_remains_in_draft_with_errors_and_blocks_approval() {
        let mut trial_balance = trial_balance(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,530000,,dollars,\n",
        );
        resolve_all(&mut trial_balance);
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        reconciliation
            .add_group(accepted_group(
                "depreciation",
                vec![component(
                    "accounting-depreciation",
                    AdjustmentKind::AccountingDepreciation,
                    dec!(40000),
                    AdjustmentDirection::AddBack,
                )],
            ))
            .expect("unique incomplete depreciation group");

        let draft = reconciliation.draft().expect("draft remains calculable");
        assert_eq!(draft.add_backs().amount(), dec!(40000));
        assert_eq!(draft.taxable_income_before_losses().amount(), dec!(570000));
        assert_eq!(reconciliation.groups().len(), 1);
        assert_eq!(
            draft.validation_errors(),
            &[ReconciliationValidationError::InvalidAdjustmentGroup {
                group_key: "depreciation".to_owned(),
                errors: vec![AdjustmentError::IncompleteDepreciationGroup],
            }]
        );
        assert_eq!(
            reconciliation.approve(),
            Err(ReconciliationError::ApprovalBlocked(
                draft.validation_errors().to_vec(),
            ))
        );
    }

    #[test]
    fn unreviewed_or_stale_groups_block_final_approval() {
        let mut trial_balance = trial_balance(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,530000,,dollars,\n",
        );
        resolve_all(&mut trial_balance);
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        reconciliation
            .add_group(
                AdjustmentGroup::new(
                    "unreviewed-fines",
                    DependencyRevision::new("source:unreviewed-fines", 1),
                    vec![component(
                        "unreviewed-fines-component",
                        AdjustmentKind::FinesAndPenalties,
                        dec!(5000),
                        AdjustmentDirection::AddBack,
                    )],
                )
                .expect("valid unreviewed group"),
            )
            .expect("unique unreviewed group");
        let mut stale_group = accepted_group(
            "stale-entertainment",
            vec![component(
                "stale-entertainment-component",
                AdjustmentKind::Entertainment,
                dec!(100),
                AdjustmentDirection::AddBack,
            )],
        );
        stale_group
            .apply_dependency_revision(DependencyRevision::new("source:stale-entertainment", 2));
        reconciliation
            .add_group(stale_group)
            .expect("unique stale group");

        let draft = reconciliation.draft().expect("draft remains calculable");
        assert_eq!(
            draft.validation_errors(),
            &[
                ReconciliationValidationError::ReviewRequirementsUnmet {
                    group_key: "unreviewed-fines".to_owned(),
                    state: ReviewState::Unreviewed,
                },
                ReconciliationValidationError::ReviewRequirementsUnmet {
                    group_key: "stale-entertainment".to_owned(),
                    state: ReviewState::Stale,
                },
            ]
        );
        assert!(matches!(
            reconciliation.approve(),
            Err(ReconciliationError::ApprovalBlocked(_))
        ));
    }

    #[test]
    fn line_queries_return_only_the_requested_component_without_staling_review() {
        let mut trial_balance = trial_balance(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,530000,,dollars,\n",
        );
        resolve_all(&mut trial_balance);
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        reconciliation
            .add_group(accepted_group(
                "fines",
                vec![component(
                    "fines-component",
                    AdjustmentKind::FinesAndPenalties,
                    dec!(5000),
                    AdjustmentDirection::AddBack,
                )],
            ))
            .expect("unique fines group");

        let line = reconciliation
            .component("fines", "fines-component")
            .expect("known component");
        assert_eq!(line.key(), "fines-component");
        assert_eq!(line.amount(), dec!(5000));
        assert!(reconciliation.component("fines", "unknown").is_none());
        assert!(
            reconciliation
                .component("unknown", "fines-component")
                .is_none()
        );
        assert_eq!(
            reconciliation.groups()[0].review_state(),
            ReviewState::Accepted
        );
        assert!(reconciliation.approve().is_ok());
    }

    #[test]
    fn empty_adjustments_require_only_complete_account_disposition() {
        let csv = "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
                   4000,Sales,income,530000,,dollars,\n";
        let mut complete_trial_balance = trial_balance(csv);
        resolve_all(&mut complete_trial_balance);
        let complete = Reconciliation::from_trial_balance(&complete_trial_balance)
            .expect("valid accounting profit");

        assert!(complete.groups().is_empty());
        assert!(
            complete
                .draft()
                .expect("valid draft")
                .validation_errors()
                .is_empty()
        );
        assert_eq!(
            complete
                .approve()
                .expect("empty adjustments are valid")
                .taxable_income_before_losses()
                .amount(),
            dec!(530000)
        );

        let unresolved_trial_balance = trial_balance(csv);
        let unresolved = Reconciliation::from_trial_balance(&unresolved_trial_balance)
            .expect("draft accounting profit");
        let draft = unresolved.draft().expect("draft remains available");
        let expected_errors = [
            ReconciliationValidationError::IncompleteAccountDisposition {
                unresolved_account_codes: vec!["4000".to_owned()],
            },
        ];
        assert_eq!(draft.validation_errors(), &expected_errors);
        assert_eq!(
            unresolved.approve(),
            Err(ReconciliationError::ApprovalBlocked(
                expected_errors.to_vec(),
            ))
        );
    }

    #[test]
    fn reconciliation_totals_and_taxable_bridge_accumulate_full_sequences() {
        let x = dec!(7922816251426433759354395033.4);
        let expected = dec!(7922816251426433759354395033.5);
        let zero_csv = "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
                        4000,Sales,income,0,,dollars,\n";

        for direction in [AdjustmentDirection::AddBack, AdjustmentDirection::Deduction] {
            for amounts in [[x, dec!(0.05), dec!(0.05)], [dec!(0.05), dec!(0.05), x]] {
                let mut zero_profit = trial_balance(zero_csv);
                resolve_all(&mut zero_profit);
                let mut reconciliation = Reconciliation::from_trial_balance(&zero_profit)
                    .expect("valid zero accounting profit");
                let components = amounts
                    .into_iter()
                    .enumerate()
                    .map(|(index, amount)| {
                        component(
                            &format!("carry-{index}"),
                            AdjustmentKind::OtherAdjustment,
                            amount,
                            direction,
                        )
                    })
                    .collect();
                reconciliation
                    .add_group(accepted_group("carry", components))
                    .expect("unique carry group");

                let approved = reconciliation
                    .approve()
                    .expect("the full signed sequence is exactly representable");
                let expected_taxable = match direction {
                    AdjustmentDirection::AddBack => expected,
                    AdjustmentDirection::Deduction => -expected,
                };
                assert_eq!(
                    approved.add_backs().amount(),
                    if direction == AdjustmentDirection::AddBack {
                        expected
                    } else {
                        Decimal::ZERO
                    }
                );
                assert_eq!(
                    approved.deductions().amount(),
                    if direction == AdjustmentDirection::Deduction {
                        expected
                    } else {
                        Decimal::ZERO
                    }
                );
                assert_eq!(
                    approved.taxable_income_before_losses().amount(),
                    expected_taxable
                );
                assert_eq!(
                    approved.difference_summary().timing().amount(),
                    expected_taxable
                );
            }
        }
    }

    #[test]
    fn difference_summary_accumulates_full_classification_sequences() {
        let x = dec!(7922816251426433759354395033.4);
        let expected = dec!(7922816251426433759354395033.5);
        for amounts in [[x, dec!(0.05), dec!(0.05)], [dec!(0.05), dec!(0.05), x]] {
            let components = amounts
                .into_iter()
                .enumerate()
                .map(|(index, amount)| {
                    component(
                        &format!("classification-carry-{index}"),
                        AdjustmentKind::OtherAdjustment,
                        amount,
                        AdjustmentDirection::AddBack,
                    )
                })
                .collect();
            let groups = vec![accepted_group("classification-carry", components)];

            let summary = DifferenceSummary::calculate(&groups, expected, Decimal::ZERO)
                .expect("classification total is exact after full accumulation");
            assert_eq!(summary.timing().amount(), expected);
            assert_eq!(summary.net_effect().amount(), expected);
        }
    }

    #[test]
    fn taxable_bridge_does_not_convert_profit_plus_addbacks_before_deductions() {
        let x = dec!(7922816251426433759354395033.4);
        let csv = format!(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,{x},,dollars,\n"
        );
        let mut trial_balance = trial_balance(&csv);
        resolve_all(&mut trial_balance);
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        reconciliation
            .add_group(accepted_group(
                "offsetting-carry",
                vec![
                    component(
                        "carry-add-back",
                        AdjustmentKind::OtherAdjustment,
                        dec!(0.05),
                        AdjustmentDirection::AddBack,
                    ),
                    component(
                        "carry-deduction",
                        AdjustmentKind::OtherAdjustment,
                        dec!(0.05),
                        AdjustmentDirection::Deduction,
                    ),
                ],
            ))
            .expect("unique offsetting group");

        let approved = reconciliation
            .approve()
            .expect("offsetting components must be accumulated before Decimal conversion");
        assert_eq!(approved.taxable_income_before_losses().amount(), x);
        assert_eq!(
            approved.difference_summary().net_effect().amount(),
            Decimal::ZERO
        );
    }

    #[test]
    fn unrepresentable_taxable_income_is_rejected_instead_of_rounded() {
        let max_csv = format!(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,{},,dollars,\n",
            Decimal::MAX
        );
        let mut max_trial_balance = trial_balance(&max_csv);
        resolve_all(&mut max_trial_balance);
        let mut reconciliation = Reconciliation::from_trial_balance(&max_trial_balance)
            .expect("MAX is a valid accounting profit before adjustments");
        reconciliation
            .add_group(accepted_group(
                "fractional-deduction",
                vec![component(
                    "fractional-deduction-component",
                    AdjustmentKind::OtherAdjustment,
                    dec!(0.1),
                    AdjustmentDirection::Deduction,
                )],
            ))
            .expect("unique deduction group");

        let error = reconciliation
            .approve()
            .expect_err("MAX - 0.1 is not exactly representable as Decimal");
        assert_eq!(
            error,
            ReconciliationError::CalculationOverflow {
                operation: ReconciliationOperation::TaxableIncomeBeforeLosses,
            }
        );
        assert!(error.to_string().contains("not exactly representable"));
    }

    #[test]
    fn checked_bridge_totals_report_overflow_instead_of_panicking() {
        let zero_profit_csv = "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
                               4000,Sales,income,0,,dollars,\n";
        let mut zero_profit = trial_balance(zero_profit_csv);
        resolve_all(&mut zero_profit);

        let overflow_group = |key: &str, amount: Decimal, direction: AdjustmentDirection| {
            accepted_group(
                key,
                vec![component(
                    &format!("{key}-component"),
                    AdjustmentKind::OtherAdjustment,
                    amount,
                    direction,
                )],
            )
        };
        let mut add_back_overflow =
            Reconciliation::from_trial_balance(&zero_profit).expect("valid zero accounting profit");
        add_back_overflow
            .add_group(overflow_group(
                "maximum-add-back",
                Decimal::MAX,
                AdjustmentDirection::AddBack,
            ))
            .expect("unique maximum add-back group");
        add_back_overflow
            .add_group(overflow_group(
                "additional-add-back",
                Decimal::ONE,
                AdjustmentDirection::AddBack,
            ))
            .expect("unique additional add-back group");
        assert_eq!(
            add_back_overflow.draft(),
            Err(ReconciliationError::CalculationOverflow {
                operation: ReconciliationOperation::AddBacks,
            })
        );

        let mut deduction_overflow =
            Reconciliation::from_trial_balance(&zero_profit).expect("valid zero accounting profit");
        deduction_overflow
            .add_group(overflow_group(
                "maximum-deduction",
                Decimal::MAX,
                AdjustmentDirection::Deduction,
            ))
            .expect("unique maximum deduction group");
        deduction_overflow
            .add_group(overflow_group(
                "additional-deduction",
                Decimal::ONE,
                AdjustmentDirection::Deduction,
            ))
            .expect("unique additional deduction group");
        assert_eq!(
            deduction_overflow.draft(),
            Err(ReconciliationError::CalculationOverflow {
                operation: ReconciliationOperation::Deductions,
            })
        );

        let max_csv = format!(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,{},,dollars,\n",
            Decimal::MAX
        );
        let mut max_trial_balance = trial_balance(&max_csv);
        resolve_all(&mut max_trial_balance);
        let mut profit_overflow = Reconciliation::from_trial_balance(&max_trial_balance)
            .expect("valid maximum accounting profit");
        profit_overflow
            .add_group(overflow_group(
                "profit-overflow-add-back",
                Decimal::ONE,
                AdjustmentDirection::AddBack,
            ))
            .expect("unique profit-overflow group");
        assert_eq!(
            profit_overflow.draft(),
            Err(ReconciliationError::CalculationOverflow {
                operation: ReconciliationOperation::TaxableIncomeBeforeLosses,
            })
        );

        let min_csv = format!(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             5000,Expenses,expense,{},,dollars,\n",
            Decimal::MAX
        );
        let mut min_trial_balance = trial_balance(&min_csv);
        resolve_all(&mut min_trial_balance);
        let mut taxable_income_overflow = Reconciliation::from_trial_balance(&min_trial_balance)
            .expect("valid minimum accounting profit");
        taxable_income_overflow
            .add_group(overflow_group(
                "taxable-income-overflow-deduction",
                Decimal::ONE,
                AdjustmentDirection::Deduction,
            ))
            .expect("unique taxable-income-overflow group");
        assert_eq!(
            taxable_income_overflow.draft(),
            Err(ReconciliationError::CalculationOverflow {
                operation: ReconciliationOperation::TaxableIncomeBeforeLosses,
            })
        );
    }

    #[test]
    fn keys_reject_cloned_groups_atomically_without_double_counting_or_ambiguous_lookup() {
        let mut trial_balance = trial_balance(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,530000,,dollars,\n",
        );
        resolve_all(&mut trial_balance);
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        let group = accepted_group(
            "fines",
            vec![component(
                "fines-component",
                AdjustmentKind::FinesAndPenalties,
                dec!(5000),
                AdjustmentDirection::AddBack,
            )],
        );
        reconciliation
            .add_group(group.clone())
            .expect("first group insertion succeeds");

        let error = reconciliation
            .add_group(group)
            .expect_err("cloned group must be rejected atomically");
        assert_eq!(
            error,
            ReconciliationError::DuplicateGroupKey {
                group_key: "fines".to_owned(),
            }
        );
        assert!(error.to_string().contains("fines"));
        assert_eq!(reconciliation.groups().len(), 1);
        let draft = reconciliation.draft().expect("valid draft");
        assert_eq!(draft.add_backs().amount(), dec!(5000));
        assert_eq!(draft.taxable_income_before_losses().amount(), dec!(535000));
        assert_eq!(
            reconciliation
                .component("fines", "fines-component")
                .expect("lookup remains unambiguous")
                .amount(),
            dec!(5000)
        );
        assert!(reconciliation.approve().is_ok());
    }
}
