use std::{env, future::Future, net::IpAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use chrono::Duration;
use fs2::FileExt;
use hmac::{Hmac, Mac};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::{PgPool, postgres::PgPoolOptions};
use tax_api::{AuthServices, authenticated_app, demo_state};
use tax_auth::{OidcConfig, OidcService, SessionService};
use tokio::sync::Mutex;
use tower::ServiceExt;
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
const TEST_DATABASE_PREFIX: &str = "tax_api_auth_test_";
const BOOTSTRAP_SQL: &str = include_str!("../../../db/bootstrap.sql");
const ISSUER: &str = "http://127.0.0.1:8081/realms/tax-reconciliation";
const CLIENT_ID: &str = "tax-reconciliation-web";
const CALLBACK_URL: &str = "http://127.0.0.1:8080/auth/callback";
const APP_URL: &str = "http://127.0.0.1:5173/";
const TEST_PASSWORD: &str = "alpha_local_dev_password_only";
const KEYCLOAK_ORIGIN: &str = "http://127.0.0.1:8081";
const TRIAL_BALANCE_CSV: &str = include_str!("../../../fixtures/trial-balance-2025-26.csv");

static TEST_DATABASE_LOCK: Mutex<()> = Mutex::const_new(());

struct TestContext {
    admin: PgPool,
    auth: PgPool,
    user_id: Uuid,
    keycloak_username: String,
    totp_counter_path: PathBuf,
    totp_secret: Mutex<Option<String>>,
}

struct TestLogin {
    name: String,
    password: String,
}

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

#[tokio::test]
async fn engagements_require_a_valid_session_and_csrf_for_state_changes() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let app = test_app(&context).await?;
        let (status, _, _) = request(&app, Method::GET, "/api/health", None, None, None).await;
        assert_eq!(status, StatusCode::OK);
        for invalid_cookie in [None, Some("tax_session=invalid-session")] {
            let (status, _, _) = request(
                &app,
                Method::GET,
                "/api/engagements/demo",
                invalid_cookie,
                None,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }

        let issued = session_service(&context)?
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let cookie = format!("tax_session={}", issued.session_token());
        let (status, _, _) = request(
            &app,
            Method::GET,
            "/api/engagements/demo",
            Some(&cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, headers, body) =
            request(&app, Method::GET, "/auth/me", Some(&cookie), None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .map(|value| value.as_bytes()),
            Some(b"no-store".as_slice())
        );
        let me: Value = serde_json::from_slice(&body)?;
        assert_eq!(me["user_id"], context.user_id.to_string());
        assert_eq!(me["amr"], json!([]));
        assert!(me["auth_time"].is_null());
        assert!(me["mfa_satisfied_at"].is_null());
        let csrf = me["csrf_token"]
            .as_str()
            .context("current CSRF token missing from /auth/me")?
            .to_owned();

        let assessment = json!({
            "aggregated_turnover": "1000000",
            "assessable_income": "1000000",
            "bre_passive_income": "250000",
            "corporate_tax_entity_confirmed": true,
            "aggregation_complete": true,
            "passive_income_classification_complete": true
        });
        for invalid_csrf in [None, Some("not-the-current-csrf-token")] {
            let (status, _, _) = request(
                &app,
                Method::POST,
                "/api/engagements/demo/bre-assessment",
                Some(&cookie),
                invalid_csrf,
                Some(assessment.clone()),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
        }
        let (status, _, _) = request(
            &app,
            Method::POST,
            "/api/engagements/demo/bre-assessment",
            Some(&cookie),
            Some(&csrf),
            Some(assessment),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn logout_requires_csrf_revokes_the_session_and_clears_the_cookie() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let app = test_app(&context).await?;
        let issued = session_service(&context)?
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let cookie = format!("tax_session={}", issued.session_token());
        let (_, _, body) = request(&app, Method::GET, "/auth/me", Some(&cookie), None, None).await;
        let me: Value = serde_json::from_slice(&body)?;
        let csrf = me["csrf_token"].as_str().context("CSRF token")?.to_owned();

        for invalid_csrf in [None, Some("wrong-csrf")] {
            let (status, _, _) = request(
                &app,
                Method::POST,
                "/auth/logout",
                Some(&cookie),
                invalid_csrf,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
        }

        let (status, headers, _) = request(
            &app,
            Method::POST,
            "/auth/logout",
            Some(&cookie),
            Some(&csrf),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .map(|value| value.as_bytes()),
            Some(b"no-store".as_slice())
        );
        let cleared = headers
            .get(header::SET_COOKIE)
            .context("logout must clear the session cookie")?
            .to_str()?;
        assert!(cleared.starts_with("tax_session=;"), "{cleared}");
        for attribute in ["HttpOnly", "SameSite=Lax", "Path=/", "Max-Age=0"] {
            assert!(
                cleared.contains(attribute),
                "missing {attribute}: {cleared}"
            );
        }
        assert!(
            !cleared.contains("Secure"),
            "local HTTP override: {cleared}"
        );
        let revoked_at: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT revoked_at FROM public.sessions WHERE id = $1")
                .bind(issued.session().session_id)
                .fetch_one(&context.admin)
                .await?;
        assert!(revoked_at.is_some());

        for uri in ["/auth/me", "/api/engagements/demo"] {
            let (status, _, _) =
                request(&app, Method::GET, uri, Some(&cookie), Some(&csrf), None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "old session at {uri}");
        }

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn authenticated_cors_is_limited_to_local_origins_and_csrf_credentials() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let app = test_app(&context).await?;
        for origin in [
            "http://127.0.0.1:5173",
            "http://localhost:5173",
            "http://127.0.0.1:5174",
            "http://localhost:5174",
        ] {
            let response = app.clone().oneshot(cors_preflight(origin)?).await?;
            assert_eq!(response.status(), StatusCode::OK);
            let headers = response.headers();
            assert_eq!(
                headers
                    .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                    .context("allowed origin")?
                    .to_str()?,
                origin
            );
            assert_eq!(
                headers
                    .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
                    .context("allowed credentials")?
                    .to_str()?,
                "true"
            );
            let allowed_headers = headers
                .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
                .context("allowed request headers")?
                .to_str()?;
            assert!(allowed_headers.contains("x-csrf-token"));
        }

        let response = app
            .clone()
            .oneshot(cors_preflight("https://attacker.invalid")?)
            .await?;
        assert!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none()
        );
        assert!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
                .is_none()
        );

        close(context).await?;
        Ok(())
    })
    .await
}

fn cors_preflight(origin: &str) -> Result<Request<Body>> {
    Ok(Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/engagements/demo/bre-assessment")
        .header(header::ORIGIN, origin)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header(
            header::ACCESS_CONTROL_REQUEST_HEADERS,
            "content-type,x-csrf-token",
        )
        .body(Body::empty())?)
}

fn assert_protected_response_headers(headers: &HeaderMap) -> Result<()> {
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .context("protected response Cache-Control")?
            .to_str()?,
        "no-store"
    );
    let varies_by_cookie = headers
        .get_all(header::VARY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|value| value.trim().eq_ignore_ascii_case("cookie"));
    assert!(varies_by_cookie, "protected response must Vary by Cookie");
    Ok(())
}

