mod api;
mod components;
mod demo;
mod view_models;

use api::{ApiClient, AuthSession, WorkpaperError};
use components::{
    login::Login,
    shell::{Screen, Shell},
};
use dioxus::prelude::*;
use futures_channel::mpsc::UnboundedReceiver;
use futures_util::StreamExt;
use std::{cell::RefCell, rc::Rc};
use tax_contracts::{
    AdjustmentGroupResponse, BreAssessmentRequest, BreAssessmentResponse,
    CreateAdjustmentGroupRequest, DemoEngagementResponse, ImportTrialBalanceRequest,
    ImportTrialBalanceResponse, ReconciliationResponse, UpdateDispositionsRequest,
    UpdateDispositionsResponse,
};
use view_models::{
    BusyTracker, SnapshotGeneration, WorkspaceFeedback, mutation_feedback, review_state_label,
};

pub(crate) const EXAMPLE_TRIAL_BALANCE_CSV: &str =
    include_str!("../../../fixtures/trial-balance-2025-26.csv");
pub(crate) const VERA_VALENTA_TRIAL_BALANCE_CSV: &str =
    include_str!("../../../fixtures/vera-valenta-fy2025-presentation.csv");

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct WorkspaceState {
    pub engagement: Signal<Option<DemoEngagementResponse>>,
    pub reconciliation: Signal<Option<ReconciliationResponse>>,
    pub error: Signal<Option<WorkpaperError>>,
    pub feedback: Signal<Option<WorkspaceFeedback>>,
    pub auth: Signal<Option<AuthSession>>,
    pub busy: Signal<bool>,
    pub stale: Signal<bool>,
}

pub(crate) enum Mutation {
    ResetDemo,
    ImportTrialBalance(ImportTrialBalanceRequest),
    UpdateDispositions(UpdateDispositionsRequest),
    CreateAdjustmentGroup(CreateAdjustmentGroupRequest),
    AssessBre(BreAssessmentRequest),
}

enum WorkspaceAction {
    Refresh,
    Mutate(Mutation),
}

pub(crate) fn tech_demo_mode() -> bool {
    option_env!("TAX_DEMO_MODE") == Some("true")
}

#[derive(Clone, Copy)]
pub(crate) struct WorkspaceCoordinator {
    coroutine: Coroutine<WorkspaceAction>,
}

impl WorkspaceCoordinator {
    pub fn refresh(&self) {
        self.coroutine.send(WorkspaceAction::Refresh);
    }

    pub fn mutate(&self, mutation: Mutation) {
        self.coroutine.send(WorkspaceAction::Mutate(mutation));
    }
}

#[derive(Clone)]
struct WorkspaceDriver {
    state: WorkspaceState,
    tracker: BusyTracker,
    generation: Rc<RefCell<SnapshotGeneration>>,
}

enum MutationSuccess {
    Demo(Box<DemoEngagementResponse>),
    Import(ImportTrialBalanceResponse),
    Dispositions(UpdateDispositionsResponse),
    Group(AdjustmentGroupResponse),
    Bre(BreAssessmentResponse),
}

impl MutationSuccess {
    fn summary(&self) -> String {
        match self {
            Self::Demo(response) => format!(
                "Vera & Valenta sample workpaper loaded: {} accounts, {} adjustment groups, BRE {}.",
                response
                    .trial_balance
                    .as_ref()
                    .map_or(0, |trial_balance| trial_balance.accounts.len()),
                response.adjustment_groups.len(),
                view_models::bre_status_label(response.bre_assessment.status)
            ),
            Self::Import(response) => format!(
                "Imported revision {}: {} accounts, {} unresolved, GST-exclusive source basis.",
                response.trial_balance_revision,
                response.trial_balance.accounts.len(),
                response
                    .trial_balance
                    .completeness
                    .unresolved_account_codes
                    .len()
            ),
            Self::Dispositions(response) => format!(
                "Disposition batch accepted: {} included, {} excluded; revision {} is complete.",
                response.trial_balance.completeness.included_count,
                response.trial_balance.completeness.excluded_count,
                response.trial_balance_revision
            ),
            Self::Group(response) => format!(
                "Created adjustment group '{}' with {} component leg(s). Review state: {}.",
                response.group.key,
                response.group.components.len(),
                review_state_label(response.group.review_state)
            ),
            Self::Bre(response) => format!(
                "Assessment updated: {}. Rule version {}.",
                view_models::bre_status_label(response.assessment.status),
                response.assessment.rule_version
            ),
        }
    }
}

