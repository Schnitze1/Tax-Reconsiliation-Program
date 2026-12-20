use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{RawQuery, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use tax_auth::{AssurancePolicy, AuthError, OidcService, SessionService};
use tax_persistence::EngagementRepository;
use tower_http::cors::CorsLayer;
use url::{Host, Url};
use uuid::Uuid;

use crate::{
    error::ApiError, financial_routes::AuthenticatedEngagement, rag_routes::RagServices,
    repository::SharedDemoEngagement,
};

#[derive(Clone)]
pub struct AuthServices {
    inner: Arc<AuthServicesInner>,
    engagement: Option<AuthenticatedEngagement>,
    rag: Option<RagServices>,
}

struct AuthServicesInner {
    oidc: OidcService,
    sessions: SessionService,
    assurance: AssurancePolicy,
    app_redirect: HeaderValue,
    cookie_secure: bool,
}

impl AuthServices {
    pub fn new(
        oidc: OidcService,
        sessions: SessionService,
        app_url: &str,
        callback_url: &str,
        insecure_loopback_only: bool,
    ) -> Result<Self, AuthError> {
        let app_url = validated_http_url(app_url)?;
        let callback_url = validated_http_url(callback_url)?;
        if insecure_loopback_only
            && (!is_loopback_http(&app_url) || !is_loopback_http(&callback_url))
        {
            return Err(AuthError::InvalidConfiguration);
        }
        let app_redirect =
            HeaderValue::from_str(app_url.as_str()).map_err(|_| AuthError::InvalidConfiguration)?;
        Ok(Self {
            inner: Arc::new(AuthServicesInner {
                oidc,
                sessions,
                assurance: AssurancePolicy::default(),
                app_redirect,
                cookie_secure: !insecure_loopback_only,
            }),
            engagement: None,
            rag: None,
        })
    }

    /// Selects the PostgreSQL engagement router for authenticated operation.
    /// Without this optional configuration, the original in-memory authenticated
    /// router remains available for backwards-compatible route tests.
    #[must_use]
    pub fn with_engagement_repository(
        mut self,
        repository: EngagementRepository,
        engagement_id: Uuid,
    ) -> Self {
        self.engagement = Some(AuthenticatedEngagement::new(repository, engagement_id));
        self
    }

    #[must_use]
    pub fn with_rag(mut self, services: RagServices) -> Self {
        self.rag = Some(services);
        self
    }

    pub(crate) fn rag(&self) -> Option<&RagServices> {
        self.rag.as_ref()
    }

    pub(crate) fn engagement(&self) -> Option<&AuthenticatedEngagement> {
        self.engagement.as_ref()
    }
}

struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct MeResponse {
    user_id: Uuid,
    session_id: Uuid,
    expires_at: DateTime<Utc>,
    idle_expires_at: DateTime<Utc>,
    amr: Vec<String>,
    auth_time: Option<DateTime<Utc>>,
    mfa_satisfied_at: Option<DateTime<Utc>>,
    csrf_token: String,
}

pub fn authenticated_app(state: SharedDemoEngagement, auth: AuthServices) -> Router {
    let engagement_router = match auth.engagement.clone() {
        Some(engagement) => crate::financial_routes::engagement_router(engagement),
        None => crate::routes::engagement_router(state),
    };
    let engagements = engagement_router
        .route_layer(middleware::from_fn_with_state(
            auth.clone(),
            require_engagement_authentication,
        ))
        .layer(middleware::from_fn(protected_response_headers));
    let auth_routes = Router::new()
        .route("/auth/login", get(login))
        .route("/auth/step-up", get(step_up))
        .route("/auth/callback", get(callback))
        .route("/auth/me", get(me))
        .route("/auth/logout", post(logout))
        .with_state(auth.clone())
        .layer(middleware::from_fn(no_store));

    Router::new()
        .route("/api/health", get(crate::routes::health))
        .merge(auth_routes)
        .merge(engagements)
        .merge(
            crate::rag_routes::router(auth.clone())
                .route_layer(middleware::from_fn_with_state(
                    auth.clone(),
                    require_engagement_authentication,
                ))
                .layer(middleware::from_fn(protected_response_headers)),
        )
        .layer(
            CorsLayer::new()
                .allow_origin([
                    HeaderValue::from_static("http://localhost:5173"),
                    HeaderValue::from_static("http://127.0.0.1:5173"),
                    HeaderValue::from_static("http://localhost:5174"),
                    HeaderValue::from_static("http://127.0.0.1:5174"),
                ])
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers([
                    header::CONTENT_TYPE,
                    HeaderName::from_static("x-csrf-token"),
                ]),
        )
        .layer(middleware::from_fn(cors_credentials))
}

async fn login(State(auth): State<AuthServices>) -> Result<Response, ApiError> {
    authorization_response(&auth, false).await
}

async fn step_up(State(auth): State<AuthServices>) -> Result<Response, ApiError> {
    authorization_response(&auth, true).await
}

async fn authorization_response(auth: &AuthServices, step_up: bool) -> Result<Response, ApiError> {
    let request = if step_up {
        auth.inner.oidc.begin_step_up_authorization().await
    } else {
        auth.inner.oidc.begin_authorization().await
    }
    .map_err(|_| {
        ApiError::with_status(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oidc_login_failed",
            "Authentication could not be started.",
        )
    })?;
    let location = HeaderValue::from_str(request.authorization_url().as_str())
        .map_err(|_| ApiError::internal())?;
    let mut response = (StatusCode::FOUND, [(header::LOCATION, location)], ()).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        browser_cookie(
            request.browser_binding().to_owned(),
            request.flow_lifetime_seconds(),
            auth.inner.cookie_secure,
        ),
    );
    Ok(response)
}

