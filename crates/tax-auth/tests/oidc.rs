use std::{
    env,
    future::Future,
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration as StdDuration,
};

use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use fs2::FileExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tax_auth::{AuthError, OidcAuthorizationRequest, OidcConfig, OidcService};
use tokio::{net::TcpListener, sync::Mutex, task::JoinHandle};
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
const TEST_DATABASE_PREFIX: &str = "tax_oidc_test_";
const BOOTSTRAP_SQL: &str = include_str!("../../../db/bootstrap.sql");
const ISSUER: &str = "http://127.0.0.1:8081/realms/tax-reconciliation";
const CLIENT_ID: &str = "tax-reconciliation-web";
const REDIRECT_URL: &str = "http://127.0.0.1:5173/auth/oidc/callback";
const TEST_USERNAME: &str = "alpha.tester";
const TEST_PASSWORD: &str = "alpha_local_dev_password_only";

static TEST_DATABASE_LOCK: Mutex<()> = Mutex::const_new(());

struct TestContext {
    admin: PgPool,
    auth: PgPool,
    user_id: Uuid,
}

struct TestLogin {
    name: String,
    password: String,
}

#[tokio::test]
async fn authorization_request_is_random_pkce_and_browser_bound_and_stores_only_hashes()
-> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let first = service.begin_authorization().await?;
        let second = service.begin_authorization().await?;
        let state = first.state().to_owned();
        let browser_binding = first.browser_binding().to_owned();
        assert_ne!(state, second.state());
        assert_ne!(browser_binding, second.browser_binding());
        assert_ne!(state, browser_binding);
        assert_eq!(URL_SAFE_NO_PAD.decode(&state)?.len(), 32);
        assert_eq!(URL_SAFE_NO_PAD.decode(&browser_binding)?.len(), 32);
        assert_eq!(first.flow_lifetime_seconds(), 600);
        assert!(!format!("{first:?}").contains(&state));
        assert!(!format!("{first:?}").contains(&browser_binding));

        let parameters = first
            .authorization_url()
            .query_pairs()
            .into_owned()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(parameters.get("state"), Some(&state));
        assert_eq!(parameters.get("client_id"), Some(&CLIENT_ID.to_owned()));
        assert_eq!(
            parameters.get("redirect_uri"),
            Some(&REDIRECT_URL.to_owned())
        );
        assert_eq!(parameters.get("response_type"), Some(&"code".to_owned()));
        assert_eq!(
            parameters.get("code_challenge_method"),
            Some(&"S256".to_owned())
        );
        assert_eq!(
            parameters.get("scope"),
            Some(&"openid email profile".to_owned())
        );
        assert!(parameters.contains_key("nonce"));
        assert!(parameters.contains_key("code_challenge"));
        assert_eq!(parameters.get("max_age"), Some(&"600".to_owned()));
        let step_up = service.begin_step_up_authorization().await?;
        let step_up_parameters = step_up
            .authorization_url()
            .query_pairs()
            .into_owned()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(step_up_parameters.get("max_age"), Some(&"0".to_owned()));
        assert_ne!(step_up.state(), state);
        assert_ne!(step_up.browser_binding(), browser_binding);
        assert!(step_up_parameters.contains_key("nonce"));
        assert!(step_up_parameters.contains_key("code_challenge"));

        let consumed = service
            .consume_authorization(&state, first.browser_binding())
            .await?;
        let expected_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(consumed.pkce_verifier()));
        assert_eq!(parameters.get("code_challenge"), Some(&expected_challenge));
        let stored: (String, String, String, String, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT state_hash, browser_binding_hash, nonce, pkce_verifier, consumed_at \
             FROM public.oidc_flows WHERE state_hash = $1",
        )
        .bind(hex::encode(Sha256::digest(state.as_bytes())))
        .fetch_one(&context.admin)
        .await?;
        assert_ne!(stored.0, state);
        assert!(!stored.0.contains(&state));
        assert_eq!(
            stored.1,
            hex::encode(Sha256::digest(browser_binding.as_bytes()))
        );
        assert_ne!(stored.1, browser_binding);
        assert!(!stored.1.contains(&browser_binding));
        assert_eq!(stored.2, consumed.nonce());
        assert_eq!(stored.3, consumed.pkce_verifier());
        assert_eq!(parameters.get("nonce"), Some(&stored.2));
        assert!(stored.4.is_some());

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn expired_flow_cannot_be_consumed() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::seconds(1)).await?;
        let request = service.begin_authorization().await?;
        tokio::time::sleep(std::time::Duration::from_millis(1_250)).await;

        let error = service
            .consume_authorization(request.state(), request.browser_binding())
            .await
            .expect_err("an expired flow must fail closed");
        assert!(matches!(error, AuthError::InvalidOidcFlow));
        let consumed_at: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT consumed_at FROM public.oidc_flows WHERE state_hash = $1")
                .bind(hex::encode(Sha256::digest(request.state().as_bytes())))
                .fetch_one(&context.admin)
                .await?;
        assert_eq!(consumed_at, None);

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sequential_replay_returns_flow_secrets_only_once() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let request = service.begin_authorization().await?;

        let error = service
            .consume_authorization(request.state(), "a-different-browser-binding")
            .await
            .expect_err("another browser must not consume the initiating browser's flow");
        assert!(matches!(error, AuthError::InvalidOidcFlow));
        let first = service
            .consume_authorization(request.state(), request.browser_binding())
            .await?;
        assert!(!first.nonce().is_empty());
        assert!(!first.pkce_verifier().is_empty());
        let error = service
            .consume_authorization(request.state(), request.browser_binding())
            .await
            .expect_err("sequential replay must fail");
        assert!(matches!(error, AuthError::InvalidOidcFlow));

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn two_concurrent_consumers_have_exactly_one_winner() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let request = service.begin_authorization().await?;

        let (first, second) = tokio::join!(
            service.consume_authorization(request.state(), request.browser_binding()),
            service.consume_authorization(request.state(), request.browser_binding())
        );
        let successes = [&first, &second]
            .into_iter()
            .filter(|result| result.is_ok())
            .count();
        assert_eq!(successes, 1, "exactly one consumer may receive the secrets");
        let failures = [&first, &second]
            .into_iter()
            .filter(|result| matches!(result, Err(AuthError::InvalidOidcFlow)))
            .count();
        assert_eq!(
            failures, 1,
            "the loser must fail closed: {first:?} {second:?}"
        );

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn authorization_code_exchange_validates_identity_and_lookup_fails_closed() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let request = service.begin_authorization().await?;
        let code = keycloak_authorization_code(&request).await?;

        let identity = service
            .exchange_authorization_code(request.state(), &code, request.browser_binding())
            .await?;
        assert_eq!(identity.issuer(), ISSUER);
        assert!(!identity.subject().is_empty());
        assert_eq!(
            service
                .user_id_for_identity(identity.issuer(), identity.subject())
                .await?,
            None,
            "a valid provider identity must not bypass the existing-link check"
        );
        let user_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.users")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(user_count, 1, "exchange must never auto-provision a user");

        sqlx::query(
            "INSERT INTO public.oidc_identities (user_id, issuer, subject) VALUES ($1, $2, $3)",
        )
        .bind(context.user_id)
        .bind(identity.issuer())
        .bind(identity.subject())
        .execute(&context.admin)
        .await?;
        assert_eq!(
            service
                .user_id_for_identity(identity.issuer(), identity.subject())
                .await?,
            Some(context.user_id)
        );

        let replay = service
            .exchange_authorization_code(request.state(), &code, request.browser_binding())
            .await
            .expect_err("a completed authorization-code exchange must be single-use");
        assert!(matches!(replay, AuthError::InvalidOidcFlow));

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn password_grant_is_rejected_while_authorization_code_pkce_still_works() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let request = service.begin_authorization().await?;
        let code = keycloak_authorization_code(&request).await?;
        let identity = service
            .exchange_authorization_code(request.state(), &code, request.browser_binding())
            .await?;
        assert_eq!(identity.issuer(), ISSUER);

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(StdDuration::from_secs(15))
            .build()?;
        let response = client
            .post(format!("{ISSUER}/protocol/openid-connect/token"))
            .form(&[
                ("grant_type", "password"),
                ("client_id", CLIENT_ID),
                ("username", TEST_USERNAME),
                ("password", TEST_PASSWORD),
                ("scope", "openid"),
            ])
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await?;
        assert_eq!(
            status,
            reqwest::StatusCode::BAD_REQUEST,
            "the public client must reject resource-owner password grants"
        );
        assert_eq!(
            body.get("error").and_then(Value::as_str),
            Some("unauthorized_client")
        );

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn authorization_code_exchange_rejects_a_nonce_mismatch() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let request = service.begin_authorization().await?;
        let code = keycloak_authorization_code(&request).await?;
        sqlx::query(
            "UPDATE public.oidc_flows SET nonce = 'not-the-request-nonce' WHERE state_hash = $1",
        )
        .bind(hex::encode(Sha256::digest(request.state().as_bytes())))
        .execute(&context.admin)
        .await?;

        let error = service
            .exchange_authorization_code(request.state(), &code, request.browser_binding())
            .await
            .expect_err("an ID token with the wrong nonce must be rejected");
        assert!(matches!(error, AuthError::InvalidIdToken));
        let replay = service
            .exchange_authorization_code(request.state(), &code, request.browser_binding())
            .await
            .expect_err("a failed token validation must not make the flow replayable");
        assert!(matches!(replay, AuthError::InvalidOidcFlow));

        close(context).await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn discovery_rejects_hostile_authorization_endpoint_before_contact() -> Result<()> {
    assert_hostile_metadata_rejected(HostileEndpoint::Authorization).await
}

