use super::{DemoRoute, ScopeDetails};
use dioxus::prelude::*;

#[component]
pub(crate) fn Overview(route: Signal<DemoRoute>, scope: Signal<ScopeDetails>) -> Element {
    let mut new_engagement_open = use_signal(|| false);
    let mut customise_open = use_signal(|| false);
    let mut show_issues = use_signal(|| true);
    let mut show_chart = use_signal(|| true);
    let mut show_tasks = use_signal(|| true);
    let mut new_name = use_signal(String::new);
    let mut new_year = use_signal(|| "2025–26".to_owned());

    rsx! {
        section { class: "tc-page tc-overview-page tc-enter", aria_labelledby: "overview-title",
            div { class: "tc-overview-heading",
                h1 { id: "overview-title", "Overview" }
                div { class: "tc-overview-actions",
                    button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| new_engagement_open.set(true), "New engagement" }
                    button { class: "tc-text-button", r#type: "button", onclick: move |_| route.set(DemoRoute::TrialBalance), "Import CSV" }
                    button { class: "tc-text-button tc-customise", r#type: "button", onclick: move |_| customise_open.set(true), "Customise" }
                }
            }
            div { class: "tc-metric-grid",
                button { class: "tc-metric-card", r#type: "button", onclick: move |_| route.set(DemoRoute::Scope), span { "Open engagements" } strong { "2" } }
                button { class: "tc-metric-card", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), span { "Open issues" } strong { "3" } }
                button { class: "tc-metric-card", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), span { "Waiting for management" } strong { "1" } }
                button { class: "tc-metric-card primary", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), span { "Ready to export" } strong { "0" } }
            }
            div { class: "tc-overview-charts",
                if show_issues() {
                    section { class: "tc-overview-card tc-issues-card",
                        h2 { "Open issues by step" }
                        IssueBar { label: "Trial balance", count: 2, width: 80, route, target: DemoRoute::TrialBalance }
                        IssueBar { label: "Adjustments", count: 1, width: 40, route, target: DemoRoute::Adjustments }
                        IssueBar { label: "Review and export", count: 0, width: 0, route, target: DemoRoute::Review }
                    }
                }
                if show_chart() {
                    section { class: "tc-overview-card tc-waterfall-card",
                        h2 { "{scope.read().entity_name}: profit to taxable income" }
                        div { class: "tc-waterfall",
                            WaterfallItem { label: "Profit", value: "485,000", kind: "profit", height: 170, target: DemoRoute::TrialBalance, route }
                            WaterfallItem { label: "Add-backs", value: "+45,000", kind: "add", height: 14, target: DemoRoute::Adjustments, route }
                            WaterfallItem { label: "Deductions", value: "−10,000", kind: "deduct", height: 5, target: DemoRoute::Adjustments, route }
                            WaterfallItem { label: "Taxable income", value: "520,000", kind: "total", height: 182, target: DemoRoute::TaxableIncome, route }
                        }
                    }
                }
            }
            div { class: if show_tasks() { "tc-engagement-layout" } else { "tc-engagement-layout full" },
                section { class: "tc-engagements",
                    h2 { "Engagements" }
                    div { class: "tc-table-scroll",
                        table { class: "tc-engagement-table",
                            thead { tr { th { "Entity" } th { "Income year" } th { "Stage" } th { "Issues" } th { "Taxable income" } th { "Updated" } } }
                            tbody {
                                EngagementRow { entity: "Synthetic Private Co", year: "2025–26", stage: "Adjustments", issues: "2", taxable: "520,000.00", updated: "2 minutes ago", selected: true, route, scope }
                                EngagementRow { entity: "Example Trading Pty Ltd", year: "2024–25", stage: "Trial balance", issues: "1", taxable: "Not calculated", updated: "Yesterday", selected: false, route, scope }
                            }
                        }
                    }
                }
                if show_tasks() {
                    aside { class: "tc-overview-card tc-tasks-card",
                        section { class: "tc-task-section",
                            h2 { "My tasks" }
                            TaskLink { title: "Map account 6900", detail: "Trial balance, due today", target: DemoRoute::TrialBalance, route }
                            TaskLink { title: "Review fines and penalties", detail: "Adjustments", target: DemoRoute::Adjustments, route }
                            TaskLink { title: "Confirm sign-in before export", detail: "Review and export", target: DemoRoute::Review, route }
                        }
                        section { class: "tc-activity-section",
                            h2 { "Recent activity" }
                            button { r#type: "button", onclick: move |_| route.set(DemoRoute::AuditTrail), strong { "Amount changed on fines and penalties" } span { "10:02, Preparer" } }
                            button { r#type: "button", onclick: move |_| route.set(DemoRoute::AuditTrail), strong { "CSV imported, 4 accounts" } span { "09:30, Preparer" } }
                        }
                    }
                }
            }
        }
        if new_engagement_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| new_engagement_open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "new-engagement-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close", onclick: move |_| new_engagement_open.set(false), "×" }
                    p { class: "tc-eyebrow", "NEW WORKPAPER" }
                    h2 { id: "new-engagement-title", "Create an engagement" }
                    form { class: "tc-form",
                        onsubmit: move |event| {
                            event.prevent_default();
                            if new_name().trim().is_empty() { return; }
                            let year = new_year();
                            let (start, end) = if year == "2024–25" { ("01/07/2024", "30/06/2025") } else { ("01/07/2025", "30/06/2026") };
                            scope.set(ScopeDetails { entity_name: new_name().trim().to_owned(), income_year: year, period_start: start.to_owned(), period_end: end.to_owned(), ..ScopeDetails::default() });
                            new_engagement_open.set(false);
                            route.set(DemoRoute::Scope);
                        },
                        label { class: "tc-field", span { "Entity name" } input { autofocus: true, r#type: "text", placeholder: "Company Pty Ltd", value: "{new_name}", oninput: move |event| new_name.set(event.value()) } }
                        label { class: "tc-field", span { "Income year" } select { value: "{new_year}", onchange: move |event| new_year.set(event.value()), option { value: "2025–26", "2025–26" } option { value: "2024–25", "2024–25" } } }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| new_engagement_open.set(false), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "submit", disabled: new_name().trim().is_empty(), "Create engagement" } }
                    }
                }
            }
        }
        if customise_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| customise_open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "customise-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close", onclick: move |_| customise_open.set(false), "×" }
                    p { class: "tc-eyebrow", "OVERVIEW LAYOUT" }
                    h2 { id: "customise-title", "Customise your view" }
                    p { class: "tc-muted", "Choose the panels you want to see. Your changes apply immediately." }
                    label { class: "tc-check-label", input { r#type: "checkbox", checked: show_issues(), onchange: move |event| show_issues.set(event.checked()) } span { "Open issues by step" } }
                    label { class: "tc-check-label", input { r#type: "checkbox", checked: show_chart(), onchange: move |event| show_chart.set(event.checked()) } span { "Profit to taxable income chart" } }
                    label { class: "tc-check-label", input { r#type: "checkbox", checked: show_tasks(), onchange: move |event| show_tasks.set(event.checked()) } span { "My tasks and recent activity" } }
                    button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| customise_open.set(false), "Done" }
                }
            }
        }
    }
}

