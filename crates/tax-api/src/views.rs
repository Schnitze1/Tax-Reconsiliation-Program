use crate::repository::StoredAdjustmentGroup;
use tax_contracts::{
    AccountDispositionDto, AdjustmentComponentDto, AdjustmentDirectionDto, AdjustmentGroupDto,
    AdjustmentKindDto, BreAssessmentDto, BreStatusDto, CalculationStatusDto, CompletenessDto,
    CorporateRateDto, DecimalString, DependencyRevisionDto, DifferenceClassificationDto,
    DifferenceSummaryDto, DispositionStatusDto, GstBasisDto, NOT_FINAL_TAX_PAYABLE_WARNING,
    PrimaFacieComparisonDto, ReconciliationValidationErrorDto, ReviewStateDto, SourceUnitDto,
    StatementSectionDto, TaxableDisposalTypeDto, TrialBalanceAccountDto, TrialBalanceDto,
    ValueOriginDto,
};
use tax_domain::{
    adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentKind, CalculationStatus,
        DependencyRevision, DifferenceClassification, ReviewState, TaxableDisposalType,
        ValueOrigin,
    },
    bre::{BreAssessment, BreStatus},
    money::{SourceUnit, StatementSection},
    prima_facie::{CorporateRate, PrimaFacieComparison},
    reconciliation::{DifferenceSummary, ReconciliationValidationError},
    trial_balance::{AccountDisposition, GstBasis, TrialBalance, TrialBalanceRow},
};

pub fn trial_balance_dto(revision: u64, trial_balance: &TrialBalance) -> TrialBalanceDto {
    let completeness = trial_balance.completeness_report();
    TrialBalanceDto {
        revision,
        gst_basis: gst_basis_dto(trial_balance.gst_basis()),
        unit: source_unit_dto(trial_balance.unit()),
        accounts: trial_balance.rows().iter().map(account_dto).collect(),
        completeness: CompletenessDto {
            included_count: completeness.included_count(),
            excluded_count: completeness.excluded_count(),
            unresolved_account_codes: completeness.unresolved_account_codes().to_vec(),
            is_complete: completeness.is_complete(),
        },
    }
}

fn account_dto(row: &TrialBalanceRow) -> TrialBalanceAccountDto {
    let disposition = match row.disposition() {
        AccountDisposition::Included { .. } => DispositionStatusDto::Included,
        AccountDisposition::Excluded { .. } => DispositionStatusDto::Excluded,
        AccountDisposition::Unresolved => DispositionStatusDto::Unresolved,
    };
    TrialBalanceAccountDto {
        account_code: row.account_code().to_owned(),
        description: row.description().to_owned(),
        section: match row.section() {
            StatementSection::Income => StatementSectionDto::Income,
            StatementSection::Expense => StatementSectionDto::Expense,
        },
        current_source_amount: DecimalString::from(row.current_source_amount().amount()),
        current_amount: DecimalString::from(row.current_amount().amount()),
        comparative_source_amount: row
            .comparative_source_amount()
            .map(|amount| DecimalString::from(amount.amount())),
        comparative_amount: row
            .comparative_amount()
            .map(|amount| DecimalString::from(amount.amount())),
        note_reference: row.note_reference().map(str::to_owned),
        disposition: AccountDispositionDto {
            status: disposition,
            canonical_account_code: row
                .disposition()
                .canonical_account_code()
                .map(str::to_owned),
            reason: row.disposition().exclusion_reason().map(str::to_owned),
        },
    }
}

fn gst_basis_dto(gst_basis: GstBasis) -> GstBasisDto {
    match gst_basis {
        GstBasis::Exclusive => GstBasisDto::Exclusive,
        GstBasis::Inclusive => GstBasisDto::Inclusive,
        GstBasis::Outside => GstBasisDto::Outside,
        GstBasis::Mixed => GstBasisDto::Mixed,
        GstBasis::Unresolved => GstBasisDto::Unresolved,
    }
}

