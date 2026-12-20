use tax_domain::{
    adjustment::{AdjustmentGroup, DependencyRevision},
    bre::{BreAssessment, BreInput, evaluate},
    company_rules::FY2025_26_PERIOD,
    scope::{Currency, EngagementScopeInput, GroupStatus, IncomePeriod},
    trial_balance::TrialBalance,
};

pub const TRIAL_BALANCE_DEPENDENCY_KEY: &str = "trial-balance";

/// A domain adjustment group together with the dependency snapshot currently
/// used by the workpaper. The group's accepted dependency may intentionally be
/// older when its review state is stale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAdjustmentGroup {
    pub group: AdjustmentGroup,
    pub dependency: DependencyRevision,
}

/// DTO-compatible engagement state reconstructed entirely from PostgreSQL.
///
/// This mirrors the existing in-memory demo state so the API can switch to this
/// representation without changing the domain or wire contracts.
#[derive(Debug, Clone)]
pub struct DemoEngagement {
    pub scope: EngagementScopeInput,
    pub trial_balance: Option<TrialBalance>,
    pub trial_balance_revision: u64,
    pub groups: Vec<StoredAdjustmentGroup>,
    pub bre_period: IncomePeriod,
    pub bre_group_status: GroupStatus,
    pub bre_assessment: BreAssessment,
}

pub type EngagementWorkspace = DemoEngagement;

impl DemoEngagement {
    #[must_use]
    pub fn new() -> Self {
        let scope = EngagementScopeInput::standalone_private_company(
            FY2025_26_PERIOD.start,
            FY2025_26_PERIOD.end,
            Currency::Aud,
        );
        let bre_assessment =
            evaluate(&default_bre_input(scope)).expect("empty demo BRE input is valid");
        Self {
            scope,
            trial_balance: None,
            trial_balance_revision: 0,
            groups: Vec::new(),
            bre_period: scope.period,
            bre_group_status: scope.group_status,
            bre_assessment,
        }
    }
}

impl Default for DemoEngagement {
    fn default() -> Self {
        Self::new()
    }
}

#[must_use]
pub fn default_bre_input(scope: EngagementScopeInput) -> BreInput {
    BreInput {
        aggregated_turnover: None,
        assessable_income: None,
        bre_passive_income: None,
        corporate_tax_entity_confirmed: None,
        aggregation_complete: None,
        passive_income_classification_complete: None,
        period: scope.period,
        group_status: scope.group_status,
    }
}