impl WorkspaceDriver {
    async fn run(mut self, mut receiver: UnboundedReceiver<WorkspaceAction>) {
        while let Some(action) = receiver.next().await {
            let _busy = self.tracker.begin();
            self.state.error.set(None);
            self.state.feedback.set(None);
            match action {
                WorkspaceAction::Refresh => {
                    self.refresh().await;
                }
                WorkspaceAction::Mutate(mutation) => match self.perform_mutation(mutation).await {
                    Ok(success) => {
                        let summary = success.summary();
                        let published = self.refresh().await;
                        self.state
                            .feedback
                            .set(Some(mutation_feedback(&summary, published)));
                    }
                    Err(error) => {
                        if error.status == Some(401) {
                            self.state.auth.set(None);
                        }
                        self.state.error.set(Some(error));
                    }
                },
            }
        }
    }

    async fn perform_mutation(
        &self,
        mutation: Mutation,
    ) -> Result<MutationSuccess, WorkpaperError> {
        let client = ApiClient::new().with_optional_auth(self.state.auth.read().as_ref());
        match mutation {
            Mutation::ResetDemo => client
                .reset_vera_valenta_demo()
                .await
                .map(|response| MutationSuccess::Demo(Box::new(response))),
            Mutation::ImportTrialBalance(request) => client
                .import_trial_balance(request)
                .await
                .map(MutationSuccess::Import),
            Mutation::UpdateDispositions(request) => client
                .update_dispositions(request)
                .await
                .map(MutationSuccess::Dispositions),
            Mutation::CreateAdjustmentGroup(request) => client
                .create_adjustment_group(request)
                .await
                .map(MutationSuccess::Group),
            Mutation::AssessBre(request) => {
                client.assess_bre(request).await.map(MutationSuccess::Bre)
            }
        }
    }

    async fn refresh(&mut self) -> bool {
        let generation = self.generation.borrow_mut().begin_refresh();
        let auth = self.state.auth.read().clone();
        match ApiClient::new()
            .with_optional_auth(auth.as_ref())
            .workspace()
            .await
        {
            Ok(snapshot) => {
                let published = self.generation.borrow_mut().publish(generation);
                if published {
                    self.state.engagement.set(Some(snapshot.engagement));
                    self.state.reconciliation.set(snapshot.reconciliation);
                    self.state.stale.set(false);
                }
                published
            }
            Err(error) => {
                if error.status == Some(401) {
                    self.state.auth.set(None);
                }
                let failed_latest = {
                    let mut generation_state = self.generation.borrow_mut();
                    generation_state.fail_refresh(generation);
                    generation_state.is_stale()
                };
                if failed_latest {
                    self.state.stale.set(true);
                    self.state.error.set(Some(error));
                }
                false
            }
        }
    }
}

fn use_workspace_coordinator(state: WorkspaceState) -> WorkspaceCoordinator {
    let tracker = use_hook(|| {
        let busy = Rc::new(RefCell::new(state.busy));
        BusyTracker::new(move |count| busy.borrow_mut().set(count > 0))
    });
    let generation = use_hook(|| Rc::new(RefCell::new(SnapshotGeneration::default())));
    let driver = WorkspaceDriver {
        state,
        tracker: tracker.clone(),
        generation: generation.clone(),
    };
    let coroutine = use_coroutine(move |receiver: UnboundedReceiver<WorkspaceAction>| {
        let driver = driver.clone();
        async move { driver.run(receiver).await }
    });
    let coordinator = WorkspaceCoordinator { coroutine };
    use_hook(|| {
        if tech_demo_mode() {
            coordinator.mutate(Mutation::ResetDemo);
        } else {
            coordinator.refresh();
        }
    });
    coordinator
}

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    let state = WorkspaceState {
        engagement: use_signal(|| None),
        reconciliation: use_signal(|| None),
        error: use_signal(|| None),
        feedback: use_signal(|| None),
        auth: use_signal(|| None),
        busy: use_signal(|| true),
        stale: use_signal(|| false),
    };
    let screen = use_signal(|| Screen::Overview);
    let coordinator = use_workspace_coordinator(state);
    use_context_provider(|| coordinator);

    rsx! {
        document::Link { rel: "stylesheet", href: asset!("/assets/workpaper.css") }
        if tech_demo_mode() {
            demo::DemoExperience { state }
        } else if state.auth.read().is_some() {
            Shell { state, screen }
        } else {
            Login { auth: state.auth }
        }
    }
}
