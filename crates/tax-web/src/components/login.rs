use crate::{
    WorkspaceCoordinator,
    api::{ApiClient, AuthSession},
};
use dioxus::prelude::*;

#[component]
pub(crate) fn Login(auth: Signal<Option<AuthSession>>) -> Element {
    let coordinator = use_context::<WorkspaceCoordinator>();
    let error = use_signal(|| None::<String>);
    let checking = use_signal(|| true);
    let mut starting = use_signal(|| false);

    use_effect(move || {
        let mut auth = auth;
        let mut error = error;
        let mut checking = checking;
        spawn(async move {
            match ApiClient::new().me().await {
                Ok(session) => {
                    auth.set(Some(session));
                    coordinator.refresh();
                }
                Err(error_value) if error_value.status == Some(401) => {}
                Err(error_value) => error.set(Some(error_value.message)),
            }
            checking.set(false);
        });
    });

    rsx! {
        main { class: "login-shell",
            section { class: "login-panel", aria_labelledby: "login-title",
                p { class: "eyebrow", "TAX RECONCILIATION" }
                h1 { id: "login-title", "Sign in to your workpaper" }
                p { class: "login-intro", "Use your organisation's Keycloak account to continue. Your password and session token are not stored in this browser application." }
                if checking() {
                    p { class: "login-note", role: "status", "Checking for an existing secure session…" }
                }
                button {
                    class: "button primary login-button",
                    r#type: "button",
                    disabled: starting() || checking(),
                    onclick: move |_| {
                        starting.set(true);
                        redirect_to_provider(&ApiClient::new().login_url());
                    },
                    if starting() { "Opening Keycloak…" } else { "Continue with Keycloak" }
                }
                if let Some(message) = error.read().as_ref() {
                    p { class: "form-error", role: "alert", "{message}" }
                }
                p { class: "login-note", "Keycloak returns you to this application with an HttpOnly secure session. Sensitive actions require recent MFA." }
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn redirect_to_provider(url: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.location().set_href(url);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn redirect_to_provider(_url: &str) {}
