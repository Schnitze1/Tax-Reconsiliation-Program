use super::{DemoRoute, DemoUser};
use dioxus::prelude::*;

#[component]
fn AuthFrame(children: Element) -> Element {
    let mut legal_page = use_signal(|| None::<&'static str>);

    rsx! {
        main { class: "tc-auth",
            section { class: "tc-auth-brand", aria_label: "About TaxCut",
                a { class: "tc-auth-wordmark", href: "#", onclick: move |event| event.prevent_default(), "TaxCut" }
                div { class: "tc-auth-hero",
                    h1 { "Company tax reconciliation,\nwith every number traced to\nits source." }
                    p { "Import a trial balance, link evidence, and review the path to taxable income in one workpaper." }
                }
                nav { class: "tc-auth-footer", aria_label: "Support and legal",
                    for label in ["Help", "Privacy", "Terms"] {
                        button { key: "{label}", r#type: "button", onclick: move |_| legal_page.set(Some(label)), "{label}" }
                    }
                }
            }
            section { class: "tc-auth-content",
                div { class: "tc-auth-form-wrap",
                    {children}
                }
            }
            if let Some(page) = legal_page() {
                div { class: "tc-modal-backdrop", role: "presentation", onclick: move |_| legal_page.set(None),
                    section { class: "tc-modal", role: "dialog", aria_modal: "true", aria_labelledby: "legal-title", onclick: move |event| event.stop_propagation(),
                        button { class: "tc-modal-close", r#type: "button", aria_label: "Close dialog", onclick: move |_| legal_page.set(None), "×" }
                        p { class: "tc-eyebrow", "TAXCUT" }
                        h2 { id: "legal-title", "{page}" }
                        p { "{legal_copy(page)}" }
                        button { class: "tc-button tc-button-primary", r#type: "button", onclick: move |_| legal_page.set(None), "Done" }
                    }
                }
            }
        }
    }
}

fn legal_copy(page: &str) -> &'static str {
    match page {
        "Help" => "For the guided walkthrough, sign in with any work email and password, then use the six-digit code 123456. Your entries stay in this local browser session.",
        "Privacy" => "This local demonstration keeps the account details you enter in browser memory only. Do not enter real client, employee, or tax information.",
        _ => "TaxCut is a demonstration workpaper. It does not provide tax advice, lodge returns, or replace review by a qualified tax professional.",
    }
}

#[component]
pub(crate) fn SignIn(route: Signal<DemoRoute>, user: Signal<DemoUser>) -> Element {
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut submitting = use_signal(|| false);
    let mut organisation_loading = use_signal(|| false);

    rsx! {
        AuthFrame {
            div { class: "tc-auth-form tc-enter",
                h2 { "Sign in" }
                p { class: "tc-auth-subtitle", "Use your work email." }
                form { class: "tc-form", novalidate: true,
                    onsubmit: move |event| {
                        event.prevent_default();
                        let email_value = email().trim().to_owned();
                        if !valid_email(&email_value) {
                            error.set(Some("Enter a valid work email address.".to_owned()));
                            return;
                        }
                        if password().is_empty() {
                            error.set(Some("Enter your password.".to_owned()));
                            return;
                        }
                        error.set(None);
                        submitting.set(true);
                        spawn(async move {
                            pause(650).await;
                            let mut next_user = user();
                            next_user.email = email_value;
                            if next_user.name.is_empty() {
                                next_user.name = "Alex Morgan".to_owned();
                            }
                            if next_user.organisation.is_empty() {
                                next_user.organisation = "Vera & Valenta Pty Ltd".to_owned();
                            }
                            user.set(next_user);
                            submitting.set(false);
                            route.set(DemoRoute::MfaChallenge);
                        });
                    },
                    label { class: "tc-field",
                        span { "Email" }
                        input {
                            r#type: "email",
                            name: "email",
                            autocomplete: "email",
                            placeholder: "name@company.com.au",
                            value: "{email}",
                            oninput: move |event| email.set(event.value()),
                        }
                    }
                    div { class: "tc-field",
                        div { class: "tc-field-label-row",
                            label { r#for: "signin-password", "Password" }
                            button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::ResetPassword), "Forgot your password?" }
                        }
                        input {
                            id: "signin-password",
                            r#type: "password",
                            name: "password",
                            autocomplete: "current-password",
                            placeholder: "Password",
                            value: "{password}",
                            oninput: move |event| password.set(event.value()),
                        }
                    }
                    if let Some(message) = error() {
                        p { class: "tc-form-error", role: "alert", "{message}" }
                    }
                    button { class: "tc-button tc-button-signin", r#type: "submit", disabled: submitting(),
                        if submitting() { span { class: "tc-spinner", aria_hidden: "true" } span { "Signing in…" } } else { "Sign in" }
                    }
                }
                div { class: "tc-divider", span { "or" } }
                button { class: "tc-button tc-button-organisation", r#type: "button", disabled: organisation_loading(),
                    onclick: move |_| {
                        organisation_loading.set(true);
                        spawn(async move {
                            pause(650).await;
                            let mut next_user = user();
                            if next_user.email.is_empty() {
                                next_user.email = "alex@veravalenta.com.au".to_owned();
                            }
                            if next_user.name.is_empty() {
                                next_user.name = "Alex Morgan".to_owned();
                            }
                            if next_user.organisation.is_empty() {
                                next_user.organisation = "Vera & Valenta Pty Ltd".to_owned();
                            }
                            user.set(next_user);
                            organisation_loading.set(false);
                            route.set(DemoRoute::MfaChallenge);
                        });
                    },
                    if organisation_loading() { span { class: "tc-spinner tc-spinner-dark", aria_hidden: "true" } }
                    "Sign in with your organisation"
                }
                p { class: "tc-auth-note", "After you sign in, you'll enter a code from your authenticator app." }
                p { class: "tc-auth-switch", "New to TaxCut? "
                    button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::CreateAccount), "Create an account" }
                }
            }
        }
    }
}

