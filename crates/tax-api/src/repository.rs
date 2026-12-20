use std::sync::Arc;

use tokio::sync::RwLock;

pub use tax_persistence::{
    DemoEngagement, StoredAdjustmentGroup, TRIAL_BALANCE_DEPENDENCY_KEY, default_bre_input,
};

pub type SharedDemoEngagement = Arc<RwLock<DemoEngagement>>;

#[must_use]
pub fn demo_state() -> SharedDemoEngagement {
    Arc::new(RwLock::new(DemoEngagement::new()))
}