fn cookie_from_headers(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|value| {
            value
                .split(';')
                .next()
                .filter(|pair| pair.starts_with(&format!("{name}=")))
                .map(str::to_owned)
        })
}

fn assert_no_named_cookie(headers: &HeaderMap, name: &str) {
    assert!(
        cookie_from_headers(headers, name).is_none(),
        "unexpected {name} cookie"
    );
}

fn assert_browser_cookie_attributes(headers: &HeaderMap, secure: bool) -> Result<()> {
    let cookie = browser_set_cookie(headers)?;
    for attribute in ["HttpOnly", "SameSite=Lax", "Path=/auth"] {
        assert!(cookie.contains(attribute), "missing {attribute}: {cookie}");
    }
    assert_eq!(cookie.contains("; Secure"), secure, "{cookie}");
    let max_age = cookie
        .split(';')
        .find_map(|part| part.trim().strip_prefix("Max-Age="))
        .context("browser binding Max-Age")?
        .parse::<u64>()?;
    assert!(max_age > 0 && max_age <= 600, "Max-Age={max_age}");
    Ok(())
}

fn assert_browser_cookie_cleared(headers: &HeaderMap, secure: bool) -> Result<()> {
    let cookie = browser_set_cookie(headers)?;
    assert!(cookie.starts_with("oidc_browser=;"), "{cookie}");
    for attribute in ["HttpOnly", "SameSite=Lax", "Path=/auth", "Max-Age=0"] {
        assert!(cookie.contains(attribute), "missing {attribute}: {cookie}");
    }
    assert_eq!(cookie.contains("; Secure"), secure, "{cookie}");
    Ok(())
}

fn browser_set_cookie(headers: &HeaderMap) -> Result<&str> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("oidc_browser="))
        .context("browser binding Set-Cookie")
}

