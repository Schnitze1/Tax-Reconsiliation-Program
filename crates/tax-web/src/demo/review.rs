use super::{
    DemoRoute, ScopeDetails,
    adjustments::{Adjustment, AdjustmentStatus},
    auth::{SixDigitCode, pause},
    icons::Icon,
    taxable_income::money,
    trial_balance::{AccountStatus, TrialAccount},
};
use dioxus::prelude::*;

#[component]
pub(crate) fn Review(
    route: Signal<DemoRoute>,
    scope: Signal<ScopeDetails>,
    accounts: Signal<Vec<TrialAccount>>,
    adjustments: Signal<Vec<Adjustment>>,
    fines_attached: Signal<bool>,
    rules_acknowledged: Signal<bool>,
    review_approved: Signal<bool>,
    custom_notes: Signal<Vec<String>>,
) -> Element {
    let mut approve_open = use_signal(|| false);
    let mut export_open = use_signal(|| false);
    let mut note_open = use_signal(|| false);
    let mut note_text = use_signal(String::new);
    let mut approval_confirmed = use_signal(|| false);
    let mut export_code = use_signal(String::new);
    let mut export_error = use_signal(|| None::<String>);
    let mut exporting = use_signal(|| false);
    let mut include_accounts = use_signal(|| true);
    let mut include_review = use_signal(|| true);
    let mut include_rules = use_signal(|| true);
    let mut include_snapshot = use_signal(|| true);
    let mut prior_checked = use_signal(|| false);
    let mut notice = use_signal(|| None::<String>);
    let unresolved = accounts().into_iter().filter(|item| item.status == AccountStatus::NeedsMapping).count();
    let accepted = adjustments().into_iter().filter(|item| item.status != AdjustmentStatus::NeedsReview && item.status != AdjustmentStatus::Proposed).count();
    let fines_reviewed = adjustments().into_iter().any(|item| item.id == "fines" && item.status != AdjustmentStatus::NeedsReview && item.status != AdjustmentStatus::Proposed);
    let ready = unresolved == 0 && accepted == adjustments().len() && rules_acknowledged();
    let taxable = 485_000.0 + sum_effect(&adjustments(), "Add back") - sum_effect(&adjustments(), "Deduct");
    let open_issues = unresolved + usize::from(!fines_reviewed);

    rsx! {
        section { class: "tc-page tc-review-page tc-enter",
            div { class: "tc-page-heading",
                p { class: "tc-breadcrumb", "{scope.read().entity_name}" }
                h1 { "Review and export" }
                div { class: "tc-scope-status",
                    div { class: "tc-step-progress", span {} }
                    span { if ready { "5 of 5 steps ready" } else { "3 of 5 steps ready" } }
                    span { class: "tc-purple-text", "{open_issues} open issues" }
                    span { class: "tc-snapshot", if review_approved() { "Snapshot v4, approved just now" } else { "Snapshot v3, saved 2 minutes ago" } }
                }
            }
            div { class: "tc-review-actions",
                button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| approve_open.set(true), if review_approved() { "Reconciliation approved" } else { "Approve reconciliation" } }
                button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| export_open.set(true), "Export working paper (CSV)" }
                button { class: "tc-text-button", r#type: "button", onclick: move |_| note_open.set(true), "Add review note" }
            }
            if let Some(message) = notice() { div { class: "tc-inline-success", role: "status", Icon { name: "check", size: 16 } "{message}" } }
            div { class: "tc-review-layout",
                div { class: "tc-review-main",
                    section { class: "tc-review-section tc-signoff-section", aria_label: "Sign-off",
                        div { class: "tc-table-scroll",
                            table { class: "tc-signoff-table",
                                thead { tr { th { "Sign-off" } th { "Person" } th { "Status" } th { "Date" } } }
                                tbody {
                                    SignoffRow { role: "Preparer", person: "Preparer", status: "Signed off", kind: "success", date: "16/12/2026 10:04" }
                                    SignoffRow { role: "Client management", person: if review_approved() { "Client management" } else { "Not assigned" }, status: if review_approved() { "Signed off" } else { "Waiting" }, kind: if review_approved() { "success" } else { "warning" }, date: if review_approved() { "16/12/2026 10:18" } else { "–" } }
                                    SignoffRow { role: "Reviewer", person: if review_approved() { "Reviewer" } else { "Not assigned" }, status: if review_approved() { "Signed off" } else { "Waiting" }, kind: if review_approved() { "success" } else { "warning" }, date: if review_approved() { "16/12/2026 10:19" } else { "–" } }
                                    SignoffRow { role: "Partner", person: if review_approved() { "Partner" } else { "Not assigned" }, status: if review_approved() { "Signed off" } else if rules_acknowledged() { "Ready for review" } else { "Locked until rules are signed off" }, kind: if review_approved() { "success" } else { "locked" }, date: if review_approved() { "16/12/2026 10:20" } else { "–" } }
                                }
                            }
                        }
                    }
                    section { class: "tc-review-section",
                        h2 { "Checks" }
                        div { class: "tc-checks-table",
                            CheckRow { label: "All accounts mapped", value: if unresolved == 0 { "All mapped".to_owned() } else { format!("{unresolved} needs mapping") }, kind: if unresolved == 0 { "success" } else { "error" }, action: None, target: DemoRoute::TrialBalance, route }
                            CheckRow { label: "Adjustments accepted by management", value: "{accepted} of {adjustments().len()}", kind: if accepted == adjustments().len() { "success" } else { "warning" }, action: None, target: DemoRoute::Adjustments, route }
                            CheckRow { label: "Rules signed off by the owner", value: if rules_acknowledged() { "Draft acknowledged".to_owned() } else { "Not signed".to_owned() }, kind: if rules_acknowledged() { "success" } else { "error" }, action: None, target: DemoRoute::Review, route }
                            if !rules_acknowledged() {
                                div { class: "tc-rule-action", button { class: "tc-link", r#type: "button", onclick: move |_| rules_acknowledged.set(true), "Acknowledge draft rule ownership for this walkthrough" } }
                            }
                            CheckRow { label: "Prior-year comparison", value: if prior_checked() { "Reviewed — no unexpected variance".to_owned() } else { "Not run".to_owned() }, kind: if prior_checked() { "success" } else { "warning" }, action: None, target: DemoRoute::Review, route }
                            if !prior_checked() { div { class: "tc-rule-action", button { class: "tc-link", r#type: "button", onclick: move |_| prior_checked.set(true), "Run prior-year comparison" } } }
                        }
                    }
                    section { class: "tc-review-section",
                        h2 { "Snapshots" }
                        div { class: "tc-table-scroll",
                            table { class: "tc-snapshots-table",
                                thead { tr { th { "Version" } th { "Saved" } th { "Taxable income" } th { "Rule version" } th { "Status" } } }
                                tbody {
                                    if review_approved() { SnapshotLine { version: "v4", saved: "16/12/2026 10:20", taxable: money(taxable), rule: "au-bre-2025-26-draft", status: "Current, approved", current: true } }
                                    SnapshotLine { version: "v3", saved: "16/12/2026 10:02", taxable: money(taxable), rule: "au-bre-2025-26-draft", status: if review_approved() { "Superseded" } else { "Current, draft" }, current: !review_approved() }
                                    SnapshotLine { version: "v2", saved: "16/12/2026 09:44", taxable: "519,500.00".to_owned(), rule: "au-bre-2025-26-draft", status: "Superseded", current: false }
                                }
                            }
                        }
                    }
                }
                aside { class: "tc-review-side",
                    section { class: "tc-review-card",
                        h2 { "Review notes" }
                        if !fines_reviewed {
                            div { class: "tc-review-note", p { "Confirm the fines amount against the notice." } span { class: "warning", i {} button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::Adjustments), "Open Adjustments" } } }
                        }
                        if unresolved > 0 {
                            div { class: "tc-review-note", p { "Map account 6900." } span { class: "error", i {} button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::TrialBalance), "Open Trial balance" } } }
                        }
                        for (index, note) in custom_notes().into_iter().enumerate() {
                            div { class: "tc-review-note", p { "{note}" } button { class: "tc-link", r#type: "button", onclick: move |_| { custom_notes.write().remove(index); }, "Remove" } }
                        }
                        if fines_reviewed && unresolved == 0 && custom_notes().is_empty() { p { class: "tc-muted", "No open review notes. Add a note to record any final context." } }
                    }
                    section { class: "tc-review-card tc-export-card",
                        h2 { "Export" }
                        label { input { r#type: "checkbox", checked: include_accounts(), onchange: move |event| include_accounts.set(event.checked()) } span { "Source accounts" } }
                        label { input { r#type: "checkbox", checked: include_review(), onchange: move |event| include_review.set(event.checked()) } span { "Review status" } }
                        label { input { r#type: "checkbox", checked: include_rules(), onchange: move |event| include_rules.set(event.checked()) } span { "Rule version" } }
                        label { input { r#type: "checkbox", checked: include_snapshot(), onchange: move |event| include_snapshot.set(event.checked()) } span { "Source snapshot" } }
                        p { "Export asks you to confirm sign-in if your last check was more than 10 minutes ago." }
                    }
                }
            }
        }
        if approve_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| approve_open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "approve-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close approval", onclick: move |_| approve_open.set(false), "×" }
                    p { class: "tc-eyebrow", "RECONCILIATION APPROVAL" }
                    h2 { id: "approve-title", if review_approved() { "Reconciliation approved" } else { "Review before approval" } }
                    if review_approved() {
                        div { class: "tc-reset-success", span { class: "tc-success-mark", "✓" } div { strong { "Snapshot v4 is approved" } p { "Source values, adjustments and the taxable-income bridge are locked into this approved snapshot." } } }
                        button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| approve_open.set(false), "Done" }
                    } else {
                        if !ready {
                            p { class: "tc-muted", "Resolve these checks before approving the reconciliation:" }
                            ul { class: "tc-blocker-list",
                                if unresolved > 0 { li { "Map or explicitly exclude every trial-balance account." } }
                                if accepted != adjustments().len() { li { "Complete management acceptance for all adjustments." } }
                                if !rules_acknowledged() { li { "Acknowledge the draft rule owner and rule version." } }
                            }
                        } else {
                            div { class: "tc-reset-success", span { class: "tc-success-mark", "✓" } div { strong { "All checks are ready" } p { "Taxable income before losses is {money(taxable)}. Approval creates a read-only v4 snapshot." } } }
                            label { class: "tc-check-label", input { r#type: "checkbox", checked: approval_confirmed(), onchange: move |event| approval_confirmed.set(event.checked()) } span { "I reviewed the source values, evidence, treatment and tax-rate comparison." } }
                        }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| approve_open.set(false), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", disabled: !ready || !approval_confirmed(), onclick: move |_| {
                            review_approved.set(true);
                            approve_open.set(false);
                            approval_confirmed.set(false);
                            notice.set(Some("Reconciliation approved. Snapshot v4 is ready to export.".to_owned()));
                        }, "Approve reconciliation" } }
                    }
                }
            }
        }
        if note_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| note_open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "note-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close note", onclick: move |_| note_open.set(false), "×" }
                    h2 { id: "note-title", "Add review note" }
                    label { class: "tc-field", span { "Note" } textarea { rows: "5", placeholder: "Record context, a question, or the outcome of your review…", value: "{note_text}", oninput: move |event| note_text.set(event.value()) } }
                    div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| note_open.set(false), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", disabled: note_text().trim().is_empty(), onclick: move |_| {
                        custom_notes.write().push(note_text().trim().to_owned());
                        note_text.set(String::new());
                        note_open.set(false);
                        notice.set(Some("Review note added.".to_owned()));
                    }, "Add note" } }
                }
            }
        }
        if export_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| export_open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "export-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close export", onclick: move |_| export_open.set(false), "×" }
                    p { class: "tc-eyebrow", "STEP-UP CONFIRMATION" }
                    h2 { id: "export-title", "Confirm sign-in to export" }
                    p { class: "tc-muted", "Your last authentication check was more than 10 minutes ago. Enter 123456 for this walkthrough, then download the CSV working paper." }
                    if !ready { p { class: "tc-export-warning", "This export will be marked draft because review checks are still open." } }
                    SixDigitCode { code: export_code }
                    if let Some(message) = export_error() { p { class: "tc-form-error", role: "alert", "{message}" } }
                    div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| export_open.set(false), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", disabled: exporting(), onclick: move |_| {
                        if export_code() != "123456" { export_error.set(Some("Enter 123456 to confirm this export.".to_owned())); return; }
                        export_error.set(None);
                        exporting.set(true);
                        let csv = build_csv(&accounts(), &adjustments(), taxable, include_accounts(), include_review(), include_rules(), include_snapshot(), review_approved(), ready);
                        spawn(async move {
                            pause(650).await;
                            download_csv(&csv);
                            exporting.set(false);
                            export_open.set(false);
                            export_code.set(String::new());
                            notice.set(Some("Working paper CSV downloaded.".to_owned()));
                        });
                    }, if exporting() { span { class: "tc-spinner" } span { "Preparing CSV…" } } else { "Verify and download" } } }
                }
            }
        }
    }
}

