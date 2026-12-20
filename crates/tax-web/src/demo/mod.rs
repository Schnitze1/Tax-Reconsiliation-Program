pub mod adjustments;
pub mod assistant;
pub mod audit;
pub mod auth;
pub mod icons;
pub mod menus;
pub mod overview;
pub mod review;
pub mod scope;
pub mod shell;
pub mod taxable_income;
pub mod trial_balance;

use crate::WorkspaceState;
use adjustments::{Adjustments, default_adjustments};
use audit::AuditTrail;
use auth::{CreateAccount, MfaChallenge, ResetPassword, SignIn, TwoStepSetup};
use dioxus::prelude::*;
use overview::Overview;
use review::Review;
use scope::Scope;
use shell::DemoShell;
use taxable_income::TaxableIncome;
use trial_balance::{TrialBalance, default_accounts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DemoRoute {
    SignIn,
    CreateAccount,
    TwoStepSetup,
    MfaChallenge,
    ResetPassword,
    Scope,
    Overview,
    TrialBalance,
    Adjustments,
    TaxableIncome,
    Review,
    AuditTrail,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DemoUser {
    pub name: String,
    pub email: String,
    pub organisation: String,
}

impl Default for DemoUser {
    fn default() -> Self {
        Self {
            name: String::new(),
            email: String::new(),
            organisation: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScopeDetails {
    pub entity_name: String,
    pub entity_type: String,
    pub income_year: String,
    pub currency: String,
    pub period_start: String,
    pub period_end: String,
    pub source_units: String,
    pub gst_basis: String,
}

impl Default for ScopeDetails {
    fn default() -> Self {
        Self {
            entity_name: "Synthetic Private Co".to_owned(),
            entity_type: "Standalone private company".to_owned(),
            income_year: "2025–26".to_owned(),
            currency: "AUD".to_owned(),
            period_start: "01/07/2025".to_owned(),
            period_end: "30/06/2026".to_owned(),
            source_units: "Dollars".to_owned(),
            gst_basis: "GST-exclusive".to_owned(),
        }
    }
}

#[component]
pub(crate) fn DemoExperience(state: WorkspaceState) -> Element {
    let route = use_signal(|| DemoRoute::SignIn);
    let user = use_signal(DemoUser::default);
    let scope = use_signal(ScopeDetails::default);
    let assistant_open = use_signal(|| false);
    let accounts = use_signal(default_accounts);
    let adjustments = use_signal(default_adjustments);
    let fines_attached = use_signal(|| false);
    let rules_acknowledged = use_signal(|| false);
    let review_approved = use_signal(|| false);
    let custom_notes = use_signal(Vec::<String>::new);

    if matches!(
        route(),
        DemoRoute::SignIn
            | DemoRoute::CreateAccount
            | DemoRoute::TwoStepSetup
            | DemoRoute::MfaChallenge
            | DemoRoute::ResetPassword
    ) {
        return rsx! {
            document::Link { rel: "stylesheet", href: asset!("/assets/demo.css") }
            match route() {
                DemoRoute::SignIn => rsx! { SignIn { route, user } },
                DemoRoute::CreateAccount => rsx! { CreateAccount { route, user } },
                DemoRoute::TwoStepSetup => rsx! { TwoStepSetup { route, user } },
                DemoRoute::MfaChallenge => rsx! { MfaChallenge { route, user } },
                DemoRoute::ResetPassword => rsx! { ResetPassword { route } },
                _ => rsx! {},
            }
        };
    }

    let content = match route() {
        DemoRoute::Scope => rsx! { Scope { route, scope } },
        DemoRoute::Overview => rsx! { Overview { route, scope } },
        DemoRoute::TrialBalance => rsx! { TrialBalance { route, scope, accounts } },
        DemoRoute::Adjustments => rsx! { Adjustments { scope, adjustments, fines_attached } },
        DemoRoute::TaxableIncome => rsx! { TaxableIncome { route, scope, adjustments } },
        DemoRoute::Review => rsx! { Review { route, scope, accounts, adjustments, fines_attached, rules_acknowledged, review_approved, custom_notes } },
        DemoRoute::AuditTrail => rsx! { AuditTrail { route, scope } },
        _ => rsx! {},
    };

    rsx! {
        document::Link { rel: "stylesheet", href: asset!("/assets/demo.css") }
        DemoShell { state, route, user, scope, assistant_open, fines_attached, {content} }
    }
}