#[tokio::test]
async fn authenticated_engagement_responses_are_no_store_and_vary_by_cookie() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let app = test_app(&context).await?;
        let issued = session_service(&context)?
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        sqlx::query(
            "UPDATE public.sessions \
             SET amr = '[\"otp\"]', auth_time = statement_timestamp(), \
                 mfa_satisfied_at = statement_timestamp() \
             WHERE id = $1",
        )
        .bind(issued.session().session_id)
        .execute(&context.admin)
        .await?;
        let cookie = format!("tax_session={}", issued.session_token());
        let (_, _, body) = request(&app, Method::GET, "/auth/me", Some(&cookie), None, None).await;
        let me: Value = serde_json::from_slice(&body)?;
        let csrf = me["csrf_token"].as_str().context("CSRF token")?.to_owned();

        let (status, headers, _) = request(
            &app,
            Method::GET,
            "/api/engagements/demo",
            Some(&cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_protected_response_headers(&headers)?;

        let import = json!({"csv": TRIAL_BALANCE_CSV, "gst_basis": "exclusive"});
        let (status, headers, _) = request(
            &app,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&cookie),
            Some(&csrf),
            Some(import),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_protected_response_headers(&headers)?;

        let (status, headers, body) = request(
            &app,
            Method::GET,
            "/api/engagements/demo/working-paper.csv",
            Some(&cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        assert_protected_response_headers(&headers)?;
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .context("working-paper content type")?
                .to_str()?,
            "text/csv; charset=utf-8"
        );
        assert!(String::from_utf8_lossy(&body).contains("taxable_income_before_losses"));

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn callback_is_bound_to_the_initiating_browser() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        link_keycloak_identity(&context).await?;
        let app = test_app_with_cookie_override(&context, false).await?;

        let (status, headers, _) =
            request(&app, Method::GET, "/auth/login", None, None, None).await;
        assert_eq!(status, StatusCode::FOUND);
        let browser_a = cookie_from_headers(&headers, "oidc_browser")
            .context("browser A must receive a pre-authentication binding cookie")?;
        assert_browser_cookie_attributes(&headers, true)?;
        let authorization_url = Url::parse(
            headers
                .get(header::LOCATION)
                .context("login Location")?
                .to_str()?,
        )?;
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = format!(
            "{}?{}",
            callback.path(),
            callback.query().context("callback query")?
        );

        let (status, headers, _) =
            request(&app, Method::GET, "/auth/login", None, None, None).await;
        assert_eq!(status, StatusCode::FOUND);
        let browser_b = cookie_from_headers(&headers, "oidc_browser")
            .context("browser B must receive an independent binding cookie")?;
        assert_ne!(browser_a, browser_b);
        let consumed_before: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.oidc_flows WHERE consumed_at IS NOT NULL",
        )
        .fetch_one(&context.admin)
        .await?;

        for wrong_browser in [None, Some(browser_b.as_str())] {
            let (status, headers, _) = request(
                &app,
                Method::GET,
                &callback_target,
                wrong_browser,
                None,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_no_named_cookie(&headers, "tax_session");
            assert_browser_cookie_cleared(&headers, true)?;
            let consumed_after: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.oidc_flows WHERE consumed_at IS NOT NULL",
            )
            .fetch_one(&context.admin)
            .await?;
            assert_eq!(
                consumed_after, consumed_before,
                "a missing or wrong browser binding must not consume the flow"
            );
            let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.sessions")
                .fetch_one(&context.admin)
                .await?;
            assert_eq!(session_count, 0);
        }

        let (status, headers, _) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser_a),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::SEE_OTHER,
            "the legitimate browser must still be able to complete the flow"
        );
        let session = cookie_from_headers(&headers, "tax_session")
            .context("legitimate browser must receive a session")?;
        assert_browser_cookie_cleared(&headers, true)?;
        let (status, _, _) =
            request(&app, Method::GET, "/auth/me", Some(&session), None, None).await;
        assert_eq!(status, StatusCode::OK);

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn callback_rejects_an_unlinked_identity_without_creating_user_or_session() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        ensure_mfa_enrolled(&context).await?;
        let app = test_app(&context).await?;
        let (status, headers, _) =
            request(&app, Method::GET, "/auth/login", None, None, None).await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .map(|value| value.as_bytes()),
            Some(b"no-store".as_slice())
        );
        let browser = cookie_from_headers(&headers, "oidc_browser")
            .context("login must bind the initiating browser")?;
        assert_browser_cookie_attributes(&headers, false)?;
        let authorization_url = Url::parse(
            headers
                .get(header::LOCATION)
                .context("login Location")?
                .to_str()?,
        )?;
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = format!(
            "{}?{}",
            callback.path(),
            callback.query().context("callback query")?
        );

        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            headers
                .get(header::CACHE_CONTROL)
                .map(|value| value.as_bytes()),
            Some(b"no-store".as_slice())
        );
        let error: Value = serde_json::from_slice(&body)?;
        assert_eq!(error["code"], "identity_not_linked");
        let rendered = String::from_utf8_lossy(&body);
        for query_parameter in callback.query_pairs() {
            assert!(!rendered.contains(query_parameter.1.as_ref()));
        }
        assert_no_named_cookie(&headers, "tax_session");
        assert_browser_cookie_cleared(&headers, false)?;
        let user_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.users")
            .fetch_one(&context.admin)
            .await?;
        let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.sessions")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(user_count, 1);
        assert_eq!(session_count, 0);

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn password_only_login_cannot_satisfy_mfa_or_issue_a_session() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        link_password_only_identity(&context).await?;
        let app = test_app_with_cookie_override(&context, false).await?;
        let (status, headers, _) =
            request(&app, Method::GET, "/auth/login", None, None, None).await;
        assert_eq!(status, StatusCode::FOUND);
        let browser = cookie_from_headers(&headers, "oidc_browser")
            .context("login must bind the initiating browser")?;
        let authorization_url = Url::parse(
            headers
                .get(header::LOCATION)
                .context("login Location")?
                .to_str()?,
        )?;
        let callback =
            keycloak_password_only_authorization_callback(&context, &authorization_url).await?;
        let callback_target = format!(
            "{}?{}",
            callback.path(),
            callback.query().context("callback query")?
        );

        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let error: Value = serde_json::from_slice(&body)?;
        assert_eq!(error["code"], "mfa_required");
        assert_no_named_cookie(&headers, "tax_session");
        assert_browser_cookie_cleared(&headers, true)?;
        let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.sessions")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(session_count, 0);

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn real_keycloak_totp_login_persists_assurance_and_rejects_replay() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        link_keycloak_identity(&context).await?;
        let app = test_app_with_cookie_override(&context, false).await?;
        let (status, headers, _) = request(&app, Method::GET, "/auth/login", None, None, None).await;
        assert_eq!(status, StatusCode::FOUND);
        let browser = cookie_from_headers(&headers, "oidc_browser")
            .context("login must bind the initiating browser")?;
        assert_browser_cookie_attributes(&headers, true)?;
        let authorization_url = Url::parse(
            headers
                .get(header::LOCATION)
                .context("login Location")?
                .to_str()?,
        )?;
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = format!(
            "{}?{}",
            callback.path(),
            callback.query().context("callback query")?
        );

        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::SEE_OTHER,
            "{}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(
            headers.get(header::CACHE_CONTROL).map(|value| value.as_bytes()),
            Some(b"no-store".as_slice())
        );
        assert_eq!(
            headers
                .get(header::LOCATION)
                .context("application redirect")?
                .to_str()?,
            APP_URL
        );
        let set_cookie = headers
            .get(header::SET_COOKIE)
            .context("callback session cookie")?
            .to_str()?
            .to_owned();
        assert!(set_cookie.starts_with("tax_session="));
        for attribute in ["HttpOnly", "SameSite=Lax", "Path=/", "Secure"] {
            assert!(set_cookie.contains(attribute), "missing {attribute}");
        }
        let max_age = set_cookie
            .split(';')
            .find_map(|part| part.trim().strip_prefix("Max-Age="))
            .context("session Max-Age")?
            .parse::<u64>()?;
        assert!(max_age > 0 && max_age <= 900, "Max-Age={max_age}");
        assert_browser_cookie_cleared(&headers, true)?;
        let cookie = set_cookie
            .split(';')
            .next()
            .context("session cookie value")?
            .to_owned();
        let (status, _, body) = request(
            &app,
            Method::GET,
            "/auth/me",
            Some(&cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let me: Value = serde_json::from_slice(&body)?;
        assert_eq!(me["user_id"], context.user_id.to_string());
        assert!(me["session_id"].as_str().is_some());
        assert!(me["expires_at"].as_str().is_some());
        assert!(
            me["amr"]
                .as_array()
                .context("verified AMR metadata")?
                .iter()
                .any(|method| method == "otp"),
            "password-only authentication must not be reported as MFA: {me}"
        );
        assert!(me["auth_time"].as_str().is_some());
        assert!(me["mfa_satisfied_at"].as_str().is_some());
        let (stored_amr, stored_auth_time, stored_mfa): (
            Value,
            chrono::DateTime<chrono::Utc>,
            chrono::DateTime<chrono::Utc>,
        ) = sqlx::query_as(
            "SELECT amr, auth_time, mfa_satisfied_at FROM public.sessions WHERE id = $1",
        )
        .bind(Uuid::parse_str(me["session_id"].as_str().context("session ID")?)?)
        .fetch_one(&context.admin)
        .await?;
        assert!(
            stored_amr
                .as_array()
                .context("stored AMR")?
                .iter()
                .any(|method| method == "otp")
        );
        assert_eq!(me["auth_time"], json!(stored_auth_time));
        assert_eq!(me["mfa_satisfied_at"], json!(stored_mfa));
        let csrf = me["csrf_token"].as_str().context("CSRF token")?.to_owned();

        let (status, _, _) = request(
            &app,
            Method::GET,
            "/api/engagements/demo",
            Some(&cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, headers, _) = request(
            &app,
            Method::POST,
            "/auth/logout",
            Some(&cookie),
            Some(&csrf),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            headers
                .get(header::SET_COOKIE)
                .context("logout cookie clearing")?
                .to_str()?
                .contains("Max-Age=0")
        );
        let (status, _, _) = request(
            &app,
            Method::GET,
            "/auth/me",
            Some(&cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_no_named_cookie(&headers, "tax_session");
        assert_browser_cookie_cleared(&headers, true)?;
        let error: Value = serde_json::from_slice(&body)?;
        assert_eq!(error["code"], "oidc_callback_failed");
        let rendered = String::from_utf8_lossy(&body);
        for query_parameter in callback.query_pairs() {
            assert!(!rendered.contains(query_parameter.1.as_ref()));
        }

        let (status, headers, body) = request(
            &app,
            Method::GET,
            "/auth/callback?error=access_denied&error_description=sensitive-code-token&state=sensitive-state",
            None,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_no_named_cookie(&headers, "tax_session");
        assert_browser_cookie_cleared(&headers, true)?;
        let rendered = String::from_utf8_lossy(&body);
        assert!(!rendered.contains("sensitive-code-token"));
        assert!(!rendered.contains("sensitive-state"));

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn real_step_up_rotates_session_and_restores_sensitive_actions() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        link_keycloak_identity(&context).await?;
        let app = test_app_with_cookie_override(&context, false).await?;

        let (browser, authorization_url) = begin_browser_flow(&app, "/auth/login", None).await?;
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = flow_callback_target(&callback)?;
        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::SEE_OTHER,
            "{}",
            String::from_utf8_lossy(&body)
        );
        let old_cookie = cookie_from_headers(&headers, "tax_session").context("initial session")?;
        let (status, _, body) =
            request(&app, Method::GET, "/auth/me", Some(&old_cookie), None, None).await;
        assert_eq!(status, StatusCode::OK);
        let old_me: Value = serde_json::from_slice(&body)?;
        let old_session_id =
            Uuid::parse_str(old_me["session_id"].as_str().context("old session ID")?)?;
        let old_csrf = old_me["csrf_token"]
            .as_str()
            .context("old CSRF token")?
            .to_owned();
        let import = json!({"csv": TRIAL_BALANCE_CSV, "gst_basis": "exclusive"});
        let (status, _, _) = request(
            &app,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&old_cookie),
            Some(&old_csrf),
            Some(import),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // Keep mfa_satisfied_at recent: only the provider auth_time may decide
        // whether the stored authentication is still sufficiently fresh.
        sqlx::query(
            "UPDATE public.sessions \
             SET auth_time = statement_timestamp() - interval '11 minutes', \
                 mfa_satisfied_at = statement_timestamp() \
             WHERE id = $1",
        )
        .bind(old_session_id)
        .execute(&context.admin)
        .await?;

        let (status, _, _) = request(
            &app,
            Method::GET,
            "/api/engagements/demo/workspace",
            Some(&old_cookie),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "ordinary workspace must remain available"
        );

        let (status, _, body) = request(
            &app,
            Method::GET,
            "/api/engagements/demo/working-paper.csv",
            Some(&old_cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_step_up_required(&body)?;
        let adjustment = step_up_adjustment();
        let (status, _, body) = request(
            &app,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&old_cookie),
            Some(&old_csrf),
            Some(adjustment.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_step_up_required(&body)?;

        let (browser, authorization_url) =
            begin_browser_flow(&app, "/auth/step-up", Some(&old_cookie)).await?;
        assert_eq!(
            authorization_url
                .query_pairs()
                .find(|(name, _)| name == "max_age")
                .map(|(_, value)| value.into_owned()),
            Some("0".to_owned())
        );
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = flow_callback_target(&callback)?;
        let (_, wrong_browser) =
            begin_browser_flow(&app, "/auth/step-up", Some(&old_cookie)).await?;
        let wrong_cookies = format!("{old_cookie}; {wrong_browser}");
        let (status, headers, _) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&wrong_cookies),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_no_named_cookie(&headers, "tax_session");
        assert_session_revocation(&context, old_session_id, false).await?;

        let cookies = format!("{old_cookie}; {browser}");
        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&cookies),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::SEE_OTHER,
            "{}",
            String::from_utf8_lossy(&body)
        );
        let new_cookie = cookie_from_headers(&headers, "tax_session").context("step-up session")?;
        assert_ne!(new_cookie, old_cookie);
        assert_browser_cookie_cleared(&headers, true)?;
        assert_session_revocation(&context, old_session_id, true).await?;

        let (status, _, body) =
            request(&app, Method::GET, "/auth/me", Some(&new_cookie), None, None).await;
        assert_eq!(status, StatusCode::OK);
        let new_me: Value = serde_json::from_slice(&body)?;
        let new_session_id =
            Uuid::parse_str(new_me["session_id"].as_str().context("new session ID")?)?;
        assert_ne!(new_session_id, old_session_id);
        assert!(
            new_me["amr"]
                .as_array()
                .context("new AMR")?
                .iter()
                .any(|method| method == "otp")
        );
        let new_csrf = new_me["csrf_token"]
            .as_str()
            .context("new CSRF token")?
            .to_owned();
        let (stored_auth_time, stored_mfa, revoked_at): (
            chrono::DateTime<chrono::Utc>,
            chrono::DateTime<chrono::Utc>,
            Option<chrono::DateTime<chrono::Utc>>,
        ) = sqlx::query_as(
            "SELECT auth_time, mfa_satisfied_at, revoked_at FROM public.sessions WHERE id = $1",
        )
        .bind(new_session_id)
        .fetch_one(&context.admin)
        .await?;
        assert!(revoked_at.is_none());
        assert_eq!(new_me["auth_time"], json!(stored_auth_time));
        assert_eq!(new_me["mfa_satisfied_at"], json!(stored_mfa));
        let age = chrono::Utc::now() - stored_auth_time;
        assert!(age >= Duration::zero() && age <= Duration::minutes(10));
        let unrevoked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.sessions WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(context.user_id)
        .fetch_one(&context.admin)
        .await?;
        assert_eq!(
            unrevoked, 1,
            "old and replacement sessions must not both be live"
        );

        let (status, _, _) =
            request(&app, Method::GET, "/auth/me", Some(&old_cookie), None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _, _) = request(
            &app,
            Method::GET,
            "/api/engagements/demo/working-paper.csv",
            Some(&new_cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, body) = request(
            &app,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&new_cookie),
            Some(&new_csrf),
            Some(adjustment),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

        let (status, headers, _) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&cookies),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "step-up callback replay must fail"
        );
        assert_no_named_cookie(&headers, "tax_session");
        let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.sessions")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(session_count, 2, "replay must not create another session");

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn duplicate_session_cookies_reject_then_allow_legitimate_replacement() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        link_keycloak_identity(&context).await?;
        let app = test_app_with_cookie_override(&context, false).await?;

        let (browser, authorization_url) = begin_browser_flow(&app, "/auth/login", None).await?;
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = flow_callback_target(&callback)?;
        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&browser),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::SEE_OTHER,
            "{}",
            String::from_utf8_lossy(&body)
        );
        let old_cookie = cookie_from_headers(&headers, "tax_session").context("initial session")?;
        let (status, _, body) =
            request(&app, Method::GET, "/auth/me", Some(&old_cookie), None, None).await;
        assert_eq!(status, StatusCode::OK);
        let old_me: Value = serde_json::from_slice(&body)?;
        let old_session_id =
            Uuid::parse_str(old_me["session_id"].as_str().context("old session ID")?)?;

        let (browser, authorization_url) =
            begin_browser_flow(&app, "/auth/step-up", Some(&old_cookie)).await?;
        let callback = keycloak_authorization_callback(&context, &authorization_url).await?;
        let callback_target = flow_callback_target(&callback)?;
        let consumed_before: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.oidc_flows WHERE consumed_at IS NOT NULL",
        )
        .fetch_one(&context.admin)
        .await?;

        let duplicate_cookies = format!("{old_cookie}; {old_cookie}; {browser}");
        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&duplicate_cookies),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let error: Value = serde_json::from_slice(&body)?;
        assert_eq!(error["code"], "oidc_callback_failed");
        assert_no_named_cookie(&headers, "tax_session");
        assert!(
            browser_set_cookie(&headers).is_err(),
            "a retryable duplicate-cookie rejection must retain the browser binding"
        );
        assert_session_revocation(&context, old_session_id, false).await?;
        let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.sessions")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(
            session_count, 1,
            "duplicate cookies must not insert a replacement"
        );
        let consumed_after: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.oidc_flows WHERE consumed_at IS NOT NULL",
        )
        .fetch_one(&context.admin)
        .await?;
        assert_eq!(
            consumed_after, consumed_before,
            "duplicate cookies must not consume the flow"
        );

        let corrected_cookies = format!("{old_cookie}; {browser}");
        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&corrected_cookies),
            None,
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::SEE_OTHER,
            "{}",
            String::from_utf8_lossy(&body)
        );
        let new_cookie =
            cookie_from_headers(&headers, "tax_session").context("replacement session")?;
        assert_ne!(new_cookie, old_cookie);
        assert_browser_cookie_cleared(&headers, true)?;
        assert_session_revocation(&context, old_session_id, true).await?;
        let consumed_after: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.oidc_flows WHERE consumed_at IS NOT NULL",
        )
        .fetch_one(&context.admin)
        .await?;
        assert_eq!(consumed_after, consumed_before + 1);
        let (status, _, _) =
            request(&app, Method::GET, "/auth/me", Some(&new_cookie), None, None).await;
        assert_eq!(status, StatusCode::OK);

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn password_only_step_up_fails_without_replacing_the_existing_session() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        link_password_only_identity(&context).await?;
        let app = test_app_with_cookie_override(&context, false).await?;
        let issued = session_service(&context)?
            .issue_password_only_session_for_test(context.user_id)
            .await?;
        let old_session_id = issued.session().session_id;
        let old_cookie = format!("tax_session={}", issued.session_token());

        let (browser, authorization_url) =
            begin_browser_flow(&app, "/auth/step-up", Some(&old_cookie)).await?;
        assert_eq!(
            authorization_url
                .query_pairs()
                .find(|(name, _)| name == "max_age")
                .map(|(_, value)| value.into_owned()),
            Some("0".to_owned())
        );
        let callback =
            keycloak_password_only_authorization_callback(&context, &authorization_url).await?;
        let callback_target = flow_callback_target(&callback)?;
        let cookies = format!("{old_cookie}; {browser}");
        let (status, headers, body) = request(
            &app,
            Method::GET,
            &callback_target,
            Some(&cookies),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let error: Value = serde_json::from_slice(&body)?;
        assert_eq!(error["code"], "mfa_required");
        assert_no_named_cookie(&headers, "tax_session");
        assert_session_revocation(&context, old_session_id, false).await?;
        let session_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.sessions")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(
            session_count, 1,
            "password-only step-up must not insert a session"
        );
        let (status, _, _) =
            request(&app, Method::GET, "/auth/me", Some(&old_cookie), None, None).await;
        assert_eq!(status, StatusCode::OK);

        close(context).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn run_isolated_cleans_keycloak_fixture_after_scenario_error() -> Result<()> {
    let captured_database = std::sync::Arc::new(std::sync::Mutex::new(None));
    let scenario_database = captured_database.clone();
    let scenario_result = run_isolated(move |admin_url, database| async move {
        *scenario_database.lock().expect("capture test database") = Some(database.clone());
        let context = setup(&admin_url, &database).await?;
        totp_code(&context, "12345678901234567890").await?;
        Err(anyhow::anyhow!("intentional isolated cleanup failure"))
    })
    .await;
    let scenario_error = scenario_result.err().map(|error| format!("{error:#}"));
    let database = captured_database
        .lock()
        .expect("read captured test database")
        .take()
        .context("scenario did not capture its isolated database")?;
    let username = keycloak_username_for_database(&database)?;
    let counter_path = totp_counter_path_for_database(&database)?;
    let client = keycloak_http_client()?;
    let access_token = keycloak_admin_access_token(&client).await?;
    let user_id = keycloak_user_id(&client, &access_token, &username).await?;
    let counter_existed = counter_path.exists();

    cleanup_keycloak_fixture(&database).await?;

    assert_eq!(
        scenario_error.as_deref(),
        Some("intentional isolated cleanup failure")
    );
    assert!(
        user_id.is_none(),
        "run_isolated left the isolated Keycloak user behind"
    );
    assert!(
        !counter_existed,
        "run_isolated left the isolated TOTP counter behind"
    );
    Ok(())
}