#[component]
fn SignoffRow(role: &'static str, person: String, status: String, kind: String, date: String) -> Element {
    rsx! { tr { td { strong { "{role}" } } td { "{person}" } td { span { class: "tc-signoff-status {kind}", i {} "{status}" } } td { "{date}" } } }
}

#[component]
fn CheckRow(label: &'static str, value: String, kind: String, action: Option<&'static str>, target: DemoRoute, route: Signal<DemoRoute>) -> Element {
    rsx! {
        div { class: "tc-check-row", span { "{label}" } span { class: "tc-check-value {kind}", i {} "{value}" }
            if let Some(action) = action { button { class: "tc-link", r#type: "button", onclick: move |_| route.set(target), "{action}" } }
        }
    }
}

#[component]
fn SnapshotLine(version: &'static str, saved: &'static str, taxable: String, rule: &'static str, status: String, current: bool) -> Element {
    rsx! {
        tr {
            class: if current { "selected" } else { "" },
            td { strong { "{version}" } }
            td { "{saved}" }
            td { class: "tc-number", "{taxable}" }
            td { "{rule}" }
            td {
                span {
                    class: if current { "tc-signoff-status warning" } else { "tc-signoff-status locked" },
                    i {}
                    "{status}"
                }
            }
        }
    }
}

fn sum_effect(items: &[Adjustment], effect: &str) -> f64 {
    items.iter().filter(|item| item.effect == effect).map(|item| item.amount.replace([',', '$', ' '], "").parse::<f64>().unwrap_or(0.0)).sum()
}

fn build_csv(accounts: &[TrialAccount], adjustments: &[Adjustment], taxable: f64, include_accounts: bool, include_review: bool, include_rules: bool, include_snapshot: bool, approved: bool, ready: bool) -> String {
    let mut csv = String::from("section,code,description,amount,effect,status,review,rule_version,snapshot\n");
    if include_accounts {
        for item in accounts {
            csv.push_str(&format!("source,{},{},{},{},,{}\n", item.code, csv_cell(&item.name), item.amount, item.direction, item.status.label()));
        }
    }
    for item in adjustments {
        csv.push_str(&format!("adjustment,{},{},{},{},{},{}\n", item.account, csv_cell(&item.kind), item.amount, item.effect, item.status.label(), if include_review { "reviewed" } else { "not included" }));
    }
    csv.push_str(&format!("result,,Taxable income before losses,{},,,{}\n", money(taxable), if approved { "approved" } else if ready { "ready" } else { "draft" }));
    if include_rules { csv.push_str("metadata,,Rule version,,,,au-bre-2025-26-draft\n"); }
    if include_snapshot { csv.push_str(&format!("metadata,,Snapshot,,,,{}\n", if approved { "v4" } else { "v3" })); }
    csv
}

fn csv_cell(value: &str) -> String {
    if value.contains([',', '"', '\n']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value.to_owned() }
}

#[cfg(target_arch = "wasm32")]
fn download_csv(csv: &str) {
    use wasm_bindgen::JsCast;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return; };
    let Ok(element) = document.create_element("a") else { return; };
    let _ = element.set_attribute("href", &format!("data:text/csv;charset=utf-8,{}", encode_uri(csv)));
    let _ = element.set_attribute("download", "taxcut-working-paper.csv");
    if let Ok(link) = element.dyn_into::<web_sys::HtmlElement>() { link.click(); }
}

#[cfg(not(target_arch = "wasm32"))]
fn download_csv(_csv: &str) {}

#[cfg(target_arch = "wasm32")]
fn encode_uri(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { output.push(byte as char); } else { output.push_str(&format!("%{byte:02X}")); }
    }
    output
}
