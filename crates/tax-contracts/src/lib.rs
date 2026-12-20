use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

pub const LOCAL_DEVELOPMENT_MODE: &str = "local-development";
pub const LOCAL_DEVELOPMENT_WARNING: &str =
    "Local-development demo only: unauthenticated, in-memory, and not production security.";
pub const AUTHENTICATED_POSTGRESQL_MODE: &str = "oidc";
pub const AUTHENTICATED_POSTGRESQL_WARNING: &str = "Authenticated local demonstration using OIDC sessions and PostgreSQL/RLS; not production-hardened.";
pub const DRAFT_RULE_WARNING: &str =
    "Draft tax rules: Tax Rule Owner approval is required; not a lodgement conclusion.";
pub const NOT_FINAL_TAX_PAYABLE_WARNING: &str =
    "Not final tax payable; losses and offsets are not applied.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DecimalString(pub Decimal);

impl DecimalString {
    #[must_use]
    pub fn amount(self) -> Decimal {
        self.0
    }
}

impl From<Decimal> for DecimalString {
    fn from(value: Decimal) -> Self {
        Self(value)
    }
}

impl From<DecimalString> for Decimal {
    fn from(value: DecimalString) -> Self {
        value.0
    }
}

impl Serialize for DecimalString {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for DecimalString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let input = String::deserialize(deserializer)?;
        Decimal::from_str(&input)
            .map(Self)
            .map_err(|_| serde::de::Error::custom("expected an exact decimal string"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub mode: String,
}

impl HealthResponse {
    #[must_use]
    pub fn local_development() -> Self {
        Self {
            status: "ok".to_owned(),
            mode: LOCAL_DEVELOPMENT_MODE.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDevelopmentMetadata {
    pub mode: String,
    pub warning: String,
    pub draft_rule_warning: String,
}

impl LocalDevelopmentMetadata {
    #[must_use]
    pub fn demo() -> Self {
        Self {
            mode: LOCAL_DEVELOPMENT_MODE.to_owned(),
            warning: LOCAL_DEVELOPMENT_WARNING.to_owned(),
            draft_rule_warning: DRAFT_RULE_WARNING.to_owned(),
        }
    }

    #[must_use]
    pub fn authenticated_postgresql() -> Self {
        Self {
            mode: AUTHENTICATED_POSTGRESQL_MODE.to_owned(),
            warning: AUTHENTICATED_POSTGRESQL_WARNING.to_owned(),
            draft_rule_warning: DRAFT_RULE_WARNING.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodDto {
    pub start: String,
    pub end: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeDto {
    pub entity_kind: String,
    pub group_status: String,
    pub period: PeriodDto,
    pub currency: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GstBasisDto {
    Exclusive,
    Inclusive,
    Outside,
    Mixed,
    Unresolved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceUnitDto {
    Dollars,
    WholeThousands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementSectionDto {
    Income,
    Expense,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispositionStatusDto {
    Included,
    Excluded,
    Unresolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountDispositionDto {
    pub status: DispositionStatusDto,
    pub canonical_account_code: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialBalanceAccountDto {
    pub account_code: String,
    pub description: String,
    pub section: StatementSectionDto,
    pub current_source_amount: DecimalString,
    pub current_amount: DecimalString,
    pub comparative_source_amount: Option<DecimalString>,
    pub comparative_amount: Option<DecimalString>,
    pub note_reference: Option<String>,
    pub disposition: AccountDispositionDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletenessDto {
    pub included_count: usize,
    pub excluded_count: usize,
    pub unresolved_account_codes: Vec<String>,
    pub is_complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialBalanceDto {
    pub revision: u64,
    pub gst_basis: GstBasisDto,
    pub unit: SourceUnitDto,
    pub accounts: Vec<TrialBalanceAccountDto>,
    pub completeness: CompletenessDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoEngagementResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    pub engagement_id: String,
    pub scope: ScopeDto,
    pub trial_balance_revision: u64,
    pub trial_balance: Option<TrialBalanceDto>,
    pub adjustment_groups: Vec<AdjustmentGroupDto>,
    pub bre_assessment: BreAssessmentDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    pub engagement: DemoEngagementResponse,
    pub reconciliation: Option<ReconciliationResponse>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportTrialBalanceRequest {
    pub csv: String,
    pub gst_basis: GstBasisDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportTrialBalanceResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    pub trial_balance_revision: u64,
    pub trial_balance: TrialBalanceDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispositionUpdateDto {
    pub account_code: String,
    pub status: DispositionStatusDto,
    pub canonical_account_code: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateDispositionsRequest {
    pub expected_trial_balance_revision: u64,
    #[serde(alias = "dispositions")]
    pub updates: Vec<DispositionUpdateDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateDispositionsResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    pub trial_balance_revision: u64,
    pub trial_balance: TrialBalanceDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdjustmentKindDto {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdjustmentDirectionDto {
    AddBack,
    Deduction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifferenceClassificationDto {
    Permanent,
    Timing,
    Capital,
    NonAssessable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueOriginDto {
    Manual,
    Imported,
    OcrAssisted,
    AiProposed,
    DeterministicCalculation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalculationStatusDto {
    SystemCalculated,
    ManualEvidenceLinked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaxableDisposalTypeDto {
    Capital,
    DepreciatingAssetBalancing,
    RevenueAsset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStateDto {
    Unreviewed,
    Accepted,
    Modified,
    Rejected,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyRevisionDto {
    pub key: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdjustmentComponentDto {
    pub key: String,
    pub kind: AdjustmentKindDto,
    pub amount: DecimalString,
    pub direction: AdjustmentDirectionDto,
    pub classification: DifferenceClassificationDto,
    pub origin: ValueOriginDto,
    pub calculation_status: CalculationStatusDto,
    pub evidence_reference: Option<String>,
    #[serde(alias = "taxable_disposal_type")]
    pub disposal_type: Option<TaxableDisposalTypeDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateAdjustmentGroupRequest {
    pub key: String,
    pub dependency: DependencyRevisionDto,
    pub components: Vec<AdjustmentComponentDto>,
    pub management_accepted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjustmentGroupDto {
    pub key: String,
    pub dependency: DependencyRevisionDto,
    pub components: Vec<AdjustmentComponentDto>,
    pub review_state: ReviewStateDto,
    pub accepted_dependency: Option<DependencyRevisionDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjustmentGroupResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    pub group: AdjustmentGroupDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupStatusDto {
    Standalone,
    TaxConsolidated,
    Consolidated,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreStatusDto {
    Eligible,
    Ineligible,
    InsufficientEvidence,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreAssessmentDto {
    pub status: BreStatusDto,
    pub reasons: Vec<String>,
    pub missing_fields: Vec<String>,
    pub rule_version: String,
    pub passive_ratio: Option<DecimalString>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BreAssessmentRequest {
    pub aggregated_turnover: Option<DecimalString>,
    pub assessable_income: Option<DecimalString>,
    pub bre_passive_income: Option<DecimalString>,
    pub corporate_tax_entity_confirmed: Option<bool>,
    pub aggregation_complete: Option<bool>,
    pub passive_income_classification_complete: Option<bool>,
    pub period: Option<PeriodDto>,
    pub group_status: Option<GroupStatusDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreAssessmentResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    #[serde(flatten)]
    pub assessment: BreAssessmentDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifferenceSummaryDto {
    pub permanent: DecimalString,
    pub timing: DecimalString,
    pub capital: DecimalString,
    pub non_assessable: DecimalString,
    pub net_effect: DecimalString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorporateRateDto {
    BaseRateEntity,
    StandardCorporate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimaFacieComparisonDto {
    pub bre_status: BreStatusDto,
    pub bre_rule_version: String,
    pub corporate_rate: Option<CorporateRateDto>,
    pub corporate_rate_percentage: Option<DecimalString>,
    pub prima_facie_amount: Option<DecimalString>,
    pub not_final_tax_payable: bool,
    pub losses_applied: bool,
    pub offsets_applied: bool,
    pub warning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationValidationErrorDto {
    pub code: String,
    pub group_key: Option<String>,
    pub unresolved_account_codes: Vec<String>,
    pub review_state: Option<ReviewStateDto>,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationResponse {
    #[serde(flatten)]
    pub local_development: LocalDevelopmentMetadata,
    pub trial_balance_revision: u64,
    pub accounting_profit: DecimalString,
    pub add_backs: DecimalString,
    pub deductions: DecimalString,
    pub taxable_income_before_losses: DecimalString,
    pub difference_summary: Option<DifferenceSummaryDto>,
    pub validation_errors: Vec<ReconciliationValidationErrorDto>,
    pub bre_assessment: BreAssessmentDto,
    pub prima_facie_comparison: Option<PrimaFacieComparisonDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiErrorResponse {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub details: serde_json::Value,
}
