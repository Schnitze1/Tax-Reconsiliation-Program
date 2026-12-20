use super::{
    DemoRoute, DemoUser, ScopeDetails,
    assistant::Assistant,
    icons::Icon,
    menus::{EngagementMenu, NewEngagementDialog, ProfileMenu, ToolsMenu},
};
use crate::WorkspaceState;
use dioxus::prelude::*;

#[component]
pub(crate) fn DemoShell(
    state: WorkspaceState,
    route: Signal<DemoRoute>,
    user: Signal<DemoUser>,
    scope: Signal<ScopeDetails>,
    assistant_open: Signal<bool>,
    fines_attached: Signal<bool>,
    children: Element,
) -> Element {
    let mut command_open = use_signal(|| false);
    let mut command_query = use_signal(String::new);
    let mut help_open = use_signal(|| false);
    let mut profile_open = use_signal(|| false);
    let mut engagement_open = use_signal(|| false);
    let mut tools_open = use_signal(|| false);
    let mut new_engagement_open = use_signal(|| false);
    let mut mobile_nav_open = use_signal(|| false);
    let current_scope = scope.read().clone();
    let navigation = [
        (DemoRoute::Overview, "Overview", "overview", 0),
        (DemoRoute::Scope, "Scope", "scope", 0),
        (DemoRoute::TrialBalance, "Trial balance", "trial", 1),
        (DemoRoute::Adjustments, "Adjustments", "adjustments", 1),
        (DemoRoute::TaxableIncome, "Taxable income", "income", 0),
        (DemoRoute::Review, "Review and export", "review", 2),
        (DemoRoute::AuditTrail, "Audit trail", "audit", 0),
    ];

    rsx! {
        div { class: "tc-app",
            onkeydown: move |event| {
                let control = event.modifiers().contains(Modifiers::CONTROL);
                match event.key() {
                    Key::Character(key) if control && key.eq_ignore_ascii_case("k") => {
                        event.prevent_default();
                        command_open.set(true);
                    }
                    Key::Character(key) if control && key.eq_ignore_ascii_case("e") => {
                        event.prevent_default();
                        route.set(DemoRoute::Review);
                    }
                    Key::Escape => {
                        command_open.set(false);
                        engagement_open.set(false);
                        tools_open.set(false);
                        profile_open.set(false);
                        help_open.set(false);
                    }
                    _ => {}
                }
            },
            a { class: "tc-skip-link", href: "#tc-main", "Skip to content" }
            header { class: "tc-topbar",
                div { class: "tc-topbar-brand",
                    button { class: "tc-mobile-menu", r#type: "button", aria_label: "Toggle navigation", onclick: move |_| mobile_nav_open.set(!mobile_nav_open()), Icon { name: "menu" } }
                    a { class: "tc-wordmark", href: "#", onclick: move |event| { event.prevent_default(); route.set(DemoRoute::Overview); }, "TaxCut" }
                }
                div { class: "tc-command-trigger",
                    input {
                        r#type: "text",
                        readonly: true,
                        placeholder: "Search or run a command (Ctrl K)",
                        aria_label: "Search or run a command",
                        onclick: move |_| command_open.set(true),
                    }
                }
                div { class: "tc-topbar-right",
                    div { class: "tc-menu-anchor",
                        button { class: "tc-company-context", r#type: "button", aria_expanded: engagement_open(), onclick: move |_| {
                            engagement_open.set(!engagement_open());
                            tools_open.set(false);
                            profile_open.set(false);
                        },
                            strong { "{current_scope.entity_name}" }
                            span { "Income year {current_scope.income_year}" }
                        }
                        if engagement_open() {
                            EngagementMenu { route, scope, on_close: move |_| engagement_open.set(false), on_new: move |_| { engagement_open.set(false); new_engagement_open.set(true); } }
                        }
                    }
                    time { class: "tc-topbar-date", datetime: "2026-12-16", "16/12/2026" }
                    div { class: "tc-menu-anchor",
                        button { class: "tc-topbar-help", r#type: "button", aria_expanded: tools_open(), onclick: move |_| {
                            tools_open.set(!tools_open());
                            engagement_open.set(false);
                            profile_open.set(false);
                        }, "Help" }
                        if tools_open() {
                            ToolsMenu { route, on_close: move |_| tools_open.set(false), on_help: move |_| { tools_open.set(false); help_open.set(true); } }
                        }
                    }
                    button { class: "tc-profile", r#type: "button", aria_expanded: profile_open(), onclick: move |_| {
                        profile_open.set(!profile_open());
                        engagement_open.set(false);
                        tools_open.set(false);
                    },
                        strong { "Preparer" }
                        span { "Signed in" }
                    }
                }
            }
            aside { class: if mobile_nav_open() { "tc-sidebar open" } else { "tc-sidebar" }, aria_label: "Workpaper navigation",
                nav { class: "tc-sidebar-nav",
                    for (item, label, icon, badge) in navigation {
                        if item == DemoRoute::AuditTrail { div { class: "tc-nav-divider" } }
                        button {
                            r#type: "button",
                            class: if route() == item { "tc-nav-link active" } else { "tc-nav-link" },
                            aria_current: if route() == item { "page" } else { "false" },
                            onclick: move |_| {
                                route.set(item);
                                mobile_nav_open.set(false);
                            },
                            Icon { name: icon, size: 22 }
                            span { class: "tc-nav-label", "{label}" }
                            if badge > 0 { span { class: "tc-nav-badge", "{badge}" } }
                        }
                    }
                }
            }
            if mobile_nav_open() { button { class: "tc-nav-scrim", r#type: "button", aria_label: "Close navigation", onclick: move |_| mobile_nav_open.set(false) } }
            main { id: "tc-main", class: "tc-workspace", tabindex: "-1",
                if let Some(error) = state.error.read().as_ref() {
                    div { class: "tc-api-error", role: "alert",
                        Icon { name: "warning" }
                        span { "{error.message}" }
                        button { r#type: "button", aria_label: "Dismiss error", onclick: move |_| state.error.set(None), Icon { name: "close", size: 16 } }
                    }
                }
                {children}
            }
            Assistant { route, open: assistant_open, fines_attached }

            if command_open() {
                div { class: "tc-command-backdrop", role: "presentation", onclick: move |_| command_open.set(false),
                    section { class: "tc-command", role: "dialog", aria_modal: "true", aria_label: "Command palette", onclick: move |event| event.stop_propagation(),
                        div { class: "tc-command-input",
                            Icon { name: "search" }
                            input { autofocus: true, r#type: "text", placeholder: "Go to a page or run a command…", value: "{command_query}", oninput: move |event| command_query.set(event.value()) }
                            kbd { "esc" }
                        }
                        div { class: "tc-command-results",
                            if command_query().to_lowercase() == "map" {
                                p { class: "tc-command-caption", "Suggested" }
                                button { r#type: "button", onclick: move |_| { route.set(DemoRoute::TrialBalance); command_open.set(false); command_query.set(String::new()); }, span { "Map account 6900" } kbd { "Enter" } }
                                button { r#type: "button", onclick: move |_| { route.set(DemoRoute::TrialBalance); command_open.set(false); command_query.set(String::new()); }, span { "Go to Trial balance" } kbd { "G then T" } }
                                button { r#type: "button", onclick: move |_| { route.set(DemoRoute::Review); command_open.set(false); command_query.set(String::new()); }, span { "Export working paper (CSV)" } kbd { "Ctrl E" } }
                                div { class: "tc-menu-divider" }
                                p { class: "tc-command-caption", "Ask the assistant" }
                                button { r#type: "button", onclick: move |_| { assistant_open.set(true); command_open.set(false); command_query.set(String::new()); }, span { "Which accounts still need mapping?" } }
                            } else {
                                p { class: "tc-command-caption", "WORKPAPER" }
                                for (item, label, icon, _) in navigation.into_iter().filter(|(_, label, _, _)| label.to_lowercase().contains(&command_query().to_lowercase())) {
                                    button { r#type: "button", onclick: move |_| { route.set(item); command_open.set(false); command_query.set(String::new()); },
                                        Icon { name: icon }
                                        span { "{label}" }
                                        Icon { name: "arrow", size: 16 }
                                    }
                                }
                                if "reset password".contains(&command_query().to_lowercase()) {
                                    button { r#type: "button", onclick: move |_| { route.set(DemoRoute::ResetPassword); command_open.set(false); }, Icon { name: "scope" } span { "Reset password" } Icon { name: "arrow", size: 16 } }
                                }
                            }
                        }
                        footer { class: "tc-command-footer", span { "↑↓ Navigate" } span { "↵ Open" } span { "Esc Close" } }
                    }
                }
            }
            if help_open() {
                div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| help_open.set(false),
                    section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "help-title", onclick: move |event| event.stop_propagation(),
                        button { class: "tc-modal-close", r#type: "button", aria_label: "Close help", onclick: move |_| help_open.set(false), "×" }
                        p { class: "tc-eyebrow", "TAXCUT HELP" }
                        h2 { id: "help-title", "Work through the reconciliation" }
                        ol { class: "tc-help-list",
                            li { strong { "Confirm the scope" } span { "Check the entity, income year, source units and GST basis." } }
                            li { strong { "Import and map the trial balance" } span { "Upload the CSV, review the source values and resolve every account." } }
                            li { strong { "Record adjustments with evidence" } span { "Ask the assistant for a starting point, then check the source and calculations yourself." } }
                            li { strong { "Review and export" } span { "Resolve open items, approve the bridge and download the working paper." } }
                        }
                        p { class: "tc-muted", "Keyboard: Ctrl K opens the command palette. The assistant is available on every page." }
                        button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| help_open.set(false), "Got it" }
                    }
                }
            }
            if engagement_open() {
                button { class: "tc-profile-scrim", r#type: "button", aria_label: "Close engagement menu", onclick: move |_| engagement_open.set(false) }
            }
            if tools_open() {
                button { class: "tc-profile-scrim", r#type: "button", aria_label: "Close tools menu", onclick: move |_| tools_open.set(false) }
            }
            if profile_open() {
                button { class: "tc-profile-scrim", r#type: "button", aria_label: "Close account menu", onclick: move |_| profile_open.set(false) }
                ProfileMenu { route, user, on_close: move |_| profile_open.set(false), on_help: move |_| { profile_open.set(false); help_open.set(true); } }
            }
            NewEngagementDialog { open: new_engagement_open, route, scope }
        }
    }
}
