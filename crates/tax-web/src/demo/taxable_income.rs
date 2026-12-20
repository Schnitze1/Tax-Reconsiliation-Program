use super::{DemoRoute, ScopeDetails, adjustments::Adjustment, auth::pause, icons::Icon};
use dioxus::prelude::*;

#[component]
pub(crate) fn TaxableIncome(route: Signal<DemoRoute>, scope: Signal<ScopeDetails>, adjustments: Signal<Vec<Adjustment>>) -> Element {
    let mut recalculating = use_signal(|| false);
    let mut compare_open = use_signal(|| false);
    let mut notice = use_signal(|| None::<String>);
    let items = adjustments();
    let add_backs = sum_effect(&items, "Add back");
    let deductions = sum_effect(&items, "Deduct");
    let profit = 485_000.0;
    let taxable = profit + add_backs - deductions;
    let permanent = sum_difference(&items, "Permanent");
    let timing = sum_difference(&items, "Timing");
    let capital = sum_difference(&items, "Capital") + sum_difference(&items, "Non-assessable");
    let net_difference = permanent + timing + capital;

    rsx! {
        section { class: "tc-page tc-income-page tc-enter",
            div { class: "tc-page-heading",
                p { class: "tc-breadcrumb", "{scope.read().entity_name}" }
                h1 { "Taxable income" }
                div { class: "tc-scope-status",
                    div { class: "tc-step-progress", span {} }
                    span { "3 of 5 steps ready" }
                    button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), "2 open issues" }
                    span { class: "tc-snapshot", if notice().is_some() { "Snapshot v4, calculated just now" } else { "Snapshot v3, saved 2 minutes ago" } }
                }
            }
            div { class: "tc-income-actions",
                div { button { class: "tc-button tc-button-secondary", r#type: "button", disabled: recalculating(), onclick: move |_| {
                    recalculating.set(true);
                    spawn(async move {
                        pause(700).await;
                        recalculating.set(false);
                        notice.set(Some("Bridge recalculated from the latest source values and adjustments.".to_owned()));
                    });
                }, if recalculating() { span { class: "tc-spinner tc-spinner-dark" } span { "Recalculating…" } } else { "Recalculate" } }
                button { class: "tc-text-button", r#type: "button", onclick: move |_| compare_open.set(true), "Compare snapshots" } }
                button { class: "tc-text-button", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), "Export" }
            }
            if let Some(message) = notice() { div { class: "tc-inline-success", role: "status", Icon { name: "check", size: 16 } "{message}" } }
            if recalculating() { div { class: "tc-recalculate-progress", role: "status", span {} } }
            div { class: "tc-metric-grid tc-income-metrics",
                article { class: "tc-metric-card", span { "Accounting profit" } strong { "{money(profit)}" } }
                article { class: "tc-metric-card", span { "Add-backs" } strong { "{money(add_backs)}" } }
                article { class: "tc-metric-card", span { "Deductions" } strong { "{money(deductions)}" } }
                article { class: "tc-metric-card primary", span { "Taxable income before losses" } strong { "{money(taxable)}" } }
            }
            div { class: "tc-income-layout",
                div { class: "tc-income-main",
                    section { class: "tc-income-card tc-bridge-card",
                        h2 { "Bridge" }
                        BridgeRow { label: "Accounting profit", amount: money(profit), width: 90, kind: "profit", route }
                        BridgeRow { label: "Add-backs", amount: format!("+{}", money(add_backs)), width: 8, kind: "add", route }
                        BridgeRow { label: "Deductions", amount: format!("−{}", money(deductions)), width: 2, kind: "deduct", route }
                        BridgeRow { label: "Taxable income before losses", amount: money(taxable), width: 96, kind: "total", route }
                        h3 { class: "tc-bre-heading", "Base rate entity test: " span { class: "tc-check-result supported", i {} "Eligible" } }
                        div { class: "tc-table-scroll",
                            table { class: "tc-bre-table",
                                thead { tr { th { "Test" } th { class: "tc-number", "Value" } th { "Limit" } th { "Result" } } }
                                tbody {
                                    tr { td { "Aggregated turnover" } td { class: "tc-number", "1,250,000.00" } td { "Under 50,000,000.00" } td { span { class: "tc-check-result supported", i {} "Pass" } } }
                                    tr { td { "Passive income share" } td { class: "tc-number", "0%" } td { "At most 80%" } td { span { class: "tc-check-result supported", i {} "Pass" } } }
                                }
                            }
                        }
                        p { class: "tc-card-note", "Test inputs are sample values. A missing input shows as not enough evidence." }
                    }
                }
                aside { class: "tc-income-side",
                    section { class: "tc-income-card tc-rate-card",
                        h2 { "Tax rate comparison" }
                        dl {
                            div { class: "applies", dt { "25% (applies)" } dd { "{money(taxable * 0.25)}" } }
                            div { dt { "30%" } dd { "{money(taxable * 0.30)}" } }
                        }
                        p { "Before losses and offsets." }
                    }
                    section { class: "tc-income-card tc-differences-card",
                        h2 { "Differences" }
                        button { class: "tc-donut", r#type: "button", aria_label: "View differences in adjustments", style: "background: conic-gradient(var(--tc-purple-600) 0 {timing_share(timing, net_difference)}%, #bf8000 {timing_share(timing, net_difference)}% 100%)", onclick: move |_| route.set(DemoRoute::Adjustments), span { "{compact_money(net_difference)}" } }
                        DifferenceLegend { label: "Permanent", amount: permanent, class_name: "permanent", route }
                        DifferenceLegend { label: "Timing", amount: timing, class_name: "timing", route }
                        DifferenceLegend { label: "Capital and not assessable", amount: capital, class_name: "capital", route }
                    }
                    section { class: "tc-income-card tc-changed-card",
                        h2 { "Changed since v2" }
                        button { r#type: "button", onclick: move |_| route.set(DemoRoute::Adjustments), strong { "Fines and penalties" } span { "4,500.00 to {money(sum_named(&items, \"Fines and penalties\"))}" } }
                        button { r#type: "button", onclick: move |_| route.set(DemoRoute::TaxableIncome), strong { "Taxable income" } span { "519,500.00 to {money(taxable)}" } }
                    }
                }
            }
        }
        if compare_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| compare_open.set(false),
                section { class: "tc-modal tc-snapshot-modal", role: "dialog", aria_modal: "true", aria_labelledby: "snapshot-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close comparison", onclick: move |_| compare_open.set(false), "×" }
                    p { class: "tc-eyebrow", "SNAPSHOT COMPARISON" }
                    h2 { id: "snapshot-title", "v3 compared with v2" }
                    p { class: "tc-muted", "Only changed values are shown. The current snapshot remains read-only in this comparison." }
                    table { class: "tc-snapshot-table",
                        thead { tr { th { "Item" } th { class: "tc-number", "v2" } th { class: "tc-number", "v3" } th { class: "tc-number", "Change" } } }
                        tbody {
                            SnapshotRow { label: "Fines and penalties", previous: 4500.0, current: sum_named(&items, "Fines and penalties") }
                            SnapshotRow { label: "Add-backs", previous: 44500.0, current: add_backs }
                            SnapshotRow { label: "Taxable income", previous: 519500.0, current: taxable }
                        }
                    }
                    button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| compare_open.set(false), "Done" }
                }
            }
        }
    }
}

