//! PostgreSQL persistence and session-scoped authorization for the tax workspace.

mod context;
mod engagement;
mod migrations;
mod workspace;

pub use context::SessionContext;
pub use engagement::{
    DispositionUpdate, EngagementRepository, EngagementRepositoryError,
    PostgresEngagementRepository,
};
pub use migrations::migrate;
pub use workspace::{
    DemoEngagement, EngagementWorkspace, StoredAdjustmentGroup, TRIAL_BALANCE_DEPENDENCY_KEY,
    default_bre_input,
};
