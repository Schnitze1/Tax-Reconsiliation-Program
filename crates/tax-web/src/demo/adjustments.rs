use super::{ScopeDetails, icons::Icon};
use dioxus::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AdjustmentStatus {
    Proposed,
    Accepted,
    NeedsReview,
    Reviewed,
    Approved,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Adjustment {
    pub id: String,
    pub kind: String,
    pub effect: String,
    pub amount: String,
    pub difference: String,
    pub account: String,
    pub status: AdjustmentStatus,
    pub evidence: String,
    pub attached: bool,
}

pub(crate) fn default_adjustments() -> Vec<Adjustment> {
    vec![
        adjustment("depreciation", "Accounting depreciation", "Add back", "40,000.00", "Timing", "6100", AdjustmentStatus::Accepted),
        adjustment("tax-depreciation", "Tax depreciation", "Deduct", "10,000.00", "Timing", "–", AdjustmentStatus::Accepted),
        adjustment("fines", "Fines and penalties", "Add back", "5,000.00", "Permanent", "6400", AdjustmentStatus::NeedsReview),
    ]
}

fn adjustment(id: &str, kind: &str, effect: &str, amount: &str, difference: &str, account: &str, status: AdjustmentStatus) -> Adjustment {
    Adjustment {
        id: id.to_owned(),
        kind: kind.to_owned(),
        effect: effect.to_owned(),
        amount: amount.to_owned(),
        difference: difference.to_owned(),
        account: account.to_owned(),
        status,
        evidence: if id == "fines" { "Infringement notice".to_owned() } else { "Fixed asset register".to_owned() },
        attached: id != "fines",
    }
}

#[component]
pub(crate) fn Adjustments(scope: Signal<ScopeDetails>, adjustments: Signal<Vec<Adjustment>>, fines_attached: Signal<bool>) -> Element {
    let mut workflow = use_signal(|| "management");
    let mut selected = use_signal(|| vec!["fines".to_owned()]);
    let mut active_id = use_signal(|| "fines".to_owned());
    let mut add_open = use_signal(|| false);
    let mut notice = use_signal(|| None::<String>);
    let mut new_kind = use_signal(|| "Entertainment".to_owned());
    let mut new_effect = use_signal(|| "Add back".to_owned());
    let mut new_amount = use_signal(String::new);
    let mut new_difference = use_signal(|| "Permanent".to_owned());
    let mut new_account = use_signal(String::new);
    let visible = adjustments()
        .into_iter()
        .filter(|item| match workflow() {
            "proposed" => item.status == AdjustmentStatus::Proposed,
            "reviewed" => item.status == AdjustmentStatus::Reviewed,
            "approved" => item.status == AdjustmentStatus::Approved,
            _ => item.status != AdjustmentStatus::Approved,
        })
        .collect::<Vec<_>>();
    let active = adjustments().into_iter().find(|item| item.id == active_id()).or_else(|| adjustments().into_iter().next());
    let needs_review = adjustments().into_iter().filter(|item| item.status == AdjustmentStatus::NeedsReview).count();
    let active_item_id = active.as_ref().map(|item| item.id.clone()).unwrap_or_default();
    let amount_edit_id = active_item_id.clone();
    let difference_edit_id = active_item_id.clone();
    let evidence_edit_id = active_item_id.clone();
    let review_edit_id = active_item_id.clone();
    let proposed_edit_id = active_item_id;

    rsx! {
        section { class: "tc-page tc-adjustments-page tc-enter",
            div { class: "tc-page-heading",
                p { class: "tc-breadcrumb", "{scope.read().entity_name}" }
                h1 { "Adjustments" }
                div { class: "tc-scope-status",
                    div { class: "tc-step-progress", span {} }
                    span { "3 of 5 steps ready" }
                    span { class: "tc-purple-text", "{needs_review + 1} open issues" }
                    span { class: "tc-snapshot", if notice().is_some() { "Snapshot v4, saved just now" } else { "Snapshot v3, saved 2 minutes ago" } }
                }
            }
            div { class: "tc-adjustment-actions",
                div {
                    button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| add_open.set(true), "Add adjustment" }
                    button { class: "tc-text-button", r#type: "button", disabled: selected().is_empty(), onclick: move |_| {
                        adjustments.write().retain(|item| !selected().contains(&item.id));
                        selected.set(Vec::new());
                        notice.set(Some("Selected adjustment deleted.".to_owned()));
                    }, "Delete" }
                    span { class: "tc-action-separator" }
                    button { class: "tc-text-button", r#type: "button", onclick: move |_| notice.set(Some("Adjustments saved".to_owned())), "Save " kbd { "Ctrl S" } }
                    button { class: "tc-text-button", r#type: "button", onclick: move |_| { adjustments.set(default_adjustments()); selected.set(vec!["fines".to_owned()]); active_id.set("fines".to_owned()); fines_attached.set(false); notice.set(None); }, "Undo" }
                }
            }
            if let Some(message) = notice() { div { class: "tc-inline-success", role: "status", Icon { name: "check", size: 16 } "{message}" } }
            div { class: "tc-workflow-tabs", role: "tablist",
                button { class: if workflow() == "proposed" { "active proposed" } else { "proposed" }, r#type: "button", onclick: move |_| workflow.set("proposed"), "Proposed" }
                button { class: if workflow() == "management" { "active management" } else { "management" }, r#type: "button", onclick: move |_| workflow.set("management"), "Management to accept" }
                button { class: if workflow() == "reviewed" { "active" } else { "" }, r#type: "button", onclick: move |_| workflow.set("reviewed"), "Reviewed" }
                button { class: if workflow() == "approved" { "active approved" } else { "approved" }, r#type: "button", onclick: move |_| workflow.set("approved"), "Approved in snapshot" }
            }
            div { class: "tc-adjustment-layout",
                div { class: "tc-adjustment-table-wrap",
                    table { class: "tc-adjustment-table",
                        thead { tr { th {} th { "Type" } th { "Effect" } th { class: "tc-number", "Amount" } th { "Difference" } th { "Account" } th { "Status" } } }
                        tbody {
                            for (code, amount_code, name_code, item) in visible.iter().map(|item| (item.id.clone(), item.id.clone(), item.id.clone(), item)) {
                                tr { key: "{item.id}", class: if selected().contains(&item.id) { "selected" } else { "" },
                                    td { class: "tc-check-cell", input { r#type: "checkbox", aria_label: "Select {item.kind}", checked: selected().contains(&item.id), onchange: move |event| {
                                        if event.checked() { if !selected().contains(&code) { selected.write().push(code.clone()); } } else { selected.write().retain(|id| id != &code); }
                                        active_id.set(code.clone());
                                    } } }
                                    td { button { class: "tc-adjustment-name", r#type: "button", onclick: move |_| active_id.set(name_code.clone()), "{item.kind}" } }
                                    td { "{item.effect}" }
                                    td { class: "tc-number", button { class: "tc-amount-link", r#type: "button", onclick: move |_| active_id.set(amount_code.clone()), "{item.amount}" } }
                                    td { "{item.difference}" }
                                    td { "{item.account}" }
                                    td { span { class: "tc-adjustment-status {item.status.class()}", i {} "{item.status.label()}" } }
                                }
                            }
                            if visible.is_empty() { tr { td { colspan: "7", class: "tc-empty-table", "No adjustments in this stage yet." } } }
                        }
                    }
                }
                if let Some(item) = active {
                    aside { class: "tc-adjustment-detail",
                        h2 { "{item.kind}" }
                        label { class: "tc-detail-field", span { "Amount" } input { r#type: "text", inputmode: "decimal", value: "{item.amount}", oninput: move |event| {
                            if let Some(current) = adjustments.write().iter_mut().find(|current| current.id == amount_edit_id) { current.amount = event.value(); }
                        } } }
                        label { class: "tc-detail-field", span { "Difference" } select { value: "{item.difference}", onchange: move |event| {
                            if let Some(current) = adjustments.write().iter_mut().find(|current| current.id == difference_edit_id) { current.difference = event.value(); }
                        }, option { "Permanent" } option { "Timing" } option { "Capital" } option { "Non-assessable" } } }
                        section { class: "tc-evidence-section",
                            h3 { "Evidence" }
                            p { class: "tc-evidence-name", "{item.evidence}" }
                            div { class: "tc-attachment-state",
                                if item.id == "fines" {
                                    span { class: if fines_attached() { "attached" } else { "not-attached" }, i {} if fines_attached() { "Attached" } else { "Not attached" } }
                                } else {
                                    span { class: if item.attached { "attached" } else { "not-attached" }, i {} if item.attached { "Attached" } else { "Not attached" } }
                                }
                                label { class: "tc-link tc-attach-label", "Attach"
                                    input { r#type: "file", onchange: move |event| {
                                        if evidence_edit_id == "fines" { fines_attached.set(true); }
                                        if let Some(current) = adjustments.write().iter_mut().find(|current| current.id == evidence_edit_id) {
                                            current.attached = true;
                                            if let Some(file) = event.files().first() { current.evidence = file.name(); }
                                        }
                                        notice.set(Some("Evidence attached.".to_owned()));
                                    } }
                                }
                            }
                            if (item.id == "fines" && fines_attached()) || item.attached {
                                div { class: "tc-evidence-preview", Icon { name: "file", size: 18 } span { "Source linked to this adjustment" } button { class: "tc-link", r#type: "button", onclick: move |_| notice.set(Some("Evidence preview opened in the document viewer.".to_owned())), "View" } }
                            }
                        }
                        section { class: "tc-review-state-section",
                            h3 { "Review state" }
                            p { class: "tc-muted", "The assistant can suggest a treatment. A person must confirm the amount, evidence and management acceptance." }
                            div { class: "tc-review-state-row", span { class: "tc-adjustment-status {item.status.class()}", i {} "{item.status.label()}" } }
                            if item.status == AdjustmentStatus::NeedsReview {
                                button { class: "tc-button tc-button-primary", r#type: "button", disabled: item.id == "fines" && !fines_attached(), onclick: move |_| {
                                    if let Some(current) = adjustments.write().iter_mut().find(|current| current.id == review_edit_id) { current.status = AdjustmentStatus::Reviewed; }
                                    notice.set(Some("Adjustment marked as reviewed.".to_owned()));
                                }, "Mark reviewed" }
                                if item.id == "fines" && !fines_attached() { p { class: "tc-detail-hint", "Attach evidence before reviewing." } }
                            } else {
                                button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| {
                                    if let Some(current) = adjustments.write().iter_mut().find(|current| current.id == proposed_edit_id) { current.status = AdjustmentStatus::Proposed; }
                                    notice.set(Some("Adjustment returned to proposed.".to_owned()));
                                }, "Return to proposed" }
                            }
                        }
                    }
                }
            }
        }
        if add_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| add_open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "add-adjustment-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close", onclick: move |_| add_open.set(false), "×" }
                    h2 { id: "add-adjustment-title", "Add adjustment" }
                    div { class: "tc-form",
                        label { class: "tc-field", span { "Type" } select { value: "{new_kind}", onchange: move |event| new_kind.set(event.value()), option { "Entertainment" } option { "Leave provisions" } option { "Prepayments" } option { "Accounting disposal gain/loss" } option { "Other reviewed adjustment" } } }
                        div { class: "tc-form-grid",
                            label { class: "tc-field", span { "Effect" } select { value: "{new_effect}", onchange: move |event| new_effect.set(event.value()), option { "Add back" } option { "Deduct" } } }
                            label { class: "tc-field", span { "Amount" } input { r#type: "text", inputmode: "decimal", placeholder: "0.00", value: "{new_amount}", oninput: move |event| new_amount.set(event.value()) } }
                        }
                        label { class: "tc-field", span { "Difference" } select { value: "{new_difference}", onchange: move |event| new_difference.set(event.value()), option { "Permanent" } option { "Timing" } option { "Capital" } option { "Non-assessable" } } }
                        label { class: "tc-field", span { "Source account (optional)" } input { r#type: "text", placeholder: "–", value: "{new_account}", oninput: move |event| new_account.set(event.value()) } }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| add_open.set(false), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", disabled: new_amount().trim().is_empty(), onclick: move |_| {
                            let id = format!("adjustment-{}", adjustments().len() + 1);
                            adjustments.write().push(Adjustment {
                                id: id.clone(), kind: new_kind(), effect: new_effect(), amount: new_amount(), difference: new_difference(), account: if new_account().trim().is_empty() { "–".to_owned() } else { new_account() }, status: AdjustmentStatus::Proposed, evidence: "No evidence attached".to_owned(), attached: false,
                            });
                            active_id.set(id.clone());
                            selected.set(vec![id]);
                            workflow.set("proposed");
                            new_amount.set(String::new());
                            add_open.set(false);
                            notice.set(Some("Proposed adjustment added. Attach evidence and review its treatment.".to_owned()));
                        }, "Add adjustment" } }
                    }
                }
            }
        }
    }
}

impl AdjustmentStatus {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Proposed => "Proposed",
            Self::Accepted => "Accepted",
            Self::NeedsReview => "Needs review",
            Self::Reviewed => "Reviewed",
            Self::Approved => "Approved",
        }
    }
    fn class(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Accepted | Self::Reviewed | Self::Approved => "accepted",
            Self::NeedsReview => "needs-review",
        }
    }
}