async fn callback(
    State(auth): State<AuthServices>,
    RawQuery(raw_query): RawQuery,
    headers: HeaderMap,
) -> Response {
    // A duplicate-cookie rejection is retryable with the same pre-authentication
    // flow. Keep its browser binding so the browser can correct the cookie header.
    let retryable_invalid_session_cookie = matches!(
        session_cookie_presence(&headers),
        SessionCookiePresence::Invalid
    );
    let result = callback_inner(&auth, raw_query, &headers).await;
    let mut response = match result {
        Ok(response) => response,
        Err(error) => error.into_response(),
    };
    if !retryable_invalid_session_cookie {
        response.headers_mut().append(
            header::SET_COOKIE,
            cleared_browser_cookie(auth.inner.cookie_secure),
        );
    }
    response
}

async fn callback_inner(
    auth: &AuthServices,
    raw_query: Option<String>,
    headers: &HeaderMap,
) -> Result<Response, ApiError> {
    let Some(raw_query) = raw_query else {
        return Err(callback_failed());
    };
    let mut query = CallbackQuery {
        code: None,
        state: None,
        error: None,
    };
    for (name, value) in url::form_urlencoded::parse(raw_query.as_bytes()) {
        let target = match name.as_ref() {
            "code" => &mut query.code,
            "state" => &mut query.state,
            "error" => &mut query.error,
            _ => continue,
        };
        if target.is_some() {
            return Err(callback_failed());
        }
        *target = Some(value.into_owned());
    }
    if query.error.is_some() {
        return Err(callback_failed());
    }
    let (Some(code), Some(state)) = (query.code, query.state) else {
        return Err(callback_failed());
    };
    if code.is_empty() || state.is_empty() {
        return Err(callback_failed());
    }
    let Some(browser_binding) = browser_binding(headers) else {
        return Err(callback_failed());
    };
    let previous_session = match session_cookie_presence(headers) {
        SessionCookiePresence::Absent => None,
        SessionCookiePresence::Present(token) => Some(token),
        SessionCookiePresence::Invalid => return Err(callback_failed()),
    };

    let identity = auth
        .inner
        .oidc
        .exchange_authorization_code(&state, &code, &browser_binding)
        .await
        .map_err(|error| match error {
            AuthError::Database(_) => ApiError::internal(),
            _ => callback_failed(),
        })?;
    let user_id = auth
        .inner
        .oidc
        .user_id_for_identity(identity.issuer(), identity.subject())
        .await
        .map_err(|_| ApiError::internal())?
        .ok_or_else(|| {
            ApiError::with_status(
                StatusCode::FORBIDDEN,
                "identity_not_linked",
                "This identity is not linked to an existing user.",
            )
        })?;
    let assurance = auth
        .inner
        .assurance
        .validate(&identity, Utc::now())
        .map_err(|_| {
            ApiError::with_status(
                StatusCode::FORBIDDEN,
                "mfa_required",
                "Recent multi-factor authentication is required.",
            )
        })?;
    let issued = auth
        .inner
        .sessions
        .issue_session_replacing(user_id, assurance, previous_session.as_deref())
        .await
        .map_err(|_| ApiError::internal())?;
    let max_age = (issued
        .session()
        .expires_at
        .min(issued.session().idle_expires_at)
        - Utc::now())
    .num_seconds()
    .max(1);
    let mut response = (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, auth.inner.app_redirect.clone())],
        (),
    )
        .into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie(
            issued.session_token().to_string(),
            max_age,
            auth.inner.cookie_secure,
        ),
    );
    Ok(response)
}

