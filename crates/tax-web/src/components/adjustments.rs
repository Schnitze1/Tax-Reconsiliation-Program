use crate::{
    Mutation, WorkspaceCoordinator, WorkspaceState,
    api::WorkpaperError,
    components::shell::{ClientErrorPanel, aria_describedby, aria_invalid, show_client_error},
    view_models::{
        FeedbackKind, calculation_status_label, direction_label, effect_summary, origin_label,
        parse_nonnegative_amount, review_state_label,
    },
};
use dioxus::prelude::*;
use tax_contracts::{
    AdjustmentComponentDto, AdjustmentDirectionDto, AdjustmentKindDto, CalculationStatusDto,
    CreateAdjustmentGroupRequest, DependencyRevisionDto, DifferenceClassificationDto,
    TaxableDisposalTypeDto, ValueOriginDto,
};

const KIND_OPTIONS: [(AdjustmentKindDto, &str, &str); 9] = [
    (
        AdjustmentKindDto::AccountingDepreciation,
        "accounting_depreciation",
        "Accounting depreciation",
    ),
    (
        AdjustmentKindDto::TaxDepreciation,
        "tax_depreciation",
        "Tax depreciation",
    ),
    (
        AdjustmentKindDto::FinesAndPenalties,
        "fines_and_penalties",
        "Fines and penalties",
    ),
    (
        AdjustmentKindDto::Entertainment,
        "entertainment",
        "Entertainment",
    ),
    (
        AdjustmentKindDto::LeaveProvisions,
        "leave_provisions",
        "Leave provisions",
    ),
    (AdjustmentKindDto::Prepayments, "prepayments", "Prepayments"),
    (
        AdjustmentKindDto::AccountingDisposalGainLoss,
        "accounting_disposal_gain_loss",
        "Accounting disposal gain/loss",
    ),
    (
        AdjustmentKindDto::TaxableDisposalGainLoss,
        "taxable_disposal_gain_loss",
        "Taxable disposal gain/loss",
    ),
    (
        AdjustmentKindDto::OtherAdjustment,
        "other_adjustment",
        "Other adjustment",
    ),
];

#[derive(Debug, Clone, PartialEq)]
struct ComponentDraft {
    key: String,
    kind: AdjustmentKindDto,
    amount: String,
    direction: AdjustmentDirectionDto,
    classification: DifferenceClassificationDto,
    origin: ValueOriginDto,
    calculation_status: CalculationStatusDto,
    evidence_reference: String,
    disposal_type: TaxableDisposalTypeDto,
}

impl Default for ComponentDraft {
    fn default() -> Self {
        Self {
            key: "leg-1".to_owned(),
            kind: AdjustmentKindDto::OtherAdjustment,
            amount: String::new(),
            direction: AdjustmentDirectionDto::AddBack,
            classification: DifferenceClassificationDto::Timing,
            origin: ValueOriginDto::Manual,
            calculation_status: CalculationStatusDto::ManualEvidenceLinked,
            evidence_reference: String::new(),
            disposal_type: TaxableDisposalTypeDto::Capital,
        }
    }
}

