use crate::{
    WorkspaceState,
    components::adjustments::kind_label,
    view_models::{calculation_status_label, origin_label, review_state_label},
};
use dioxus::prelude::*;

#[component]
pub(crate) fn Review(state: WorkspaceState) -> Element {
    let groups = state
        .engagement
        .read()
        .as_ref()
        .map(|engagement| engagement.adjustment_groups.clone())
        .unwrap_or_default();

    rsx! {
        section { class: "screen", aria_labelledby: "review-title",
            div { class: "screen-heading",
                div {
                    p { class: "eyebrow", "Independence and authorship" }
                    h2 { id: "review-title", "Review" }
                    p { "Inspect the recorded treatment, provenance and dependency state. This screen is read-only. Management acceptance is recorded in Adjustments and remains unattributed until a verified approval workflow is available." }
                }
                span { class: "revision-chip", "Read-only" }
            }
            div { class: "review-explainer two-column",
                article { class: "panel role-panel management",
                    span { class: "role-icon", aria_hidden: "true", "M" }
                    h3 { "Client management" }
                    p { "Owns and accepts the accounting and tax treatment. Acceptance applies to the complete group and binds to its recorded dependency revision. A changed trial-balance dependency can make an accepted group stale. Production requires attributed client-management acceptance." }
                    p { class: "field-help", "The management_accepted flag records the dependency transition only. It is not identity evidence or attributed management approval." }
                }
                article { class: "panel role-panel auditor",
                    span { class: "role-icon", aria_hidden: "true", "A" }
                    h3 { "Auditor, OCR or AI proposals" }
                    p { "May supply proposed components, evidence references and review comments. Their origin remains visible. A proposal is Unreviewed until the local demo records an acceptance assertion to demonstrate the transition. Production acceptance instead requires an attributed client-management workflow." }
                    p { class: "field-help", "No Accept, Approve or self-approval controls are provided on this read-only screen. Local acceptance assertions are not evidence of statutory independence or legal compliance." }
                }
            }
            section { class: "panel", aria_labelledby: "review-groups-title",
                div { class: "panel-heading",
                    div {
                        h3 { id: "review-groups-title", "Current groups" }
                        p { class: "subtle", "Origin, calculation status, evidence and review labels are shown exactly as workflow information, never hidden by a colour-only status." }
                    }
                }
                if groups.is_empty() {
                    div { class: "empty-state compact",
                        h4 { "No groups to review" }
                        p { "Create an adjustment group first. If the local acceptance assertion is left off, the new group will remain explicitly unreviewed." }
                    }
                } else {
                    for group in groups.iter() {
                        article { class: "review-group", key: "{group.key}",
                            div { class: "review-group-header",
                                div {
                                    p { class: "eyebrow", "ADJUSTMENT GROUP" }
                                    h4 { "{group.key}" }
                                }
                                span { class: review_class(group.review_state),
                                    span { aria_hidden: "true", "{review_icon(group.review_state)}" }
                                    " {review_state_label(group.review_state)}"
                                }
                            }
                            dl { class: "detail-list review-dependencies",
                                div {
                                    dt { "Current dependency" }
                                    dd { "{group.dependency.key} · revision {group.dependency.revision}" }
                                }
                                div {
                                    dt { "Accepted dependency" }
                                    dd {
                                        if let Some(accepted) = group.accepted_dependency.as_ref() {
                                            "{accepted.key} · revision {accepted.revision}"
                                        } else {
                                            "Not recorded — no local management-acceptance assertion"
                                        }
                                    }
                                }
                            }
                            div { class: "table-scroll",
                                table { class: "data-table",
                                    caption { "Components in adjustment group {group.key}" }
                                    thead {
                                        tr {
                                            th { scope: "col", "Component" }
                                            th { scope: "col", "Kind" }
                                            th { scope: "col", "Origin" }
                                            th { scope: "col", "Calculation" }
                                            th { scope: "col", "Evidence" }
                                        }
                                    }
                                    tbody {
                                        for component in group.components.iter() {
                                            tr { key: "{component.key}",
                                                th { scope: "row", "{component.key}" }
                                                td { "{kind_label(component.kind)}" }
                                                td { "{origin_label(component.origin)}" }
                                                td { "{calculation_status_label(component.calculation_status)}" }
                                                td { "{component.evidence_reference.as_deref().unwrap_or(\"Not provided\")}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn review_icon(state: tax_contracts::ReviewStateDto) -> &'static str {
    match state {
        tax_contracts::ReviewStateDto::Accepted => "✓",
        tax_contracts::ReviewStateDto::Rejected => "✕",
        tax_contracts::ReviewStateDto::Unreviewed
        | tax_contracts::ReviewStateDto::Modified
        | tax_contracts::ReviewStateDto::Stale => "•",
    }
}

fn review_class(state: tax_contracts::ReviewStateDto) -> &'static str {
    match state {
        tax_contracts::ReviewStateDto::Accepted => "status-badge success",
        tax_contracts::ReviewStateDto::Rejected => "status-badge danger",
        tax_contracts::ReviewStateDto::Unreviewed
        | tax_contracts::ReviewStateDto::Modified
        | tax_contracts::ReviewStateDto::Stale => "status-badge warning",
    }
}