#[component]
fn BridgeRow(label: &'static str, amount: String, width: u32, kind: &'static str, route: Signal<DemoRoute>) -> Element {
    rsx! {
        div { class: "tc-bridge-row {kind}",
            strong { "{label}" }
            span { class: "tc-bridge-track", span { style: "width: {width}%" } }
            button { class: "tc-amount-link", r#type: "button", onclick: move |_| route.set(DemoRoute::Adjustments), "{amount}" }
        }
    }
}

#[component]
fn DifferenceLegend(label: &'static str, amount: f64, class_name: &'static str, route: Signal<DemoRoute>) -> Element {
    rsx! {
        button { class: "tc-difference-legend", r#type: "button", onclick: move |_| route.set(DemoRoute::Adjustments),
            i { class: "{class_name}" }
            div { strong { "{label}" } span { "{money(amount)}" } }
        }
    }
}

#[component]
fn SnapshotRow(label: &'static str, previous: f64, current: f64) -> Element {
    let change = current - previous;
    let change_label = format!("{}{}", if change >= 0.0 { "+" } else { "" }, money(change));
    rsx! {
        tr { td { "{label}" } td { class: "tc-number", "{money(previous)}" } td { class: "tc-number", "{money(current)}" } td { class: "tc-number", "{change_label}" } }
    }
}

fn sum_effect(items: &[Adjustment], effect: &str) -> f64 {
    items.iter().filter(|item| item.effect == effect).map(|item| amount(&item.amount)).sum()
}

fn sum_difference(items: &[Adjustment], difference: &str) -> f64 {
    items.iter().filter(|item| item.difference == difference).map(|item| if item.effect == "Deduct" { -amount(&item.amount) } else { amount(&item.amount) }).sum()
}

fn sum_named(items: &[Adjustment], name: &str) -> f64 {
    items.iter().filter(|item| item.kind == name).map(|item| amount(&item.amount)).sum()
}

fn amount(value: &str) -> f64 {
    value.replace([',', '$', ' '], "").parse().unwrap_or(0.0)
}

pub(super) fn money(value: f64) -> String {
    let negative = value < 0.0;
    let formatted = format!("{:.2}", value.abs());
    let (whole, decimal) = formatted.split_once('.').unwrap_or((&formatted, "00"));
    let mut grouped = String::new();
    for (index, character) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 { grouped.push(','); }
        grouped.push(character);
    }
    format!("{}{grouped}.{decimal}", if negative { "−" } else { "" })
}

fn compact_money(value: f64) -> String {
    money(value).split('.').next().unwrap_or("0").to_owned()
}

fn timing_share(permanent: f64, total: f64) -> f64 {
    if total == 0.0 { 0.0 } else { (permanent / total * 100.0).clamp(0.0, 100.0) }
}