#[component]
pub(crate) fn Adjustments(state: WorkspaceState) -> Element {
    let coordinator = use_context::<WorkspaceCoordinator>();
    let mut group_key = use_signal(String::new);
    let mut dependency_key = use_signal(|| "trial-balance".to_owned());
    let mut dependency_revision = use_signal(|| "0".to_owned());
    let mut components = use_signal(|| vec![ComponentDraft::default()]);
    let mut management_accepted = use_signal(|| false);
    let mut error = use_signal(|| None::<WorkpaperError>);
    let mut submitted_group_key = use_signal(|| None::<String>);

    use_effect(move || {
        let revision = state
            .engagement
            .read()
            .as_ref()
            .map_or(0, |engagement| engagement.trial_balance_revision);
        dependency_revision.set(revision.to_string());
    });

    use_effect(move || {
        let published_key = state.feedback.read().as_ref().and_then(|feedback| {
            if feedback.kind == FeedbackKind::Success {
                submitted_group_key().filter(|key| {
                    feedback
                        .message
                        .starts_with(&format!("Created adjustment group '{key}'"))
                })
            } else {
                None
            }
        });
        if published_key.is_some() {
            group_key.set(String::new());
            components.set(vec![ComponentDraft::default()]);
            management_accepted.set(false);
            submitted_group_key.set(None);
        }
    });

    let groups = state
        .engagement
        .read()
        .as_ref()
        .map(|engagement| engagement.adjustment_groups.clone())
        .unwrap_or_default();

    rsx! {
        section { class: "screen", aria_labelledby: "adjustments-title",
            div { class: "screen-heading",
                div {
                    p { class: "eyebrow", "Tax effect workpapers" }
                    h2 { id: "adjustments-title", "Adjustments" }
                    p { "Build a group from one or more component legs. Amounts stay nonnegative; direction supplies the signed tax effect and provenance stays visible through review." }
                }
                span { class: "revision-chip", "{groups.len()} groups" }
            }
            div { class: "guidance-banner", role: "note",
                span { aria_hidden: "true", "ⓘ" }
                div {
                    strong { "Authorship and acceptance are different" }
                    p { "Client management authors and accepts the treatment. An auditor or AI proposal is not management accepted merely because it is entered here. Leave acceptance off unless this complete group records a genuine client-management decision." }
                }
            }
            section { class: "panel", aria_labelledby: "group-editor-title",
                div { class: "panel-heading",
                    div {
                        h3 { id: "group-editor-title", "New adjustment group" }
                        p { class: "subtle", "The trial-balance dependency key and revision guard against silently accepting stale source data." }
                    }
                }
                div { class: "form-grid three-columns",
                    div { class: "form-field",
                        label { for: "group-key", "Group key" }
                        input {
                            id: "group-key",
                            r#type: "text",
                            placeholder: "e.g. depreciation",
                            value: group_key(),
                            aria_invalid: aria_invalid(&error.read(), "group-key"),
                            aria_describedby: aria_describedby(&error.read(), "group-key", "group-key-help", "adjustment-client-error"),
                            oninput: move |event| group_key.set(event.value()),
                        }
                        p { id: "group-key-help", class: "field-help", "Required unique group identifier." }
                    }
                    div { class: "form-field",
                        label { for: "dependency-key", "Dependency key" }
                        input {
                            id: "dependency-key",
                            r#type: "text",
                            value: dependency_key(),
                            aria_invalid: aria_invalid(&error.read(), "dependency-key"),
                            aria_describedby: aria_describedby(&error.read(), "dependency-key", "dependency-key-help", "adjustment-client-error"),
                            oninput: move |event| dependency_key.set(event.value()),
                        }
                        p { id: "dependency-key-help", class: "field-help", "Required dependency identifier, normally trial-balance." }
                    }
                    div { class: "form-field",
                        label { for: "dependency-revision", "Dependency revision" }
                        input {
                            id: "dependency-revision",
                            r#type: "text",
                            inputmode: "numeric",
                            value: dependency_revision(),
                            aria_invalid: aria_invalid(&error.read(), "dependency-revision"),
                            aria_describedby: aria_describedby(&error.read(), "dependency-revision", "dependency-revision-help", "adjustment-client-error"),
                            oninput: move |event| dependency_revision.set(event.value()),
                        }
                        p { id: "dependency-revision-help", class: "field-help", "Required nonnegative whole-number revision." }
                    }
                }
                div { class: "component-editor-heading",
                    div {
                        h4 { "Component legs" }
                        p { class: "subtle", "All nine adjustment kinds are supported. Add multiple legs where accounting and taxable treatments must remain separate." }
                    }
                    button {
                        r#type: "button",
                        class: "button secondary small",
                        onclick: move |_| {
                            let mut next = components();
                            let number = next.len() + 1;
                            next.push(ComponentDraft {
                                key: format!("leg-{number}"),
                                ..ComponentDraft::default()
                            });
                            components.set(next);
                        },
                        "+ Add component leg"
                    }
                }
                for (index, draft) in components.read().iter().cloned().enumerate() {
                    ComponentEditor { key: "component-{index}", index, draft, components, error }
                }
                div { class: "acceptance-box",
                    input {
                        id: "management-accepted",
                        r#type: "checkbox",
                        checked: management_accepted(),
                        onchange: move |event| management_accepted.set(event.checked()),
                    }
                    div {
                        label { for: "management-accepted", "Client management has accepted this complete group" }
                        p { "Optional and off by default. This workspace records the assertion without verifying the reviewer’s identity; it is not evidence of independent approval." }
                    }
                }
                div { class: "button-row",
                    button {
                        r#type: "button",
                        class: "button primary",
                        disabled: (state.busy)(),
                        onclick: move |_| {
                            error.set(None);
                            if group_key().trim().is_empty() {
                                show_client_error(error, WorkpaperError::client("group-key", "Group key is required."));
                                return;
                            }
                            if dependency_key().trim().is_empty() {
                                show_client_error(error, WorkpaperError::client("dependency-key", "Dependency key is required."));
                                return;
                            }
                            let revision = match dependency_revision().trim().parse::<u64>() {
                                Ok(value) => value,
                                Err(_) => {
                                    show_client_error(error, WorkpaperError::client(
                                        "dependency-revision",
                                        "Dependency revision must be a nonnegative whole number.",
                                    ));
                                    return;
                                }
                            };
                            let mut component_dtos = Vec::new();
                            for (index, draft) in components().iter().enumerate() {
                                if draft.key.trim().is_empty() {
                                    show_client_error(error, WorkpaperError::client(
                                        format!("component-key-{index}"),
                                        format!("Component leg {}: component key is required.", index + 1),
                                    ));
                                    return;
                                }
                                let amount = match parse_nonnegative_amount(&draft.amount) {
                                    Ok(amount) => amount,
                                    Err(message) => {
                                        show_client_error(error, WorkpaperError::client(
                                            format!("component-amount-{index}"),
                                            format!("Component leg {}: {message}", index + 1),
                                        ));
                                        return;
                                    }
                                };
                                component_dtos.push(AdjustmentComponentDto {
                                    key: draft.key.trim().to_owned(),
                                    kind: draft.kind,
                                    amount,
                                    direction: draft.direction,
                                    classification: draft.classification,
                                    origin: draft.origin,
                                    calculation_status: draft.calculation_status,
                                    evidence_reference: (!draft.evidence_reference.trim().is_empty())
                                        .then(|| draft.evidence_reference.trim().to_owned()),
                                    disposal_type: (draft.kind == AdjustmentKindDto::TaxableDisposalGainLoss)
                                        .then_some(draft.disposal_type),
                                });
                            }
                            let request_key = group_key().trim().to_owned();
                            let request = CreateAdjustmentGroupRequest {
                                key: request_key.clone(),
                                dependency: DependencyRevisionDto {
                                    key: dependency_key().trim().to_owned(),
                                    revision,
                                },
                                components: component_dtos,
                                management_accepted: management_accepted(),
                            };
                            submitted_group_key.set(Some(request_key));
                            coordinator.mutate(Mutation::CreateAdjustmentGroup(request));
                        },
                        if (state.busy)() { "Submitting…" } else { "Create adjustment group" }
                    }
                }
                if let Some(client_error) = error.read().clone() {
                    ClientErrorPanel { id: "adjustment-client-error", error: client_error }
                }
            }
            section { class: "panel", aria_labelledby: "current-groups-title",
                div { class: "panel-heading",
                    div {
                        h3 { id: "current-groups-title", "Current groups and review state" }
                        p { class: "subtle", "Signed effects, origins and evidence remain attached to every leg. Review labels are read from the API, not inferred from authorship." }
                    }
                }
                if groups.is_empty() {
                    div { class: "empty-state compact",
                        h4 { "No adjustment groups yet" }
                        p { "Create a group above. Unaccepted auditor proposals will appear as Unreviewed — not management accepted." }
                    }
                } else {
                    div { class: "table-scroll",
                        table { class: "data-table adjustments-table",
                            caption { "Current adjustment components with signed effect, provenance and review state" }
                            thead {
                                tr {
                                    th { scope: "col", "Group / review" }
                                    th { scope: "col", "Component / kind" }
                                    th { scope: "col", class: "numeric", "Signed effect" }
                                    th { scope: "col", "Classification" }
                                    th { scope: "col", "Origin / calculation" }
                                    th { scope: "col", "Evidence / disposal" }
                                    th { scope: "col", "Dependency" }
                                }
                            }
                            tbody {
                                for group in groups.iter() {
                                    for component in group.components.iter() {
                                        tr { key: "{group.key}-{component.key}",
                                            th { scope: "row",
                                                span { class: "account-code", "{group.key}" }
                                                span { class: "table-secondary", "{review_state_label(group.review_state)}" }
                                            }
                                            td {
                                                strong { "{component.key}" }
                                                span { class: "table-secondary", "{kind_label(component.kind)}" }
                                            }
                                            td { class: "numeric signed-effect", "{effect_summary(component.direction, &component.amount)}" }
                                            td { "{classification_label(component.classification)}" }
                                            td {
                                                "{origin_label(component.origin)}"
                                                span { class: "table-secondary", "{calculation_status_label(component.calculation_status)}" }
                                            }
                                            td {
                                                "{component.evidence_reference.as_deref().unwrap_or(\"Not provided\")}"
                                                if let Some(disposal) = component.disposal_type {
                                                    span { class: "table-secondary", "{disposal_label(disposal)}" }
                                                }
                                            }
                                            td { "{group.dependency.key} · revision {group.dependency.revision}" }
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

#[component]
fn ComponentEditor(
    index: usize,
    draft: ComponentDraft,
    components: Signal<Vec<ComponentDraft>>,
    error: Signal<Option<WorkpaperError>>,
) -> Element {
    rsx! {
        fieldset { class: "component-fieldset",
            legend { "Component leg {index + 1}" }
            div { class: "component-actions",
                if components.read().len() > 1 {
                    button {
                        r#type: "button",
                        class: "button danger-link small",
                        onclick: move |_| {
                            let mut next = components();
                            next.remove(index);
                            components.set(next);
                        },
                        "Remove leg {index + 1}"
                    }
                }
            }
            div { class: "form-grid three-columns",
                div { class: "form-field",
                    label { for: "component-key-{index}", "Component key" }
                    input {
                        id: "component-key-{index}",
                        r#type: "text",
                        value: draft.key.clone(),
                        aria_invalid: aria_invalid(&error.read(), &format!("component-key-{index}")),
                        aria_describedby: aria_describedby(&error.read(), &format!("component-key-{index}"), &format!("component-key-{index}-help"), "adjustment-client-error"),
                        oninput: move |event| update_component(components, index, |draft| draft.key = event.value()),
                    }
                    p { id: "component-key-{index}-help", class: "field-help", "Required unique key within this adjustment group." }
                }
                div { class: "form-field",
                    label { for: "component-kind-{index}", "Adjustment kind" }
                    select {
                        id: "component-kind-{index}",
                        value: kind_value(draft.kind),
                        onchange: move |event| update_component(components, index, |draft| {
                            draft.kind = parse_kind(&event.value());
                        }),
                        for (kind, value, label) in KIND_OPTIONS {
                            option { key: "{value}", value, selected: kind == draft.kind, "{label}" }
                        }
                    }
                }
                div { class: "form-field",
                    label { for: "component-amount-{index}", "Nonnegative exact amount" }
                    input {
                        id: "component-amount-{index}",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: draft.amount.clone(),
                        aria_invalid: aria_invalid(&error.read(), &format!("component-amount-{index}")),
                        aria_describedby: aria_describedby(&error.read(), &format!("component-amount-{index}"), &format!("component-amount-{index}-help"), "adjustment-client-error"),
                        oninput: move |event| update_component(components, index, |draft| draft.amount = event.value()),
                    }
                    p { id: "component-amount-{index}-help", class: "field-help", "Required nonnegative exact decimal. No thousands separators; direction determines the sign." }
                }
                div { class: "form-field",
                    label { for: "component-direction-{index}", "Direction" }
                    select {
                        id: "component-direction-{index}",
                        value: if draft.direction == AdjustmentDirectionDto::AddBack { "add_back" } else { "deduction" },
                        onchange: move |event| update_component(components, index, |draft| {
                            draft.direction = if event.value() == "deduction" { AdjustmentDirectionDto::Deduction } else { AdjustmentDirectionDto::AddBack };
                        }),
                        option { value: "add_back", "{direction_label(AdjustmentDirectionDto::AddBack)}" }
                        option { value: "deduction", "{direction_label(AdjustmentDirectionDto::Deduction)}" }
                    }
                }
                div { class: "form-field",
                    label { for: "component-classification-{index}", "Difference classification" }
                    select {
                        id: "component-classification-{index}",
                        value: classification_value(draft.classification),
                        onchange: move |event| update_component(components, index, |draft| {
                            draft.classification = parse_classification(&event.value());
                        }),
                        option { value: "permanent", "Permanent" }
                        option { value: "timing", "Timing" }
                        option { value: "capital", "Capital" }
                        option { value: "non_assessable", "Non-assessable" }
                    }
                }
                if draft.kind == AdjustmentKindDto::TaxableDisposalGainLoss {
                    div { class: "form-field",
                        label { for: "component-disposal-{index}", "Taxable disposal type" }
                        select {
                            id: "component-disposal-{index}",
                            value: disposal_value(draft.disposal_type),
                            onchange: move |event| update_component(components, index, |draft| {
                                draft.disposal_type = parse_disposal(&event.value());
                            }),
                            option { value: "capital", "Capital" }
                            option { value: "depreciating_asset_balancing", "Depreciating asset balancing" }
                            option { value: "revenue_asset", "Revenue asset" }
                        }
                    }
                }
                div { class: "form-field",
                    label { for: "component-origin-{index}", "Value origin" }
                    select {
                        id: "component-origin-{index}",
                        value: origin_value(draft.origin),
                        onchange: move |event| update_component(components, index, |draft| {
                            draft.origin = parse_origin(&event.value());
                        }),
                        option { value: "manual", "Manually entered" }
                        option { value: "imported", "Imported" }
                        option { value: "ocr_assisted", "OCR-assisted" }
                        option { value: "ai_proposed", "AI proposed — review required" }
                        option { value: "deterministic_calculation", "Deterministic system calculation" }
                    }
                }
                div { class: "form-field",
                    label { for: "component-calculation-{index}", "Calculation status" }
                    select {
                        id: "component-calculation-{index}",
                        value: if draft.calculation_status == CalculationStatusDto::SystemCalculated { "system_calculated" } else { "manual_evidence_linked" },
                        onchange: move |event| update_component(components, index, |draft| {
                            draft.calculation_status = if event.value() == "system_calculated" { CalculationStatusDto::SystemCalculated } else { CalculationStatusDto::ManualEvidenceLinked };
                        }),
                        option { value: "manual_evidence_linked", "Manual amount with linked evidence" }
                        option { value: "system_calculated", "System calculated" }
                    }
                }
                div { class: "form-field span-two",
                    label { for: "component-evidence-{index}", "Evidence reference" }
                    input { id: "component-evidence-{index}", r#type: "text", placeholder: "Workpaper or evidence reference", value: draft.evidence_reference.clone(), oninput: move |event| update_component(components, index, |draft| draft.evidence_reference = event.value()) }
                    p { class: "field-help", "Blank means not provided. Manual evidence-linked provenance requires a reference; API validation errors are shown without partial group creation." }
                }
            }
        }
    }
}

fn update_component(
    mut components: Signal<Vec<ComponentDraft>>,
    index: usize,
    update: impl FnOnce(&mut ComponentDraft),
) {
    let mut next = components();
    if let Some(component) = next.get_mut(index) {
        update(component);
        components.set(next);
    }
}

fn kind_value(kind: AdjustmentKindDto) -> &'static str {
    KIND_OPTIONS
        .iter()
        .find(|(candidate, _, _)| *candidate == kind)
        .map_or("other_adjustment", |(_, value, _)| *value)
}

fn parse_kind(value: &str) -> AdjustmentKindDto {
    KIND_OPTIONS
        .iter()
        .find(|(_, candidate, _)| *candidate == value)
        .map_or(AdjustmentKindDto::OtherAdjustment, |(kind, _, _)| *kind)
}

pub(crate) fn kind_label(kind: AdjustmentKindDto) -> &'static str {
    KIND_OPTIONS
        .iter()
        .find(|(candidate, _, _)| *candidate == kind)
        .map_or("Other adjustment", |(_, _, label)| *label)
}

fn classification_value(classification: DifferenceClassificationDto) -> &'static str {
    match classification {
        DifferenceClassificationDto::Permanent => "permanent",
        DifferenceClassificationDto::Timing => "timing",
        DifferenceClassificationDto::Capital => "capital",
        DifferenceClassificationDto::NonAssessable => "non_assessable",
    }
}

fn parse_classification(value: &str) -> DifferenceClassificationDto {
    match value {
        "permanent" => DifferenceClassificationDto::Permanent,
        "capital" => DifferenceClassificationDto::Capital,
        "non_assessable" => DifferenceClassificationDto::NonAssessable,
        _ => DifferenceClassificationDto::Timing,
    }
}

fn classification_label(classification: DifferenceClassificationDto) -> &'static str {
    match classification {
        DifferenceClassificationDto::Permanent => "Permanent",
        DifferenceClassificationDto::Timing => "Timing",
        DifferenceClassificationDto::Capital => "Capital",
        DifferenceClassificationDto::NonAssessable => "Non-assessable",
    }
}

fn origin_value(origin: ValueOriginDto) -> &'static str {
    match origin {
        ValueOriginDto::Manual => "manual",
        ValueOriginDto::Imported => "imported",
        ValueOriginDto::OcrAssisted => "ocr_assisted",
        ValueOriginDto::AiProposed => "ai_proposed",
        ValueOriginDto::DeterministicCalculation => "deterministic_calculation",
    }
}

fn parse_origin(value: &str) -> ValueOriginDto {
    match value {
        "imported" => ValueOriginDto::Imported,
        "ocr_assisted" => ValueOriginDto::OcrAssisted,
        "ai_proposed" => ValueOriginDto::AiProposed,
        "deterministic_calculation" => ValueOriginDto::DeterministicCalculation,
        _ => ValueOriginDto::Manual,
    }
}

fn disposal_value(disposal: TaxableDisposalTypeDto) -> &'static str {
    match disposal {
        TaxableDisposalTypeDto::Capital => "capital",
        TaxableDisposalTypeDto::DepreciatingAssetBalancing => "depreciating_asset_balancing",
        TaxableDisposalTypeDto::RevenueAsset => "revenue_asset",
    }
}

fn parse_disposal(value: &str) -> TaxableDisposalTypeDto {
    match value {
        "depreciating_asset_balancing" => TaxableDisposalTypeDto::DepreciatingAssetBalancing,
        "revenue_asset" => TaxableDisposalTypeDto::RevenueAsset,
        _ => TaxableDisposalTypeDto::Capital,
    }
}

fn disposal_label(disposal: TaxableDisposalTypeDto) -> &'static str {
    match disposal {
        TaxableDisposalTypeDto::Capital => "Capital disposal",
        TaxableDisposalTypeDto::DepreciatingAssetBalancing => "Depreciating asset balancing",
        TaxableDisposalTypeDto::RevenueAsset => "Revenue asset",
    }
}
