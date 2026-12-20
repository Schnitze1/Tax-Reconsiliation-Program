use crate::{
    Mutation, WorkspaceCoordinator, WorkspaceState,
    api::WorkpaperError,
    components::shell::{ClientErrorPanel, aria_describedby, aria_invalid, show_client_error},
    tech_demo_mode,
    view_models::{
        bre_ratio_display, bre_status_icon, bre_status_label, parse_optional_decimal,
        reconciliation_warning,
    },
};
use dioxus::prelude::*;
use tax_contracts::{BreAssessmentRequest, BreStatusDto};

#[component]
pub(crate) fn Bre(state: WorkspaceState) -> Element {
    let coordinator = use_context::<WorkspaceCoordinator>();
    let mut aggregated_turnover = use_signal(String::new);
    let mut assessable_income = use_signal(String::new);
    let mut passive_income = use_signal(String::new);
    let mut corporate_entity = use_signal(|| None::<bool>);
    let mut aggregation_complete = use_signal(|| None::<bool>);
    let mut classification_complete = use_signal(|| None::<bool>);
    let mut error = use_signal(|| None::<WorkpaperError>);

    use_effect(move || {
        if tech_demo_mode() {
            aggregated_turnover.set("951071".to_owned());
            assessable_income.set("558617".to_owned());
            passive_income.set("19657".to_owned());
            corporate_entity.set(Some(true));
            aggregation_complete.set(Some(true));
            classification_complete.set(Some(true));
        }
    });

    let assessment = state
        .engagement
        .read()
        .as_ref()
        .map(|engagement| engagement.bre_assessment.clone());
    let rule_pack_label = assessment.as_ref().map_or_else(
        || "Draft base rate entity rules".to_owned(),
        |assessment| assessment_rule_pack_label(&assessment.rule_version),
    );

    rsx! {
        section { class: "screen", aria_labelledby: "bre-title",
            div { class: "screen-heading",
                div {
                    p { class: "eyebrow", "{rule_pack_label}" }
                    h2 { id: "bre-title", "BRE assessment" }
                    p { "Provide statutory evidence without turning an unknown answer into No. The rule engine returns a decisive outcome only when scope and evidence support one." }
                }
                if let Some(assessment) = assessment.as_ref() {
                    span { class: status_class(assessment.status),
                        span { aria_hidden: "true", "{bre_status_icon(assessment.status)}" }
                        " {bre_status_label(assessment.status)}"
                    }
                }
            }
            div { class: "two-column bre-layout",
                section { class: "panel", aria_labelledby: "bre-input-title",
                    div { class: "panel-heading",
                        div {
                            h3 { id: "bre-input-title", "Statutory inputs" }
                            p { class: "subtle", "Amounts are optional until evidence is available. Blank means Not provided; malformed exact decimals are rejected before submission." }
                        }
                    }
                    div { class: "form-field",
                        label { for: "bre-turnover", "Aggregated turnover (optional exact decimal)" }
                        input {
                            id: "bre-turnover",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: "Not provided",
                            value: aggregated_turnover(),
                            aria_invalid: aria_invalid(&error.read(), "bre-turnover"),
                            aria_describedby: aria_describedby(&error.read(), "bre-turnover", "bre-turnover-help", "bre-client-error"),
                            oninput: move |event| aggregated_turnover.set(event.value()),
                        }
                        p { id: "bre-turnover-help", class: "field-help", "Optional exact decimal; blank means Not provided." }
                    }
                    div { class: "form-field",
                        label { for: "bre-assessable", "Assessable income (optional exact decimal)" }
                        input {
                            id: "bre-assessable",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: "Not provided",
                            value: assessable_income(),
                            aria_invalid: aria_invalid(&error.read(), "bre-assessable"),
                            aria_describedby: aria_describedby(&error.read(), "bre-assessable", "bre-assessable-help", "bre-client-error"),
                            oninput: move |event| assessable_income.set(event.value()),
                        }
                        p { id: "bre-assessable-help", class: "field-help", "Optional exact decimal; blank means Not provided." }
                    }
                    div { class: "form-field",
                        label { for: "bre-passive", "BRE passive income (optional exact decimal)" }
                        input {
                            id: "bre-passive",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: "Not provided",
                            value: passive_income(),
                            aria_invalid: aria_invalid(&error.read(), "bre-passive"),
                            aria_describedby: aria_describedby(&error.read(), "bre-passive", "bre-passive-help", "bre-client-error"),
                            oninput: move |event| passive_income.set(event.value()),
                        }
                        p { id: "bre-passive-help", class: "field-help", "Optional exact decimal; blank means Not provided." }
                    }
                    ConfirmationSelect {
                        id: "bre-corporate",
                        label: "Corporate tax entity confirmed",
                        value: corporate_entity,
                        onchange: move |value| corporate_entity.set(value),
                    }
                    ConfirmationSelect {
                        id: "bre-aggregation",
                        label: "Aggregation complete",
                        value: aggregation_complete,
                        onchange: move |value| aggregation_complete.set(value),
                    }
                    ConfirmationSelect {
                        id: "bre-classification",
                        label: "Passive-income classification complete",
                        value: classification_complete,
                        onchange: move |value| classification_complete.set(value),
                    }
                    div { class: "button-row",
                        button {
                            r#type: "button",
                            class: "button primary",
                            disabled: (state.busy)(),
                            onclick: move |_| {
                                error.set(None);
                                let turnover = match parse_optional_decimal(&aggregated_turnover()) {
                                    Ok(value) => value,
                                    Err(message) => {
                                        show_client_error(error, WorkpaperError::client("bre-turnover", format!("Aggregated turnover: {message}")));
                                        return;
                                    }
                                };
                                let assessable = match parse_optional_decimal(&assessable_income()) {
                                    Ok(value) => value,
                                    Err(message) => {
                                        show_client_error(error, WorkpaperError::client("bre-assessable", format!("Assessable income: {message}")));
                                        return;
                                    }
                                };
                                let passive = match parse_optional_decimal(&passive_income()) {
                                    Ok(value) => value,
                                    Err(message) => {
                                        show_client_error(error, WorkpaperError::client("bre-passive", format!("BRE passive income: {message}")));
                                        return;
                                    }
                                };
                                coordinator.mutate(Mutation::AssessBre(BreAssessmentRequest {
                                    aggregated_turnover: turnover,
                                    assessable_income: assessable,
                                    bre_passive_income: passive,
                                    corporate_tax_entity_confirmed: corporate_entity(),
                                    aggregation_complete: aggregation_complete(),
                                    passive_income_classification_complete: classification_complete(),
                                    period: None,
                                    group_status: None,
                                }));
                            },
                            if (state.busy)() { "Assessing…" } else { "Submit BRE assessment" }
                        }
                    }
                    if let Some(client_error) = error.read().clone() {
                        ClientErrorPanel { id: "bre-client-error", error: client_error }
                    }
                }
                div {
                    if let Some(assessment) = assessment.as_ref() {
                        section { class: "panel assessment-result", aria_labelledby: "bre-result-title", aria_live: "polite",
                            p { class: "eyebrow", "Current assessment" }
                            div { class: "assessment-status",
                                span { class: "assessment-icon", aria_hidden: "true", "{bre_status_icon(assessment.status)}" }
                                div {
                                    h3 { id: "bre-result-title", "{bre_status_label(assessment.status)}" }
                                    p { "{assessment.rule_version}" }
                                }
                            }
                            dl { class: "detail-list",
                                div {
                                    dt { "Passive-income ratio" }
                                    dd { class: "numeric", "{bre_ratio_display(assessment)}" }
                                }
                                div {
                                    dt { "Numeric rate conclusion" }
                                    dd {
                                        if matches!(assessment.status, BreStatusDto::Eligible | BreStatusDto::Ineligible) {
                                            "Available in Reconciliation only when the bridge is complete."
                                        } else {
                                            "Not available for this unresolved outcome."
                                        }
                                    }
                                }
                            }
                            h4 { "Reasons" }
                            if assessment.reasons.is_empty() {
                                p { class: "subtle", "No reasons supplied." }
                            } else {
                                ul { class: "reason-list",
                                    for reason in assessment.reasons.iter() {
                                        li { key: "{reason}", "{reason}" }
                                    }
                                }
                            }
                            h4 { "Missing fields" }
                            if assessment.missing_fields.is_empty() {
                                p { class: "success-text", "✓ No missing fields reported." }
                            } else {
                                ul { class: "missing-list",
                                    for field in assessment.missing_fields.iter() {
                                        li { key: "{field}", span { aria_hidden: "true", "? " }, "{field.replace('_', \" \")}" }
                                    }
                                }
                            }
                        }
                    } else {
                        div { class: "empty-state",
                            h3 { "Assessment unavailable" }
                            p { "Refresh the local engagement to load the current BRE state." }
                        }
                    }
                    div { class: "warning-note",
                        strong { "Rate comparisons are conditional" }
                        p { "A 25% or 30% prima-facie amount appears only for a decisive BRE outcome and a complete reconciliation. The ratio above is display metadata, not the legal threshold calculation." }
                        p { "{reconciliation_warning()}" }
                    }
                }
            }
        }
    }
}

