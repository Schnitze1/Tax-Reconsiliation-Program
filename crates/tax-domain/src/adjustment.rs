use crate::exact_arithmetic;
use rust_decimal::Decimal;
use std::collections::HashSet;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustmentDirection {
    AddBack,
    Deduction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DifferenceClassification {
    Permanent,
    Timing,
    Capital,
    NonAssessable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueOrigin {
    Manual,
    Imported,
    OcrAssisted,
    AiProposed,
    DeterministicCalculation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalculationStatus {
    SystemCalculated,
    ManualEvidenceLinked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentProvenance {
    origin: ValueOrigin,
    calculation_status: CalculationStatus,
    evidence_reference: Option<String>,
}

impl ComponentProvenance {
    pub fn new(
        origin: ValueOrigin,
        calculation_status: CalculationStatus,
        evidence_reference: Option<String>,
    ) -> Result<Self, AdjustmentError> {
        let evidence_reference = evidence_reference
            .map(|reference| reference.trim().to_owned())
            .filter(|reference| !reference.is_empty());
        let provenance = Self {
            origin,
            calculation_status,
            evidence_reference,
        };
        provenance.validate()?;
        Ok(provenance)
    }

    pub fn validate(&self) -> Result<(), AdjustmentError> {
        if self.origin == ValueOrigin::DeterministicCalculation {
            if self.calculation_status != CalculationStatus::SystemCalculated {
                return Err(AdjustmentError::DeterministicOriginRequiresSystemCalculation);
            }
        } else if self.calculation_status == CalculationStatus::SystemCalculated {
            return Err(
                AdjustmentError::SystemCalculationRequiresDeterministicOrigin {
                    origin: self.origin,
                },
            );
        }

        if self.calculation_status == CalculationStatus::ManualEvidenceLinked
            && self.evidence_reference.is_none()
        {
            return Err(AdjustmentError::MissingEvidenceReference);
        }
        Ok(())
    }

    pub fn is_system_calculated(&self) -> bool {
        self.calculation_status == CalculationStatus::SystemCalculated
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxableDisposalType {
    Capital,
    DepreciatingAssetBalancing,
    RevenueAsset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustmentComponent {
    key: String,
    kind: AdjustmentKind,
    amount: Decimal,
    direction: AdjustmentDirection,
    classification: DifferenceClassification,
    provenance: ComponentProvenance,
    taxable_disposal_type: Option<TaxableDisposalType>,
}

impl AdjustmentComponent {
    pub fn new(
        key: impl Into<String>,
        kind: AdjustmentKind,
        amount: Decimal,
        direction: AdjustmentDirection,
        classification: DifferenceClassification,
        provenance: ComponentProvenance,
    ) -> Result<Self, AdjustmentError> {
        Self::with_disposal_type(
            key,
            kind,
            amount,
            direction,
            classification,
            provenance,
            None,
        )
    }

    pub fn taxable_disposal(
        key: impl Into<String>,
        amount: Decimal,
        direction: AdjustmentDirection,
        classification: DifferenceClassification,
        disposal_type: TaxableDisposalType,
        provenance: ComponentProvenance,
    ) -> Result<Self, AdjustmentError> {
        Self::with_disposal_type(
            key,
            AdjustmentKind::TaxableDisposalGainLoss,
            amount,
            direction,
            classification,
            provenance,
            Some(disposal_type),
        )
    }

    fn with_disposal_type(
        key: impl Into<String>,
        kind: AdjustmentKind,
        amount: Decimal,
        direction: AdjustmentDirection,
        classification: DifferenceClassification,
        provenance: ComponentProvenance,
        taxable_disposal_type: Option<TaxableDisposalType>,
    ) -> Result<Self, AdjustmentError> {
        let key = key.into().trim().to_owned();
        if key.is_empty() {
            return Err(AdjustmentError::BlankComponentKey);
        }
        if amount.is_sign_negative() && !amount.is_zero() {
            return Err(AdjustmentError::NegativeAmount);
        }
        if kind == AdjustmentKind::TaxableDisposalGainLoss && taxable_disposal_type.is_none() {
            return Err(AdjustmentError::MissingTaxableDisposalType);
        }

        Ok(Self {
            key,
            kind,
            amount,
            direction,
            classification,
            provenance,
            taxable_disposal_type,
        })
    }

    pub fn accounting_disposal_reversal(
        key: impl Into<String>,
        accounting_gain_loss: Decimal,
        classification: DifferenceClassification,
        provenance: ComponentProvenance,
    ) -> Result<Self, AdjustmentError> {
        let (amount, direction) = if accounting_gain_loss < Decimal::ZERO {
            (
                exact_arithmetic::sub(Decimal::ZERO, accounting_gain_loss)
                    .map_err(|_| AdjustmentError::AmountOverflow)?,
                AdjustmentDirection::AddBack,
            )
        } else {
            (accounting_gain_loss, AdjustmentDirection::Deduction)
        };
        Self::new(
            key,
            AdjustmentKind::AccountingDisposalGainLoss,
            amount,
            direction,
            classification,
            provenance,
        )
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn kind(&self) -> AdjustmentKind {
        self.kind
    }

    pub fn amount(&self) -> Decimal {
        self.amount
    }

    pub fn direction(&self) -> AdjustmentDirection {
        self.direction
    }

    pub fn classification(&self) -> DifferenceClassification {
        self.classification
    }

    pub fn origin(&self) -> ValueOrigin {
        self.provenance.origin
    }

    pub fn calculation_status(&self) -> CalculationStatus {
        self.provenance.calculation_status
    }

    pub fn evidence_reference(&self) -> Option<&str> {
        self.provenance.evidence_reference.as_deref()
    }

    pub fn is_system_calculated(&self) -> bool {
        self.provenance.is_system_calculated()
    }

    pub fn taxable_disposal_type(&self) -> Option<TaxableDisposalType> {
        self.taxable_disposal_type
    }

    pub fn signed_effect(&self) -> Decimal {
        match self.direction {
            AdjustmentDirection::AddBack => self.amount,
            AdjustmentDirection::Deduction => -self.amount,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyRevision {
    key: String,
    revision: u64,
}

impl DependencyRevision {
    pub fn new(key: impl Into<String>, revision: u64) -> Self {
        Self {
            key: key.into(),
            revision,
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewState {
    Unreviewed,
    Accepted,
    Modified,
    Rejected,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustmentGroup {
    key: String,
    dependency: DependencyRevision,
    components: Vec<AdjustmentComponent>,
    review_state: ReviewState,
    accepted_dependency: Option<DependencyRevision>,
}

impl AdjustmentGroup {
    pub fn new(
        key: impl Into<String>,
        dependency: DependencyRevision,
        components: Vec<AdjustmentComponent>,
    ) -> Result<Self, AdjustmentError> {
        let key = key.into().trim().to_owned();
        if key.is_empty() {
            return Err(AdjustmentError::BlankGroupKey);
        }

        let mut component_keys = HashSet::new();
        for component in &components {
            if !component_keys.insert(component.key()) {
                return Err(AdjustmentError::DuplicateComponentKey {
                    component_key: component.key().to_owned(),
                });
            }
        }

        Ok(Self {
            key,
            dependency,
            components,
            review_state: ReviewState::Unreviewed,
            accepted_dependency: None,
        })
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn dependency(&self) -> &DependencyRevision {
        &self.dependency
    }

    pub fn components(&self) -> &[AdjustmentComponent] {
        &self.components
    }

    pub fn review_state(&self) -> ReviewState {
        self.review_state
    }

    pub fn accepted_dependency(&self) -> Option<&DependencyRevision> {
        self.accepted_dependency.as_ref()
    }

    pub fn accept(&mut self) {
        self.accepted_dependency = Some(self.dependency.clone());
        self.review_state = ReviewState::Accepted;
    }

    pub fn modify(&mut self) {
        self.accepted_dependency = None;
        self.review_state = ReviewState::Modified;
    }

    pub fn reject(&mut self) {
        self.accepted_dependency = None;
        self.review_state = ReviewState::Rejected;
    }

    pub fn apply_dependency_revision(&mut self, dependency: DependencyRevision) -> bool {
        if dependency.key != self.dependency.key {
            return false;
        }

        self.dependency = dependency;
        if self.review_state == ReviewState::Accepted
            && self.accepted_dependency.as_ref() != Some(&self.dependency)
        {
            self.review_state = ReviewState::Stale;
        }
        true
    }

    pub fn validation_errors(&self) -> Vec<AdjustmentError> {
        let mut errors = self
            .components
            .iter()
            .filter_map(|component| component.provenance.validate().err())
            .collect::<Vec<_>>();
        if self.components.is_empty() {
            errors.push(AdjustmentError::EmptyGroup);
            return errors;
        }

        let is_depreciation = self.components.iter().any(|component| {
            matches!(
                component.kind,
                AdjustmentKind::AccountingDepreciation | AdjustmentKind::TaxDepreciation
            )
        });
        if is_depreciation {
            let accounting_legs = self
                .components
                .iter()
                .filter(|component| {
                    component.kind == AdjustmentKind::AccountingDepreciation
                        && component.direction == AdjustmentDirection::AddBack
                })
                .count();
            let tax_legs = self
                .components
                .iter()
                .filter(|component| {
                    component.kind == AdjustmentKind::TaxDepreciation
                        && component.direction == AdjustmentDirection::Deduction
                })
                .count();

            if self.components.len() != 2 || accounting_legs != 1 || tax_legs != 1 {
                errors.push(AdjustmentError::IncompleteDepreciationGroup);
            }
            return errors;
        }

        let is_disposal = self.components.iter().any(|component| {
            matches!(
                component.kind,
                AdjustmentKind::AccountingDisposalGainLoss
                    | AdjustmentKind::TaxableDisposalGainLoss
            )
        });
        if is_disposal {
            let accounting_legs = self
                .components
                .iter()
                .filter(|component| component.kind == AdjustmentKind::AccountingDisposalGainLoss)
                .count();
            let taxable_legs = self
                .components
                .iter()
                .filter(|component| {
                    component.kind == AdjustmentKind::TaxableDisposalGainLoss
                        && component.taxable_disposal_type.is_some()
                })
                .count();

            if accounting_legs != 1
                || taxable_legs < 1
                || self.components.len() != accounting_legs + taxable_legs
            {
                errors.push(AdjustmentError::IncompleteDisposalGroup);
            }
            return errors;
        }

        let expected = self.components[0].kind;
        if let Some(conflicting) = self
            .components
            .iter()
            .skip(1)
            .find(|component| component.kind != expected)
        {
            errors.push(AdjustmentError::ContradictoryAdjustmentKinds {
                expected,
                found: conflicting.kind,
            });
        }
        errors
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AdjustmentError {
    #[error("adjustment amount must be nonnegative; use direction to express its sign")]
    NegativeAmount,
    #[error("depreciation requires exactly one accounting add-back and one tax deduction leg")]
    IncompleteDepreciationGroup,
    #[error(
        "accounting disposal amount is not exactly representable as a nonnegative Decimal without rescaling"
    )]
    AmountOverflow,
    #[error("a taxable disposal component requires a capital, balancing, or revenue-asset type")]
    MissingTaxableDisposalType,
    #[error("an asset disposal requires one accounting reversal and at least one taxable leg")]
    IncompleteDisposalGroup,
    #[error("adjustment groups cannot be empty")]
    EmptyGroup,
    #[error("a manual evidence-linked component requires a non-empty evidence reference")]
    MissingEvidenceReference,
    #[error(
        "SystemCalculated requires DeterministicCalculation origin; {origin:?} must use ManualEvidenceLinked with non-empty evidence"
    )]
    SystemCalculationRequiresDeterministicOrigin { origin: ValueOrigin },
    #[error("DeterministicCalculation origin requires SystemCalculated status")]
    DeterministicOriginRequiresSystemCalculation,
    #[error("adjustment component key must not be blank")]
    BlankComponentKey,
    #[error("adjustment group key must not be blank")]
    BlankGroupKey,
    #[error("duplicate adjustment component key `{component_key}` within one group")]
    DuplicateComponentKey { component_key: String },
    #[error(
        "ordinary adjustment group expects {expected:?} components, found contradictory {found:?} component"
    )]
    ContradictoryAdjustmentKinds {
        expected: AdjustmentKind,
        found: AdjustmentKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustmentKind {
    AccountingDepreciation,
    TaxDepreciation,
    FinesAndPenalties,
    Entertainment,
    LeaveProvisions,
    Prepayments,
    AccountingDisposalGainLoss,
    TaxableDisposalGainLoss,
    OtherAdjustment,
}

#[cfg(test)]
mod tests {
    use super::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentError, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ReviewState, TaxableDisposalType, ValueOrigin,
    };
    use crate::reconciliation::{
        Reconciliation, ReconciliationError, ReconciliationValidationError,
    };
    use crate::trial_balance::{AccountDisposition, GstBasis, TrialBalance};
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn provenance() -> ComponentProvenance {
        ComponentProvenance::new(
            ValueOrigin::Manual,
            CalculationStatus::ManualEvidenceLinked,
            Some("workpaper-1".to_owned()),
        )
        .expect("valid provenance")
    }

    fn depreciation_component(
        key: &str,
        kind: AdjustmentKind,
        direction: AdjustmentDirection,
    ) -> AdjustmentComponent {
        AdjustmentComponent::new(
            key,
            kind,
            dec!(100),
            direction,
            DifferenceClassification::Timing,
            provenance(),
        )
        .expect("valid component")
    }

    #[test]
    fn adjustment_kind_covers_all_assisted_categories_and_other() {
        let kinds = [
            AdjustmentKind::AccountingDepreciation,
            AdjustmentKind::TaxDepreciation,
            AdjustmentKind::FinesAndPenalties,
            AdjustmentKind::Entertainment,
            AdjustmentKind::LeaveProvisions,
            AdjustmentKind::Prepayments,
            AdjustmentKind::AccountingDisposalGainLoss,
            AdjustmentKind::TaxableDisposalGainLoss,
            AdjustmentKind::OtherAdjustment,
        ];

        assert_eq!(kinds.len(), 9);
    }

    #[test]
    fn component_amounts_are_nonnegative_and_direction_controls_signed_effect() {
        let add_back = AdjustmentComponent::new(
            "fines-add-back",
            AdjustmentKind::FinesAndPenalties,
            dec!(5000),
            AdjustmentDirection::AddBack,
            DifferenceClassification::Permanent,
            provenance(),
        )
        .expect("nonnegative amount");
        let deduction = AdjustmentComponent::new(
            "tax-depreciation-deduction",
            AdjustmentKind::TaxDepreciation,
            dec!(55000),
            AdjustmentDirection::Deduction,
            DifferenceClassification::Timing,
            provenance(),
        )
        .expect("nonnegative amount");
        let zero = AdjustmentComponent::new(
            "zero-adjustment",
            AdjustmentKind::OtherAdjustment,
            Decimal::ZERO,
            AdjustmentDirection::AddBack,
            DifferenceClassification::Permanent,
            provenance(),
        )
        .expect("zero is representable");

        assert_eq!(add_back.signed_effect(), dec!(5000));
        assert_eq!(deduction.signed_effect(), dec!(-55000));
        assert_eq!(zero.signed_effect(), Decimal::ZERO);
        assert_eq!(
            AdjustmentComponent::new(
                "negative-adjustment",
                AdjustmentKind::OtherAdjustment,
                dec!(-1),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Permanent,
                provenance(),
            ),
            Err(AdjustmentError::NegativeAmount)
        );
    }

    #[test]
    fn depreciation_group_requires_exactly_one_add_back_and_one_deduction_leg() {
        let accounting = || {
            depreciation_component(
                "accounting-depreciation",
                AdjustmentKind::AccountingDepreciation,
                AdjustmentDirection::AddBack,
            )
        };
        let tax = || {
            depreciation_component(
                "tax-depreciation",
                AdjustmentKind::TaxDepreciation,
                AdjustmentDirection::Deduction,
            )
        };
        let group = |components| {
            AdjustmentGroup::new(
                "depreciation",
                DependencyRevision::new("depreciation-schedule", 1),
                components,
            )
            .expect("valid component keys and group key")
        };

        assert!(
            group(vec![accounting(), tax()])
                .validation_errors()
                .is_empty()
        );
        assert_eq!(
            group(vec![accounting()]).validation_errors(),
            vec![AdjustmentError::IncompleteDepreciationGroup]
        );
        assert_eq!(
            group(vec![
                depreciation_component(
                    "accounting-wrong-direction",
                    AdjustmentKind::AccountingDepreciation,
                    AdjustmentDirection::Deduction,
                ),
                depreciation_component(
                    "tax-wrong-direction",
                    AdjustmentKind::TaxDepreciation,
                    AdjustmentDirection::AddBack,
                ),
            ])
            .validation_errors(),
            vec![AdjustmentError::IncompleteDepreciationGroup]
        );
        assert_eq!(
            group(vec![
                accounting(),
                depreciation_component(
                    "accounting-depreciation-second-leg",
                    AdjustmentKind::AccountingDepreciation,
                    AdjustmentDirection::AddBack,
                ),
                tax(),
            ])
            .validation_errors(),
            vec![AdjustmentError::IncompleteDepreciationGroup]
        );
    }

    #[test]
    fn accounting_disposal_reversal_uses_the_opposite_sign_and_absolute_amount() {
        let gain = AdjustmentComponent::accounting_disposal_reversal(
            "accounting-gain-reversal",
            dec!(1250),
            DifferenceClassification::Capital,
            provenance(),
        )
        .expect("valid gain reversal");
        let loss = AdjustmentComponent::accounting_disposal_reversal(
            "accounting-loss-reversal",
            dec!(-800),
            DifferenceClassification::Capital,
            provenance(),
        )
        .expect("valid loss reversal");

        assert_eq!(gain.kind(), AdjustmentKind::AccountingDisposalGainLoss);
        assert_eq!(gain.direction(), AdjustmentDirection::Deduction);
        assert_eq!(gain.amount(), dec!(1250));
        assert_eq!(loss.direction(), AdjustmentDirection::AddBack);
        assert_eq!(loss.amount(), dec!(800));
        let minimum = AdjustmentComponent::accounting_disposal_reversal(
            "minimum-disposal",
            Decimal::MIN,
            DifferenceClassification::Capital,
            provenance(),
        )
        .expect("Decimal boundaries have symmetric magnitudes");
        assert_eq!(minimum.amount(), Decimal::MAX);
        assert_eq!(minimum.direction(), AdjustmentDirection::AddBack);
    }

    #[test]
    fn taxable_disposal_components_require_and_preserve_distinct_legal_types() {
        let cases = [
            ("capital", TaxableDisposalType::Capital),
            (
                "depreciating-balancing",
                TaxableDisposalType::DepreciatingAssetBalancing,
            ),
            ("revenue-asset", TaxableDisposalType::RevenueAsset),
        ];

        for (key, disposal_type) in cases {
            let component = AdjustmentComponent::taxable_disposal(
                key,
                dec!(100),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Capital,
                disposal_type,
                provenance(),
            )
            .expect("typed taxable disposal");
            assert_eq!(component.kind(), AdjustmentKind::TaxableDisposalGainLoss);
            assert_eq!(component.taxable_disposal_type(), Some(disposal_type));
        }

        assert_eq!(
            AdjustmentComponent::new(
                "untyped-disposal",
                AdjustmentKind::TaxableDisposalGainLoss,
                dec!(100),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Capital,
                provenance(),
            ),
            Err(AdjustmentError::MissingTaxableDisposalType)
        );
    }

    #[test]
    fn disposal_group_is_atomic_and_other_groups_cannot_be_empty() {
        let reversal = || {
            AdjustmentComponent::accounting_disposal_reversal(
                "accounting-reversal",
                dec!(100),
                DifferenceClassification::Capital,
                provenance(),
            )
            .expect("valid accounting reversal")
        };
        let taxable = || {
            AdjustmentComponent::taxable_disposal(
                "capital-disposal",
                dec!(150),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Capital,
                TaxableDisposalType::Capital,
                provenance(),
            )
            .expect("valid taxable disposal")
        };
        let group = |components| {
            AdjustmentGroup::new(
                "asset-disposal",
                DependencyRevision::new("disposal-schedule", 1),
                components,
            )
            .expect("valid component keys and group key")
        };

        assert!(
            group(vec![reversal(), taxable()])
                .validation_errors()
                .is_empty()
        );
        assert_eq!(
            group(vec![reversal()]).validation_errors(),
            vec![AdjustmentError::IncompleteDisposalGroup]
        );
        assert_eq!(
            group(vec![taxable()]).validation_errors(),
            vec![AdjustmentError::IncompleteDisposalGroup]
        );
        assert_eq!(
            AdjustmentGroup::new(
                "empty-other",
                DependencyRevision::new("other-schedule", 1),
                Vec::new(),
            )
            .expect("non-blank group key")
            .validation_errors(),
            vec![AdjustmentError::EmptyGroup]
        );
    }

    #[test]
    fn difference_classification_is_recorded_per_component() {
        let permanent = AdjustmentComponent::new(
            "permanent-component",
            AdjustmentKind::Entertainment,
            dec!(10),
            AdjustmentDirection::AddBack,
            DifferenceClassification::Permanent,
            provenance(),
        )
        .expect("valid permanent component");
        let non_assessable = AdjustmentComponent::new(
            "non-assessable-component",
            AdjustmentKind::Entertainment,
            dec!(5),
            AdjustmentDirection::Deduction,
            DifferenceClassification::NonAssessable,
            provenance(),
        )
        .expect("valid non-assessable component");

        assert_eq!(
            permanent.classification(),
            DifferenceClassification::Permanent
        );
        assert_eq!(
            non_assessable.classification(),
            DifferenceClassification::NonAssessable
        );
        assert_ne!(permanent.classification(), non_assessable.classification());
    }

    #[test]
    fn manual_evidence_linked_amounts_require_evidence_and_are_not_system_calculated() {
        let origins = [
            ValueOrigin::Manual,
            ValueOrigin::Imported,
            ValueOrigin::OcrAssisted,
            ValueOrigin::AiProposed,
        ];

        for origin in origins {
            let provenance = ComponentProvenance::new(
                origin,
                CalculationStatus::ManualEvidenceLinked,
                Some("  evidence-reference  ".to_owned()),
            )
            .expect("non-empty evidence");
            let component = AdjustmentComponent::new(
                "manual-component",
                AdjustmentKind::OtherAdjustment,
                dec!(100),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Permanent,
                provenance,
            )
            .expect("valid manual component");

            assert_eq!(component.origin(), origin);
            assert_eq!(
                component.calculation_status(),
                CalculationStatus::ManualEvidenceLinked
            );
            assert_eq!(component.evidence_reference(), Some("evidence-reference"));
            assert!(!component.is_system_calculated());
        }

        for evidence_reference in [None, Some(" \t ".to_owned())] {
            assert_eq!(
                ComponentProvenance::new(
                    ValueOrigin::Manual,
                    CalculationStatus::ManualEvidenceLinked,
                    evidence_reference,
                ),
                Err(AdjustmentError::MissingEvidenceReference)
            );
        }

        let system = ComponentProvenance::new(
            ValueOrigin::DeterministicCalculation,
            CalculationStatus::SystemCalculated,
            None,
        )
        .expect("system calculation does not require manual evidence");
        assert!(system.is_system_calculated());
    }

    #[test]
    fn review_acceptance_is_bound_only_to_the_groups_dependency_revision() {
        let component = || {
            AdjustmentComponent::new(
                "fines-component",
                AdjustmentKind::FinesAndPenalties,
                dec!(5000),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Permanent,
                provenance(),
            )
            .expect("valid component")
        };
        let mut group = AdjustmentGroup::new(
            "fines",
            DependencyRevision::new("source:fines-schedule", 7),
            vec![component()],
        )
        .expect("valid group");

        assert_eq!(group.review_state(), ReviewState::Unreviewed);
        group.accept();
        assert_eq!(group.review_state(), ReviewState::Accepted);
        assert_eq!(
            group.accepted_dependency(),
            Some(&DependencyRevision::new("source:fines-schedule", 7))
        );

        assert!(
            !group.apply_dependency_revision(DependencyRevision::new(
                "evidence:unrelated-upload",
                99,
            ))
        );
        assert_eq!(group.review_state(), ReviewState::Accepted);

        assert!(
            group.apply_dependency_revision(DependencyRevision::new("source:fines-schedule", 8,))
        );
        assert_eq!(group.review_state(), ReviewState::Stale);

        group.modify();
        assert_eq!(group.review_state(), ReviewState::Modified);
        group.reject();
        assert_eq!(group.review_state(), ReviewState::Rejected);

        for dependency_key in ["fact:fines-character", "rule:fines-2025-26"] {
            let mut dependent_group = AdjustmentGroup::new(
                "dependent-fines",
                DependencyRevision::new(dependency_key, 1),
                vec![component()],
            )
            .expect("valid dependent group");
            dependent_group.accept();
            dependent_group.apply_dependency_revision(DependencyRevision::new(dependency_key, 2));
            assert_eq!(dependent_group.review_state(), ReviewState::Stale);
        }
    }

    #[test]
    fn provenance_rejects_system_calculation_for_every_non_deterministic_origin() {
        for origin in [
            ValueOrigin::Manual,
            ValueOrigin::Imported,
            ValueOrigin::OcrAssisted,
            ValueOrigin::AiProposed,
        ] {
            let error = ComponentProvenance::new(origin, CalculationStatus::SystemCalculated, None)
                .expect_err("non-deterministic values cannot be system-calculated");

            assert_eq!(
                error,
                AdjustmentError::SystemCalculationRequiresDeterministicOrigin { origin }
            );
            assert!(error.to_string().contains("DeterministicCalculation"));
            assert!(error.to_string().contains("ManualEvidenceLinked"));
        }
    }

    #[test]
    fn provenance_rejects_deterministic_origin_with_manual_status() {
        assert_eq!(
            ComponentProvenance::new(
                ValueOrigin::DeterministicCalculation,
                CalculationStatus::ManualEvidenceLinked,
                Some("calculation-workpaper".to_owned()),
            ),
            Err(AdjustmentError::DeterministicOriginRequiresSystemCalculation)
        );
    }

    #[test]
    fn reconciliation_never_approves_inconsistent_provenance() {
        let invalid_component = AdjustmentComponent {
            key: "invalid-manual-system".to_owned(),
            kind: AdjustmentKind::OtherAdjustment,
            amount: dec!(100),
            direction: AdjustmentDirection::AddBack,
            classification: DifferenceClassification::Permanent,
            provenance: ComponentProvenance {
                origin: ValueOrigin::Manual,
                calculation_status: CalculationStatus::SystemCalculated,
                evidence_reference: None,
            },
            taxable_disposal_type: None,
        };
        let mut group = AdjustmentGroup::new(
            "invalid-provenance",
            DependencyRevision::new("source:invalid-provenance", 1),
            vec![invalid_component],
        )
        .expect("non-blank unique keys");
        group.accept();
        let mut trial_balance = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,dollars,\n",
            GstBasis::Exclusive,
        )
        .expect("valid trial balance");
        trial_balance
            .set_disposition(
                "4000",
                AccountDisposition::included("revenue.sales").expect("valid mapping"),
            )
            .expect("known account");
        let mut reconciliation =
            Reconciliation::from_trial_balance(&trial_balance).expect("valid accounting profit");
        reconciliation
            .add_group(group)
            .expect("unique group insertion");

        let draft = reconciliation.draft().expect("draft remains available");
        let expected_errors = [ReconciliationValidationError::InvalidAdjustmentGroup {
            group_key: "invalid-provenance".to_owned(),
            errors: vec![
                AdjustmentError::SystemCalculationRequiresDeterministicOrigin {
                    origin: ValueOrigin::Manual,
                },
            ],
        }];
        assert_eq!(draft.validation_errors(), &expected_errors);
        assert_eq!(
            reconciliation.approve(),
            Err(ReconciliationError::ApprovalBlocked(
                expected_errors.to_vec(),
            ))
        );
    }

    #[test]
    fn keys_reject_blank_component_and_group_keys() {
        assert_eq!(
            AdjustmentComponent::new(
                " \t ",
                AdjustmentKind::OtherAdjustment,
                dec!(1),
                AdjustmentDirection::AddBack,
                DifferenceClassification::Permanent,
                provenance(),
            ),
            Err(AdjustmentError::BlankComponentKey)
        );
        assert_eq!(
            AdjustmentGroup::new(
                " \n ",
                DependencyRevision::new("source:blank-group", 1),
                Vec::new(),
            )
            .expect_err("blank group key must be rejected"),
            AdjustmentError::BlankGroupKey
        );
    }

    #[test]
    fn keys_reject_cloned_components_and_preserve_valid_multi_component_groups() {
        let component = depreciation_component(
            "cloned-component",
            AdjustmentKind::Entertainment,
            AdjustmentDirection::AddBack,
        );
        assert_eq!(
            AdjustmentGroup::new(
                "cloned-components",
                DependencyRevision::new("source:cloned-components", 1),
                vec![component.clone(), component],
            )
            .expect_err("clone must not be inserted twice"),
            AdjustmentError::DuplicateComponentKey {
                component_key: "cloned-component".to_owned(),
            }
        );

        let valid = AdjustmentGroup::new(
            "partial-entertainment",
            DependencyRevision::new("source:partial-entertainment", 1),
            vec![
                depreciation_component(
                    "entertainment-add-back",
                    AdjustmentKind::Entertainment,
                    AdjustmentDirection::AddBack,
                ),
                depreciation_component(
                    "entertainment-deduction",
                    AdjustmentKind::Entertainment,
                    AdjustmentDirection::Deduction,
                ),
            ],
        )
        .expect("distinct component keys are valid");
        assert!(valid.validation_errors().is_empty());
        assert_eq!(valid.components().len(), 2);
    }

    #[test]
    fn ordinary_groups_reject_contradictory_assisted_kinds() {
        let group = AdjustmentGroup::new(
            "contradictory-ordinary-group",
            DependencyRevision::new("source:contradictory-ordinary-group", 1),
            vec![
                depreciation_component(
                    "fines-component",
                    AdjustmentKind::FinesAndPenalties,
                    AdjustmentDirection::AddBack,
                ),
                depreciation_component(
                    "entertainment-component",
                    AdjustmentKind::Entertainment,
                    AdjustmentDirection::AddBack,
                ),
            ],
        )
        .expect("unique non-blank keys");

        assert_eq!(
            group.validation_errors(),
            vec![AdjustmentError::ContradictoryAdjustmentKinds {
                expected: AdjustmentKind::FinesAndPenalties,
                found: AdjustmentKind::Entertainment,
            }]
        );
    }
}