async fn begin_browser_flow(
    app: &Router,
    path: &str,
    session_cookie: Option<&str>,
) -> Result<(String, Url)> {
    let (status, headers, _) = request(app, Method::GET, path, session_cookie, None, None).await;
    assert_eq!(status, StatusCode::FOUND);
    let browser = cookie_from_headers(&headers, "oidc_browser")
        .context("flow must bind the initiating browser")?;
    assert_browser_cookie_attributes(&headers, true)?;
    let authorization_url = Url::parse(
        headers
            .get(header::LOCATION)
            .context("flow Location")?
            .to_str()?,
    )?;
    Ok((browser, authorization_url))
}

fn flow_callback_target(callback: &Url) -> Result<String> {
    Ok(format!(
        "{}?{}",
        callback.path(),
        callback.query().context("callback query")?
    ))
}

fn step_up_adjustment() -> Value {
    json!({
        "key": "mfa-step-up-review",
        "dependency": {"key": "mfa-step-up-evidence", "revision": 1},
        "management_accepted": true,
        "components": [{
            "key": "reviewed-other",
            "kind": "other_adjustment",
            "direction": "add_back",
            "classification": "permanent",
            "amount": "1",
            "origin": "manual",
            "calculation_status": "manual_evidence_linked",
            "evidence_reference": "mfa-step-up-evidence"
        }]
    })
}

