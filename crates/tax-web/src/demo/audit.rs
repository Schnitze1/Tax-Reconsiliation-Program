use super::{DemoRoute, ScopeDetails, icons::Icon};
use dioxus::prelude::*;

#[derive(Clone, PartialEq)]
struct AuditEntry {
    time: &'static str,
    user: &'static str,
    action: &'static str,
    item: &'static str,
    change: &'static str,
    source: &'static str,
}

const ENTRIES: &[AuditEntry] = &[
    AuditEntry { time: "10:02", user: "Preparer", action: "Changed amount", item: "Fines and penalties", change: "4,500.00 to 5,000.00", source: "Entered by user" },
    AuditEntry { time: "09:58", user: "Preparer", action: "Attached evidence", item: "Accounting depreciation", change: "Depreciation schedule, p. 2", source: "Entered by user" },
    AuditEntry { time: "09:41", user: "Preparer", action: "Mapped account", item: "6400", change: "Needs mapping to Fines and penalties", source: "Assistant suggestion, accepted" },
    AuditEntry { time: "09:30", user: "Preparer", action: "Imported CSV", item: "trial-balance-2025-26.csv", change: "4 accounts", source: "Import" },
    AuditEntry { time: "09:29", user: "Preparer", action: "Created engagement", item: "Synthetic Private Co", change: "Income year 2025–26", source: "Entered by user" },
];

#[component]
pub(crate) fn AuditTrail(route: Signal<DemoRoute>, scope: Signal<ScopeDetails>) -> Element {
    let mut search = use_signal(String::new);
    let mut user = use_signal(|| "All users".to_owned());
    let mut source = use_signal(|| "All sources".to_owned());
    let mut date_range = use_signal(|| "16/12/2026 to 16/12/2026".to_owned());
    let mut notice = use_signal(|| None::<String>);
    let query = search().to_lowercase();
    let entries = ENTRIES.iter().filter(|entry| {
        let matches_query = query.is_empty() || [entry.time, entry.user, entry.action, entry.item, entry.change, entry.source]
            .into_iter()
            .any(|value| value.to_lowercase().contains(&query));
        let matches_user = user() == "All users" || user() == entry.user;
        let matches_source = source() == "All sources" || source() == entry.source;
        let matches_date = date_range().trim().is_empty() || date_range().contains("16/12/2026");
        matches_query && matches_user && matches_source && matches_date
    }).collect::<Vec<_>>();

    rsx! {
        section { class: "tc-page tc-audit-page tc-enter", aria_labelledby: "audit-title",
            div { class: "tc-page-heading",
                p { class: "tc-breadcrumb", "{scope.read().entity_name}" }
                h1 { id: "audit-title", "Audit trail" }
                div { class: "tc-scope-status",
                    div { class: "tc-step-progress", span {} }
                    span { "3 of 5 steps ready" }
                    button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), "2 open issues" }
                    span { class: "tc-snapshot", "Snapshot v3, saved 2 minutes ago" }
                }
            }
            div { class: "tc-audit-actions",
                button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| {
                    download_log(&audit_csv());
                    notice.set(Some("Audit log exported.".to_owned()));
                }, "Export log" }
            }
            if let Some(message) = notice() { div { class: "tc-inline-success", role: "status", Icon { name: "check", size: 16 } "{message}" } }
            div { class: "tc-audit-filters",
                input { r#type: "search", aria_label: "Search the audit log", placeholder: "Search the log", value: "{search}", oninput: move |event| search.set(event.value()) }
                select { aria_label: "Filter audit entries by user", value: "{user}", onchange: move |event| user.set(event.value()),
                    option { "All users" }
                    option { "Preparer" }
                }
                select { aria_label: "Filter audit entries by source", value: "{source}", onchange: move |event| source.set(event.value()),
                    option { "All sources" }
                    option { "Entered by user" }
                    option { "Assistant suggestion, accepted" }
                    option { "Import" }
                }
                input { class: "tc-audit-date", r#type: "text", aria_label: "Filter audit entries by date range", value: "{date_range}", oninput: move |event| date_range.set(event.value()) }
            }
            div { class: "tc-audit-table-wrap",
                table { class: "tc-audit-table",
                    colgroup { col { class: "time" } col { class: "user" } col { class: "action" } col { class: "item" } col { class: "change" } col { class: "source" } }
                    thead { tr { th { "Time" } th { "User" } th { "Action" } th { "Item" } th { "Change" } th { "Source" } } }
                    tbody {
                        for entry in entries.iter() {
                            tr { key: "{entry.time}-{entry.action}",
                                td { "{entry.time}" }
                                td { "{entry.user}" }
                                td { "{entry.action}" }
                                td { "{entry.item}" }
                                td { "{entry.change}" }
                                td { "{entry.source}" }
                            }
                        }
                        if entries.is_empty() { tr { td { colspan: "6", class: "tc-empty-table", "No audit entries match these filters." } } }
                    }
                }
            }
            p { class: "tc-audit-note", "Entries can't be edited or deleted." }
        }
    }
}

fn audit_csv() -> String {
    let mut csv = String::from("Time,User,Action,Item,Change,Source\n");
    for entry in ENTRIES {
        csv.push_str(&format!("{},{},{},{},{},{}\n", entry.time, entry.user, csv_cell(entry.action), csv_cell(entry.item), csv_cell(entry.change), csv_cell(entry.source)));
    }
    csv
}

fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.to_owned() }
}

#[cfg(target_arch = "wasm32")]
fn download_log(csv: &str) {
    use wasm_bindgen::JsCast;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return; };
    let Ok(element) = document.create_element("a") else { return; };
    let encoded = csv.bytes().map(|byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }
    }).collect::<String>();
    let _ = element.set_attribute("href", &format!("data:text/csv;charset=utf-8,{encoded}"));
    let _ = element.set_attribute("download", "taxcut-audit-log.csv");
    if let Ok(link) = element.dyn_into::<web_sys::HtmlElement>() { link.click(); }
}

#[cfg(not(target_arch = "wasm32"))]
fn download_log(_csv: &str) {}
