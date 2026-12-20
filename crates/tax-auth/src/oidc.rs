use std::{fmt, net::IpAddr, time::Duration as StdDuration};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use openidconnect::{
    AuthorizationCode, ClientId, CsrfToken, EndpointMaybeSet, EndpointNotSet, EndpointSet,
    IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
    core::{CoreAuthenticationFlow, CoreClient, CoreJsonWebKeySet, CoreProviderMetadata},
};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use url::{Host, Url};
use uuid::Uuid;

use crate::{AuthError, DEFAULT_MAX_AUTH_AGE_MINUTES};

type DiscoveredClient = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

#[derive(Clone, Debug)]
pub struct OidcConfig {
    issuer_url: IssuerUrl,
    client_id: ClientId,
    redirect_url: RedirectUrl,
    flow_lifetime: Duration,
}

impl OidcConfig {
    pub fn new(
        issuer_url: &str,
        client_id: &str,
        redirect_url: &str,
        flow_lifetime: Duration,
    ) -> Result<Self, AuthError> {
        if flow_lifetime <= Duration::zero()
            || client_id.trim().is_empty()
            || !valid_endpoint(issuer_url)
            || !valid_endpoint(redirect_url)
        {
            return Err(AuthError::InvalidOidcConfiguration);
        }
        Ok(Self {
            issuer_url: IssuerUrl::new(issuer_url.to_owned())
                .map_err(|_| AuthError::InvalidOidcConfiguration)?,
            client_id: ClientId::new(client_id.to_owned()),
            redirect_url: RedirectUrl::new(redirect_url.to_owned())
                .map_err(|_| AuthError::InvalidOidcConfiguration)?,
            flow_lifetime,
        })
    }
}

#[derive(Clone)]
pub struct OidcService {
    pool: PgPool,
    client: DiscoveredClient,
    http_client: reqwest::Client,
    flow_lifetime: Duration,
}

pub struct OidcAuthorizationRequest {
    authorization_url: Url,
    state: String,
    browser_binding: String,
    flow_lifetime: Duration,
}

impl OidcAuthorizationRequest {
    pub const fn authorization_url(&self) -> &Url {
        &self.authorization_url
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn browser_binding(&self) -> &str {
        &self.browser_binding
    }

    pub fn flow_lifetime_seconds(&self) -> i64 {
        self.flow_lifetime.num_seconds().max(1)
    }
}

impl fmt::Debug for OidcAuthorizationRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OidcAuthorizationRequest")
            .field("authorization_url", &"[REDACTED]")
            .field("state", &"[REDACTED]")
            .field("browser_binding", &"[REDACTED]")
            .field("flow_lifetime", &self.flow_lifetime)
            .finish()
    }
}

pub struct ConsumedOidcFlow {
    nonce: String,
    pkce_verifier: String,
}

impl ConsumedOidcFlow {
    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    pub fn pkce_verifier(&self) -> &str {
        &self.pkce_verifier
    }
}

