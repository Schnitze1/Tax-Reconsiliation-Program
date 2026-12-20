use super::{DemoRoute, ScopeDetails, auth::pause, icons::Icon};
use dioxus::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccountStatus {
    Included,
    NeedsMapping,
    Excluded,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TrialAccount {
    pub code: String,
    pub name: String,
    pub amount: String,
    pub direction: String,
    pub gst: String,
    pub prior_year: String,
    pub status: AccountStatus,
    pub mapped_to: String,
}

pub(crate) fn default_accounts() -> Vec<TrialAccount> {
    vec![
        account("4000", "Sales revenue", "1,250,000.00", "Cr", AccountStatus::Included, "Income, sales"),
        account("6100", "Depreciation expense", "40,000.00", "Dr", AccountStatus::Included, "Accounting depreciation"),
        account("6400", "Fines & penalties", "5,000.00", "Dr", AccountStatus::Included, "Fines and penalties"),
        account("6900", "Other operating expenses", "720,000.00", "Dr", AccountStatus::NeedsMapping, "Not mapped"),
    ]
}

fn account(code: &str, name: &str, amount: &str, direction: &str, status: AccountStatus, mapped_to: &str) -> TrialAccount {
    TrialAccount {
        code: code.to_owned(),
        name: name.to_owned(),
        amount: amount.to_owned(),
        direction: direction.to_owned(),
        gst: "Excl.".to_owned(),
        prior_year: "–".to_owned(),
        status,
        mapped_to: mapped_to.to_owned(),
    }
}

#[component]
pub(crate) fn TrialBalance(route: Signal<DemoRoute>, scope: Signal<ScopeDetails>, accounts: Signal<Vec<TrialAccount>>) -> Element {
    let mut search = use_signal(String::new);
    let mut status_filter = use_signal(|| "All statuses".to_owned());
    let mut view = use_signal(|| "All accounts".to_owned());
    let mut density = use_signal(|| "Comfortable".to_owned());
    let mut selected = use_signal(|| vec!["6900".to_owned()]);
    let mut active_code = use_signal(|| "6900".to_owned());
    let mut modal = use_signal(|| None::<&'static str>);
    let mut import_text = use_signal(String::new);
    let mut import_name = use_signal(|| "trial-balance-2025-26.csv".to_owned());
    let mut importing = use_signal(|| false);
    let mut mapping_choice = use_signal(|| "Expense, other operating".to_owned());
    let mut exclude_reason = use_signal(String::new);
    let mut new_code = use_signal(String::new);
    let mut new_name = use_signal(String::new);
    let mut new_amount = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);
    let mut show_gst = use_signal(|| true);
    let mut show_prior = use_signal(|| true);
    let mut show_mapping = use_signal(|| true);
    let mut row_menu_open = use_signal(|| false);
    let query = search().to_lowercase();
    let visible_accounts = accounts()
        .into_iter()
        .filter(|item| item.code.to_lowercase().contains(&query) || item.name.to_lowercase().contains(&query))
        .filter(|item| status_filter() == "All statuses" || item.status.label() == status_filter())
        .filter(|item| match view().as_str() {
            "Included" => item.status == AccountStatus::Included,
            "Needs mapping" => item.status == AccountStatus::NeedsMapping,
            "Excluded" => item.status == AccountStatus::Excluded,
            _ => true,
        })
        .collect::<Vec<_>>();
    let included = accounts().into_iter().filter(|item| item.status == AccountStatus::Included).count();
    let unresolved = accounts().into_iter().filter(|item| item.status == AccountStatus::NeedsMapping).count();
    let excluded = accounts().into_iter().filter(|item| item.status == AccountStatus::Excluded).count();
    let all_visible_selected = !visible_accounts.is_empty() && visible_accounts.iter().all(|item| selected().contains(&item.code));
    let active = accounts().into_iter().find(|item| item.code == active_code()).or_else(|| accounts().into_iter().next());
    let selected_unmapped = accounts().into_iter().any(|item| selected().contains(&item.code) && item.status == AccountStatus::NeedsMapping);
    let visible_for_select = visible_accounts.clone();

    rsx! {
        section { class: "tc-page tc-tb-page tc-enter", aria_labelledby: "tb-title",
            div { class: "tc-page-heading",
                p { class: "tc-breadcrumb", "{scope.read().entity_name}" }
                h1 { id: "tb-title", "Trial balance" }
                div { class: "tc-scope-status",
                    div { class: "tc-step-progress", span {} }
                    span { "3 of 5 steps ready" }
                    button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::Review), "{unresolved + 1} open issues" }
                    span { class: "tc-snapshot", if notice().is_some() { "Snapshot v4, saved just now" } else { "Snapshot v3, saved 2 minutes ago" } }
                }
            }
            div { class: "tc-tb-actions",
                div { class: "tc-tb-action-group",
                    button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| modal.set(Some("import")), "Import CSV " kbd { "Ctrl I" } }
                    button { class: "tc-text-button", r#type: "button", onclick: move |_| modal.set(Some("add")), "Add account" }
                    span { class: "tc-action-separator" }
                    button { class: "tc-text-button", r#type: "button", onclick: move |_| { notice.set(Some("Trial balance saved".to_owned())); }, "Save " kbd { "Ctrl S" } }
                    button { class: "tc-text-button", r#type: "button", onclick: move |_| { accounts.set(default_accounts()); selected.set(vec!["6900".to_owned()]); active_code.set("6900".to_owned()); notice.set(None); }, "Undo " kbd { "Ctrl Z" } }
                }
                button { class: "tc-button tc-button-primary", r#type: "button", disabled: unresolved > 0, onclick: move |_| route.set(DemoRoute::Adjustments), "Continue" }
            }
            if let Some(message) = notice() { div { class: "tc-inline-success", role: "status", Icon { name: "check", size: 16 } "{message}" } }
            div { class: "tc-tb-toolbar",
                div { class: "tc-tb-search", input { r#type: "search", placeholder: "Search accounts", value: "{search}", oninput: move |event| search.set(event.value()) } }
                select { aria_label: "Filter by status", value: "{status_filter}", onchange: move |event| status_filter.set(event.value()), option { "All statuses" } option { "Included" } option { "Needs mapping" } option { "Excluded" } }
                select { aria_label: "Choose accounts view", value: "{view}", onchange: move |event| view.set(event.value()), option { "View: All accounts" } option { value: "Included", "Included" } option { value: "Needs mapping", "Needs mapping" } option { value: "Excluded", "Excluded" } }
                button { class: "tc-text-button", r#type: "button", onclick: move |_| modal.set(Some("columns")), "Columns" }
                button { class: "tc-text-button tc-density", r#type: "button", title: "Density: {density()}. Click to change.", aria_label: "Change table density, currently {density()}", onclick: move |_| density.set(if density() == "Comfortable" { "Compact".to_owned() } else { "Comfortable".to_owned() }), "Density" }
                div { class: "tc-tb-counts",
                    span { class: "included", i {} "{included} included" }
                    span { class: "needs", i {} "{unresolved} needs mapping" }
                    span { class: "excluded", i {} "{excluded} excluded" }
                }
            }
            if !selected().is_empty() {
                div { class: "tc-selection-bar",
                    strong { "{selected().len()} selected" }
                    button { r#type: "button", disabled: !selected_unmapped, onclick: move |_| modal.set(Some("map")), "Map to…" }
                    button { r#type: "button", onclick: move |_| modal.set(Some("exclude")), "Exclude with reason" }
                    button { class: "tc-selection-clear", r#type: "button", onclick: move |_| selected.set(Vec::new()), "Clear" }
                }
            }
            div { class: "tc-tb-layout",
                div { class: "tc-tb-table-wrap",
                    table { class: if density() == "Compact" { "tc-tb-table compact" } else { "tc-tb-table" },
                        thead { tr {
                            th { class: "tc-check-cell", input { r#type: "checkbox", aria_label: if all_visible_selected { "Deselect all visible accounts" } else { "Select all visible accounts" }, checked: all_visible_selected, onchange: move |event| {
                                if event.checked() {
                                    let mut next = selected().clone();
                                    for item in &visible_for_select { if !next.contains(&item.code) { next.push(item.code.clone()); } }
                                    selected.set(next);
                                } else {
                                    selected.set(selected().into_iter().filter(|code| !visible_for_select.iter().any(|item| &item.code == code)).collect());
                                }
                            } } }
                            th { "Code" } th { "Account" } th { class: "tc-number", "Source amount" }
                            if show_gst() { th { "GST" } }
                            if show_prior() { th { "Prior year" } }
                            th { "Status" }
                            if show_mapping() { th { "Mapped to" } }
                        } }
                        tbody {
                            for (checkbox_code, name_code, amount_code, item) in visible_accounts.iter().map(|item| (item.code.clone(), item.code.clone(), item.code.clone(), item)) {
                                tr { key: "{item.code}", class: if selected().contains(&item.code) { "selected" } else { "" },
                                    td { class: "tc-check-cell", input { r#type: "checkbox", aria_label: "Select account {item.code}", checked: selected().contains(&item.code), onchange: move |event| {
                                        let mut next = selected().clone();
                                        if event.checked() { if !next.contains(&checkbox_code) { next.push(checkbox_code.clone()); } } else { next.retain(|code| code != &checkbox_code); }
                                        selected.set(next);
                                        active_code.set(checkbox_code.clone());
                                    } } }
                                    td { "{item.code}" }
                                    td { class: "tc-account-name", button { r#type: "button", onclick: move |_| { active_code.set(name_code.clone()); if !selected().contains(&name_code) { selected.write().push(name_code.clone()); } }, "{item.name}" } }
                                    td { class: "tc-number", button { class: "tc-amount-link", r#type: "button", onclick: move |_| active_code.set(amount_code.clone()), "{item.amount} {item.direction}" } }
                                    if show_gst() { td { "{item.gst}" } }
                                    if show_prior() { td { "{item.prior_year}" } }
                                    td { span { class: "tc-account-status {item.status.class()}", i {} "{item.status.label()}" } }
                                    if show_mapping() { td { "{item.mapped_to}" } }
                                }
                            }
                            if visible_accounts.is_empty() { tr { td { colspan: "8", class: "tc-empty-table", "No accounts match these filters." } } }
                        }
                        tfoot { tr { td { colspan: "2", strong { "Accounting profit" } } td { class: "tc-number", strong { "485,000.00" } } td { colspan: "5", "Income 1,250,000.00 less expenses 765,000.00" } } }
                    }
                }
                if let Some(item) = active {
                    aside { class: "tc-account-detail",
                        div { class: "tc-account-detail-heading",
                            h2 { "Account {item.code}" }
                            button { class: "tc-text-button", r#type: "button", aria_expanded: row_menu_open(), onclick: move |_| row_menu_open.set(!row_menu_open()), "Actions" }
                        }
                        if row_menu_open() {
                            section { class: "tc-menu-card tc-row-menu", aria_label: "Row actions",
                                button { class: "tc-menu-item", r#type: "button", onclick: move |_| row_menu_open.set(false), "Open" }
                                button { class: "tc-menu-item", r#type: "button", onclick: move |_| { route.set(DemoRoute::Adjustments); row_menu_open.set(false); }, "Attach evidence" }
                                button { class: "tc-menu-item", r#type: "button", onclick: move |_| {
                                    if let Some(current) = accounts.write().iter_mut().find(|current| current.code == active_code()) { current.status = AccountStatus::NeedsMapping; current.mapped_to = "Marked for review".to_owned(); }
                                    row_menu_open.set(false);
                                    notice.set(Some("Account marked for review.".to_owned()));
                                }, "Mark for review" }
                                button { class: "tc-menu-item", r#type: "button", onclick: move |_| {
                                    if let Some(source_account) = accounts().into_iter().find(|current| current.code == active_code()) {
                                        let mut duplicate = source_account.clone();
                                        duplicate.code = format!("{}-copy", source_account.code);
                                        duplicate.status = AccountStatus::NeedsMapping;
                                        duplicate.mapped_to = "Not mapped".to_owned();
                                        active_code.set(duplicate.code.clone());
                                        selected.set(vec![duplicate.code.clone()]);
                                        accounts.write().push(duplicate);
                                    }
                                    row_menu_open.set(false);
                                    notice.set(Some("Account duplicated for review.".to_owned()));
                                }, "Duplicate" }
                                div { class: "tc-menu-divider" }
                                button { class: "tc-menu-item destructive", r#type: "button", onclick: move |_| {
                                    accounts.write().retain(|current| current.code != active_code());
                                    selected.set(Vec::new());
                                    active_code.set(accounts().first().map(|current| current.code.clone()).unwrap_or_default());
                                    row_menu_open.set(false);
                                    notice.set(Some("Account removed from this draft.".to_owned()));
                                }, "Delete" }
                            }
                        }
                        dl {
                            div { dt { "Source" } dd { "{import_name}, row {source_row(&item.code)}" } }
                            div { dt { "Amount" } dd { "{item.amount} {item.direction}, dollars, GST-exclusive" } }
                        }
                        if item.status == AccountStatus::NeedsMapping {
                            div { class: "tc-suggested-mapping",
                                h3 { "Suggested mapping" }
                                p { "Expense, other operating. " button { class: "tc-link", r#type: "button", onclick: move |_| { mapping_choice.set("Expense, other operating".to_owned()); modal.set(Some("map")); }, "Accept or choose another" } }
                            }
                            div { class: "tc-detail-actions",
                                button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| modal.set(Some("map")), "Map account" }
                                button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| modal.set(Some("exclude")), "Exclude" }
                            }
                        } else {
                            div { class: "tc-detail-actions",
                                span { class: "tc-account-status {item.status.class()}", i {} "{item.status.label()}" }
                                if item.status == AccountStatus::Excluded { button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| { selected.set(vec![item.code.clone()]); modal.set(Some("map")); }, "Map instead" } }
                            }
                        }
                        section { class: "tc-account-history",
                            h3 { "History" }
                            div { strong { "Imported" } span { "16/12/2026 09:30, Preparer" } }
                        }
                    }
                }
            }
        }
        if let Some(kind) = modal() {
            TbModal { title: modal_title(kind), on_close: move |_| modal.set(None),
                match kind {
                    "import" => rsx! {
                        div { class: "tc-import-drop",
                            Icon { name: "upload", size: 28 }
                            strong { "Choose a CSV file" }
                            p { "Account code, description, section, current amount and source units are preserved." }
                            input { r#type: "file", accept: ".csv,text/csv", onchange: move |event| read_csv_file(event, import_text, import_name) }
                        }
                        label { class: "tc-field", span { "Or paste CSV" } textarea { rows: "7", placeholder: "account_code,description,section,current_amount,unit", value: "{import_text}", oninput: move |event| import_text.set(event.value()) } }
                        div { class: "tc-modal-actions",
                            button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| { import_text.set(sample_csv().to_owned()); import_name.set("trial-balance-2025-26.csv".to_owned()); }, "Use sample CSV" }
                            button { class: "tc-button tc-button-primary", r#type: "button", disabled: import_text().trim().is_empty() || importing(), onclick: move |_| {
                                importing.set(true);
                                let imported = parse_accounts(&import_text());
                                spawn(async move {
                                    pause(750).await;
                                    accounts.set(imported);
                                    selected.set(Vec::new());
                                    importing.set(false);
                                    modal.set(None);
                                    notice.set(Some("CSV imported successfully. Source values were preserved.".to_owned()));
                                });
                            }, if importing() { span { class: "tc-spinner" } span { "Importing…" } } else { "Import accounts" } }
                        }
                    },
                    "map" => rsx! {
                        p { class: "tc-muted", "Map {selected().len()} selected account(s) to a canonical tax treatment. Source amounts will not change." }
                        label { class: "tc-field", span { "Canonical account" } select { value: "{mapping_choice}", onchange: move |event| mapping_choice.set(event.value()),
                            option { "Expense, other operating" } option { "Accounting depreciation" } option { "Fines and penalties" } option { "Entertainment" } option { "Income, sales" }
                        } }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| modal.set(None), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| {
                            let choice = mapping_choice();
                            accounts.write().iter_mut().for_each(|item| {
                                let is_target = selected().contains(&item.code) || item.code == active_code();
                                if is_target { item.status = AccountStatus::Included; item.mapped_to = choice.clone(); }
                            });
                            selected.set(Vec::new());
                            modal.set(None);
                            notice.set(Some("Account mapping saved.".to_owned()));
                        }, "Save mapping" } }
                    },
                    "exclude" => rsx! {
                        label { class: "tc-field", span { "Reason for exclusion" } textarea { rows: "4", placeholder: "Explain why this account is outside the reconciliation…", value: "{exclude_reason}", oninput: move |event| exclude_reason.set(event.value()) } }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| modal.set(None), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", disabled: exclude_reason().trim().is_empty(), onclick: move |_| {
                            let reason = exclude_reason().trim().to_owned();
                            accounts.write().iter_mut().for_each(|item| {
                                let is_target = selected().contains(&item.code) || item.code == active_code();
                                if is_target { item.status = AccountStatus::Excluded; item.mapped_to = format!("Excluded — {reason}"); }
                            });
                            selected.set(Vec::new());
                            exclude_reason.set(String::new());
                            modal.set(None);
                            notice.set(Some("Account excluded with a documented reason.".to_owned()));
                        }, "Exclude account" } }
                    },
                    "add" => rsx! {
                        div { class: "tc-form-grid",
                            label { class: "tc-field", span { "Account code" } input { r#type: "text", placeholder: "7000", value: "{new_code}", oninput: move |event| new_code.set(event.value()) } }
                            label { class: "tc-field", span { "Account name" } input { r#type: "text", placeholder: "Account name", value: "{new_name}", oninput: move |event| new_name.set(event.value()) } }
                        }
                        label { class: "tc-field", span { "Source amount (Dr)" } input { r#type: "text", inputmode: "decimal", placeholder: "0.00", value: "{new_amount}", oninput: move |event| new_amount.set(event.value()) } }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| modal.set(None), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "button", disabled: new_code().trim().is_empty() || new_name().trim().is_empty(), onclick: move |_| {
                            let code = new_code().trim().to_owned();
                            let amount = if new_amount().trim().is_empty() { "0.00".to_owned() } else { new_amount().trim().to_owned() };
                            accounts.write().push(account(&code, new_name().trim(), &amount, "Dr", AccountStatus::NeedsMapping, "Not mapped"));
                            active_code.set(code.clone());
                            selected.set(vec![code]);
                            new_code.set(String::new()); new_name.set(String::new()); new_amount.set(String::new());
                            modal.set(None);
                            notice.set(Some("Account added. Choose its mapping to continue.".to_owned()));
                        }, "Add account" } }
                    },
                    _ => rsx! {
                        p { class: "tc-muted", "Choose which source and mapping columns appear in the table." }
                        label { class: "tc-check-label", input { r#type: "checkbox", checked: show_gst(), onchange: move |event| show_gst.set(event.checked()) } span { "GST basis" } }
                        label { class: "tc-check-label", input { r#type: "checkbox", checked: show_prior(), onchange: move |event| show_prior.set(event.checked()) } span { "Prior year" } }
                        label { class: "tc-check-label", input { r#type: "checkbox", checked: show_mapping(), onchange: move |event| show_mapping.set(event.checked()) } span { "Mapped to" } }
                        button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| modal.set(None), "Done" }
                    },
                }
            }
        }
    }
}

#[component]
fn TbModal(title: &'static str, on_close: EventHandler<()>, children: Element) -> Element {
    rsx! {
        div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| on_close.call(()),
            section { class: "tc-modal tc-tb-modal", role: "dialog", aria_modal: "true", aria_label: "{title}", onclick: move |event| event.stop_propagation(),
                button { class: "tc-modal-close", r#type: "button", aria_label: "Close", onclick: move |_| on_close.call(()), "×" }
                h2 { "{title}" }
                {children}
            }
        }
    }
}

fn modal_title(kind: &str) -> &'static str {
    match kind {
        "import" => "Import trial balance",
        "map" => "Map accounts",
        "exclude" => "Exclude with reason",
        "add" => "Add an account",
        _ => "Visible columns",
    }
}

impl AccountStatus {
    pub(super) fn label(self) -> &'static str {
        match self { Self::Included => "Included", Self::NeedsMapping => "Needs mapping", Self::Excluded => "Excluded" }
    }
    fn class(self) -> &'static str {
        match self { Self::Included => "included", Self::NeedsMapping => "needs", Self::Excluded => "excluded" }
    }
}

fn source_row(code: &str) -> &'static str {
    match code { "4000" => "2", "6100" => "3", "6400" => "4", "6900" => "5", _ => "6" }
}

fn sample_csv() -> &'static str {
    "account_code,description,section,current_amount,unit\n4000,Sales revenue,income,1250000,dollars\n6100,Depreciation expense,expense,40000,dollars\n6400,Fines & penalties,expense,5000,dollars\n6900,Other operating expenses,expense,720000,dollars"
}

fn parse_accounts(csv: &str) -> Vec<TrialAccount> {
    let parsed = csv.lines().skip(1).filter_map(|line| {
        let cells = line.split(',').map(str::trim).collect::<Vec<_>>();
        if cells.len() < 5 { return None; }
        let code = cells[0];
        let name = cells[1];
        let section = cells[2];
        let amount = cells[3].parse::<f64>().unwrap_or(0.0);
        let direction = if section == "income" { "Cr" } else { "Dr" };
        let (status, mapping) = if name.to_lowercase().contains("depreciation") {
            (AccountStatus::Included, "Accounting depreciation")
        } else if name.to_lowercase().contains("fine") || name.to_lowercase().contains("penalt") {
            (AccountStatus::Included, "Fines and penalties")
        } else if section == "income" {
            (AccountStatus::Included, "Income, sales")
        } else {
            (AccountStatus::NeedsMapping, "Not mapped")
        };
        Some(account(code, name, &format_money(amount), direction, status, mapping))
    }).collect::<Vec<_>>();
    if parsed.is_empty() { default_accounts() } else { parsed }
}

fn format_money(value: f64) -> String {
    let negative = value < 0.0;
    let formatted = format!("{:.2}", value.abs());
    let (whole, decimal) = formatted.split_once('.').unwrap_or((&formatted, "00"));
    let mut grouped = String::new();
    for (index, character) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 { grouped.push(','); }
        grouped.push(character);
    }
    format!("{}{grouped}.{decimal}", if negative { "-" } else { "" })
}

fn read_csv_file(event: Event<FormData>, mut import_text: Signal<String>, mut import_name: Signal<String>) {
    let Some(file) = event.files().into_iter().next() else { return; };
    import_name.set(file.name());
    spawn(async move {
        if let Ok(text) = file.read_string().await {
            import_text.set(text);
        }
    });
}
