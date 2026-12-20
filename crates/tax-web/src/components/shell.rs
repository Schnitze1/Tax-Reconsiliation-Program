use crate::{
    Mutation, WorkspaceCoordinator, WorkspaceState,
    api::{ApiClient, ErrorKind, WorkpaperError},
    components::{
        adjustments::Adjustments, bre::Bre, reconciliation::Reconciliation, review::Review,
        trial_balance::TrialBalance,
    },
    tech_demo_mode,
    view_models::{
        FeedbackKind, bre_status_icon, bre_status_label, default_engagement_period,
        development_warning_for_period, draft_rules_label, format_normalised_amount,
        income_year_label, overview_text, stale_snapshot_message,
    },
};
use dioxus::prelude::*;
use tax_contracts::BreStatusDto;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Overview,
    TrialBalance,
    Adjustments,
    Bre,
    Reconciliation,
    Review,
}

#[component]
pub(crate) fn Shell(state: WorkspaceState, screen: Signal<Screen>) -> Element {
    let navigation = [
        (Screen::Overview, "Overview", "overview"),
        (Screen::TrialBalance, "Trial balance", "ledger"),
        (Screen::Adjustments, "Adjustments", "adjustments"),
        (Screen::Bre, "BRE assessment", "percentage"),
        (Screen::Reconciliation, "Reconciliation", "reconciliation"),
        (Screen::Review, "Review", "review"),
    ];
    let engagement = state.engagement.read().clone();
    let applicable_period = engagement
        .as_ref()
        .map_or_else(default_engagement_period, |engagement| {
            engagement.scope.period.clone()
        });
    let period = income_year_label(&applicable_period);
    let draft_rules = draft_rules_label(&applicable_period);
    let warning = if tech_demo_mode() {
        format!(
            "Sample workpaper · {} · Tax Rule Owner approval required",
            draft_rules.to_lowercase()
        )
    } else {
        development_warning_for_period(&applicable_period)
    };
    let currency = engagement.as_ref().map_or_else(
        || "AUD".to_owned(),
        |engagement| engagement.scope.currency.clone(),
    );
    let entity = if tech_demo_mode() {
        "Vera & Valenta Pty Ltd"
    } else {
        "Private company"
    };

    rsx! {
        a { class: "skip-link", href: "#main-content", "Skip to workpaper content" }
        div { class: "app-frame",
            header { class: "topbar",
                div { class: "brand-block",
                    span { class: "brand-mark", aria_hidden: "true",
                        svg { view_box: "0 0 32 32", fill: "none",
                            path { d: "M7 8h18M7 16h12M7 24h18", stroke: "currentColor", stroke_width: "2.4", stroke_linecap: "round" }
                            path { d: "M23 13v6", stroke: "currentColor", stroke_width: "2.4", stroke_linecap: "round" }
                        }
                    }
                    div {
                        p { class: "brand-name", "TaxCut" }
                        p { class: "brand-product", "Tax reconciliation" }
                    }
                }
                div { class: "topbar-context",
                    span { class: "topbar-label", "Active workpaper" }
                    strong { "{entity}" }
                    span { class: "topbar-period", "{period}" }
                }
                div { class: "topbar-actions",
                    span { class: "topbar-meta", "{currency}" }
                    span { class: "topbar-meta optional", "GST exclusive" }
                    if let Some(session) = state.auth.read().as_ref() {
                        span { class: "session-badge", title: "User {session.user_id} · session {session.session_id}", "Signed in" }
                    }
                    if !tech_demo_mode() {
                        button {
                            class: "button topbar-button logout-button",
                            r#type: "button",
                            aria_label: "Sign out of the workpaper",
                            onclick: move |_| {
                                spawn(async move {
                                    let auth = state.auth.read().clone();
                                    let result = ApiClient::new()
                                        .with_optional_auth(auth.as_ref())
                                        .logout()
                                        .await;
                                    match result {
                                        Ok(()) | Err(WorkpaperError { status: Some(401), .. }) => {
                                            state.auth.set(None);
                                            state.engagement.set(None);
                                            state.reconciliation.set(None);
                                            state.error.set(None);
                                            state.feedback.set(None);
                                            state.stale.set(false);
                                        }
                                        Err(error) => state.error.set(Some(error)),
                                    }
                                });
                            },
                            "Sign out"
                        }
                    }
                }
            }
            div { class: "app-body",
                aside { class: "sidebar", aria_label: "Workpaper navigation",
                    p { class: "nav-section-label", "Workpaper" }
                    nav { class: "primary-nav", aria_label: "Workpaper sections",
                        for (item, label, icon) in navigation {
                            button {
                                key: "{label}",
                                r#type: "button",
                                class: if screen() == item { "nav-link active" } else { "nav-link" },
                                aria_current: if screen() == item { "page" } else { "false" },
                                onclick: move |_| screen.set(item),
                                Icon { name: icon }
                                span { "{label}" }
                            }
                        }
                    }
                    div { class: "sidebar-meta",
                        span { class: "draft-indicator", aria_hidden: "true" }
                        div {
                            strong { "Draft workpaper" }
                            p { "{draft_rules}" }
                        }
                    }
                }
                div { class: "workspace",
                    div { class: "development-banner", role: "note",
                        Icon { name: "info" }
                        span { "{warning}" }
                    }
                    if (state.stale)() {
                        div { class: "global-message stale-banner", role: "alert",
                            strong { "{stale_snapshot_message(state.engagement.read().is_some())}" }
                        }
                    }
                    if let Some(error) = state.error.read().clone() {
                        div { class: "global-message", ErrorPanel { error } }
                    }
                    if let Some(feedback) = state.feedback.read().clone() {
                        div { class: if feedback.kind == FeedbackKind::Success { "global-message success-note" } else { "global-message warning-note" }, role: if feedback.kind == FeedbackKind::Success { "status" } else { "alert" },
                            strong { if feedback.kind == FeedbackKind::Success { "Workpaper updated" } else { "Refresh required" } }
                            p { "{feedback.message}" }
                        }
                    }
                    main { id: "main-content", class: "main-content", tabindex: "-1",
                        match screen() {
                            Screen::Overview => rsx! { Overview { state, screen } },
                            Screen::TrialBalance => rsx! { TrialBalance { state } },
                            Screen::Adjustments => rsx! { Adjustments { state } },
                            Screen::Bre => rsx! { Bre { state } },
                            Screen::Reconciliation => rsx! { Reconciliation { state } },
                            Screen::Review => rsx! { Review { state } },
                        }
                    }
                    footer { class: "workpaper-footer",
                        "Draft working paper · Tax Rule Owner approval required · Not an ATO lodgement"
                    }
                }
            }
        }
    }
}

