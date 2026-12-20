use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Extension, State},
    http::StatusCode,
    routing::post,
};
use serde::Deserialize;
use tax_auth::ValidatedSession;
use tax_rag::{
    provider::EmbeddingProvider,
    repository::{RagAnswer, RagError, RagRepository},
};

use crate::{
    auth::AuthServices,
    error::{ApiError, ApiJson},
};

#[derive(Clone)]
pub struct RagServices {
    repository: RagRepository,
    provider: Arc<dyn EmbeddingProvider>,
}

impl RagServices {
    #[must_use]
    pub fn new(repository: RagRepository, provider: Arc<dyn EmbeddingProvider>) -> Self {
        Self {
            repository,
            provider,
        }
    }
}

pub(crate) fn router(auth: AuthServices) -> Router {
    Router::new()
        .route("/api/engagements/demo/documents", post(ingest_document))
        .route("/api/engagements/demo/rag/retrieve", post(retrieve))
        .with_state(auth)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IngestDocumentRequest {
    original_filename: String,
    media_type: String,
    source_text: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetrieveRequest {
    query: String,
    top_k: usize,
}

async fn ingest_document(
    State(auth): State<AuthServices>,
    Extension(session): Extension<ValidatedSession>,
    ApiJson(request): ApiJson<IngestDocumentRequest>,
) -> Result<Json<tax_rag::repository::IngestedDocument>, ApiError> {
    let services = services(&auth)?;
    let engagement_id = engagement_id(&auth)?;
    services
        .repository
        .ingest_document(
            session.session_id,
            engagement_id,
            &request.original_filename,
            &request.media_type,
            &request.source_text,
            services.provider.as_ref(),
        )
        .await
        .map(Json)
        .map_err(map_rag_error)
}

async fn retrieve(
    State(auth): State<AuthServices>,
    Extension(session): Extension<ValidatedSession>,
    ApiJson(request): ApiJson<RetrieveRequest>,
) -> Result<Json<RagAnswer>, ApiError> {
    let services = services(&auth)?;
    let engagement_id = engagement_id(&auth)?;
    services
        .repository
        .retrieve(
            session.session_id,
            engagement_id,
            &request.query,
            request.top_k,
            services.provider.as_ref(),
        )
        .await
        .map(Json)
        .map_err(map_rag_error)
}

fn services(auth: &AuthServices) -> Result<&RagServices, ApiError> {
    auth.rag().ok_or_else(|| {
        ApiError::with_status(
            StatusCode::SERVICE_UNAVAILABLE,
            "rag_not_configured",
            "RAG is not configured for this deployment.",
        )
    })
}

fn engagement_id(auth: &AuthServices) -> Result<uuid::Uuid, ApiError> {
    auth.engagement()
        .as_ref()
        .map(|engagement| engagement.id())
        .ok_or_else(|| {
            ApiError::with_status(
                StatusCode::SERVICE_UNAVAILABLE,
                "rag_engagement_not_configured",
                "No engagement is configured for RAG retrieval.",
            )
        })
}

fn map_rag_error(error: RagError) -> ApiError {
    match error {
        RagError::AccessDenied => ApiError::with_status(
            StatusCode::FORBIDDEN,
            "rag_access_denied",
            "You do not have access to this engagement's documents.",
        ),
        RagError::DuplicateDocument => ApiError::with_status(
            StatusCode::CONFLICT,
            "duplicate_document",
            "This document has already been uploaded to the engagement.",
        ),
        RagError::InvalidTopK => ApiError::unprocessable(
            "invalid_top_k",
            "Retrieval top-k must be between 1 and 20.",
            serde_json::json!({}),
        ),
        RagError::InvalidMinScore => ApiError::with_status(
            StatusCode::INTERNAL_SERVER_ERROR,
            "invalid_rag_configuration",
            "The configured minimum similarity score is invalid.",
        ),
        RagError::Ingest(error) => ApiError::unprocessable(
            "invalid_document",
            "The document could not be ingested.",
            serde_json::json!({"reason": error.to_string()}),
        ),
        RagError::Provider(error) => ApiError::with_status(
            StatusCode::SERVICE_UNAVAILABLE,
            "embedding_provider_unavailable",
            format!("The embedding provider is unavailable: {error}"),
        ),
        RagError::Database(_) => ApiError::internal(),
    }
}
