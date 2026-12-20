use axum::{
    Json,
    extract::{FromRequest, Request},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tax_contracts::ApiErrorResponse;

#[derive(Debug, Clone)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    details: Value,
}

impl ApiError {
    #[must_use]
    pub(crate) fn with_status(
        status: StatusCode,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            details: json!({}),
        }
    }

    #[must_use]
    pub(crate) fn mfa_step_up_required() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "mfa_step_up_required",
            message: "Fresh multi-factor authentication is required for this action.".to_owned(),
            details: json!({"reauthentication_path": "/auth/step-up"}),
        }
    }

    #[must_use]
    pub fn unprocessable(code: &'static str, message: impl Into<String>, details: Value) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code,
            message: message.into(),
            details,
        }
    }

    #[must_use]
    pub fn missing_trial_balance() -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "missing_trial_balance",
            message: "Import a valid trial balance before using this endpoint.".to_owned(),
            details: json!({"prerequisite": "trial_balance_import"}),
        }
    }

    #[must_use]
    pub fn stale_trial_balance_revision(expected_revision: u64, current_revision: u64) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "stale_trial_balance_revision",
            message: format!(
                "The trial balance changed from revision {expected_revision} to {current_revision}. Review the newer import before resubmitting dispositions."
            ),
            details: json!({
                "expected_revision": expected_revision,
                "current_revision": current_revision,
            }),
        }
    }

    #[must_use]
    pub fn internal() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "internal_error",
            message: "An unexpected internal error occurred.".to_owned(),
            details: json!({}),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ApiErrorResponse {
            status: self.status.as_u16(),
            code: self.code.to_owned(),
            message: self.message,
            details: self.details,
        };
        (self.status, Json(body)).into_response()
    }
}

pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(_) => Err(ApiError::unprocessable(
                "malformed_request",
                "The JSON request is malformed or contains invalid field types.",
                json!({"reason": "expected a JSON object matching the endpoint contract"}),
            )),
        }
    }
}
