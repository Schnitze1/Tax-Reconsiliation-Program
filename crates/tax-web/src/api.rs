use reqwest::RequestBuilder;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::time::Duration;
use tax_contracts::{
    AdjustmentGroupResponse, ApiErrorResponse, BreAssessmentRequest, BreAssessmentResponse,
    CreateAdjustmentGroupRequest, DemoEngagementResponse, ImportTrialBalanceRequest,
    ImportTrialBalanceResponse, UpdateDispositionsRequest, UpdateDispositionsResponse,
    WorkspaceResponse,
};

const DEFAULT_API_BASE: &str = "http://127.0.0.1:8080/api";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    ClientValidation,
    ApiResponse,
    Transport,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkpaperError {
    pub kind: ErrorKind,
    pub status: Option<u16>,
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
    pub field_id: Option<String>,
}

impl WorkpaperError {
    #[must_use]
    pub fn client(field_id: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::ClientValidation,
            status: None,
            code: "client_validation".to_owned(),
            message: message.into(),
            details: None,
            field_id: Some(field_id.into()),
        }
    }

    #[must_use]
    pub fn is_for_field(&self, field_id: &str) -> bool {
        self.kind == ErrorKind::ClientValidation && self.field_id.as_deref() == Some(field_id)
    }

    fn transport(error: reqwest::Error) -> Self {
        Self {
            kind: ErrorKind::Transport,
            status: None,
            code: "local_api_unavailable".to_owned(),
            message: format!(
                "The local API could not be reached or did not respond within {} seconds at {}. Start tax-api on 127.0.0.1:8080, then retry Refresh. ({error})",
                REQUEST_TIMEOUT.as_secs(),
                api_base_url()
            ),
            details: None,
            field_id: None,
        }
    }

    fn invalid_response(error: reqwest::Error) -> Self {
        Self {
            kind: ErrorKind::ApiResponse,
            status: None,
            code: "invalid_api_response".to_owned(),
            message: format!("The local API returned an unreadable response. ({error})"),
            details: None,
            field_id: None,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn timeout() -> Self {
        Self {
            kind: ErrorKind::Transport,
            status: None,
            code: "local_api_timeout".to_owned(),
            message: format!(
                "The local API did not respond within {} seconds. Retained data is stale where present; retry Refresh after the API recovers.",
                REQUEST_TIMEOUT.as_secs()
            ),
            details: None,
            field_id: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct AuthSession {
    pub csrf_token: String,
    pub user_id: String,
    pub session_id: String,
}

#[derive(Debug, Deserialize)]
pub struct MeResponse {
    pub user_id: String,
    pub session_id: String,
    pub csrf_token: String,
}

#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
    base_url: String,
    session: Option<AuthSession>,
}

impl ApiClient {
    #[must_use]
    pub fn new() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .cookie_store(true)
            .build()
            .expect("static reqwest client configuration is valid");
        #[cfg(target_arch = "wasm32")]
        let client = reqwest::Client::builder()
            .build()
            .expect("static reqwest client configuration is valid");
        Self {
            client,
            base_url: api_base_url().trim_end_matches('/').to_owned(),
            session: None,
        }
    }

    #[must_use]
    pub fn with_optional_auth(mut self, session: Option<&AuthSession>) -> Self {
        self.session = session.cloned();
        self
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    fn auth_endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base_url.trim_end_matches("/api"))
    }

    async fn send<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, WorkpaperError> {
        let request = if let Some(session) = &self.session {
            request.header("x-csrf-token", &session.csrf_token)
        } else {
            request
        };
        #[cfg(target_arch = "wasm32")]
        let request = request.fetch_credentials_include();
        #[cfg(not(target_arch = "wasm32"))]
        let response = request.send().await.map_err(WorkpaperError::transport)?;
        #[cfg(target_arch = "wasm32")]
        let response = send_browser_request(request).await?;
        let status = response.status();
        if status.is_success() {
            response
                .json::<T>()
                .await
                .map_err(WorkpaperError::invalid_response)
        } else {
            Err(api_error(response).await)
        }
    }

    pub async fn workspace(&self) -> Result<WorkspaceResponse, WorkpaperError> {
        self.send(
            self.client
                .get(self.endpoint("/engagements/demo/workspace")),
        )
        .await
    }

    pub async fn reset_vera_valenta_demo(&self) -> Result<DemoEngagementResponse, WorkpaperError> {
        self.send(
            self.client
                .post(self.endpoint("/engagements/demo/tech-demo/vera-valenta"))
                .json(&serde_json::json!({})),
        )
        .await
    }

    pub async fn import_trial_balance(
        &self,
        request: ImportTrialBalanceRequest,
    ) -> Result<ImportTrialBalanceResponse, WorkpaperError> {
        self.send(
            self.client
                .post(self.endpoint("/engagements/demo/trial-balance/import"))
                .json(&request),
        )
        .await
    }

    pub async fn update_dispositions(
        &self,
        request: UpdateDispositionsRequest,
    ) -> Result<UpdateDispositionsResponse, WorkpaperError> {
        self.send(
            self.client
                .post(self.endpoint("/engagements/demo/trial-balance/dispositions"))
                .json(&request),
        )
        .await
    }

    pub async fn create_adjustment_group(
        &self,
        request: CreateAdjustmentGroupRequest,
    ) -> Result<AdjustmentGroupResponse, WorkpaperError> {
        self.send(
            self.client
                .post(self.endpoint("/engagements/demo/adjustment-groups"))
                .json(&request),
        )
        .await
    }

    pub async fn assess_bre(
        &self,
        request: BreAssessmentRequest,
    ) -> Result<BreAssessmentResponse, WorkpaperError> {
        self.send(
            self.client
                .post(self.endpoint("/engagements/demo/bre-assessment"))
                .json(&request),
        )
        .await
    }

    #[must_use]
    pub fn login_url(&self) -> String {
        self.auth_endpoint("/auth/login")
    }

    #[must_use]
    pub fn step_up_url(&self) -> String {
        self.auth_endpoint("/auth/step-up")
    }

    pub async fn me(&self) -> Result<AuthSession, WorkpaperError> {
        let me: MeResponse = self
            .send(self.client.get(self.auth_endpoint("/auth/me")))
            .await?;
        Ok(AuthSession {
            csrf_token: me.csrf_token,
            user_id: me.user_id,
            session_id: me.session_id,
        })
    }

    pub async fn logout(&self) -> Result<(), WorkpaperError> {
        let session = self.session.as_ref().ok_or_else(|| WorkpaperError {
            kind: ErrorKind::ApiResponse,
            status: Some(401),
            code: "session_required".to_owned(),
            message: "There is no active session to sign out of.".to_owned(),
            details: None,
            field_id: None,
        })?;
        let request = self
            .client
            .post(self.auth_endpoint("/auth/logout"))
            .header("x-csrf-token", &session.csrf_token);
        #[cfg(target_arch = "wasm32")]
        let request = request.fetch_credentials_include();
        #[cfg(not(target_arch = "wasm32"))]
        let response = request.send().await.map_err(WorkpaperError::transport)?;
        #[cfg(target_arch = "wasm32")]
        let response = send_browser_request(request).await?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(api_error(response).await)
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn send_browser_request(
    request: RequestBuilder,
) -> Result<reqwest::Response, WorkpaperError> {
    use futures_util::{FutureExt, select};

    let timeout_ms = u32::try_from(REQUEST_TIMEOUT.as_millis()).unwrap_or(u32::MAX);
    let mut request = Box::pin(request.send()).fuse();
    let mut timeout = Box::pin(gloo_timers::future::TimeoutFuture::new(timeout_ms)).fuse();
    select! {
        response = request => response.map_err(WorkpaperError::transport),
        _ = timeout => Err(WorkpaperError::timeout()),
    }
}

impl Default for ApiClient {
    fn default() -> Self {
        Self::new()
    }
}

async fn api_error(response: reqwest::Response) -> WorkpaperError {
    let status = response.status();
    match response.json::<ApiErrorResponse>().await {
        Ok(error) => WorkpaperError {
            kind: ErrorKind::ApiResponse,
            status: Some(error.status),
            code: error.code,
            message: error.message,
            details: Some(error.details),
            field_id: None,
        },
        Err(_) => WorkpaperError {
            kind: ErrorKind::ApiResponse,
            status: Some(status.as_u16()),
            code: "api_request_failed".to_owned(),
            message: format!("The local API returned HTTP {}.", status.as_u16()),
            details: None,
            field_id: None,
        },
    }
}

#[must_use]
pub fn api_base_url() -> &'static str {
    option_env!("TAX_API_BASE_URL").unwrap_or(DEFAULT_API_BASE)
}

#[must_use]
pub fn working_paper_url() -> String {
    format!(
        "{}/engagements/demo/working-paper.csv",
        api_base_url().trim_end_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_form_errors_carry_kind_field_and_actionable_message() {
        let error = WorkpaperError::client(
            "component-amount-2",
            "Component leg 3: Amount must be zero or greater.",
        );
        assert_eq!(error.kind, ErrorKind::ClientValidation);
        assert_eq!(error.code, "client_validation");
        assert_eq!(error.field_id.as_deref(), Some("component-amount-2"));
        assert_eq!(
            error.message,
            "Component leg 3: Amount must be zero or greater."
        );
        assert!(error.is_for_field("component-amount-2"));
        assert!(!error.is_for_field("component-amount-0"));
        assert_ne!(error.kind, ErrorKind::ApiResponse);
        assert_ne!(error.kind, ErrorKind::Transport);
    }
}