fn source_unit_dto(unit: SourceUnit) -> SourceUnitDto {
    match unit {
        SourceUnit::Dollars => SourceUnitDto::Dollars,
        SourceUnit::WholeThousands => SourceUnitDto::WholeThousands,
    }
}

pub fn adjustment_group_dto(stored: &StoredAdjustmentGroup) -> AdjustmentGroupDto {
    AdjustmentGroupDto {
        key: stored.group.key().to_owned(),
        dependency: dependency_dto(&stored.dependency),
        components: stored
            .group
            .components()
            .iter()
            .map(component_dto)
            .collect(),
        review_state: review_state_dto(stored.group.review_state()),
        accepted_dependency: stored.group.accepted_dependency().map(dependency_dto),
    }
}

fn component_dto(component: &AdjustmentComponent) -> AdjustmentComponentDto {
    AdjustmentComponentDto {
        key: component.key().to_owned(),
        kind: match component.kind() {
            AdjustmentKind::AccountingDepreciation => AdjustmentKindDto::AccountingDepreciation,
            AdjustmentKind::TaxDepreciation => AdjustmentKindDto::TaxDepreciation,
            AdjustmentKind::FinesAndPenalties => AdjustmentKindDto::FinesAndPenalties,
            AdjustmentKind::Entertainment => AdjustmentKindDto::Entertainment,
            AdjustmentKind::LeaveProvisions => AdjustmentKindDto::LeaveProvisions,
            AdjustmentKind::Prepayments => AdjustmentKindDto::Prepayments,
            AdjustmentKind::AccountingDisposalGainLoss => {
                AdjustmentKindDto::AccountingDisposalGainLoss
            }
            AdjustmentKind::TaxableDisposalGainLoss => AdjustmentKindDto::TaxableDisposalGainLoss,
            AdjustmentKind::OtherAdjustment => AdjustmentKindDto::OtherAdjustment,
        },
        amount: DecimalString::from(component.amount()),
        direction: match component.direction() {
            AdjustmentDirection::AddBack => AdjustmentDirectionDto::AddBack,
            AdjustmentDirection::Deduction => AdjustmentDirectionDto::Deduction,
        },
        classification: match component.classification() {
            DifferenceClassification::Permanent => DifferenceClassificationDto::Permanent,
            DifferenceClassification::Timing => DifferenceClassificationDto::Timing,
            DifferenceClassification::Capital => DifferenceClassificationDto::Capital,
            DifferenceClassification::NonAssessable => DifferenceClassificationDto::NonAssessable,
        },
        origin: match component.origin() {
            ValueOrigin::Manual => ValueOriginDto::Manual,
            ValueOrigin::Imported => ValueOriginDto::Imported,
            ValueOrigin::OcrAssisted => ValueOriginDto::OcrAssisted,
            ValueOrigin::AiProposed => ValueOriginDto::AiProposed,
            ValueOrigin::DeterministicCalculation => ValueOriginDto::DeterministicCalculation,
        },
        calculation_status: match component.calculation_status() {
            CalculationStatus::SystemCalculated => CalculationStatusDto::SystemCalculated,
            CalculationStatus::ManualEvidenceLinked => CalculationStatusDto::ManualEvidenceLinked,
        },
        evidence_reference: component.evidence_reference().map(str::to_owned),
        disposal_type: component
            .taxable_disposal_type()
            .map(|disposal_type| match disposal_type {
                TaxableDisposalType::Capital => TaxableDisposalTypeDto::Capital,
                TaxableDisposalType::DepreciatingAssetBalancing => {
                    TaxableDisposalTypeDto::DepreciatingAssetBalancing
                }
                TaxableDisposalType::RevenueAsset => TaxableDisposalTypeDto::RevenueAsset,
            }),
    }
}

fn dependency_dto(dependency: &DependencyRevision) -> DependencyRevisionDto {
    DependencyRevisionDto {
        key: dependency.key().to_owned(),
        revision: dependency.revision(),
    }
}