fn assessment_rule_pack_label(rule_version: &str) -> String {
    let year = rule_version
        .strip_prefix("au-bre-")
        .and_then(|version| version.strip_suffix("-draft"))
        .unwrap_or(rule_version);
    format!("Draft {year} base rate entity rules")
}

#[component]
fn ConfirmationSelect(
    id: &'static str,
    label: &'static str,
    value: Signal<Option<bool>>,
    onchange: EventHandler<Option<bool>>,
) -> Element {
    rsx! {
        div { class: "form-field",
            label { for: id, "{label}" }
            select {
                id,
                value: confirmation_value(value()),
                onchange: move |event| {
                    let parsed = match event.value().as_str() {
                        "yes" => Some(true),
                        "no" => Some(false),
                        _ => None,
                    };
                    onchange.call(parsed);
                },
                option { value: "not_provided", "Not provided" }
                option { value: "yes", "Yes" }
                option { value: "no", "No" }
            }
            p { class: "field-help", "Not provided is unknown and is never conflated with No." }
        }
    }
}

fn confirmation_value(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not_provided",
    }
}

fn status_class(status: BreStatusDto) -> &'static str {
    match status {
        BreStatusDto::Eligible => "status-badge success",
        BreStatusDto::Ineligible => "status-badge danger",
        BreStatusDto::InsufficientEvidence => "status-badge warning",
        BreStatusDto::Unsupported => "status-badge neutral",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assessment_rule_pack_label_tracks_version_for_mixed_engagement_year() {
        assert_eq!(
            assessment_rule_pack_label("au-bre-2024-25-draft"),
            "BASE RATE ENTITY · DRAFT 2024-25 RULE PACK"
        );
    }

    #[test]
    fn assessment_rule_pack_label_matches_both_registered_versions() {
        assert_eq!(
            assessment_rule_pack_label("au-bre-2024-25-draft"),
            "BASE RATE ENTITY · DRAFT 2024-25 RULE PACK"
        );
        assert_eq!(
            assessment_rule_pack_label("au-bre-2025-26-draft"),
            "BASE RATE ENTITY · DRAFT 2025-26 RULE PACK"
        );
    }
}