fn assert_step_up_required(body: &[u8]) -> Result<()> {
    let error: Value = serde_json::from_slice(body)?;
    assert_eq!(error["code"], "mfa_step_up_required");
    assert_eq!(error["details"]["reauthentication_path"], "/auth/step-up");
    Ok(())
}

async fn assert_session_revocation(
    context: &TestContext,
    session_id: Uuid,
    expected: bool,
) -> Result<()> {
    let revoked_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT revoked_at FROM public.sessions WHERE id = $1")
            .bind(session_id)
            .fetch_one(&context.admin)
            .await?;
    assert_eq!(revoked_at.is_some(), expected);
    Ok(())
}

async fn test_app(context: &TestContext) -> Result<Router> {
    test_app_with_cookie_override(context, true).await
}

async fn test_app_with_cookie_override(
    context: &TestContext,
    insecure_loopback_only: bool,
) -> Result<Router> {
    let oidc = OidcService::discover(context.auth.clone(), oidc_config()?).await?;
    let services = AuthServices::new(
        oidc,
        session_service(context)?,
        APP_URL,
        CALLBACK_URL,
        insecure_loopback_only,
    )?;
    Ok(authenticated_app(demo_state(), services))
}

async fn link_keycloak_identity(context: &TestContext) -> Result<()> {
    ensure_mfa_enrolled(context).await?;
    link_identity(context, false).await
}

async fn link_password_only_identity(context: &TestContext) -> Result<()> {
    link_identity(context, true).await
}

async fn link_identity(context: &TestContext, password_only: bool) -> Result<()> {
    let oidc = OidcService::discover(context.auth.clone(), oidc_config()?).await?;
    let request = oidc.begin_authorization().await?;
    let callback = if password_only {
        keycloak_password_only_authorization_callback(context, request.authorization_url()).await?
    } else {
        keycloak_authorization_callback(context, request.authorization_url()).await?
    };
    let parameters = callback
        .query_pairs()
        .into_owned()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(parameters.get("state"), Some(&request.state().to_owned()));
    let code = parameters.get("code").context("authorization code")?;
    let identity = oidc
        .exchange_authorization_code(request.state(), code, request.browser_binding())
        .await?;
    if password_only {
        assert!(
            !identity.amr().iter().any(|method| method == "otp"),
            "password-only login must not emit OTP AMR: {identity:?}"
        );
    } else {
        assert!(
            identity.amr().iter().any(|method| method == "otp"),
            "OTP login did not produce OTP AMR: {identity:?}"
        );
        assert!(
            identity.auth_time().is_some(),
            "OTP login did not produce auth_time: {identity:?}"
        );
    }
    sqlx::query(
        "INSERT INTO public.oidc_identities (user_id, issuer, subject) VALUES ($1, $2, $3)",
    )
    .bind(context.user_id)
    .bind(identity.issuer())
    .bind(identity.subject())
    .execute(&context.admin)
    .await?;
    Ok(())
}