async fn me(
    State(auth): State<AuthServices>,
    headers: HeaderMap,
) -> Result<Json<MeResponse>, ApiError> {
    let token = session_token(&headers).ok_or_else(session_required)?;
    let (session, csrf) = auth
        .inner
        .sessions
        .rotate_csrf_token(&token)
        .await
        .map_err(session_or_csrf_error)?;
    Ok(Json(MeResponse {
        user_id: session.user_id,
        session_id: session.session_id,
        expires_at: session.expires_at,
        idle_expires_at: session.idle_expires_at,
        amr: session.amr,
        auth_time: session.auth_time,
        mfa_satisfied_at: session.mfa_satisfied_at,
        csrf_token: csrf.to_string(),
    }))
}

async fn logout(
    State(auth): State<AuthServices>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let token = session_token(&headers).ok_or_else(session_required)?;
    let csrf = headers
        .get(HeaderName::from_static("x-csrf-token"))
        .and_then(|value| value.to_str().ok())
        .ok_or_else(csrf_required)?;
    auth.inner
        .sessions
        .revoke_session(&token, csrf)
        .await
        .map_err(session_or_csrf_error)?;

    let mut response = Json(serde_json::json!({"logged_out": true})).into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        cleared_session_cookie(auth.inner.cookie_secure),
    );
    Ok(response)
}

async fn require_engagement_authentication(
    State(auth): State<AuthServices>,
    mut request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::OPTIONS {
        return next.run(request).await;
    }
    let Some(token) = session_token(request.headers()) else {
        return session_required().into_response();
    };
    let path = request.uri().path();
    let requires_recent_mfa = (request.method() == Method::POST
        && path == "/api/engagements/demo/adjustment-groups")
        || ((request.method() == Method::GET || request.method() == Method::HEAD)
            && path == "/api/engagements/demo/working-paper.csv");
    let validation = if requires_recent_mfa {
        auth.inner.sessions.require_recent_mfa(&token).await
    } else {
        auth.inner.sessions.validate_session(&token).await
    };
    let validated_session = match validation {
        Ok(session) => session,
        Err(error) => {
            return if requires_recent_mfa {
                session_or_assurance_error(error).into_response()
            } else {
                session_or_csrf_error(error).into_response()
            };
        }
    };
    if request.method() != Method::GET && request.method() != Method::HEAD {
        let Some(csrf) = request
            .headers()
            .get(HeaderName::from_static("x-csrf-token"))
            .and_then(|value| value.to_str().ok())
        else {
            return csrf_required().into_response();
        };
        if let Err(error) = auth.inner.sessions.validate_csrf(&token, csrf).await {
            return session_or_csrf_error(error).into_response();
        }
    }
    request.extensions_mut().insert(validated_session);
    next.run(request).await
}

async fn cors_credentials(request: Request, next: Next) -> Response {
    let credentials_allowed = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|origin| {
            matches!(
                origin,
                "http://127.0.0.1:5173"
                    | "http://localhost:5173"
                    | "http://127.0.0.1:5174"
                    | "http://localhost:5174"
            )
        });
    let mut response = next.run(request).await;
    if credentials_allowed {
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
    } else {
        response
            .headers_mut()
            .remove(header::ACCESS_CONTROL_ALLOW_CREDENTIALS);
    }
    response
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn protected_response_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .append(header::VARY, HeaderValue::from_static("Cookie"));
    response
}