#[component]
pub(crate) fn MfaChallenge(route: Signal<DemoRoute>, user: Signal<DemoUser>) -> Element {
    let code = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut submitting = use_signal(|| false);

    rsx! {
        AuthFrame {
            div { class: "tc-auth-form tc-enter",
                h2 { "Two-step sign-in" }
                p { class: "tc-auth-subtitle", "Enter the six-digit code from your authenticator app. For this walkthrough, use 123456." }
                form { class: "tc-form", novalidate: true,
                    onsubmit: move |event| {
                        event.prevent_default();
                        if code() != "123456" {
                            error.set(Some("That code is not correct. Enter 123456 for this walkthrough.".to_owned()));
                            return;
                        }
                        error.set(None);
                        submitting.set(true);
                        spawn(async move {
                            pause(550).await;
                            submitting.set(false);
                            route.set(DemoRoute::Scope);
                        });
                    },
                    div { class: "tc-field",
                        span { "Authentication code" }
                        SixDigitCode { code }
                    }
                    if let Some(message) = error() { p { class: "tc-form-error", role: "alert", "{message}" } }
                    button { class: "tc-button tc-button-signin", r#type: "submit", disabled: submitting(), if submitting() { span { class: "tc-spinner" } span { "Verifying…" } } else { "Verify and continue" } }
                }
                p { class: "tc-auth-switch", "Signed in as {user.read().email}" }
                button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::SignIn), "Use a different account" }
            }
        }
    }
}