#[tokio::test]
async fn discovery_rejects_hostile_token_endpoint_before_contact() -> Result<()> {
    assert_hostile_metadata_rejected(HostileEndpoint::Token).await
}

#[tokio::test]
async fn discovery_rejects_hostile_jwks_endpoint_before_contact() -> Result<()> {
    assert_hostile_metadata_rejected(HostileEndpoint::Jwks).await
}

#[tokio::test]
async fn identity_lookup_is_linked_only_and_unknown_returns_no_user() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let service = discover(&context.auth, Duration::minutes(10)).await?;
        let subject = Uuid::new_v4().to_string();

        assert_eq!(service.user_id_for_identity(ISSUER, &subject).await?, None);
        let user_count: i64 = sqlx::query_scalar("SELECT count(*) FROM public.users")
            .fetch_one(&context.admin)
            .await?;
        assert_eq!(user_count, 1, "lookup must never auto-provision a user");

        sqlx::query(
            "INSERT INTO public.oidc_identities (user_id, issuer, subject) VALUES ($1, $2, $3)",
        )
        .bind(context.user_id)
        .bind(ISSUER)
        .bind(&subject)
        .execute(&context.admin)
        .await?;
        assert_eq!(
            service.user_id_for_identity(ISSUER, &subject).await?,
            Some(context.user_id)
        );
        assert_eq!(
            service
                .user_id_for_identity("https://wrong-issuer.invalid", &subject)
                .await?,
            None
        );

        close(context).await;
        Ok(())
    })
    .await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HostileEndpoint {
    Authorization,
    Token,
    Jwks,
}