fn callback_failed() -> ApiError {
    ApiError::with_status(
        StatusCode::BAD_REQUEST,
        "oidc_callback_failed",
        "Authentication could not be completed.",
    )
}

fn browser_cookie(secret: String, max_age: i64, secure: bool) -> HeaderValue {
    let mut cookie =
        format!("oidc_browser={secret}; HttpOnly; SameSite=Lax; Path=/auth; Max-Age={max_age}");
    if secure {
        cookie.push_str("; Secure");
    }
    HeaderValue::from_str(&cookie).expect("generated browser secret and attributes are header-safe")
}

fn cleared_browser_cookie(secure: bool) -> HeaderValue {
    let mut cookie = "oidc_browser=; HttpOnly; SameSite=Lax; Path=/auth; Max-Age=0".to_owned();
    if secure {
        cookie.push_str("; Secure");
    }
    HeaderValue::from_str(&cookie).expect("statically safe cookie attributes")
}

fn session_cookie(token: String, max_age: i64, secure: bool) -> HeaderValue {
    let mut cookie =
        format!("tax_session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}");
    if secure {
        cookie.push_str("; Secure");
    }
    HeaderValue::from_str(&cookie).expect("generated session token and attributes are header-safe")
}

fn cleared_session_cookie(secure: bool) -> HeaderValue {
    let mut cookie = "tax_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0".to_owned();
    if secure {
        cookie.push_str("; Secure");
    }
    HeaderValue::from_str(&cookie).expect("statically safe cookie attributes")
}

enum SessionCookiePresence {
    Absent,
    Present(String),
    Invalid,
}

fn session_cookie_presence(headers: &HeaderMap) -> SessionCookiePresence {
    let mut values = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix("tax_session="))
        .filter(|value| !value.is_empty());
    let Some(token) = values.next() else {
        return SessionCookiePresence::Absent;
    };
    if values.next().is_some() {
        return SessionCookiePresence::Invalid;
    }
    SessionCookiePresence::Present(token.to_owned())
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    match session_cookie_presence(headers) {
        SessionCookiePresence::Present(token) => Some(token),
        SessionCookiePresence::Absent | SessionCookiePresence::Invalid => None,
    }
}

fn browser_binding(headers: &HeaderMap) -> Option<String> {
    let mut values = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix("oidc_browser="))
        .filter(|value| !value.is_empty());
    let binding = values.next()?;
    if values.next().is_some() {
        return None;
    }
    Some(binding.to_owned())
}

fn session_required() -> ApiError {
    ApiError::with_status(
        StatusCode::UNAUTHORIZED,
        "authentication_required",
        "A valid session is required.",
    )
}

fn csrf_required() -> ApiError {
    ApiError::with_status(
        StatusCode::FORBIDDEN,
        "invalid_csrf",
        "A valid CSRF token is required for this request.",
    )
}

fn session_or_assurance_error(error: AuthError) -> ApiError {
    match error {
        AuthError::InsufficientAssurance => ApiError::mfa_step_up_required(),
        other => session_or_csrf_error(other),
    }
}

fn session_or_csrf_error(error: AuthError) -> ApiError {
    match error {
        AuthError::InvalidCsrf => csrf_required(),
        AuthError::Database(_) => ApiError::internal(),
        _ => session_required(),
    }
}

fn validated_http_url(raw_url: &str) -> Result<Url, AuthError> {
    let url = Url::parse(raw_url).map_err(|_| AuthError::InvalidConfiguration)?;
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || (url.scheme() != "https" && !is_loopback_http(&url))
    {
        return Err(AuthError::InvalidConfiguration);
    }
    Ok(url)
}

fn is_loopback_http(url: &Url) -> bool {
    if url.scheme() != "http" {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(domain)) => {
            domain.eq_ignore_ascii_case("localhost")
                || domain
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|address| address.is_loopback())
        }
        None => false,
    }
}