#[component]
fn Icon(name: &'static str) -> Element {
    rsx! {
        svg {
            class: "icon",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.7",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            match name {
                "overview" => rsx! {
                    rect { x: "3", y: "3", width: "7", height: "7", rx: "1" }
                    rect { x: "14", y: "3", width: "7", height: "7", rx: "1" }
                    rect { x: "3", y: "14", width: "7", height: "7", rx: "1" }
                    rect { x: "14", y: "14", width: "7", height: "7", rx: "1" }
                },
                "ledger" => rsx! {
                    path { d: "M5 3h13a1 1 0 0 1 1 1v16H6a3 3 0 0 1-3-3V4a1 1 0 0 1 1-1h1" }
                    path { d: "M3 17a3 3 0 0 1 3-3h13M8 7h7M8 11h5" }
                },
                "adjustments" => rsx! {
                    path { d: "M4 7h9M17 7h3M4 17h3M11 17h9" }
                    circle { cx: "15", cy: "7", r: "2" }
                    circle { cx: "9", cy: "17", r: "2" }
                },
                "percentage" => rsx! {
                    path { d: "m6 18 12-12" }
                    circle { cx: "7", cy: "7", r: "2.5" }
                    circle { cx: "17", cy: "17", r: "2.5" }
                },
                "reconciliation" => rsx! {
                    path { d: "M4 7h14M14 3l4 4-4 4M20 17H6M10 13l-4 4 4 4" }
                },
                "review" => rsx! {
                    circle { cx: "12", cy: "12", r: "9" }
                    path { d: "m8 12 2.5 2.5L16 9" }
                },
                _ => rsx! {
                    circle { cx: "12", cy: "12", r: "9" }
                    path { d: "M12 11v5M12 8h.01" }
                },
            }
        }
    }
}

