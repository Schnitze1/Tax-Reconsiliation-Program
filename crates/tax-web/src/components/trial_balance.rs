use crate::{
    EXAMPLE_TRIAL_BALANCE_CSV, Mutation, VERA_VALENTA_TRIAL_BALANCE_CSV, WorkspaceCoordinator,
    WorkspaceState,
    api::WorkpaperError,
    components::shell::{ClientErrorPanel, aria_describedby, aria_invalid, show_client_error},
    tech_demo_mode,
    view_models::{
        disposition_status_icon, disposition_status_label, format_normalised_amount,
        format_optional_money, format_source_amount,
    },
};
use dioxus::prelude::*;
use tax_contracts::{
    DispositionStatusDto, DispositionUpdateDto, GstBasisDto, ImportTrialBalanceRequest,
    UpdateDispositionsRequest,
};

#[derive(Debug, Clone, PartialEq)]
struct DispositionDraft {
    account_code: String,
    status: DispositionStatusDto,
    canonical_account_code: String,
    reason: String,
}

#[component]
pub(crate) fn TrialBalance(state: WorkspaceState) -> Element {
    let coordinator = use_context::<WorkspaceCoordinator>();
    let mut csv = use_signal(String::new);
    let mut editor_note = use_signal(|| None::<String>);
    let mut error = use_signal(|| None::<WorkpaperError>);
    let mut drafts = use_signal(Vec::<DispositionDraft>::new);
    let mut edited_revision = use_signal(|| 0_u64);

    use_effect(move || {
        let snapshot = state
            .engagement
            .read()
            .as_ref()
            .and_then(|engagement| engagement.trial_balance.clone());
        edited_revision.set(snapshot.as_ref().map_or(0, |value| value.revision));
        drafts.set(
            snapshot
                .map(|trial_balance| {
                    trial_balance
                        .accounts
                        .iter()
                        .map(|account| DispositionDraft {
                            account_code: account.account_code.clone(),
                            status: account.disposition.status,
                            canonical_account_code: account
                                .disposition
                                .canonical_account_code
                                .clone()
                                .unwrap_or_default(),
                            reason: account.disposition.reason.clone().unwrap_or_default(),
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        );
    });

    let trial_balance = state
        .engagement
        .read()
        .as_ref()
        .and_then(|engagement| engagement.trial_balance.clone());

    rsx! {
        section { class: "screen", aria_labelledby: "trial-balance-title",
            div { class: "screen-heading",
                div {
                    p { class: "eyebrow", "Source ledger" }
                    h2 { id: "trial-balance-title", "Trial balance" }
                    p { "Import exact decimal source values, then resolve every account in one atomic disposition batch. Reimporting starts a new revision and resets imported dispositions." }
                }
                span { class: "revision-chip", "Revision {trial_balance.as_ref().map_or(0, |value| value.revision)}" }
            }
            section { class: "panel import-panel", aria_labelledby: "csv-import-title",
                div { class: "panel-heading",
                    div {
                        h3 { id: "csv-import-title", "CSV import" }
                        p { class: "subtle", "Required basis: GST-exclusive. Unit and comparative values are read from the CSV, not inferred." }
                    }
                    span { class: "basis-badge", "GST exclusive" }
                }
                div { class: "form-field",
                    label { for: "trial-balance-csv", "Trial-balance CSV" }
                    textarea {
                        id: "trial-balance-csv",
                        rows: "10",
                        spellcheck: "false",
                        placeholder: "account_code,description,section,current_amount,comparative_amount,unit,note_reference",
                        value: csv(),
                        aria_invalid: aria_invalid(&error.read(), "trial-balance-csv"),
                        aria_describedby: aria_describedby(&error.read(), "trial-balance-csv", "trial-balance-csv-help", "trial-balance-client-error"),
                        oninput: move |event| csv.set(event.value()),
                    }
                    p { id: "trial-balance-csv-help", class: "field-help", "Use exact decimal strings without thousands separators. Pasting or inserting the example does not submit anything." }
                }
                div { class: "button-row",
                    button {
                        r#type: "button",
                        class: "button secondary",
                        disabled: (state.busy)(),
                        onclick: move |_| {
                            let (fixture, note) = if tech_demo_mode() {
                                (VERA_VALENTA_TRIAL_BALANCE_CSV, "Vera sample CSV inserted into the editor only. Review it, then choose Import CSV to send it.")
                            } else {
                                (EXAMPLE_TRIAL_BALANCE_CSV, "Example fixture inserted into the editor only. Review it, then choose Import CSV to send it.")
                            };
                            csv.set(fixture.to_owned());
                            editor_note.set(Some(note.to_owned()));
                            error.set(None);
                        },
                        "Insert sample CSV"
                    }
                    button {
                        r#type: "button",
                        class: "button primary",
                        disabled: (state.busy)() || csv().trim().is_empty(),
                        onclick: move |_| {
                            error.set(None);
                            editor_note.set(None);
                            if csv().trim().is_empty() {
                                show_client_error(error, WorkpaperError::client(
                                    "trial-balance-csv",
                                    "Trial-balance CSV is required before import.",
                                ));
                                return;
                            }
                            coordinator.mutate(Mutation::ImportTrialBalance(ImportTrialBalanceRequest {
                                csv: csv(),
                                gst_basis: GstBasisDto::Exclusive,
                            }));
                        },
                        if (state.busy)() { "Working…" } else { "Import CSV" }
                    }
                }
                if let Some(message) = editor_note.read().clone() {
                    div { class: "success-note", role: "status",
                        strong { "✓ Editor only — not imported" }
                        p { "{message}" }
                    }
                }
                if let Some(client_error) = error.read().clone() {
                    ClientErrorPanel { id: "trial-balance-client-error", error: client_error }
                }
            }
            if let Some(trial_balance) = trial_balance {
                section { class: "panel", aria_labelledby: "source-grid-title",
                    div { class: "panel-heading",
                        div {
                            h3 { id: "source-grid-title", "Source and normalised values" }
                            p { class: "subtle", "Source values retain their original units. Normalised values are AUD with canonical income/expense signs." }
                        }
                        span { class: if trial_balance.completeness.is_complete { "status-badge success" } else { "status-badge warning" },
                            if trial_balance.completeness.is_complete { "✓ Complete" } else { "• Dispositions unresolved" }
                        }
                    }
                    div { class: "table-scroll",
                        table { class: "data-table source-table",
                            caption { "Imported trial-balance source amounts, normalised amounts and current dispositions" }
                            thead {
                                tr {
                                    th { scope: "col", "Account" }
                                    th { scope: "col", "Section" }
                                    th { scope: "col", class: "numeric", "Current source" }
                                    th { scope: "col", class: "numeric", "Current normalised" }
                                    th { scope: "col", class: "numeric", "Comparative source" }
                                    th { scope: "col", class: "numeric", "Comparative normalised" }
                                    th { scope: "col", "Note" }
                                    th { scope: "col", "Disposition" }
                                }
                            }
                            tbody {
                                for account in trial_balance.accounts.iter() {
                                    tr { key: "{account.account_code}",
                                        th { scope: "row",
                                            span { class: "account-code", "{account.account_code}" }
                                            span { class: "account-description", "{account.description}" }
                                        }
                                        td { "{account.section:?}" }
                                        td { class: "numeric", "{format_source_amount(&account.current_source_amount, trial_balance.unit)}" }
                                        td { class: "numeric", "{format_normalised_amount(&account.current_amount, \"AUD\")}" }
                                        td { class: "numeric",
                                            if let Some(value) = account.comparative_source_amount.as_ref() {
                                                "{format_source_amount(value, trial_balance.unit)}"
                                            } else {
                                                "Not provided"
                                            }
                                        }
                                        td { class: "numeric", "{format_optional_money(account.comparative_amount.as_ref(), \"AUD\")}" }
                                        td { "{account.note_reference.as_deref().unwrap_or(\"Not provided\")}" }
                                        td {
                                            span { class: "status-badge neutral",
                                                span { aria_hidden: "true", "{disposition_status_icon(account.disposition.status)}" }
                                                " {disposition_status_label(account.disposition.status)}"
                                            }
                                            if let Some(code) = account.disposition.canonical_account_code.as_ref() {
                                                span { class: "table-secondary", "{code}" }
                                            }
                                            if let Some(reason) = account.disposition.reason.as_ref() {
                                                span { class: "table-secondary", "{reason}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    p { class: "table-footnote", "Included: {trial_balance.completeness.included_count} · Excluded: {trial_balance.completeness.excluded_count} · Unresolved: {trial_balance.completeness.unresolved_account_codes.len()}" }
                }
                section { class: "panel", aria_labelledby: "disposition-title",
                    div { class: "panel-heading",
                        div {
                            h3 { id: "disposition-title", "Account disposition batch" }
                            p { class: "subtle", "Every row is submitted with the revision being edited. The API rejects stale batches and rejects the whole batch if any row is invalid." }
                        }
                    }
                    div { class: "table-scroll",
                        table { class: "data-table disposition-table",
                            caption { "Choose Included with a canonical account code or Excluded with a reason for every imported account" }
                            thead {
                                tr {
                                    th { scope: "col", "Account" }
                                    th { scope: "col", "Decision" }
                                    th { scope: "col", "Canonical code or exclusion reason" }
                                }
                            }
                            tbody {
                                for (index, draft) in drafts.read().iter().cloned().enumerate() {
                                    tr { key: "{draft.account_code}",
                                        th { scope: "row", "{draft.account_code}" }
                                        td {
                                            label { class: "sr-only", for: "disposition-{index}", "Disposition for account {draft.account_code}" }
                                            select {
                                                id: "disposition-{index}",
                                                value: status_value(draft.status),
                                                aria_invalid: aria_invalid(&error.read(), &format!("disposition-{index}")),
                                                aria_describedby: aria_describedby(&error.read(), &format!("disposition-{index}"), &format!("disposition-{index}-help"), "trial-balance-client-error"),
                                                onchange: move |event| {
                                                    update_draft(drafts, index, |draft| {
                                                        draft.status = parse_status(&event.value());
                                                    });
                                                },
                                                option { value: "unresolved", "Unresolved — do not submit yet" }
                                                option { value: "included", "Included" }
                                                option { value: "excluded", "Excluded" }
                                            }
                                            span { id: "disposition-{index}-help", class: "sr-only", "Account {draft.account_code}: choose Included or Excluded." }
                                        }
                                        td {
                                            match draft.status {
                                                DispositionStatusDto::Included => rsx! {
                                                    label { class: "sr-only", for: "canonical-{index}", "Canonical account code for {draft.account_code}" }
                                                    input {
                                                        id: "canonical-{index}",
                                                        r#type: "text",
                                                        placeholder: "e.g. revenue.sales",
                                                        value: draft.canonical_account_code.clone(),
                                                        aria_invalid: aria_invalid(&error.read(), &format!("canonical-{index}")),
                                                        aria_describedby: aria_describedby(&error.read(), &format!("canonical-{index}"), &format!("canonical-{index}-help"), "trial-balance-client-error"),
                                                        oninput: move |event| update_draft(drafts, index, |draft| {
                                                            draft.canonical_account_code = event.value();
                                                        }),
                                                    }
                                                    p { id: "canonical-{index}-help", class: "field-help", "Required canonical code for Included account {draft.account_code}." }
                                                },
                                                DispositionStatusDto::Excluded => rsx! {
                                                    label { class: "sr-only", for: "reason-{index}", "Exclusion reason for {draft.account_code}" }
                                                    input {
                                                        id: "reason-{index}",
                                                        r#type: "text",
                                                        placeholder: "Why is this account outside the reconciliation?",
                                                        value: draft.reason.clone(),
                                                        aria_invalid: aria_invalid(&error.read(), &format!("reason-{index}")),
                                                        aria_describedby: aria_describedby(&error.read(), &format!("reason-{index}"), &format!("reason-{index}-help"), "trial-balance-client-error"),
                                                        oninput: move |event| update_draft(drafts, index, |draft| {
                                                            draft.reason = event.value();
                                                        }),
                                                    }
                                                    p { id: "reason-{index}-help", class: "field-help", "Required exclusion reason for account {draft.account_code}." }
                                                },
                                                DispositionStatusDto::Unresolved => rsx! {
                                                    span { class: "subtle", "Select Included or Excluded to enter disposition evidence." }
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "button-row sticky-actions",
                        button {
                            r#type: "button",
                            class: "button primary",
                            disabled: (state.busy)() || drafts.read().is_empty(),
                            onclick: move |_| {
                                error.set(None);
                                editor_note.set(None);
                                let current = drafts();
                                for (index, draft) in current.iter().enumerate() {
                                    match draft.status {
                                        DispositionStatusDto::Unresolved => {
                                            show_client_error(error, WorkpaperError::client(
                                                format!("disposition-{index}"),
                                                format!("Account {}: select Included or Excluded before submitting the batch.", draft.account_code),
                                            ));
                                            return;
                                        }
                                        DispositionStatusDto::Included if draft.canonical_account_code.trim().is_empty() => {
                                            show_client_error(error, WorkpaperError::client(
                                                format!("canonical-{index}"),
                                                format!("Account {}: canonical account code is required for an Included account.", draft.account_code),
                                            ));
                                            return;
                                        }
                                        DispositionStatusDto::Excluded if draft.reason.trim().is_empty() => {
                                            show_client_error(error, WorkpaperError::client(
                                                format!("reason-{index}"),
                                                format!("Account {}: exclusion reason is required for an Excluded account.", draft.account_code),
                                            ));
                                            return;
                                        }
                                        _ => {}
                                    }
                                }
                                let updates = current.iter().map(|draft| DispositionUpdateDto {
                                    account_code: draft.account_code.clone(),
                                    status: draft.status,
                                    canonical_account_code: (draft.status == DispositionStatusDto::Included)
                                        .then(|| draft.canonical_account_code.trim().to_owned()),
                                    reason: (draft.status == DispositionStatusDto::Excluded)
                                        .then(|| draft.reason.trim().to_owned()),
                                }).collect::<Vec<_>>();
                                coordinator.mutate(Mutation::UpdateDispositions(UpdateDispositionsRequest {
                                    expected_trial_balance_revision: edited_revision(),
                                    updates,
                                }));
                            },
                            "Submit complete disposition batch"
                        }
                    }
                }
            } else {
                div { class: "empty-state getting-started",
                    h3 { "No trial balance imported" }
                    p { "This is a prerequisite state, not an API failure. Insert the example or paste your own CSV above, then explicitly import it." }
                }
            }
        }
    }
}

fn update_draft(
    mut drafts: Signal<Vec<DispositionDraft>>,
    index: usize,
    update: impl FnOnce(&mut DispositionDraft),
) {
    let mut next = drafts();
    if let Some(draft) = next.get_mut(index) {
        update(draft);
        drafts.set(next);
    }
}

fn status_value(status: DispositionStatusDto) -> &'static str {
    match status {
        DispositionStatusDto::Included => "included",
        DispositionStatusDto::Excluded => "excluded",
        DispositionStatusDto::Unresolved => "unresolved",
    }
}

fn parse_status(value: &str) -> DispositionStatusDto {
    match value {
        "included" => DispositionStatusDto::Included,
        "excluded" => DispositionStatusDto::Excluded,
        _ => DispositionStatusDto::Unresolved,
    }
}