fn oidc_config() -> Result<OidcConfig> {
    Ok(OidcConfig::new(
        ISSUER,
        CLIENT_ID,
        CALLBACK_URL,
        Duration::minutes(10),
    )?)
}

fn session_service(context: &TestContext) -> Result<SessionService> {
    Ok(SessionService::new(
        context.auth.clone(),
        Duration::hours(1),
        Duration::minutes(15),
    )?)
}

async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        builder = builder.header("x-csrf-token", csrf);
    }
    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(builder.body(body).expect("valid request"))
        .await
        .expect("infallible application response");
    let (parts, body) = response.into_parts();
    let bytes = body
        .collect()
        .await
        .expect("readable response body")
        .to_bytes()
        .to_vec();
    (parts.status, parts.headers, bytes)
}

async fn ensure_mfa_enrolled(context: &TestContext) -> Result<String> {
    let mut cached = context.totp_secret.lock().await;
    if let Some(secret) = cached.clone() {
        return Ok(secret);
    }

    reset_keycloak_mfa_user(context).await?;
    let oidc = OidcService::discover(context.auth.clone(), oidc_config()?).await?;
    let request = oidc.begin_step_up_authorization().await?;
    let client = keycloak_http_client()?;
    let login_page = client
        .get(request.authorization_url().clone())
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let action = keycloak_form_action(&login_page, "kc-form-login")?;
    let response = client
        .post(action)
        .form(&[
            ("username", context.keycloak_username.as_str()),
            ("password", TEST_PASSWORD),
        ])
        .send()
        .await?;
    let response = if response.status().is_redirection() {
        let required_action = keycloak_required_action_url(&response)?;
        client.get(required_action).send().await?
    } else {
        response
    };
    let enrollment_status = response.status();
    let enrollment_page = response.error_for_status()?.text().await?;
    let action = keycloak_form_action(&enrollment_page, "kc-totp-settings-form")
        .with_context(|| format!("MFA enrollment response was HTTP {enrollment_status}"))?;
    let totp_secret = keycloak_input_value(&enrollment_page, "totpSecret")?;
    let code = totp_code(context, &totp_secret).await?;
    let response = client
        .post(action)
        .form(&[
            ("totp", code.as_str()),
            ("totpSecret", totp_secret.as_str()),
            ("userLabel", "Tax Alpha Test Device"),
            ("submitAction", "Save"),
        ])
        .send()
        .await?;
    let callback = keycloak_callback(response)
        .await
        .context("submit TOTP enrollment")?;
    let parameters = callback
        .query_pairs()
        .into_owned()
        .collect::<std::collections::HashMap<_, _>>();
    let code = parameters.get("code").context("enrollment callback code")?;
    let identity = oidc
        .exchange_authorization_code(request.state(), code, request.browser_binding())
        .await?;
    // Required-action enrollment proves possession for setup, but Keycloak does
    // not necessarily add `otp` to AMR until a later OTP authentication flow.
    let auth_time = identity.auth_time().context("enrollment auth_time")?;
    let age = chrono::Utc::now() - auth_time;
    assert!(age >= Duration::zero() && age <= Duration::minutes(10));

    *cached = Some(totp_secret.clone());
    Ok(totp_secret)
}

