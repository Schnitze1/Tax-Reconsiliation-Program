use crate::{
    WorkspaceCoordinator, WorkspaceState,
    api::working_paper_url,
    view_models::{
        bre_status_icon, bre_status_label, format_normalised_amount, prima_facie_view,
        reconciliation_warning, review_state_label,
    },
};
use dioxus::prelude::*;

#[component]
pub(crate) fn Reconciliation(state: WorkspaceState) -> Element {
    let coordinator = use_context::<WorkspaceCoordinator>();
    let reconciliation = state.reconciliation.read().clone();

    rsx! {
        section { class: "screen", aria_labelledby: "reconciliation-title",
            div { class: "screen-heading",
                div {
                    p { class: "eyebrow", "Accounting to taxable income" }
                    h2 { id: "reconciliation-title", "Reconciliation" }
                    p { "Review the exact bridge, unresolved validation requirements and conditional prima-facie comparison. Draft totals do not include brought-forward losses or offsets." }
                }
                div { class: "button-row",
                    button {
                        r#type: "button",
                        class: "button secondary",
                        disabled: (state.busy)(),
                        onclick: move |_| coordinator.refresh(),
                        if (state.busy)() { "Refreshing…" } else { "Refresh reconciliation" }
                    }
                    if reconciliation.is_some() {
                        a {
                            class: "button primary download-link",
                            href: working_paper_url(),
                            download: "taxcut-working-paper.csv",
                            target: "_blank",
                            rel: "noreferrer",
                            span { aria_hidden: "true", "⇩" }
                            " Working-paper CSV"
                        }
                    }
                }
            }
            div { class: "warning-note persistent-warning", role: "note",
                span { aria_hidden: "true", "⚠" }
                strong { "{reconciliation_warning()}" }
            }
            if let Some(reconciliation) = reconciliation.as_ref() {
                section { class: "panel", aria_labelledby: "bridge-title",
                    div { class: "panel-heading",
                        div {
                            h3 { id: "bridge-title", "Complete bridge" }
                            p { class: "subtle", "Trial-balance revision {reconciliation.trial_balance_revision} · exact decimal arithmetic" }
                        }
                        span { class: if reconciliation.validation_errors.is_empty() { "status-badge success" } else { "status-badge warning" },
                            if reconciliation.validation_errors.is_empty() { "✓ Complete" } else { "• Draft / blocked" }
                        }
                    }
                    div { class: "table-scroll",
                        table { class: "data-table bridge-table",
                            caption { "Accounting profit to taxable income before brought-forward losses and offsets" }
                            thead {
                                tr {
                                    th { scope: "col", "Bridge line" }
                                    th { scope: "col", "Treatment" }
                                    th { scope: "col", class: "numeric", "Amount (AUD)" }
                                }
                            }
                            tbody {
                                BridgeRow { label: "Accounting profit", treatment: "Total income minus total expenses", amount: format_normalised_amount(&reconciliation.accounting_profit, "AUD") }
                                BridgeRow { label: "Add-backs", treatment: "Increase taxable income", amount: format_normalised_amount(&reconciliation.add_backs, "AUD") }
                                BridgeRow { label: "Deductions", treatment: "Decrease taxable income", amount: format_normalised_amount(&reconciliation.deductions, "AUD") }
                                BridgeRow { label: "Taxable income before losses", treatment: "Accounting profit + add-backs − deductions", amount: format_normalised_amount(&reconciliation.taxable_income_before_losses, "AUD"), total: true }
                            }
                        }
                    }
                }
                div { class: "two-column",
                    section { class: "panel", aria_labelledby: "difference-title",
                        div { class: "panel-heading",
                            h3 { id: "difference-title", "Difference summary" }
                        }
                        if let Some(summary) = reconciliation.difference_summary.as_ref() {
                            dl { class: "detail-list difference-list",
                                DifferenceItem { label: "Permanent", amount: format_normalised_amount(&summary.permanent, "AUD") }
                                DifferenceItem { label: "Timing", amount: format_normalised_amount(&summary.timing, "AUD") }
                                DifferenceItem { label: "Capital", amount: format_normalised_amount(&summary.capital, "AUD") }
                                DifferenceItem { label: "Non-assessable", amount: format_normalised_amount(&summary.non_assessable, "AUD") }
                                DifferenceItem { label: "Net effect", amount: format_normalised_amount(&summary.net_effect, "AUD") }
                            }
                            p { class: "field-help", "Net effect equals add-backs minus deductions. Classification subtotals are signed." }
                        } else {
                            div { class: "empty-state compact",
                                h4 { "Difference summary not available" }
                                p { "Resolve account dispositions and management-review requirements. Unknown or blocked values are not rendered as zero." }
                            }
                        }
                    }
                    section { class: "panel", aria_labelledby: "validation-title",
                        div { class: "panel-heading",
                            h3 { id: "validation-title", "Validation requirements" }
                            span { class: "revision-chip", "{reconciliation.validation_errors.len()}" }
                        }
                        if reconciliation.validation_errors.is_empty() {
                            div { class: "success-note",
                                strong { "✓ No validation blockers" }
                                p { "The current source revision and all required management-review states support the bridge." }
                            }
                        } else {
                            div { class: "validation-list",
                                for validation in reconciliation.validation_errors.iter() {
                                    article { class: "validation-item", key: "{validation.code}-{validation.group_key:?}",
                                        h4 { "{validation.code.replace('_', \" \")}" }
                                        if let Some(group) = validation.group_key.as_ref() {
                                            p { strong { "Group: " }, "{group}" }
                                        }
                                        if let Some(review) = validation.review_state {
                                            p { strong { "Review state: " }, "{review_state_label(review)}" }
                                        }
                                        if !validation.unresolved_account_codes.is_empty() {
                                            p { strong { "Unresolved accounts: " }, "{validation.unresolved_account_codes.join(\", \")}" }
                                        }
                                        ul {
                                            for reason in validation.reasons.iter() {
                                                li { key: "{reason}", "{reason}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                section { class: "panel prima-facie-panel", aria_labelledby: "prima-facie-title",
                    div { class: "panel-heading",
                        div {
                            h3 { id: "prima-facie-title", "Prima-facie comparison" }
                            p { class: "subtle", "Current BRE: {bre_status_label(reconciliation.bre_assessment.status)} · {reconciliation.bre_assessment.rule_version}" }
                        }
                        span { class: "status-badge neutral",
                            span { aria_hidden: "true", "{bre_status_icon(reconciliation.bre_assessment.status)}" }
                            " {bre_status_label(reconciliation.bre_assessment.status)}"
                        }
                    }
                    if let Some(view) = prima_facie_view(reconciliation) {
                        div { class: "prima-facie-result",
                            div {
                                p { class: "card-label", "Corporate rate" }
                                p { class: "rate-value numeric", "{view.rate}" }
                                p { "{view.rate_kind}" }
                            }
                            div {
                                p { class: "card-label", "PRIMA-FACIE AMOUNT" }
                                p { class: "rate-value numeric", "{view.amount}" }
                                p { "Before brought-forward losses and offsets" }
                            }
                        }
                        div { class: "warning-note", strong { "{view.warning}" } }
                    } else {
                        div { class: "empty-state compact",
                            h4 { "No numeric rate result" }
                            p { "A 25% or 30% comparison is shown only when the reconciliation has no validation blockers and BRE is Eligible or Ineligible. Insufficient evidence, unsupported scope and unresolved approval never produce a numeric result." }
                        }
                    }
                }
                a { class: "text-link", href: working_paper_url(), target: "_blank", rel: "noreferrer", "Download the current working-paper CSV snapshot ↗" }
            } else {
                div { class: "empty-state getting-started",
                    p { class: "step-kicker", "PREREQUISITE" }
                    h3 { "Import a trial balance before reconciling" }
                    p { "A 409 missing-trial-balance response is represented here as a getting-started state, not a red server failure. Complete Trial balance first, then refresh this screen." }
                }
            }
        }
    }
}

#[component]
fn BridgeRow(
    label: &'static str,
    treatment: &'static str,
    amount: String,
    #[props(default)] total: bool,
) -> Element {
    rsx! {
        tr { class: if total { "total-row" } else { "" },
            th { scope: "row", "{label}" }
            td { "{treatment}" }
            td { class: "numeric", "{amount}" }
        }
    }
}

#[component]
fn DifferenceItem(label: &'static str, amount: String) -> Element {
    rsx! {
        div {
            dt { "{label}" }
            dd { class: "numeric", "{amount}" }
        }
    }
}
