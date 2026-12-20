use super::{DemoRoute, icons::Icon};
use dioxus::prelude::*;

#[derive(Clone, PartialEq)]
struct ChatMessage {
    from_user: bool,
    text: String,
}

#[component]
pub(crate) fn Assistant(route: Signal<DemoRoute>, open: Signal<bool>, fines_attached: Signal<bool>) -> Element {
    let mut input = use_signal(String::new);
    let thinking = use_signal(|| false);
    let mut messages = use_signal(Vec::<ChatMessage>::new);
    let mut menu_open = use_signal(|| false);
    let mut history_open = use_signal(|| false);
    let mut show_scenario = use_signal(|| true);
    let mut document_open = use_signal(|| false);

    rsx! {
        if open() {
            aside { class: "tc-assistant", aria_label: "TaxCut assistant",
                header { class: "tc-assistant-header",
                    div { class: "tc-assistant-title",
                        strong { "Assistant" }
                        span { "{assistant_context(route())}" }
                    }
                    div { class: "tc-assistant-header-actions",
                        button { r#type: "button", onclick: move |_| menu_open.set(!menu_open()), "Menu" }
                        button { r#type: "button", onclick: move |_| { open.set(false); menu_open.set(false); }, "Hide" }
                    }
                }
                if menu_open() {
                    div { class: "tc-assistant-menu",
                        button { r#type: "button", onclick: move |_| { messages.set(Vec::new()); show_scenario.set(false); history_open.set(false); menu_open.set(false); }, "New conversation" }
                        button { r#type: "button", onclick: move |_| history_open.set(!history_open()), "Conversation history" }
                        button { r#type: "button", onclick: move |_| { messages.set(Vec::new()); show_scenario.set(false); history_open.set(false); menu_open.set(false); }, "Clear this conversation" }
                        div { class: "tc-menu-divider" }
                        button { r#type: "button", onclick: move |_| { open.set(false); menu_open.set(false); history_open.set(false); }, "Hide assistant" }
                    }
                    if history_open() {
                        div { class: "tc-assistant-history",
                            p { "Recent conversations" }
                            button { r#type: "button", onclick: move |_| { show_scenario.set(true); history_open.set(false); menu_open.set(false); }, "Evidence for fines, 16/12/2026" }
                            button { r#type: "button", onclick: move |_| { show_scenario.set(false); messages.set(vec![ChatMessage { from_user: false, text: "One account still needs mapping: 6900, Other operating expenses.".to_owned() }]); history_open.set(false); menu_open.set(false); }, "Trial balance mapping, 16/12/2026" }
                        }
                    }
                }
                div { class: "tc-assistant-messages", aria_live: "polite",
                    if route() == DemoRoute::Adjustments && show_scenario() {
                        div { class: "tc-chat-message user", "Is there evidence for the fines amount?" }
                        div { class: "tc-evidence-answer",
                            p { "I found one match in the uploaded documents. Its amount differs from this line, so check which one is right before you attach it." }
                            blockquote { "“Traffic infringement of $12,551.”" cite { "Page 2, Fines & Penalties" } }
                            div { class: "tc-evidence-answer-actions",
button { class: "tc-button tc-button-secondary", r#type: "button", disabled: fines_attached(), onclick: move |_| {
                                     fines_attached.set(true);
                                    messages.write().push(ChatMessage { from_user: false, text: "Infringement notice attached to Fines and penalties. Confirm the $5,000 workpaper amount against the $12,551 document total before marking it reviewed.".to_owned() });
                                }, if fines_attached() { "Evidence attached" } else { "Attach as evidence" } }
                                button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| document_open.set(true), "Open page" }
                            }
                        }
                    } else if messages().is_empty() {
                        div { class: "tc-chat-message assistant", "Hi, I’m your TaxCut assistant. I can explain the workpaper, find supporting evidence, or help you review an adjustment." }
                    }
                    for message in messages() {
                        div { class: if message.from_user { "tc-chat-message user" } else { "tc-chat-message assistant" }, "{message.text}" }
                    }
                    if thinking() { div { class: "tc-typing", aria_label: "Assistant is thinking", span {} span {} span {} } }
                }
                div { class: "tc-assistant-suggestions",
                    if route() == DemoRoute::Adjustments {
                        button { r#type: "button", onclick: move |_| send_query("Explain this adjustment".to_owned(), route, input, thinking, messages), "Explain this adjustment" }
                        button { r#type: "button", onclick: move |_| send_query("What blocks approval?".to_owned(), route, input, thinking, messages), "What blocks approval?" }
                    } else {
                        for suggestion in ["What needs my attention?", "Explain this page", "Find supporting evidence"] {
                            button { key: "{suggestion}", r#type: "button", onclick: move |_| send_query(suggestion.to_owned(), route, input, thinking, messages), "{suggestion}" }
                        }
                    }
                }
                form { class: "tc-assistant-form",
                    onsubmit: move |event| {
                        event.prevent_default();
                        let query = input().trim().to_owned();
                        if !query.is_empty() { send_query(query, route, input, thinking, messages); }
                    },
                    input { r#type: "text", placeholder: "Ask about this workpaper", value: "{input}", oninput: move |event| input.set(event.value()) }
                    button { r#type: "submit", disabled: thinking(), "Send" }
                }
                p { class: "tc-assistant-disclaimer", "The assistant suggests. You review and approve." }
            }
        } else {
            button { class: "tc-assistant-launcher", r#type: "button", onclick: move |_| open.set(true), Icon { name: "assistant", size: 21 } span { "Assistant" } }
        }
        if document_open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| document_open.set(false),
                section { class: "tc-document-viewer", role: "dialog", aria_modal: "true", aria_labelledby: "document-title", onclick: move |event| event.stop_propagation(),
                    header { div { p { class: "tc-eyebrow", "UPLOADED DOCUMENT" } h2 { id: "document-title", "Fines & Penalties — page 2" } } button { class: "tc-modal-close", r#type: "button", aria_label: "Close document", onclick: move |_| document_open.set(false), "×" } }
                    div { class: "tc-document-page",
                        h3 { "INFRINGEMENT NOTICE" }
                        p { "Document reference: FN-2025-0640" }
                        hr {}
                        dl { div { dt { "Description" } dd { "Traffic infringement" } } div { dt { "Document total" } dd { "$12,551" } } div { dt { "Workpaper line" } dd { "Fines and penalties — account 6400" } } }
                        p { class: "tc-document-note", "The document total covers multiple infringement lines. Confirm the amount allocated to this adjustment before accepting the evidence." }
                    }
                    footer { button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| document_open.set(false), "Close" } button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| { fines_attached.set(true); document_open.set(false); }, "Attach as evidence" } }
                }
            }
        }
    }
}

fn send_query(
    query: String,
    route: Signal<DemoRoute>,
    mut input: Signal<String>,
    mut thinking: Signal<bool>,
    mut messages: Signal<Vec<ChatMessage>>,
) {
    input.set(String::new());
    messages.write().push(ChatMessage { from_user: true, text: query.clone() });
    thinking.set(true);
    spawn(async move {
        #[cfg(target_arch = "wasm32")]
        gloo_timers::future::TimeoutFuture::new(850).await;
        let answer = answer_for(&query, route());
        messages.write().push(ChatMessage { from_user: false, text: answer });
        thinking.set(false);
    });
}

fn answer_for(query: &str, route: DemoRoute) -> String {
    let query = query.to_lowercase();
    if query.contains("explain this adjustment") {
        return "Fines and penalties are added back because they are not deductible. This $5,000 item is a permanent difference. The remaining check is to attach the supporting notice and confirm its amount against the ledger.".to_owned();
    }
    if query.contains("blocks approval") {
        return "The fines adjustment is blocked by two things: the infringement notice must be attached, and the reviewed treatment needs management acceptance. The document’s $12,551 total also needs to be reconciled to the $5,000 workpaper line.".to_owned();
    }
    if query.contains("attention") || query.contains("review") {
        return "Two items need attention: the fine adjustment needs management acceptance, and the entertainment treatment needs its evidence note reviewed. Both are listed in Review and export.".to_owned();
    }
    if query.contains("evidence") || query.contains("source") {
        return "The strongest source links are the fixed-asset register for depreciation, the ledger narration for fines and penalties, and the infringement notice on page 2. Open the relevant adjustment to inspect its evidence note.".to_owned();
    }
    match route {
        DemoRoute::Scope => "This page locks down the engagement boundary. The current setup is a standalone Australian private company with a standard 2025–26 income year, AUD amounts and GST-exclusive source values, so all five scope checks pass.".to_owned(),
        DemoRoute::TrialBalance => "The trial balance is the source layer. Amounts are preserved exactly as imported; mapping an account changes its tax disposition, not its source value. Filter unresolved rows or select account 6900 to complete its mapping.".to_owned(),
        DemoRoute::Adjustments => "Adjustments bridge accounting profit to taxable income. I can draft the accounting treatment and evidence note, but verify the amount, direction and supporting document before marking it reviewed.".to_owned(),
        DemoRoute::TaxableIncome => "The bridge starts with accounting profit, adds non-deductible and timing amounts, then subtracts tax-only deductions. Select any row to trace it back to its adjustment or source account.".to_owned(),
        DemoRoute::Review => "Review combines calculation checks, evidence provenance and human acceptance. Export is available once required review items are resolved; sensitive export actions use two-step confirmation.".to_owned(),
        DemoRoute::AuditTrail => "The audit trail records who changed each value, when the change occurred, and the previous and new state. Use the filters to isolate a user, action or workpaper area.".to_owned(),
        _ => "I can trace amounts across the trial balance, adjustments, taxable-income bridge and review notes. Ask about a specific account, adjustment or open review item.".to_owned(),
    }
}

fn assistant_context(route: DemoRoute) -> &'static str {
    match route {
        DemoRoute::Scope => "Scope and engagement checks",
        DemoRoute::Overview => "Engagement overview",
        DemoRoute::TrialBalance => "Trial balance and account mapping",
        DemoRoute::Adjustments => "Adjustments: Fines and penalties",
        DemoRoute::TaxableIncome => "Taxable income bridge",
        DemoRoute::Review => "Review and export",
        DemoRoute::AuditTrail => "Audit trail",
        _ => "TaxCut workpaper",
    }
}