impl HostileEndpoint {
    const fn path(self) -> &'static str {
        match self {
            Self::Authorization => "/authorize",
            Self::Token => "/token",
            Self::Jwks => "/jwks",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum AttackUrl {
    CrossOrigin,
    CleartextNonLoopback,
}

#[derive(Default)]
struct ContactLog {
    authorization: AtomicUsize,
    token: AtomicUsize,
    jwks: AtomicUsize,
}

impl ContactLog {
    fn total(&self) -> usize {
        self.authorization.load(Ordering::SeqCst)
            + self.token.load(Ordering::SeqCst)
            + self.jwks.load(Ordering::SeqCst)
    }
}

struct TestHttpServer {
    origin: String,
    port: u16,
    contacts: Arc<ContactLog>,
    task: JoinHandle<()>,
}

impl Drop for TestHttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn assert_hostile_metadata_rejected(endpoint: HostileEndpoint) -> Result<()> {
    for attack in [AttackUrl::CrossOrigin, AttackUrl::CleartextNonLoopback] {
        let attacker = spawn_attacker().await?;
        let hostile_url = match attack {
            AttackUrl::CrossOrigin => format!("{}{}", attacker.origin, endpoint.path()),
            AttackUrl::CleartextNonLoopback => {
                format!("http://localhost.:{}{}", attacker.port, endpoint.path())
            }
        };
        let provider = spawn_metadata_provider(|provider_origin| {
            let valid_authorization = format!("{provider_origin}/realms/hostile/authorize");
            let valid_token = format!("{provider_origin}/realms/hostile/token");
            let valid_jwks = format!("{provider_origin}/realms/hostile/jwks");
            json!({
                "issuer": format!("{provider_origin}/realms/hostile"),
                "authorization_endpoint": if endpoint == HostileEndpoint::Authorization {
                    &hostile_url
                } else {
                    &valid_authorization
                },
                "token_endpoint": if endpoint == HostileEndpoint::Token {
                    &hostile_url
                } else {
                    &valid_token
                },
                "jwks_uri": if endpoint == HostileEndpoint::Jwks {
                    &hostile_url
                } else {
                    &valid_jwks
                },
                "response_types_supported": ["code"],
                "subject_types_supported": ["public"],
                "id_token_signing_alg_values_supported": ["RS256"]
            })
        })
        .await?;
        let issuer = format!("{}/realms/hostile", provider.origin);
        let config = OidcConfig::new(&issuer, CLIENT_ID, REDIRECT_URL, Duration::minutes(10))?;
        let pool = PgPoolOptions::new().connect_lazy(DEFAULT_ADMIN_URL)?;

        let result = OidcService::discover(pool, config).await;
        assert_eq!(
            attacker.contacts.total(),
            0,
            "{attack:?} {endpoint:?} endpoint was contacted"
        );
        assert!(
            matches!(result, Err(AuthError::OidcProvider)),
            "{attack:?} {endpoint:?} endpoint was accepted"
        );
        drop(provider);
    }
    Ok(())
}

async fn spawn_attacker() -> Result<TestHttpServer> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let contacts = Arc::new(ContactLog::default());
    let app = Router::new()
        .route("/authorize", get(record_authorization_contact))
        .route("/token", post(record_token_contact))
        .route("/jwks", get(record_jwks_contact))
        .with_state(contacts.clone());
    Ok(TestHttpServer {
        origin: format!("http://{address}"),
        port: address.port(),
        contacts,
        task: tokio::spawn(async move {
            axum::serve(listener, app)
                .await
                .expect("attacker HTTP server");
        }),
    })
}

async fn spawn_metadata_provider(metadata: impl FnOnce(&str) -> Value) -> Result<TestHttpServer> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let origin = format!("http://{address}");
    let metadata = metadata(&origin);
    let app = Router::new()
        .route(
            "/realms/hostile/.well-known/openid-configuration",
            get(move || {
                let metadata = metadata.clone();
                async move { Json(metadata) }
            }),
        )
        .route(
            "/realms/hostile/jwks",
            get(|| async { Json(json!({ "keys": [] })) }),
        );
    Ok(TestHttpServer {
        origin,
        port: address.port(),
        contacts: Arc::new(ContactLog::default()),
        task: tokio::spawn(async move {
            axum::serve(listener, app)
                .await
                .expect("metadata HTTP server");
        }),
    })
}

