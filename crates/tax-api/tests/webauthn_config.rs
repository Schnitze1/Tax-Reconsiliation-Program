use anyhow::{Context, Result};
use serde_json::{Value, json};

fn realm_flow<'a>(realm: &'a Value, alias: &str) -> Result<&'a Value> {
    realm["authenticationFlows"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|flow| flow["alias"] == alias)
        .with_context(|| format!("realm flow {alias} is missing"))
}

fn realm_execution<'a>(flow: &'a Value, authenticator: &str) -> Result<&'a Value> {
    flow["authenticationExecutions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|execution| execution["authenticator"] == authenticator)
        .with_context(|| format!("realm execution {authenticator} is missing"))
}

fn realm_authenticator_config<'a>(realm: &'a Value, alias: &str) -> Result<&'a Value> {
    realm["authenticatorConfig"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|config| config["alias"] == alias)
        .with_context(|| format!("realm authenticator config {alias} is missing"))
}

fn realm_user<'a>(realm: &'a Value, username: &str) -> Result<&'a Value> {
    realm["users"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|user| user["username"] == username)
        .with_context(|| format!("realm user {username} is missing"))
}

#[test]
fn realm_webauthn_configuration_preserves_existing_authentication_contract() -> Result<()> {
    let realm: Value = serde_json::from_str(include_str!(
        "../../../infra/keycloak/realm-tax-reconciliation.json"
    ))?;
    let conditional = realm_flow(&realm, "tax-browser-mfa Browser - Conditional 2FA")?;
    let webauthn = realm_execution(conditional, "webauthn-authenticator")?;
    assert_eq!(webauthn["requirement"], "ALTERNATIVE");
    assert_eq!(webauthn["authenticatorConfig"], "tax-webauthn-amr");
    assert_eq!(webauthn["priority"], 40);
    assert_eq!(webauthn["authenticatorFlow"], false);
    assert_eq!(
        realm_authenticator_config(&realm, "tax-webauthn-amr")?["config"],
        json!({
            "default.reference.value": "webauthn",
            "default.reference.maxAge": "600"
        })
    );

    assert_eq!(realm["webAuthnPolicyRpId"], "localhost");
    assert_eq!(
        realm["webAuthnPolicyUserVerificationRequirement"],
        "required"
    );
    assert_eq!(realm["webAuthnPolicyAuthenticatorAttachment"], "platform");
    assert_eq!(
        realm["webAuthnPolicyAttestationConveyancePreference"],
        "none"
    );

    let users = realm["users"].as_array().context("realm users")?;
    for user in users {
        let username = user["username"].as_str().context("realm username")?;
        let has_webauthn_registration = user["requiredActions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|action| action == "webauthn-register");
        assert_eq!(
            has_webauthn_registration,
            username == "alpha.mfa",
            "unexpected WebAuthn registration requirement for {username}"
        );
    }
    assert_eq!(
        realm_user(&realm, "alpha.mfa")?["requiredActions"],
        json!(["webauthn-register"])
    );
    assert_eq!(
        realm_user(&realm, "alpha.tester")?["requiredActions"],
        json!([])
    );

    assert_eq!(realm["browserFlow"], "tax-browser-mfa");
    assert_eq!(realm["otpPolicyType"], "totp");
    assert_eq!(realm["otpPolicyAlgorithm"], "HmacSHA256");
    assert_eq!(realm["otpPolicyDigits"], 6);
    assert_eq!(realm["otpPolicyPeriod"], 30);
    assert_eq!(realm["otpPolicyInitialCounter"], 0);
    assert_eq!(realm["otpPolicyLookAheadWindow"], 1);
    assert_eq!(realm["otpPolicyCodeReusable"], false);
    let otp = realm_execution(conditional, "auth-otp-form")?;
    assert_eq!(otp["authenticatorConfig"], "tax-otp-amr");
    assert_eq!(otp["requirement"], "ALTERNATIVE");
    assert_eq!(otp["priority"], 30);
    assert_eq!(
        realm_authenticator_config(&realm, "tax-otp-amr")?["config"],
        json!({
            "default.reference.value": "otp",
            "default.reference.maxAge": "600"
        })
    );

    let forms = realm_flow(&realm, "tax-browser-mfa forms")?;
    let password = realm_execution(forms, "auth-username-password-form")?;
    assert_eq!(password["authenticatorConfig"], "tax-password-amr");
    assert_eq!(password["requirement"], "REQUIRED");
    assert_eq!(password["priority"], 10);
    assert_eq!(
        realm_authenticator_config(&realm, "tax-password-amr")?["config"],
        json!({
            "default.reference.value": "pwd",
            "default.reference.maxAge": "600"
        })
    );

    let client = realm["clients"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|client| client["clientId"] == "tax-reconciliation-web")
        .context("web client")?;
    assert_eq!(client["publicClient"], true);
    assert_eq!(client["standardFlowEnabled"], true);
    assert_eq!(client["directAccessGrantsEnabled"], false);
    assert_eq!(client["implicitFlowEnabled"], false);
    assert_eq!(client["attributes"]["pkce.code.challenge.method"], "S256");

    let conditional_reference = forms["authenticationExecutions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|execution| execution["flowAlias"] == "tax-browser-mfa Browser - Conditional 2FA")
        .context("conditional 2FA flow reference")?;
    assert_eq!(conditional_reference["requirement"], "CONDITIONAL");
    assert_eq!(conditional_reference["priority"], 20);
    let configured = realm_execution(conditional, "conditional-user-configured")?;
    assert_eq!(configured["requirement"], "REQUIRED");
    assert_eq!(configured["priority"], 10);
    let credential = realm_execution(conditional, "conditional-credential")?;
    assert_eq!(
        credential["authenticatorConfig"],
        "tax-browser-mfa browser-conditional-credential"
    );
    assert_eq!(credential["requirement"], "REQUIRED");
    assert_eq!(credential["priority"], 20);
    assert_eq!(
        realm_authenticator_config(&realm, "tax-browser-mfa browser-conditional-credential")?["config"],
        json!({"credentials": "webauthn-passwordless"})
    );
    let recovery = realm_execution(conditional, "auth-recovery-authn-code-form")?;
    assert_eq!(recovery["requirement"], "DISABLED");
    assert_eq!(recovery["priority"], 50);

    for setting in [
        "ssoSessionIdleTimeout",
        "ssoSessionMaxLifespan",
        "ssoSessionIdleTimeoutRememberMe",
        "ssoSessionMaxLifespanRememberMe",
        "offlineSessionIdleTimeout",
        "offlineSessionMaxLifespan",
        "clientSessionIdleTimeout",
        "clientSessionMaxLifespan",
    ] {
        assert!(
            realm.get(setting).is_none(),
            "session setting {setting} must remain at its existing Keycloak default"
        );
    }
    Ok(())
}