#[component]
fn IssueBar(label: &'static str, count: u32, width: u32, route: Signal<DemoRoute>, target: DemoRoute) -> Element {
    rsx! {
        button { class: "tc-issue-row", r#type: "button", onclick: move |_| route.set(target),
            span { "{label}" }
            span { class: "tc-issue-track", span { class: "tc-issue-fill", style: "width: {width}%" } }
            strong { "{count}" }
        }
    }
}

#[component]
fn WaterfallItem(label: &'static str, value: &'static str, kind: &'static str, height: u32, target: DemoRoute, route: Signal<DemoRoute>) -> Element {
    rsx! {
        button { class: "tc-waterfall-item", r#type: "button", onclick: move |_| route.set(target),
            strong { "{value}" }
            span { class: "tc-waterfall-bar {kind}", style: "height: {height}px" }
            span { class: "tc-waterfall-label", "{label}" }
        }
    }
}

#[component]
fn EngagementRow(entity: &'static str, year: &'static str, stage: &'static str, issues: &'static str, taxable: &'static str, updated: &'static str, selected: bool, route: Signal<DemoRoute>, scope: Signal<ScopeDetails>) -> Element {
    rsx! {
        tr { class: if selected { "selected" } else { "" },
            td { button { class: "tc-link", r#type: "button", onclick: move |_| {
                let (start, end) = if year == "2024–25" { ("01/07/2024", "30/06/2025") } else { ("01/07/2025", "30/06/2026") };
                scope.set(ScopeDetails { entity_name: entity.to_owned(), income_year: year.to_owned(), period_start: start.to_owned(), period_end: end.to_owned(), ..ScopeDetails::default() });
                route.set(DemoRoute::Scope);
            }, "{entity}" } }
            td { "{year}" }
            td { "{stage}" }
            td { "{issues}" }
            td { class: "tc-number", "{taxable}" }
            td { "{updated}" }
        }
    }
}

#[component]
fn TaskLink(title: &'static str, detail: &'static str, target: DemoRoute, route: Signal<DemoRoute>) -> Element {
    rsx! {
        button { class: "tc-task-link", r#type: "button", onclick: move |_| route.set(target), strong { "{title}" } span { "{detail}" } }
    }
}