async fn record_authorization_contact(State(contacts): State<Arc<ContactLog>>) -> Json<Value> {
    contacts.authorization.fetch_add(1, Ordering::SeqCst);
    Json(json!({ "error": "unexpected_contact" }))
}

async fn record_token_contact(State(contacts): State<Arc<ContactLog>>) -> Json<Value> {
    contacts.token.fetch_add(1, Ordering::SeqCst);
    Json(json!({ "error": "unexpected_contact" }))
}

async fn record_jwks_contact(State(contacts): State<Arc<ContactLog>>) -> Json<Value> {
    contacts.jwks.fetch_add(1, Ordering::SeqCst);
    Json(json!({ "keys": [] }))
}

async fn keycloak_authorization_code(request: &OidcAuthorizationRequest) -> Result<String> {
    let client = reqwest::Client::builder()
        .cookie_store(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(StdDuration::from_secs(15))
        .build()?;
    let login_page = client
        .get(request.authorization_url().clone())
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let action = keycloak_login_action(&login_page)?;
    let response = client
        .post(action)
        .form(&[("username", TEST_USERNAME), ("password", TEST_PASSWORD)])
        .send()
        .await?;
    if !response.status().is_redirection() {
        bail!(
            "Keycloak login did not redirect to the callback: HTTP {}",
            response.status()
        );
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .context("Keycloak login redirect has no Location header")?
        .to_str()?;
    let callback = Url::parse(location).context("parse Keycloak callback URL")?;
    let expected_callback = Url::parse(REDIRECT_URL)?;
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
    assert_eq!(parameters.get("state"), Some(&request.state().to_owned()));
    parameters
        .get("code")
        .filter(|code| !code.is_empty())
        .cloned()
        .context("Keycloak callback did not contain an authorization code")
}

fn keycloak_login_action(html: &str) -> Result<Url> {
    let form = html
        .split("id=\"kc-form-login\"")
        .nth(1)
        .context("Keycloak login form was not found")?;
    let action = form
        .split("action=\"")
        .nth(1)
        .and_then(|tail| tail.split('"').next())
        .context("Keycloak login form action was not found")?
        .replace("&amp;", "&");
    let action = Url::parse(&action).context("parse Keycloak login form action")?;
    if action.scheme() != "http"
        || action.host_str() != Some("127.0.0.1")
        || action.port() != Some(8081)
    {
        bail!("refusing to submit test credentials to a non-Keycloak URL");
    }
    Ok(action)
}

async fn discover(pool: &PgPool, flow_lifetime: Duration) -> Result<OidcService> {
    let config = OidcConfig::new(ISSUER, CLIENT_ID, REDIRECT_URL, flow_lifetime)?;
    Ok(OidcService::discover(pool.clone(), config).await?)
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
    let admin = PgPool::connect(&admin_url).await?;
    sqlx::query(&format!("CREATE DATABASE {database}"))
        .execute(&admin)
        .await?;
    admin.close().await;

    let scenario = scenario(admin_url.clone(), database.clone());
    let scenario = tokio::task::LocalSet::new()
        .run_until(async move { tokio::task::spawn_local(scenario).await })
        .await;
    let cleanup = cleanup_test_database(&admin_url, &database).await;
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
    sqlx::query("INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, 'OIDC Test')")
        .bind(user_id)
        .bind(format!("{user_id}@oidc.test"))
        .execute(&admin)
        .await?;
    let login = create_login(&admin, database, "auth", "tax_auth").await?;
    let auth = PgPool::connect(&login_database_url(&database_url, &login)?).await?;
    let current_user: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&auth)
        .await?;
    assert_eq!(current_user, login.name);
    Ok(TestContext {
        admin,
        auth,
        user_id,
    })
}

async fn create_login(
    admin: &PgPool,
    database: &str,
    suffix: &str,
    parent_role: &str,
) -> Result<TestLogin> {
    let login = TestLogin {
        name: format!("{database}_{suffix}"),
        password: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };
    sqlx::query(&format!(
        "CREATE ROLE {} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE \
         NOBYPASSRLS INHERIT PASSWORD '{}'",
        login.name, login.password
    ))
    .execute(admin)
    .await?;
    sqlx::query(&format!("GRANT {parent_role} TO {}", login.name))
        .execute(admin)
        .await?;
    Ok(login)
}

async fn close(context: TestContext) {
    context.auth.close().await;
    context.admin.close().await;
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
