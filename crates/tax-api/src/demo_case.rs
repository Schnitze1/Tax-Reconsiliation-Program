use rust_decimal::Decimal;
use tax_domain::{
    adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ValueOrigin,
    },
    bre::{BreInput, evaluate},
    company_rules::FY2024_25_PERIOD,
    scope::{Currency, EngagementScopeInput},
    trial_balance::{AccountDisposition, GstBasis, TrialBalance},
};

use crate::{
    error::ApiError,
    repository::{DemoEngagement, StoredAdjustmentGroup, TRIAL_BALANCE_DEPENDENCY_KEY},
};

const PRESENTATION_CSV: &str =
    include_str!("../../../fixtures/vera-valenta-fy2025-presentation.csv");

pub(crate) fn vera_valenta() -> Result<DemoEngagement, ApiError> {
    let scope = EngagementScopeInput::standalone_private_company(
        FY2024_25_PERIOD.start,
        FY2024_25_PERIOD.end,
        Currency::Aud,
    );
    let mut trial_balance = TrialBalance::from_csv(PRESENTATION_CSV, GstBasis::Exclusive)
        .map_err(|_| ApiError::internal())?;
    let account_codes = trial_balance
        .rows()
        .iter()
        .map(|row| row.account_code().to_owned())
        .collect::<Vec<_>>();
    for account_code in account_codes {
        let canonical_account_code = match account_code.as_str() {
            "4000" => "revenue.sales".to_owned(),
            "4100" => "revenue.interest".to_owned(),
            "4200" => "revenue.fbt_reimbursement".to_owned(),
            "4300" => "revenue.disposal_gain".to_owned(),
            "6100" => "expense.depreciation".to_owned(),
            "6130" => "expense.entertainment".to_owned(),
            "6170" => "expense.fines_and_penalties".to_owned(),
            "6200" => "expense.legal".to_owned(),
            _ => format!("expense.account_{account_code}"),
        };
        trial_balance
            .set_disposition(
                &account_code,
                AccountDisposition::included(canonical_account_code)
                    .map_err(|_| ApiError::internal())?,
            )
            .map_err(|_| ApiError::internal())?;
    }

    let dependency = DependencyRevision::new(TRIAL_BALANCE_DEPENDENCY_KEY, 1);
    let depreciation = accepted_group(
        "depreciation",
        dependency.clone(),
        vec![
            component(
                "accounting-depreciation",
                AdjustmentKind::AccountingDepreciation,
                46667,
                AdjustmentDirection::AddBack,
                DifferenceClassification::Timing,
                "Vera FY2025 page 3, footnote 2",
            )?,
            component(
                "tax-depreciation",
                AdjustmentKind::TaxDepreciation,
                41730,
                AdjustmentDirection::Deduction,
                DifferenceClassification::Timing,
                "Vera FY2025 page 3, footnote 2: 1830 + 39900",
            )?,
        ],
    )?;
    let fines = accepted_group(
        "fines-and-penalties",
        dependency.clone(),
        vec![component(
            "fines-and-penalties",
            AdjustmentKind::FinesAndPenalties,
            12551,
            AdjustmentDirection::AddBack,
            DifferenceClassification::Permanent,
            "Vera FY2025 page 3, footnote 5",
        )?],
    )?;
    let entertainment = accepted_group(
        "entertainment",
        dependency.clone(),
        vec![component(
            "non-deductible-entertainment",
            AdjustmentKind::Entertainment,
            1000,
            AdjustmentDirection::AddBack,
            DifferenceClassification::Permanent,
            "Vera FY2025 page 3, footnote 4",
        )?],
    )?;
    let legal_costs = accepted_group(
        "traffic-infringement-legal-costs",
        dependency,
        vec![component(
            "traffic-infringement-legal-costs",
            AdjustmentKind::OtherAdjustment,
            1735,
            AdjustmentDirection::AddBack,
            DifferenceClassification::Permanent,
            "Vera FY2025 page 3, footnote 7",
        )?],
    )?;
    let bre_input = BreInput {
        aggregated_turnover: Some(Decimal::from(951071)),
        assessable_income: Some(Decimal::from(558617)),
        bre_passive_income: Some(Decimal::from(19657)),
        corporate_tax_entity_confirmed: Some(true),
        aggregation_complete: Some(true),
        passive_income_classification_complete: Some(true),
        period: scope.period,
        group_status: scope.group_status,
    };
    let bre_assessment = evaluate(&bre_input).map_err(|_| ApiError::internal())?;

    Ok(DemoEngagement {
        scope,
        trial_balance: Some(trial_balance),
        trial_balance_revision: 1,
        groups: vec![depreciation, fines, entertainment, legal_costs],
        bre_period: bre_input.period,
        bre_group_status: bre_input.group_status,
        bre_assessment,
    })
}

fn component(
    key: &str,
    kind: AdjustmentKind,
    amount: i64,
    direction: AdjustmentDirection,
    classification: DifferenceClassification,
    evidence_reference: &str,
) -> Result<AdjustmentComponent, ApiError> {
    let provenance = ComponentProvenance::new(
        ValueOrigin::Manual,
        CalculationStatus::ManualEvidenceLinked,
        Some(evidence_reference.to_owned()),
    )
    .map_err(|_| ApiError::internal())?;
    AdjustmentComponent::new(
        key,
        kind,
        Decimal::from(amount),
        direction,
        classification,
        provenance,
    )
    .map_err(|_| ApiError::internal())
}

fn accepted_group(
    key: &str,
    dependency: DependencyRevision,
    components: Vec<AdjustmentComponent>,
) -> Result<StoredAdjustmentGroup, ApiError> {
    let mut group = AdjustmentGroup::new(key, dependency.clone(), components)
        .map_err(|_| ApiError::internal())?;
    group.accept();
    Ok(StoredAdjustmentGroup { group, dependency })
}