#[component]
fn Overview(state: WorkspaceState, screen: Signal<Screen>) -> Element {
    let coordinator = use_context::<WorkspaceCoordinator>();
    let engagement = state.engagement.read().clone();
    let applicable_period = engagement
        .as_ref()
        .map_or_else(default_engagement_period, |engagement| {
            engagement.scope.period.clone()
        });
    let overview = if tech_demo_mode() {
        "Review the Vera & Valenta FY2024–25 sample workpaper from source ledger to final reconciliation."
            .to_owned()
    } else {
        overview_text(&applicable_period)
    };
    let reconciliation = state.reconciliation.read().clone();
    let import_complete = engagement
        .as_ref()
        .is_some_and(|value| value.trial_balance.is_some());
    let dispositions_complete = engagement.as_ref().is_some_and(|value| {
        value
            .trial_balance
            .as_ref()
            .is_some_and(|trial_balance| trial_balance.completeness.is_complete)
    });
    let management_review_complete = reconciliation
        .as_ref()
        .is_some_and(|value| value.validation_errors.is_empty());
    let bre_complete = engagement.as_ref().is_some_and(|value| {
        matches!(
            value.bre_assessment.status,
            BreStatusDto::Eligible | BreStatusDto::Ineligible
        )
    });
    let completed = [
        import_complete,
        dispositions_complete,
        management_review_complete,
        bre_complete,
    ]
    .into_iter()
    .filter(|complete| *complete)
    .count();
    let mut blockers = Vec::new();

    if engagement.is_some() && !bre_complete {
        blockers.push(
            "Complete the BRE statutory evidence; no corporate-rate comparison is available yet."
                .to_owned(),
        );
    }

    if let Some(reconciliation) = reconciliation.as_ref() {
        for error in &reconciliation.validation_errors {
            let group = error
                .group_key
                .as_ref()
                .map(|key| format!(" ({key})"))
                .unwrap_or_default();
            blockers.push(format!(
                "{}{}: {}",
                error.code,
                group,
                error.reasons.join(" ")
            ));
        }
    }

    rsx! {
        section { class: "screen", aria_labelledby: "overview-title",
            div { class: "screen-heading",
                div {
                    p { class: "eyebrow", "Workpaper control" }
                    h2 { id: "overview-title", "Overview" }
                    p { "{overview}" }
                }
                div { class: "button-row",
                    if tech_demo_mode() {
                        button {
                            r#type: "button",
                            class: "button primary",
                            disabled: (state.busy)(),
                            onclick: move |_| coordinator.mutate(Mutation::ResetDemo),
                            if (state.busy)() { "Resetting…" } else { "Reset sample workpaper" }
                        }
                    }
                    button {
                        r#type: "button",
                        class: "button secondary",
                        disabled: (state.busy)(),
                        onclick: move |_| coordinator.refresh(),
                        if (state.busy)() { "Refreshing…" } else { "Refresh workpaper" }
                    }
                }
            }
            if (state.busy)() && engagement.is_none() {
                div { class: "empty-state loading-state", role: "status",
                    div { class: "loading-copy",
                        h3 { "Loading workpaper" }
                        p { "The latest saved values will appear when the API responds." }
                    }
                    div { class: "skeleton-lines", aria_hidden: "true",
                        span {}
                        span {}
                        span {}
                    }
                }
            } else if engagement.as_ref().is_some_and(|value| value.trial_balance.is_none()) {
                div { class: "empty-state getting-started",
                    p { class: "step-kicker", "GETTING STARTED · STEP 1 OF 4" }
                    h3 { "Import a trial balance to begin" }
                    p { "There is no imported source data yet. This prerequisite is an empty workpaper, not a server failure. Use Trial balance to paste CSV or insert the labelled example fixture." }
                }
            }
            if tech_demo_mode() {
                section { class: "panel demo-guide", aria_labelledby: "demo-guide-title",
                    div { class: "panel-heading",
                        div {
                            p { class: "eyebrow", "Vera & Valenta Pty Ltd · Sample workpaper" }
                            h3 { id: "demo-guide-title", "Preparation workflow" }
                            p { class: "subtle", "Work through the source-to-review sequence for this internally consistent FY2025 case. Original source documents remain unchanged." }
                        }
                        span { class: "status-badge success", "Sample data ready" }
                    }
                    ol { class: "demo-steps",
                        li {
                            button { r#type: "button", class: "demo-step", onclick: move |_| screen.set(Screen::TrialBalance),
                                span { class: "demo-step-number", "1" }
                                strong { "Source and mapping" }
                                span { "48 case accounts, exact values, note references and completed dispositions" }
                            }
                        }
                        li {
                            button { r#type: "button", class: "demo-step", onclick: move |_| screen.set(Screen::Adjustments),
                                span { class: "demo-step-number", "2" }
                                strong { "Adjustments" }
                                span { "Depreciation and permanent items with evidence and signed effects" }
                            }
                        }
                        li {
                            button { r#type: "button", class: "demo-step", onclick: move |_| screen.set(Screen::Bre),
                                span { class: "demo-step-number", "3" }
                                strong { "BRE assessment" }
                                span { "FY2024–25 draft rules and an eligible assessment" }
                            }
                        }
                        li {
                            button { r#type: "button", class: "demo-step", onclick: move |_| screen.set(Screen::Reconciliation),
                                span { class: "demo-step-number", "4" }
                                strong { "Bridge and export" }
                                span { "Exact reconciliation, prima-facie comparison and working-paper CSV" }
                            }
                        }
                        li {
                            button { r#type: "button", class: "demo-step", onclick: move |_| screen.set(Screen::Review),
                                span { class: "demo-step-number", "5" }
                                strong { "Review" }
                                span { "Read-only provenance, dependencies and management-acceptance state" }
                            }
                        }
                    }
                }
            }
            div { class: "summary-grid",
                article { class: "summary-card progress-card",
                    p { class: "card-label", "Workpaper progress" }
                    p { class: "progress-value", "{completed} / 4" }
                    p { "Import · dispositions · management review · BRE evidence" }
                    progress { max: "4", value: "{completed}", aria_label: "Workpaper steps completed" }
                }
                MetricCard {
                    label: "Accounting profit",
                    value: reconciliation.as_ref().map_or_else(|| "Not available".to_owned(), |value| format_normalised_amount(&value.accounting_profit, "AUD")),
                }
                MetricCard {
                    label: "Add-backs",
                    value: reconciliation.as_ref().map_or_else(|| "Not available".to_owned(), |value| format_normalised_amount(&value.add_backs, "AUD")),
                }
                MetricCard {
                    label: "Deductions",
                    value: reconciliation.as_ref().map_or_else(|| "Not available".to_owned(), |value| format_normalised_amount(&value.deductions, "AUD")),
                }
                MetricCard {
                    label: "Taxable income before losses",
                    value: reconciliation.as_ref().map_or_else(|| "Not available".to_owned(), |value| format_normalised_amount(&value.taxable_income_before_losses, "AUD")),
                    emphasis: true,
                }
            }
            div { class: "two-column",
                section { class: "panel",
                    div { class: "panel-heading",
                        h3 { "Preparation checklist" }
                        span { class: "subtle", "Source first" }
                    }
                    ol { class: "checklist",
                        ChecklistItem { number: "1", title: "Import trial balance", detail: "Preserve source amounts, units and comparatives.", done: import_complete }
                        ChecklistItem { number: "2", title: "Resolve every account", detail: "Include with a canonical code or exclude with a reason.", done: dispositions_complete }
                        ChecklistItem { number: "3", title: "Complete management review", detail: "Auditor proposals remain unreviewed until client management accepts them.", done: management_review_complete }
                        ChecklistItem { number: "4", title: "Assess BRE evidence", detail: "Insufficient or unsupported evidence produces no numeric rate result.", done: bre_complete }
                    }
                }
                section { class: "panel", aria_labelledby: "blockers-title",
                    div { class: "panel-heading",
                        h3 { id: "blockers-title", if tech_demo_mode() { "Case evidence" } else { "Blockers and evidence" } }
                        if let Some(engagement) = engagement.as_ref() {
                            span { class: "status-badge neutral",
                                span { aria_hidden: "true", "{bre_status_icon(engagement.bre_assessment.status)}" }
                                " {bre_status_label(engagement.bre_assessment.status)}"
                            }
                        }
                    }
                    if tech_demo_mode() {
                        ul { class: "evidence-list",
                            li { "48 current-year source accounts; comparatives are intentionally blank in this sample workpaper." }
                            li { "Depreciation: 46,667 AUD accounting and 41,730 AUD tax, linked to footnote 2." }
                            li { "Permanent items: 12,551 AUD fines, 1,000 AUD entertainment and 1,735 AUD traffic-related legal costs." }
                            li { "BRE inputs: 951,071 AUD turnover, 558,617 AUD assessable income and 19,657 AUD passive interest." }
                            li { "Disposal, leave and prepayment treatments are outside this sample workpaper." }
                        }
                    } else if blockers.is_empty() {
                        if reconciliation.is_some() {
                            div { class: "success-note",
                                strong { "✓ No reconciliation blockers" }
                                p { "The available bridge and decisive BRE assessment can be reviewed. Losses and offsets remain outside this slice." }
                            }
                        } else {
                            p { class: "subtle", "Blockers will appear after the trial-balance prerequisite is satisfied." }
                        }
                    } else {
                        ul { class: "blocker-list",
                            for blocker in blockers {
                                li { key: "{blocker}", span { aria_hidden: "true", "• " }, "{blocker}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn MetricCard(label: &'static str, value: String, #[props(default)] emphasis: bool) -> Element {
    rsx! {
        article { class: if emphasis { "summary-card emphasis" } else { "summary-card" },
            p { class: "card-label", "{label}" }
            p { class: "metric numeric", "{value}" }
        }
    }
}

#[component]
fn ChecklistItem(
    number: &'static str,
    title: &'static str,
    detail: &'static str,
    done: bool,
) -> Element {
    rsx! {
        li { class: if done { "checklist-item done" } else { "checklist-item" },
            span { class: "check-number", aria_hidden: "true", if done { "✓" } else { "{number}" } }
            div {
                strong { "{title}" }
                p { "{detail}" }
            }
            span { class: "check-state", if done { "Complete" } else { "Pending" } }
        }
    }
}

#[component]
pub(crate) fn ErrorPanel(error: WorkpaperError) -> Element {
    let heading = match error.kind {
        ErrorKind::ClientValidation => "Check the highlighted form field",
        ErrorKind::ApiResponse => "API response error",
        ErrorKind::Transport => "Local API transport error",
    };
    rsx! {
        div { class: "error-panel", role: "alert",
            div { class: "error-heading",
                span { aria_hidden: "true", "⚠" }
                strong { "{heading}" }
                if let Some(status) = error.status {
                    span { class: "error-status", "HTTP {status}" }
                }
            }
            p { class: "error-code", "{error.code}" }
            p { "{error.message}" }
            if error.code == "mfa_step_up_required" {
                a { class: "button primary", href: ApiClient::new().step_up_url(), "Reauthenticate with MFA" }
            }
            if let Some(details) = error.details {
                if !details.is_null() {
                    details { class: "error-details",
                        summary { "Error details" }
                        pre { "{details}" }
                    }
                }
            }
        }
    }
}

#[component]
pub(crate) fn ClientErrorPanel(id: String, error: WorkpaperError) -> Element {
    rsx! {
        div { id, ErrorPanel { error } }
    }
}

#[must_use]
pub(crate) fn aria_invalid(error: &Option<WorkpaperError>, field_id: &str) -> &'static str {
    if error
        .as_ref()
        .is_some_and(|error| error.is_for_field(field_id))
    {
        "true"
    } else {
        "false"
    }
}

#[must_use]
pub(crate) fn aria_describedby(
    error: &Option<WorkpaperError>,
    field_id: &str,
    help_id: &str,
    error_id: &str,
) -> String {
    if error
        .as_ref()
        .is_some_and(|error| error.is_for_field(field_id))
    {
        format!("{help_id} {error_id}")
    } else {
        help_id.to_owned()
    }
}

pub(crate) fn show_client_error(mut target: Signal<Option<WorkpaperError>>, error: WorkpaperError) {
    #[cfg(target_arch = "wasm32")]
    if let Some(field_id) = error.field_id.as_deref() {
        focus_field(field_id);
    }
    target.set(Some(error));
}

#[cfg(target_arch = "wasm32")]
fn focus_field(field_id: &str) {
    use wasm_bindgen::JsCast;

    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(element) = document.get_element_by_id(field_id) else {
        return;
    };
    if let Ok(element) = element.dyn_into::<web_sys::HtmlElement>() {
        let _ = element.focus();
    }
}
