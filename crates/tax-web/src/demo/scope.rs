use super::{DemoRoute, ScopeDetails, auth::pause, icons::Icon};
use dioxus::prelude::*;

#[component]
pub(crate) fn Scope(route: Signal<DemoRoute>, scope: Signal<ScopeDetails>) -> Element {
    let mut draft = use_signal(|| scope());
    let mut active_tab = use_signal(|| "checks");
    let mut notice = use_signal(|| None::<String>);
    let mut confirming = use_signal(|| false);
    let checks = scope_checks(&draft());
    let all_supported = checks.iter().all(|check| check.supported);

    rsx! {
        section { class: "tc-page tc-scope-page tc-enter", aria_labelledby: "scope-title",
            div { class: "tc-page-heading tc-scope-heading",
                p { class: "tc-breadcrumb", "Engagements" }
                h1 { id: "scope-title", "Scope: {scope.read().entity_name}" }
                div { class: "tc-scope-status",
                    div { class: "tc-step-progress", aria_label: "3 of 5 steps ready", span {} }
                    span { "3 of 5 steps ready" }
                    button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), "2 open issues" }
                    span { class: "tc-snapshot", if notice().is_some() { "Snapshot v4, saved just now" } else { "Snapshot v3, saved 2 minutes ago" } }
                }
            }
            div { class: "tc-scope-actions",
                div { class: "tc-text-actions",
                    button { r#type: "button", onclick: move |_| { scope.set(draft()); notice.set(Some("Scope saved".to_owned())); }, "Save" }
                    button { r#type: "button", onclick: move |_| { draft.set(scope()); notice.set(None); }, "Undo" }
                }
                button { class: "tc-button tc-button-primary tc-confirm-scope", r#type: "button", disabled: !all_supported || confirming(),
                    onclick: move |_| {
                        scope.set(draft());
                        confirming.set(true);
                        spawn(async move {
                            pause(650).await;
                            confirming.set(false);
                            route.set(DemoRoute::Overview);
                        });
                    },
                    if confirming() { span { class: "tc-spinner" } span { "Confirming…" } } else { "Confirm scope" }
                }
            }
            if let Some(message) = notice() { div { class: "tc-inline-success", role: "status", Icon { name: "check", size: 16 } "{message}" } }
            div { class: "tc-scope-form",
                ScopeInput { label: "Entity name", value: draft.read().entity_name.clone(), placeholder: "Entity name", on_change: move |value| draft.write().entity_name = value }
                ScopeSelect { label: "Entity type", value: draft.read().entity_type.clone(), options: &["Standalone private company", "Public company", "Part of a consolidated group"], on_change: move |value| draft.write().entity_type = value }
                ScopeSelect { label: "Income year", value: draft.read().income_year.clone(), options: &["2025–26", "2024–25"], on_change: move |value| {
                    let (start, end) = if value == "2024–25" { ("01/07/2024".to_owned(), "30/06/2025".to_owned()) } else { ("01/07/2025".to_owned(), "30/06/2026".to_owned()) };
                    draft.write().income_year = value;
                    draft.write().period_start = start;
                    draft.write().period_end = end;
                } }
                ScopeInput { label: "Currency", value: draft.read().currency.clone(), placeholder: "AUD", on_change: move |value: String| draft.write().currency = value.to_uppercase() }
                ScopeInput { label: "Period start", value: draft.read().period_start.clone(), placeholder: "01/07/2025", on_change: move |value| draft.write().period_start = value }
                ScopeSelect { label: "Source units", value: draft.read().source_units.clone(), options: &["Dollars", "Thousands"], on_change: move |value| draft.write().source_units = value }
                ScopeInput { label: "Period end", value: draft.read().period_end.clone(), placeholder: "30/06/2026", on_change: move |value| draft.write().period_end = value }
                ScopeSelect { label: "GST basis", value: draft.read().gst_basis.clone(), options: &["GST-exclusive", "GST-inclusive"], on_change: move |value| draft.write().gst_basis = value }
            }
            div { class: "tc-tabs", role: "tablist",
                button { class: if active_tab() == "checks" { "active" } else { "" }, r#type: "button", role: "tab", aria_selected: active_tab() == "checks", onclick: move |_| active_tab.set("checks"), "Scope checks" }
                button { class: if active_tab() == "unsupported" { "active" } else { "" }, r#type: "button", role: "tab", aria_selected: active_tab() == "unsupported", onclick: move |_| active_tab.set("unsupported"), "Not supported" }
            }
            if active_tab() == "checks" {
                div { class: "tc-scope-table-wrap", role: "tabpanel",
                    table { class: "tc-scope-table",
                        thead { tr { th { "Check" } th { "Result" } } }
                        tbody {
                            for check in checks {
                                tr { key: "{check.label}",
                                    td { "{check.label}" }
                                    td { span { class: if check.supported { "tc-check-result supported" } else { "tc-check-result unsupported" }, span { class: "tc-status-dot" } "{check.result}" } }
                                }
                            }
                        }
                    }
                }
            } else {
                div { class: "tc-unsupported-panel", role: "tabpanel",
                    div { h2 { "Outside this workpaper" } p { "These items are reported explicitly rather than silently treated as zero or inferred." } }
                    ul {
                        li { "Public companies and consolidated or tax-consolidated groups" }
                        li { "Non-AUD calculations and cross-border tax treatments" }
                        li { "Non-standard income periods and years before 2024–25" }
                        li { "Brought-forward losses, offsets, franking and final tax payable" }
                        li { "ATO lodgement and autonomous tax or audit approval" }
                    }
                }
            }
        }
    }
}

#[component]
fn ScopeInput(label: &'static str, value: String, placeholder: &'static str, on_change: EventHandler<String>) -> Element {
    rsx! {
        label { class: "tc-scope-field",
            span { "{label}" }
            input { r#type: "text", value: "{value}", placeholder: "{placeholder}", oninput: move |event| on_change.call(event.value()) }
        }
    }
}

#[component]
fn ScopeSelect(label: &'static str, value: String, options: &'static [&'static str], on_change: EventHandler<String>) -> Element {
    rsx! {
        label { class: "tc-scope-field",
            span { "{label}" }
            select { value: "{value}", onchange: move |event| on_change.call(event.value()),
                for option in options { option { key: "{option}", value: "{option}", selected: *option == value, "{option}" } }
            }
        }
    }
}

struct ScopeCheck {
    label: &'static str,
    result: &'static str,
    supported: bool,
}

fn scope_checks(scope: &ScopeDetails) -> Vec<ScopeCheck> {
    let standalone = scope.entity_type == "Standalone private company";
    let standard_dates = (scope.income_year == "2025–26" && scope.period_start == "01/07/2025" && scope.period_end == "30/06/2026")
        || (scope.income_year == "2024–25" && scope.period_start == "01/07/2024" && scope.period_end == "30/06/2025");
    let aud = scope.currency == "AUD";
    vec![
        ScopeCheck { label: "Standalone private company", result: if standalone { "Supported" } else { "Not supported" }, supported: standalone },
        ScopeCheck { label: "Standard income year, 1 July to 30 June", result: if standard_dates { "Supported" } else { "Check dates" }, supported: standard_dates },
        ScopeCheck { label: "Australian dollars only", result: if aud { "Supported" } else { "Not supported" }, supported: aud },
        ScopeCheck { label: "Not part of a group or consolidated group", result: if standalone { "Supported" } else { "Not supported" }, supported: standalone },
        ScopeCheck { label: "No foreign currency or cross-border amounts", result: if aud { "Supported" } else { "Review required" }, supported: aud },
    ]
}