impl fmt::Debug for ConsumedOidcFlow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConsumedOidcFlow")
            .field("nonce", &"[REDACTED]")
            .field("pkce_verifier", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedOidcIdentity {
    issuer: String,
    subject: String,
    amr: Vec<String>,
    auth_time: Option<DateTime<Utc>>,
    acr: Option<String>,
}

impl ValidatedOidcIdentity {
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn amr(&self) -> &[String] {
        &self.amr
    }

    pub const fn auth_time(&self) -> Option<DateTime<Utc>> {
        self.auth_time
    }

    pub fn acr(&self) -> Option<&str> {
        self.acr.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn from_verified_claims_for_test(
        amr: Vec<String>,
        auth_time: Option<DateTime<Utc>>,
        acr: Option<String>,
    ) -> Self {
        Self {
            issuer: "https://issuer.test".to_owned(),
            subject: "test-subject".to_owned(),
            amr,
            auth_time,
            acr,
        }
    }
}

impl OidcService {
    /// Fetches provider metadata and JWKS without redirects or unvalidated
    /// secondary requests. Every endpoint must be same-origin with the issuer
    /// and use HTTPS, except for loopback development URLs.
    pub async fn discover(pool: PgPool, config: OidcConfig) -> Result<Self, AuthError> {
        const MAX_METADATA_BYTES: usize = 256 * 1024;
        const MAX_JWKS_BYTES: usize = 1024 * 1024;

        let http_client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(StdDuration::from_secs(5))
            .timeout(StdDuration::from_secs(15))
            .build()
            .map_err(|_| AuthError::InvalidOidcConfiguration)?;
        let discovery_url = config
            .issuer_url
            .join(".well-known/openid-configuration")
            .map_err(|_| AuthError::InvalidOidcConfiguration)?;
        let metadata_body = fetch_bounded_json(&http_client, &discovery_url, MAX_METADATA_BYTES)
            .await
            .map_err(|_| AuthError::OidcProvider)?;
        let metadata: CoreProviderMetadata =
            serde_json::from_slice(&metadata_body).map_err(|_| AuthError::OidcProvider)?;
        let token_endpoint = metadata.token_endpoint().ok_or(AuthError::OidcProvider)?;
        if metadata.issuer() != &config.issuer_url
            || !valid_provider_endpoint(
                metadata.authorization_endpoint().url(),
                config.issuer_url.url(),
            )
            || !valid_provider_endpoint(token_endpoint.url(), config.issuer_url.url())
            || !valid_provider_endpoint(metadata.jwks_uri().url(), config.issuer_url.url())
        {
            return Err(AuthError::OidcProvider);
        }

        let jwks_url = metadata.jwks_uri().url().clone();
        let jwks_body = fetch_bounded_json(&http_client, &jwks_url, MAX_JWKS_BYTES)
            .await
            .map_err(|_| AuthError::OidcProvider)?;
        let jwks: CoreJsonWebKeySet =
            serde_json::from_slice(&jwks_body).map_err(|_| AuthError::OidcProvider)?;
        let metadata = metadata.set_jwks(jwks).set_userinfo_endpoint(None);
        let client = CoreClient::from_provider_metadata(metadata, config.client_id, None)
            .set_redirect_uri(config.redirect_url);
        Ok(Self {
            pool,
            client,
            http_client,
            flow_lifetime: config.flow_lifetime,
        })
    }

    pub async fn begin_authorization(&self) -> Result<OidcAuthorizationRequest, AuthError> {
        self.begin_authorization_with_max_age(StdDuration::from_secs(
            DEFAULT_MAX_AUTH_AGE_MINUTES as u64 * 60,
        ))
        .await
    }

    /// Starts a fresh-authentication flow. A zero max_age requires the provider
    /// to authenticate again instead of reusing its existing SSO authentication.
    pub async fn begin_step_up_authorization(&self) -> Result<OidcAuthorizationRequest, AuthError> {
        self.begin_authorization_with_max_age(StdDuration::ZERO)
            .await
    }

    async fn begin_authorization_with_max_age(
        &self,
        max_age: StdDuration,
    ) -> Result<OidcAuthorizationRequest, AuthError> {
        let state = CsrfToken::new(random_secret());
        let browser_binding = random_secret();
        let nonce = Nonce::new_random();
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let request_state = state.clone();
        let request_nonce = nonce.clone();
        let (authorization_url, _, _) = self
            .client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                move || request_state,
                move || request_nonce,
            )
            .add_scope(Scope::new("email".to_owned()))
            .add_scope(Scope::new("profile".to_owned()))
            // Requesting max_age also requires the provider to return auth_time,
            // which the assurance policy verifies instead of trusting issuance time.
            .set_max_age(max_age)
            .set_pkce_challenge(challenge)
            .url();

        sqlx::query(
            "INSERT INTO public.oidc_flows \
             (state_hash, browser_binding_hash, nonce, pkce_verifier, expires_at) \
             VALUES ($1, $2, $3, $4, statement_timestamp() + $5)",
        )
        .bind(state_hash(state.secret()))
        .bind(browser_binding_hash(&browser_binding))
        .bind(nonce.secret())
        .bind(verifier.secret())
        .bind(self.flow_lifetime)
        .execute(&self.pool)
        .await?;

        Ok(OidcAuthorizationRequest {
            authorization_url,
            state: state.secret().clone(),
            browser_binding,
            flow_lifetime: self.flow_lifetime,
        })
    }

    /// Atomically consumes a live flow only when its state and initiating-browser
    /// binding both match. Expiry and single use are enforced by the same UPDATE
    /// statement, including under concurrent consumers.
    pub async fn consume_authorization(
        &self,
        state: &str,
        browser_binding: &str,
    ) -> Result<ConsumedOidcFlow, AuthError> {
        let consumed = sqlx::query_as::<_, (String, String)>(
            "UPDATE public.oidc_flows \
             SET consumed_at = statement_timestamp() \
             WHERE state_hash = $1 \
               AND browser_binding_hash = $2 \
               AND consumed_at IS NULL \
               AND expires_at > statement_timestamp() \
             RETURNING nonce, pkce_verifier",
        )
        .bind(state_hash(state))
        .bind(browser_binding_hash(browser_binding))
        .fetch_optional(&self.pool)
        .await?
        .ok_or(AuthError::InvalidOidcFlow)?;
        Ok(ConsumedOidcFlow {
            nonce: consumed.0,
            pkce_verifier: consumed.1,
        })
    }

    /// Exchanges an authorization code with PKCE and validates the returned ID
    /// token's signature, issuer, audience, lifetime, and nonce. Consuming the
    /// flow first makes every exchange attempt single-use, including failures.
    pub async fn exchange_authorization_code(
        &self,
        state: &str,
        code: &str,
        browser_binding: &str,
    ) -> Result<ValidatedOidcIdentity, AuthError> {
        let flow = self.consume_authorization(state, browser_binding).await?;
        let token_response = self
            .client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .map_err(|_| AuthError::OidcProvider)?
            .set_pkce_verifier(PkceCodeVerifier::new(flow.pkce_verifier))
            .request_async(&self.http_client)
            .await
            .map_err(|_| AuthError::OidcProvider)?;
        let id_token = token_response.id_token().ok_or(AuthError::InvalidIdToken)?;
        let verifier = self.client.id_token_verifier();
        let claims = id_token
            .claims(&verifier, &Nonce::new(flow.nonce))
            .map_err(|_| AuthError::InvalidIdToken)?;

        Ok(ValidatedOidcIdentity {
            issuer: claims.issuer().to_string(),
            subject: claims.subject().to_string(),
            amr: claims
                .auth_method_refs()
                .map(|methods| {
                    methods
                        .iter()
                        .map(|method| method.as_str().to_owned())
                        .collect()
                })
                .unwrap_or_default(),
            auth_time: claims.auth_time(),
            acr: claims
                .auth_context_ref()
                .map(|context| context.as_str().to_owned()),
        })
    }

    /// Resolves only a pre-existing identity link. No user or tenant is created.
    pub async fn user_id_for_identity(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<Uuid>, AuthError> {
        Ok(sqlx::query_scalar(
            "SELECT user_id FROM public.oidc_identities WHERE issuer = $1 AND subject = $2",
        )
        .bind(issuer)
        .bind(subject)
        .fetch_optional(&self.pool)
        .await?)
    }
}

fn state_hash(state: &str) -> String {
    hex::encode(Sha256::digest(state.as_bytes()))
}

fn browser_binding_hash(browser_binding: &str) -> String {
    hex::encode(Sha256::digest(browser_binding.as_bytes()))
}

fn random_secret() -> String {
    let mut secret = [0_u8; 32];
    OsRng.fill_bytes(&mut secret);
    URL_SAFE_NO_PAD.encode(secret)
}

async fn fetch_bounded_json(
    http_client: &reqwest::Client,
    url: &Url,
    max_bytes: usize,
) -> Result<Vec<u8>, AuthError> {
    let mut response = http_client
        .get(url.clone())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| AuthError::OidcProvider)?;
    let json_content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if response.status() != reqwest::StatusCode::OK
        || !json_content_type
        || response
            .content_length()
            .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(AuthError::OidcProvider);
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| AuthError::OidcProvider)?
    {
        if chunk.len() > max_bytes.saturating_sub(body.len()) {
            return Err(AuthError::OidcProvider);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn valid_provider_endpoint(endpoint: &Url, issuer: &Url) -> bool {
    valid_endpoint(endpoint.as_str())
        && endpoint.scheme() == issuer.scheme()
        && endpoint.host() == issuer.host()
        && endpoint.port_or_known_default() == issuer.port_or_known_default()
}

fn valid_endpoint(raw_url: &str) -> bool {
    let Ok(url) = Url::parse(raw_url) else {
        return false;
    };
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    match url.scheme() {
        "https" => true,
        "http" => match url.host() {
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            Some(Host::Domain(domain)) => {
                domain.eq_ignore_ascii_case("localhost")
                    || domain
                        .parse::<IpAddr>()
                        .is_ok_and(|address| address.is_loopback())
            }
            None => false,
        },
        _ => false,
    }
}