async fn keycloak_admin_access_token(client: &reqwest::Client) -> Result<String> {
    let admin =
        env::var("KEYCLOAK_ADMIN").unwrap_or_else(|_| "tax_keycloak_admin_local_only".to_owned());
    let password = env::var("KEYCLOAK_ADMIN_PASSWORD")
        .unwrap_or_else(|_| "tax_keycloak_admin_dev_password".to_owned());
    let token: Value = client
        .post(format!(
            "{KEYCLOAK_ORIGIN}/realms/master/protocol/openid-connect/token"
        ))
        .form(&[
            ("grant_type", "password"),
            ("client_id", "admin-cli"),
            ("username", admin.as_str()),
            ("password", password.as_str()),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(token["access_token"]
        .as_str()
        .context("Keycloak admin access token")?
        .to_owned())
}

async fn keycloak_user_id(
    client: &reqwest::Client,
    access_token: &str,
    username: &str,
) -> Result<Option<String>> {
    let users: Value = client
        .get(format!(
            "{KEYCLOAK_ORIGIN}/admin/realms/tax-reconciliation/users"
        ))
        .query(&[("username", username), ("exact", "true")])
        .bearer_auth(access_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(users
        .as_array()
        .and_then(|users| users.first())
        .and_then(|user| user["id"].as_str())
        .map(str::to_owned))
}

async fn create_keycloak_user(context: &TestContext) -> Result<()> {
    let client = keycloak_http_client()?;
    let access_token = keycloak_admin_access_token(&client).await?;
    let response = client
        .post(format!(
            "{KEYCLOAK_ORIGIN}/admin/realms/tax-reconciliation/users"
        ))
        .bearer_auth(access_token)
        .json(&json!({
            "username": context.keycloak_username.as_str(),
            "email": format!("{}@api-auth.test", context.keycloak_username),
            "emailVerified": true,
            "firstName": "API Auth",
            "lastName": "Test User",
            "enabled": true,
            "requiredActions": [],
            "credentials": [{
                "type": "password",
                "value": TEST_PASSWORD,
                "temporary": false
            }]
        }))
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await?;
        bail!("Keycloak isolated user creation failed: HTTP {status}: {body}");
    }
    Ok(())
}

async fn reset_keycloak_mfa_user(context: &TestContext) -> Result<()> {
    let client = keycloak_http_client()?;
    let access_token = keycloak_admin_access_token(&client).await?;
    let user_id = keycloak_user_id(&client, &access_token, &context.keycloak_username)
        .await?
        .context("isolated Keycloak MFA test user")?;
    let user_url = format!("{KEYCLOAK_ORIGIN}/admin/realms/tax-reconciliation/users/{user_id}");
    let credentials: Value = client
        .get(format!("{user_url}/credentials"))
        .bearer_auth(&access_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    for credential in credentials
        .as_array()
        .into_iter()
        .flatten()
        .filter(|credential| credential["type"] == "otp")
    {
        let credential_id = credential["id"].as_str().context("OTP credential ID")?;
        client
            .delete(format!("{user_url}/credentials/{credential_id}"))
            .bearer_auth(&access_token)
            .send()
            .await?
            .error_for_status()?;
    }
    client
        .put(user_url)
        .bearer_auth(access_token)
        .json(&json!({"requiredActions": ["CONFIGURE_TOTP"]}))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

async fn cleanup_keycloak_fixture(database: &str) -> Result<()> {
    let username = keycloak_username_for_database(database)?;
    let counter_path = totp_counter_path_for_database(database)?;
    let client = keycloak_http_client()?;
    let access_token = keycloak_admin_access_token(&client).await?;
    if let Some(user_id) = keycloak_user_id(&client, &access_token, &username).await? {
        client
            .delete(format!(
                "{KEYCLOAK_ORIGIN}/admin/realms/tax-reconciliation/users/{user_id}"
            ))
            .bearer_auth(access_token)
            .send()
            .await?
            .error_for_status()?;
    }
    match std::fs::remove_file(counter_path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

async fn keycloak_authorization_callback(
    context: &TestContext,
    authorization_url: &Url,
) -> Result<Url> {
    let secret = context.totp_secret.lock().await.clone();
    let secret = secret.context("MFA enrollment must precede the TOTP login")?;
    keycloak_authorization_callback_with_credentials(context, authorization_url, Some(&secret))
        .await
}

async fn keycloak_password_only_authorization_callback(
    context: &TestContext,
    authorization_url: &Url,
) -> Result<Url> {
    keycloak_authorization_callback_with_credentials(context, authorization_url, None).await
}

async fn keycloak_authorization_callback_with_credentials(
    context: &TestContext,
    authorization_url: &Url,
    totp_secret: Option<&str>,
) -> Result<Url> {
    let client = keycloak_http_client()?;
    let login_page = client
        .get(authorization_url.clone())
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let action = keycloak_form_action(&login_page, "kc-form-login")?;
    let response = client
        .post(action)
        .form(&[
            ("username", context.keycloak_username.as_str()),
            ("password", TEST_PASSWORD),
        ])
        .send()
        .await?;
    if response.status().is_redirection() {
        return keycloak_callback(response).await;
    }

    let otp_page = response.error_for_status()?.text().await?;
    let totp_secret = totp_secret.context("password-only login did not redirect")?;
    let action = keycloak_form_action(&otp_page, "kc-otp-login-form")?;
    let code = totp_code(context, totp_secret).await?;
    let response = client
        .post(action)
        .form(&[("otp", code.as_str())])
        .send()
        .await?;
    keycloak_callback(response).await
}

fn keycloak_http_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()?)
}

fn keycloak_form_action(html: &str, form_id: &str) -> Result<Url> {
    let id_attribute = format!("id=\"{form_id}\"");
    let form = html
        .split("<form")
        .skip(1)
        .filter_map(|tail| tail.split('>').next())
        .find(|form| form.contains(&id_attribute))
        .with_context(|| {
            let available = html
                .split("<form")
                .skip(1)
                .filter_map(|tail| tail.split('>').next())
                .filter_map(|form| {
                    form.split("id=\"")
                        .nth(1)
                        .and_then(|tail| tail.split('"').next())
                })
                .collect::<Vec<_>>();
            format!("Keycloak form {form_id} was not found; available forms: {available:?}")
        })?;
    let action = form
        .split("action=\"")
        .nth(1)
        .and_then(|tail| tail.split('"').next())
        .with_context(|| format!("Keycloak form action was not found in <form{form}>"))?
        .replace("&amp;", "&");
    let action = Url::parse(&action).context("parse Keycloak form action")?;
    if action.scheme() != "http"
        || action.host_str() != Some("127.0.0.1")
        || action.port() != Some(8081)
    {
        bail!("refusing to submit test credentials to a non-Keycloak URL");
    }
    Ok(action)
}

fn keycloak_input_value(html: &str, name: &str) -> Result<String> {
    let name_attribute = format!("name=\"{name}\"");
    html.split("<input")
        .filter_map(|tail| tail.split('>').next())
        .find(|input| input.contains(&name_attribute))
        .and_then(|input| {
            input
                .split("value=\"")
                .nth(1)
                .and_then(|tail| tail.split('"').next())
        })
        .map(str::to_owned)
        .with_context(|| format!("Keycloak input {name} was not found"))
}

fn keycloak_required_action_url(response: &reqwest::Response) -> Result<Url> {
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .context("Keycloak required-action redirect has no Location header")?
        .to_str()?;
    let action = response.url().join(location)?;
    if action.scheme() != "http"
        || action.host_str() != Some("127.0.0.1")
        || action.port() != Some(8081)
        || !action.path().contains("/login-actions/")
    {
        bail!("Keycloak redirected to an unexpected required-action URL");
    }
    Ok(action)
}

async fn keycloak_callback(response: reqwest::Response) -> Result<Url> {
    if !response.status().is_redirection() {
        let status = response.status();
        let page = response.text().await?;
        let feedback = keycloak_feedback(&page).unwrap_or_else(|| "no feedback text".to_owned());
        bail!(
            "Keycloak authentication did not redirect to the callback: HTTP {status}: {feedback}"
        );
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .context("Keycloak redirect has no Location header")?
        .to_str()?;
    let callback = Url::parse(location).context("parse Keycloak callback URL")?;
    let expected_callback = Url::parse(CALLBACK_URL)?;
    if callback.scheme() != expected_callback.scheme()
        || callback.host() != expected_callback.host()
        || callback.port() != expected_callback.port()
        || callback.path() != expected_callback.path()
    {
        bail!("Keycloak redirected to an unexpected callback origin or path");
    }
    let parameters = callback
        .query_pairs()
        .into_owned()
        .collect::<std::collections::HashMap<_, _>>();
    if let Some(error) = parameters.get("error") {
        bail!("Keycloak authorization failed: {error}");
    }
    assert!(parameters.contains_key("state"));
    assert!(parameters.contains_key("code"));
    Ok(callback)
}

fn keycloak_feedback(html: &str) -> Option<String> {
    html.split("kc-feedback-text").nth(1).and_then(|tail| {
        let text = tail.split('>').nth(1)?.split('<').next()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    })
}

async fn totp_code(context: &TestContext, secret: &str) -> Result<String> {
    use std::io::{Read, Seek, SeekFrom, Write};

    std::fs::create_dir_all(".tools")?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&context.totp_counter_path)?;
    file.lock_exclusive()?;
    let mut previous = String::new();
    file.read_to_string(&mut previous)?;
    let previous_counter = previous.trim().parse::<u64>().unwrap_or(0);
    loop {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        let current = seconds / 30;
        let counter = current.max(previous_counter.saturating_add(1));
        if counter > current + 1 {
            let remaining = counter * 30 - seconds;
            tokio::time::sleep(
                std::time::Duration::from_secs(remaining) + std::time::Duration::from_millis(100),
            )
            .await;
            continue;
        }
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(counter.to_string().as_bytes())?;
        file.sync_all()?;
        return Ok(totp_code_for_counter(secret, counter));
    }
}

fn totp_code_for_counter(secret: &str, counter: u64) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let binary = (u32::from(digest[offset] & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    format!("{:06}", binary % 1_000_000)
}

fn database_suffix(database: &str) -> Result<&str> {
    let suffix = database
        .strip_prefix(TEST_DATABASE_PREFIX)
        .context("auth fixture requires an isolated test database")?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("auth fixture database suffix must be hexadecimal");
    }
    Ok(suffix)
}

fn keycloak_username_for_database(database: &str) -> Result<String> {
    Ok(format!("tax-api-auth-{}", database_suffix(database)?))
}

fn totp_counter_path_for_database(database: &str) -> Result<PathBuf> {
    Ok(format!(
        ".tools/auth-totp-counter-{}.txt",
        database_suffix(database)?
    )
    .into())
}

async fn setup(admin_url: &str, database: &str) -> Result<TestContext> {
    let database_url = database_url(admin_url, database)?;
    let admin = PgPool::connect(&database_url).await?;
    let mut connection = admin.acquire().await?;
    sqlx::query(BOOTSTRAP_SQL).execute(&mut *connection).await?;
    sqlx::query(&format!(
        "GRANT CONNECT ON DATABASE {} TO tax_migrator",
        quote_identifier(database)
    ))
    .execute(&mut *connection)
    .await?;
    sqlx::query("REVOKE CREATE ON SCHEMA public FROM PUBLIC")
        .execute(&mut *connection)
        .await?;
    sqlx::query("GRANT USAGE ON SCHEMA public TO tax_app")
        .execute(&mut *connection)
        .await?;
    sqlx::query("GRANT USAGE, CREATE ON SCHEMA public TO tax_migrator WITH GRANT OPTION")
        .execute(&mut *connection)
        .await?;

    let migration_result: Result<()> = async {
        sqlx::query("SET ROLE tax_migrator")
            .execute(&mut *connection)
            .await?;
        sqlx::migrate!("../tax-persistence/migrations")
            .run(&mut *connection)
            .await
            .context("run real SQL migrations as tax_migrator")?;
        Ok(())
    }
    .await;
    let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
    migration_result?;
    reset_result?;
    drop(connection);

    let user_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, 'API Auth Test')",
    )
    .bind(user_id)
    .bind(format!("{user_id}@api-auth.test"))
    .execute(&admin)
    .await?;
    let login = create_login(&admin, database).await?;
    let auth = PgPool::connect(&login_database_url(&database_url, &login)?).await?;
    let current_user: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&auth)
        .await?;
    assert_eq!(current_user, login.name);
    let context = TestContext {
        admin,
        auth,
        user_id,
        keycloak_username: keycloak_username_for_database(database)?,
        totp_counter_path: totp_counter_path_for_database(database)?,
        totp_secret: Mutex::new(None),
    };
    create_keycloak_user(&context).await?;
    Ok(context)
}

async fn create_login(admin: &PgPool, database: &str) -> Result<TestLogin> {
    let login = TestLogin {
        name: format!("{database}_auth"),
        password: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };
    sqlx::query(&format!(
        "CREATE ROLE {} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE \
         NOBYPASSRLS INHERIT PASSWORD '{}'",
        login.name, login.password
    ))
    .execute(admin)
    .await?;
    sqlx::query(&format!("GRANT tax_auth TO {}", login.name))
        .execute(admin)
        .await?;
    Ok(login)
}

async fn close(context: TestContext) -> Result<()> {
    context.auth.close().await;
    context.admin.close().await;
    Ok(())
}

fn auth_test_lock() -> Result<std::fs::File> {
    std::fs::create_dir_all(".tools")?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(".tools/auth-test.lock")?;
    file.lock_exclusive()?;
    Ok(file)
}

async fn run_isolated<F, Fut>(scenario: F) -> Result<()>
where
    F: FnOnce(String, String) -> Fut + 'static,
    Fut: Future<Output = Result<()>> + 'static,
{
    let _auth_lock = auth_test_lock()?;
    let _guard = TEST_DATABASE_LOCK.lock().await;
    let admin_url = env::var("TAX_TEST_ADMIN_URL").unwrap_or_else(|_| DEFAULT_ADMIN_URL.into());
    let admin_url = validate_test_admin_url(&admin_url)?;
    let database = format!("{TEST_DATABASE_PREFIX}{}", Uuid::new_v4().simple());
    let admin = PgPoolOptions::new().connect(&admin_url).await?;
    sqlx::query(&format!("CREATE DATABASE {database}"))
        .execute(&admin)
        .await?;
    admin.close().await;

    let scenario = scenario(admin_url.clone(), database.clone());
    let scenario = tokio::task::LocalSet::new()
        .run_until(async move { tokio::task::spawn_local(scenario).await })
        .await;
    let keycloak_cleanup = cleanup_keycloak_fixture(&database).await;
    let database_cleanup = cleanup_test_database(&admin_url, &database).await;
    let cleanup = match (keycloak_cleanup, database_cleanup) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
        (Err(keycloak_error), Err(database_error)) => {
            Err(keycloak_error.context(format!("database cleanup also failed: {database_error:#}")))
        }
    };
    match scenario {
        Ok(Ok(())) => cleanup,
        Ok(Err(error)) => {
            if let Err(cleanup_error) = cleanup {
                return Err(error.context(format!("cleanup also failed: {cleanup_error:#}")));
            }
            Err(error)
        }
        Err(join_error) => {
            cleanup?;
            std::panic::resume_unwind(join_error.into_panic());
        }
    }
}

