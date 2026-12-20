use super::{DemoRoute, DemoUser, ScopeDetails};
use dioxus::prelude::*;

#[component]
pub(crate) fn EngagementMenu(route: Signal<DemoRoute>, scope: Signal<ScopeDetails>, on_close: EventHandler<()>, on_new: EventHandler<()>) -> Element {
    let current = scope.read().clone();
    rsx! {
        section { class: "tc-menu-card tc-engagement-menu", aria_label: "Engagement menu",
            p { class: "tc-menu-caption", "Current" }
            div { class: "tc-menu-current",
                strong { "{current.entity_name}" }
                span { "Income year {current.income_year}" }
            }
            div { class: "tc-menu-divider" }
            p { class: "tc-menu-caption", "Recent" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| {
                scope.set(ScopeDetails { entity_name: "Example Trading Pty Ltd".to_owned(), income_year: "2024–25".to_owned(), period_start: "01/07/2024".to_owned(), period_end: "30/06/2025".to_owned(), ..ScopeDetails::default() });
                route.set(DemoRoute::Scope);
                on_close.call(());
            }, "Example Trading Pty Ltd, 2024–25" }
            div { class: "tc-menu-divider" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| { route.set(DemoRoute::Overview); on_close.call(()); }, "All engagements" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| on_new.call(()), "New engagement" }
        }
    }
}

#[component]
pub(crate) fn ToolsMenu(route: Signal<DemoRoute>, on_close: EventHandler<()>, on_help: EventHandler<()>) -> Element {
    rsx! {
        section { class: "tc-menu-card tc-tools-menu", aria_label: "Tools menu",
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| { route.set(DemoRoute::TrialBalance); on_close.call(()); }, "Import CSV" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| { route.set(DemoRoute::Review); on_close.call(()); }, "Export working paper (CSV)" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| { print_page(); on_close.call(()); }, "Print" }
            div { class: "tc-menu-divider" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| on_help.call(()), "Keyboard shortcuts" }
        }
    }
}

#[component]
pub(crate) fn ProfileMenu(route: Signal<DemoRoute>, user: Signal<DemoUser>, on_close: EventHandler<()>, on_help: EventHandler<()>) -> Element {
    let name = user.read().name.clone();
    let display_name = if name.is_empty() { "Preparer".to_owned() } else { name };
    rsx! {
        section { class: "tc-menu-card tc-profile-menu", aria_label: "Account menu",
            div { class: "tc-profile-summary",
                strong { "{display_name}" }
                span { "Sign-in confirmed 4 minutes ago" }
            }
            div { class: "tc-menu-divider" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| { route.set(DemoRoute::MfaChallenge); on_close.call(()); }, "Confirm sign-in again" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| on_help.call(()), "Keyboard shortcuts" }
            div { class: "tc-menu-divider" }
            button { class: "tc-menu-item", r#type: "button", onclick: move |_| { route.set(DemoRoute::SignIn); on_close.call(()); }, "Sign out" }
        }
    }
}

#[component]
pub(crate) fn NewEngagementDialog(open: Signal<bool>, route: Signal<DemoRoute>, scope: Signal<ScopeDetails>) -> Element {
    let mut name = use_signal(String::new);
    let mut year = use_signal(|| "2025–26".to_owned());
    rsx! {
        if open() {
            div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| open.set(false),
                section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "shell-new-engagement-title", onclick: move |event| event.stop_propagation(),
                    button { class: "tc-modal-close", r#type: "button", aria_label: "Close", onclick: move |_| open.set(false), "×" }
                    p { class: "tc-eyebrow", "NEW WORKPAPER" }
                    h2 { id: "shell-new-engagement-title", "Create an engagement" }
                    form { class: "tc-form",
                        onsubmit: move |event| {
                            event.prevent_default();
                            if name().trim().is_empty() { return; }
                            let (start, end) = if year() == "2024–25" { ("01/07/2024", "30/06/2025") } else { ("01/07/2025", "30/06/2026") };
                            scope.set(ScopeDetails { entity_name: name().trim().to_owned(), income_year: year(), period_start: start.to_owned(), period_end: end.to_owned(), ..ScopeDetails::default() });
                            name.set(String::new());
                            open.set(false);
                            route.set(DemoRoute::Scope);
                        },
                        label { class: "tc-field", span { "Entity name" } input { autofocus: true, r#type: "text", placeholder: "Company Pty Ltd", value: "{name}", oninput: move |event| name.set(event.value()) } }
                        label { class: "tc-field", span { "Income year" } select { value: "{year}", onchange: move |event| year.set(event.value()), option { value: "2025–26", "2025–26" } option { value: "2024–25", "2024–25" } } }
                        div { class: "tc-modal-actions", button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| open.set(false), "Cancel" } button { class: "tc-button tc-button-primary", r#type: "submit", disabled: name().trim().is_empty(), "Create engagement" } }
                    }
                }
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn print_page() {
    if let Some(window) = web_sys::window() { let _ = window.print(); }
}

#[cfg(not(target_arch = "wasm32"))]
fn print_page() {}