pub fn bre_assessment_dto(assessment: &BreAssessment) -> BreAssessmentDto {
    BreAssessmentDto {
        status: bre_status_dto(assessment.status),
        reasons: assessment.reasons.clone(),
        missing_fields: assessment.missing_fields.clone(),
        rule_version: assessment.rule_version.to_owned(),
        passive_ratio: assessment.passive_ratio.map(DecimalString::from),
    }
}

pub fn difference_summary_dto(summary: &DifferenceSummary) -> DifferenceSummaryDto {
    DifferenceSummaryDto {
        permanent: DecimalString::from(summary.permanent().amount()),
        timing: DecimalString::from(summary.timing().amount()),
        capital: DecimalString::from(summary.capital().amount()),
        non_assessable: DecimalString::from(summary.non_assessable().amount()),
        net_effect: DecimalString::from(summary.net_effect().amount()),
    }
}

pub fn prima_facie_comparison_dto(comparison: &PrimaFacieComparison) -> PrimaFacieComparisonDto {
    PrimaFacieComparisonDto {
        bre_status: bre_status_dto(comparison.bre_status()),
        bre_rule_version: comparison.bre_rule_version().to_owned(),
        corporate_rate: comparison.corporate_rate().map(|rate| match rate {
            CorporateRate::BaseRateEntity => CorporateRateDto::BaseRateEntity,
            CorporateRate::StandardCorporate => CorporateRateDto::StandardCorporate,
        }),
        corporate_rate_percentage: comparison
            .corporate_rate_percentage()
            .map(DecimalString::from),
        prima_facie_amount: comparison
            .prima_facie_amount()
            .map(|amount| DecimalString::from(amount.amount())),
        not_final_tax_payable: comparison.not_final_tax_payable(),
        losses_applied: comparison.losses_applied(),
        offsets_applied: comparison.offsets_applied(),
        warning: NOT_FINAL_TAX_PAYABLE_WARNING.to_owned(),
    }
}

pub fn reconciliation_validation_error_dto(
    error: &ReconciliationValidationError,
) -> ReconciliationValidationErrorDto {
    match error {
        ReconciliationValidationError::IncompleteAccountDisposition {
            unresolved_account_codes,
        } => ReconciliationValidationErrorDto {
            code: "incomplete_account_disposition".to_owned(),
            group_key: None,
            unresolved_account_codes: unresolved_account_codes.clone(),
            review_state: None,
            reasons: vec!["Resolve every imported account disposition before approval.".to_owned()],
        },
        ReconciliationValidationError::InvalidAdjustmentGroup { group_key, errors } => {
            ReconciliationValidationErrorDto {
                code: "invalid_adjustment_group".to_owned(),
                group_key: Some(group_key.clone()),
                unresolved_account_codes: Vec::new(),
                review_state: None,
                reasons: errors.iter().map(ToString::to_string).collect(),
            }
        }
        ReconciliationValidationError::ReviewRequirementsUnmet { group_key, state } => {
            ReconciliationValidationErrorDto {
                code: "review_requirements_unmet".to_owned(),
                group_key: Some(group_key.clone()),
                unresolved_account_codes: Vec::new(),
                review_state: Some(review_state_dto(*state)),
                reasons: vec!["Client management must accept the complete group.".to_owned()],
            }
        }
    }
}

fn bre_status_dto(status: BreStatus) -> BreStatusDto {
    match status {
        BreStatus::Eligible => BreStatusDto::Eligible,
        BreStatus::Ineligible => BreStatusDto::Ineligible,
        BreStatus::InsufficientEvidence => BreStatusDto::InsufficientEvidence,
        BreStatus::Unsupported => BreStatusDto::Unsupported,
    }
}

fn review_state_dto(state: ReviewState) -> ReviewStateDto {
    match state {
        ReviewState::Unreviewed => ReviewStateDto::Unreviewed,
        ReviewState::Accepted => ReviewStateDto::Accepted,
        ReviewState::Modified => ReviewStateDto::Modified,
        ReviewState::Rejected => ReviewStateDto::Rejected,
        ReviewState::Stale => ReviewStateDto::Stale,
    }
}