async fn cleanup_test_database(admin_url: &str, database: &str) -> Result<()> {
    if !database.starts_with(TEST_DATABASE_PREFIX) || database == "tax_reconciliation" {
        bail!("refusing to drop a non-test database: {database}");
    }
    let admin = PgPool::connect(admin_url).await?;
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = $1 AND pid <> pg_backend_pid()",
    )
    .bind(database)
    .execute(&admin)
    .await?;
    let drop_result = sqlx::query(&format!("DROP DATABASE {database}"))
        .execute(&admin)
        .await;
    let auth_role_result = sqlx::query(&format!("DROP ROLE IF EXISTS {database}_auth"))
        .execute(&admin)
        .await;
    admin.close().await;
    drop_result?;
    auth_role_result?;
    Ok(())
}

fn validate_test_admin_url(admin_url: &str) -> Result<String> {
    let url = Url::parse(admin_url)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(domain)) => {
            domain.eq_ignore_ascii_case("localhost")
                || domain
                    .parse::<IpAddr>()
                    .is_ok_and(|address| address.is_loopback())
        }
        _ => false,
    };
    if !loopback || url.port() != Some(55_432) {
        bail!("TAX_TEST_ADMIN_URL must use a loopback host and explicit port 55432");
    }
    Ok(url.into())
}

fn database_url(admin_url: &str, database: &str) -> Result<String> {
    let mut url = Url::parse(admin_url)?;
    url.set_path(database);
    Ok(url.into())
}

fn login_database_url(database_url: &str, login: &TestLogin) -> Result<String> {
    let mut url = Url::parse(database_url)?;
    url.set_username(&login.name)
        .map_err(|_| anyhow::anyhow!("could not set test username"))?;
    url.set_password(Some(&login.password))
        .map_err(|_| anyhow::anyhow!("could not set test password"))?;
    Ok(url.into())
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

#[cfg(test)]
mod totp_tests {
    use super::{
        TEST_DATABASE_PREFIX, keycloak_username_for_database, totp_code_for_counter,
        totp_counter_path_for_database,
    };

    #[test]
    fn keycloak_fixture_state_is_unique_per_database() {
        let first = format!("{TEST_DATABASE_PREFIX}{}", "0".repeat(32));
        let second = format!("{TEST_DATABASE_PREFIX}{}", "1".repeat(32));
        assert_ne!(
            keycloak_username_for_database(&first).unwrap(),
            keycloak_username_for_database(&second).unwrap()
        );
        assert_ne!(
            totp_counter_path_for_database(&first).unwrap(),
            totp_counter_path_for_database(&second).unwrap()
        );
    }

    #[test]
    fn uses_keycloaks_raw_utf8_secret_for_hmac_sha256() {
        // Independent HMAC-SHA256 result for the raw secret bytes at counter 1.
        assert_eq!(totp_code_for_counter("12345678901234567890", 1), "247374");
    }
}