#[component]
pub(crate) fn CreateAccount(route: Signal<DemoRoute>, user: Signal<DemoUser>) -> Element {
    let mut name = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut organisation = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut accepted = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut submitting = use_signal(|| false);
    let has_length = password().chars().count() >= 12;
    let has_cases = password().chars().any(char::is_lowercase) && password().chars().any(char::is_uppercase);
    let has_number = password().chars().any(|character| character.is_ascii_digit());

    rsx! {
        AuthFrame {
            div { class: "tc-auth-form tc-auth-form-create tc-enter",
                div { class: "tc-progress-pair", aria_label: "Step 1 of 2",
                    span { class: "complete" }
                    span {}
                }
                h2 { "Create your account" }
                p { class: "tc-auth-subtitle", "Step 1 of 2. Next you'll set up two-step sign-in." }
                form { class: "tc-form", novalidate: true,
                    onsubmit: move |event| {
                        event.prevent_default();
                        let validation = if name().trim().len() < 2 {
                            Some("Enter your full name.".to_owned())
                        } else if !valid_email(email().trim()) {
                            Some("Enter a valid work email address.".to_owned())
                        } else if organisation().trim().len() < 2 {
                            Some("Enter your organisation.".to_owned())
                        } else if !(has_length && has_cases && has_number) {
                            Some("Your password must meet all three requirements.".to_owned())
                        } else if !accepted() {
                            Some("Agree to the Terms and Privacy Policy to continue.".to_owned())
                        } else {
                            None
                        };
                        if let Some(message) = validation {
                            error.set(Some(message));
                            return;
                        }
                        error.set(None);
                        submitting.set(true);
                        let name_value = name().trim().to_owned();
                        let email_value = email().trim().to_owned();
                        let organisation_value = organisation().trim().to_owned();
                        spawn(async move {
                            pause(700).await;
                            user.set(DemoUser { name: name_value, email: email_value, organisation: organisation_value });
                            submitting.set(false);
                            route.set(DemoRoute::TwoStepSetup);
                        });
                    },
                    label { class: "tc-field",
                        span { "Full name" }
                        input { r#type: "text", name: "name", autocomplete: "name", placeholder: "Full name", value: "{name}", oninput: move |event| name.set(event.value()) }
                    }
                    label { class: "tc-field",
                        span { "Work email" }
                        input { r#type: "email", name: "email", autocomplete: "email", placeholder: "name@company.com.au", value: "{email}", oninput: move |event| email.set(event.value()) }
                    }
                    label { class: "tc-field",
                        span { "Organisation" }
                        input { r#type: "text", name: "organisation", autocomplete: "organization", placeholder: "Organisation", value: "{organisation}", oninput: move |event| organisation.set(event.value()) }
                    }
                    label { class: "tc-field",
                        span { "Password" }
                        input { r#type: "password", name: "new-password", autocomplete: "new-password", placeholder: "Password", value: "{password}", oninput: move |event| password.set(event.value()) }
                    }
                    div { class: "tc-password-rules", aria_label: "Password requirements",
                        PasswordRule { met: password().is_empty() || has_length, text: "At least 12 characters" }
                        PasswordRule { met: has_cases, text: "Upper and lower case letters" }
                        PasswordRule { met: password().is_empty() || has_number, text: "A number" }
                    }
                    label { class: "tc-check-label",
                        input { r#type: "checkbox", checked: accepted(), onchange: move |event| accepted.set(event.checked()) }
                        span { "I agree to the Terms and Privacy Policy" }
                    }
                    if let Some(message) = error() { p { class: "tc-form-error", role: "alert", "{message}" } }
                    button { class: "tc-button tc-button-signin", r#type: "submit", disabled: submitting(),
                        if submitting() { span { class: "tc-spinner" } span { "Creating account…" } } else { "Create account" }
                    }
                }
                p { class: "tc-auth-switch", "Already have an account? "
                    button { class: "tc-link", r#type: "button", onclick: move |_| route.set(DemoRoute::SignIn), "Sign in" }
                }
            }
        }
    }
}

#[component]
fn PasswordRule(met: bool, text: &'static str) -> Element {
    rsx! {
        div { class: if met { "tc-password-rule met" } else { "tc-password-rule" },
            span { class: "tc-rule-dot", aria_hidden: "true" }
            span { "{text}" }
        }
    }
}

#[component]
pub(crate) fn TwoStepSetup(route: Signal<DemoRoute>, user: Signal<DemoUser>) -> Element {
    let code = use_signal(String::new);
    let mut copied = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut submitting = use_signal(|| false);
    let mut recovery = use_signal(|| false);
    let mut recovery_copied = use_signal(|| false);
    let recovery_codes = "TC7K-92MQ-4X\nP8RV-3LDA-6N\nM2XA-7QWE-9C\nK4QF-7XJ2-9W\n3TRA-8N5P-2D\nH6TY-1KXZ-8B";

    rsx! {
        AuthFrame {
            if recovery() {
                div { class: "tc-auth-form tc-enter",
                    div { class: "tc-progress-pair", span { class: "complete" } span { class: "complete" } }
                    h2 { "Save your recovery codes" }
                    p { class: "tc-auth-subtitle", "Store these one-time codes somewhere safe. Each code can be used once if you lose access to your authenticator app." }
                    pre { class: "tc-recovery-codes", "{recovery_codes}" }
                    div { class: "tc-recovery-actions",
                        button { class: "tc-button tc-button-secondary", r#type: "button", onclick: move |_| {
                            copy_to_clipboard(recovery_codes);
                            recovery_copied.set(true);
                        }, if recovery_copied() { "Copied" } else { "Copy codes" } }
                        a { class: "tc-button tc-button-secondary", href: "data:text/plain;charset=utf-8,TC7K-92MQ-4X%0AP8RV-3LDA-6N%0AM2XA-7QWE-9C%0AK4QF-7XJ2-9W%0A3TRA-8N5P-2D%0AH6TY-1KXZ-8B", download: "taxcut-recovery-codes.txt", "Download" }
                    }
                    button { class: "tc-button tc-button-signin", r#type: "button", onclick: move |_| route.set(DemoRoute::Scope), "Continue to TaxCut" }
                }
            } else {
                div { class: "tc-auth-form tc-auth-form-setup tc-enter",
                    div { class: "tc-progress-pair", aria_label: "Step 2 of 2", span { class: "complete tc-progress-success" } span { class: "complete" } }
                    h2 { "Set up two-step sign-in" }
                    p { class: "tc-auth-subtitle", "Step 2 of 2. You'll use a code from your authenticator app to sign in and to export working papers." }
                    div { class: "tc-setup-step tc-setup-install",
                        h3 { "1. Install an authenticator app" }
                        p { "Any app that makes time-based codes works." }
                    }
                    div { class: "tc-setup-step tc-setup-scan",
                        h3 { "2. Scan this code" }
                        div { class: "tc-qr-row",
                            div { class: "tc-qr", QrCode {} }
                            div { class: "tc-key-block",
                                p { "Can't scan? Enter this key in your app." }
                                strong { "K4QF 7XJ2 9WMD\n3TRA" }
                                button { class: "tc-button tc-button-secondary tc-copy-key", r#type: "button", onclick: move |_| {
                                    copy_to_clipboard("K4QF7XJ29WMD3TRA");
                                    copied.set(true);
                                }, if copied() { "Copied" } else { "Copy key" } }
                            }
                        }
                    }
                    div { class: "tc-setup-step tc-setup-code",
                        h3 { "3. Enter the 6-digit code" }
                        SixDigitCode { code }
                    }
                    if let Some(message) = error() { p { class: "tc-form-error", role: "alert", "{message}" } }
                    button { class: "tc-button tc-button-signin tc-setup-verify", r#type: "button", disabled: submitting(),
                        onclick: move |_| {
                            if code() != "123456" {
                                error.set(Some("Enter 123456 to verify this local demonstration.".to_owned()));
                                return;
                            }
                            error.set(None);
                            submitting.set(true);
                            spawn(async move {
                                pause(650).await;
                                submitting.set(false);
                                recovery.set(true);
                            });
                        },
                        if submitting() { span { class: "tc-spinner" } span { "Verifying…" } } else { "Verify and turn on" }
                    }
                    p { class: "tc-auth-note", "You'll get recovery codes next. "
                        a { class: "tc-link", href: "#", onclick: move |event| { event.prevent_default(); route.set(DemoRoute::Scope); }, "Use a passkey or Windows Hello instead" }
                    }
                }
            }
        }
    }
}

#[component]
fn QrCode() -> Element {
    rsx! {
        svg { view_box: "0 0 25 25", shape_rendering: "crispEdges",
            title { "Authenticator setup QR code" }
            rect { width: "25", height: "25", fill: "#ffffff" }
            QrFinder { x: 1, y: 1 }
            QrFinder { x: 17, y: 1 }
            QrFinder { x: 1, y: 17 }
            for y in 1..24 {
                for x in 1..24 {
                    if !in_finder(x, y) && ((x * 3 + y * 5 + x * y) % 7 < 3 || (x + y) % 11 == 0) {
                        rect { x: "{x}", y: "{y}", width: "1", height: "1", fill: "#111111" }
                    }
                }
            }
        }
    }
}

#[component]
fn QrFinder(x: i32, y: i32) -> Element {
    rsx! {
        rect { x: "{x}", y: "{y}", width: "7", height: "7", fill: "#111111" }
        rect { x: "{x + 1}", y: "{y + 1}", width: "5", height: "5", fill: "#ffffff" }
        rect { x: "{x + 2}", y: "{y + 2}", width: "3", height: "3", fill: "#111111" }
    }
}

fn in_finder(x: i32, y: i32) -> bool {
    [(1, 1), (17, 1), (1, 17)].into_iter().any(|(fx, fy)| {
        (fx - 1..=fx + 7).contains(&x) && (fy - 1..=fy + 7).contains(&y)
    })
}

#[component]
pub(super) fn SixDigitCode(code: Signal<String>) -> Element {
    rsx! {
        div { class: "tc-six-digit", role: "group", aria_label: "Six-digit authentication code",
            for index in 0..6 {
                input {
                    key: "{index}",
                    id: "tc-code-{index}",
                    r#type: "text",
                    inputmode: "numeric",
                    autocomplete: if index == 0 { "one-time-code" } else { "off" },
                    maxlength: "1",
                    aria_label: "Digit {index + 1}",
                    value: "{code().chars().nth(index).unwrap_or(' ')}",
                    oninput: move |event| {
                        let mut current = code().chars().collect::<Vec<_>>();
                        current.resize(6, ' ');
                        current[index] = event.value().chars().rev().find(char::is_ascii_digit).unwrap_or(' ');
                        let next = current.into_iter().collect::<String>().trim_end().to_owned();
                        code.set(next);
                        if !event.value().is_empty() && index < 5 {
                            focus_code_input(index + 1);
                        }
                    },
                    onkeydown: move |event| {
                        if event.key() == Key::Backspace && code().chars().count() <= index && index > 0 {
                            focus_code_input(index - 1);
                        }
                    },
                }
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_code_input(index: usize) {
    use wasm_bindgen::JsCast;
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&format!("tc-code-{index}")))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.focus();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_code_input(_index: usize) {}

fn copy_to_clipboard(text: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.navigator().clipboard().write_text(text);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = text;
}

#[component]
pub(crate) fn ResetPassword(route: Signal<DemoRoute>) -> Element {
    let mut email = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut submitting = use_signal(|| false);
    let mut sent = use_signal(|| false);

    rsx! {
        AuthFrame {
            div { class: "tc-auth-form tc-enter",
                h2 { "Reset your password" }
                p { class: "tc-auth-subtitle", "Enter your work email. If it matches an account, we'll send a link that works for 30 minutes." }
                if sent() {
                    div { class: "tc-reset-success", role: "status",
                        span { class: "tc-success-mark", aria_hidden: "true", "✓" }
                        div { strong { "Check your email" } p { "If {email} matches an account, a password reset link is on its way." } }
                    }
                } else {
                    form { class: "tc-form", novalidate: true,
                        onsubmit: move |event| {
                            event.prevent_default();
                            if !valid_email(email().trim()) {
                                error.set(Some("Enter a valid work email address.".to_owned()));
                                return;
                            }
                            error.set(None);
                            submitting.set(true);
                            spawn(async move {
                                pause(650).await;
                                submitting.set(false);
                                sent.set(true);
                            });
                        },
                        label { class: "tc-field",
                            span { "Email" }
                            input { r#type: "email", autocomplete: "email", placeholder: "name@company.com.au", value: "{email}", oninput: move |event| email.set(event.value()) }
                        }
                        if let Some(message) = error() { p { class: "tc-form-error", role: "alert", "{message}" } }
                        button { class: "tc-button tc-button-signin", r#type: "submit", disabled: submitting(), if submitting() { span { class: "tc-spinner" } span { "Sending…" } } else { "Send reset link" } }
                    }
                }
                button { class: "tc-link tc-back-link", r#type: "button", onclick: move |_| route.set(DemoRoute::SignIn), "Back to sign in" }
            }
        }
    }
}

fn valid_email(value: &str) -> bool {
    let mut parts = value.split('@');
    matches!((parts.next(), parts.next(), parts.next()), (Some(local), Some(domain), None) if !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.'))
}

pub(super) async fn pause(milliseconds: u32) {
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(milliseconds).await;
    #[cfg(not(target_arch = "wasm32"))]
    let _ = milliseconds;
}
