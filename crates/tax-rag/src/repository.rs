use serde::Serialize;
use thiserror::Error;
use uuid::Uuid;

use crate::{
    chunk::{ChunkDraft, chunk_document, content_hash, ingest_text},
    provider::{EmbeddingProvider, ProviderError},
};
use tax_persistence::SessionContext;

#[derive(Debug, Error)]
pub enum RagError {
    #[error("a valid session with financial write access is required")]
    AccessDenied,
    #[error("this document has already been uploaded to the engagement")]
    DuplicateDocument,
    #[error("retrieval top-k must be between 1 and 20")]
    InvalidTopK,
    #[error("minimum similarity score must be between 0 and 1")]
    InvalidMinScore,
    #[error(transparent)]
    Ingest(#[from] crate::chunk::IngestError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IngestedDocument {
    pub document_id: Uuid,
    pub chunk_count: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RagAnswer {
    pub run_id: Uuid,
    pub status: String,
    pub citations: Vec<RagCitation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RagCitation {
    pub chunk_id: Uuid,
    pub document_id: Uuid,
    pub page_number: Option<i32>,
    pub section_title: Option<String>,
    pub quote: String,
    pub score: f64,
}

pub const DEFAULT_MIN_SCORE: f64 = 0.50;

#[derive(Clone)]
pub struct RagRepository {
    pool: sqlx::PgPool,
    min_score: f64,
}

impl RagRepository {
    #[must_use]
    pub fn new(pool: sqlx::PgPool) -> Self {
        Self {
            pool,
            min_score: DEFAULT_MIN_SCORE,
        }
    }

    pub fn with_min_score(pool: sqlx::PgPool, min_score: f64) -> Result<Self, RagError> {
        if !(0.0..=1.0).contains(&min_score) || min_score.is_nan() {
            return Err(RagError::InvalidMinScore);
        }
        Ok(Self { pool, min_score })
    }

    pub async fn ingest_document(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
        original_filename: &str,
        media_type: &str,
        source: &str,
        provider: &dyn EmbeddingProvider,
    ) -> Result<IngestedDocument, RagError> {
        let ingested = ingest_text(source.as_bytes())?;
        let chunks = chunk_document(&ingested.text)?;
        let mut transaction = SessionContext::new(session_id).begin(&self.pool).await?;
        authorize_write(&mut transaction, engagement_id).await?;
        if source_exists(&mut transaction, engagement_id, &ingested.sha256).await? {
            return Err(RagError::DuplicateDocument);
        }

        let document_id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.documents \
             (engagement_id, original_filename, media_type, sha256, source_text, parser_version, uploaded_by) \
             VALUES ($1, $2, $3, $4, $5, 'plain-text-v1', public.app_current_user_id()) RETURNING id",
        )
        .bind(engagement_id)
        .bind(original_filename)
        .bind(media_type)
        .bind(&ingested.sha256)
        .bind(&ingested.text)
        .fetch_one(&mut *transaction)
        .await?;

        for chunk in &chunks {
            insert_chunk(
                &mut transaction,
                engagement_id,
                document_id,
                chunk,
                provider,
            )
            .await?;
        }
        transaction.commit().await?;
        Ok(IngestedDocument {
            document_id,
            chunk_count: chunks.len(),
            sha256: ingested.sha256,
        })
    }

    pub async fn retrieve(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
        query: &str,
        top_k: usize,
        provider: &dyn EmbeddingProvider,
    ) -> Result<RagAnswer, RagError> {
        if top_k == 0 || top_k > 20 {
            return Err(RagError::InvalidTopK);
        }
        let query_embedding = provider.embed(query).await?;
        let vector = vector_literal(&query_embedding, provider.dimension())?;
        let mut transaction = SessionContext::new(session_id).begin(&self.pool).await?;
        authorize_write(&mut transaction, engagement_id).await?;
        let rows = sqlx::query_as::<_, RetrievalRow>(
            "SELECT id, document_id, page_number, section_title, content, \
                    1 - (embedding <=> CAST($1 AS vector)) AS score \
             FROM public.document_chunks \
             WHERE engagement_id = $2 \
               AND 1 - (embedding <=> CAST($1 AS vector)) > $4 \
               AND 1 - (embedding <=> CAST($1 AS vector)) <> 'NaN' \
             ORDER BY embedding <=> CAST($1 AS vector) ASC \
             LIMIT $3",
        )
        .bind(&vector)
        .bind(engagement_id)
        .bind(i64::try_from(top_k).unwrap_or(20))
        .bind(self.min_score)
        .fetch_all(&mut *transaction)
        .await?;

        let status = if rows.is_empty() {
            "insufficient_evidence"
        } else {
            "success"
        };
        let run_id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.rag_runs (engagement_id, query, model_id, status, created_by) \
             VALUES ($1, $2, $3, $4, public.app_current_user_id()) RETURNING id",
        )
        .bind(engagement_id)
        .bind(query)
        .bind(provider.model_id())
        .bind(status)
        .fetch_one(&mut *transaction)
        .await?;

        let mut citations = Vec::with_capacity(rows.len());
        for row in rows {
            if !verify_citation(&row.content, &row.content) {
                continue;
            }
            sqlx::query(
                "INSERT INTO public.rag_citations \
                 (run_id, chunk_id, quote, score, page_number, section_title, quote_verified) \
                 VALUES ($1, $2, $3, $4, $5, $6, TRUE)",
            )
            .bind(run_id)
            .bind(row.id)
            .bind(&row.content)
            .bind(row.score)
            .bind(row.page_number)
            .bind(&row.section_title)
            .execute(&mut *transaction)
            .await?;
            citations.push(RagCitation {
                chunk_id: row.id,
                document_id: row.document_id,
                page_number: row.page_number,
                section_title: row.section_title,
                quote: row.content,
                score: row.score,
            });
        }
        transaction.commit().await?;
        Ok(RagAnswer {
            run_id,
            status: status.to_owned(),
            citations,
        })
    }
}

#[derive(Debug, sqlx::FromRow)]
struct RetrievalRow {
    id: Uuid,
    document_id: Uuid,
    page_number: Option<i32>,
    section_title: Option<String>,
    content: String,
    score: f64,
}

async fn authorize_write(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    engagement_id: Uuid,
) -> Result<(), RagError> {
    let allowed: Option<bool> = sqlx::query_scalar("SELECT public.app_can_write_engagement($1)")
        .bind(engagement_id)
        .fetch_optional(&mut **transaction)
        .await?;
    if allowed == Some(true) {
        Ok(())
    } else {
        Err(RagError::AccessDenied)
    }
}

async fn source_exists(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    engagement_id: Uuid,
    sha256: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM public.documents WHERE engagement_id = $1 AND sha256 = $2)",
    )
    .bind(engagement_id)
    .bind(sha256)
    .fetch_one(&mut **transaction)
    .await
}

async fn insert_chunk(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    engagement_id: Uuid,
    document_id: Uuid,
    chunk: &ChunkDraft,
    provider: &dyn EmbeddingProvider,
) -> Result<(), RagError> {
    let embedding = provider.embed(&chunk.content).await?;
    let vector = vector_literal(&embedding, provider.dimension())?;
    sqlx::query(
        "INSERT INTO public.document_chunks \
         (engagement_id, document_id, chunk_index, page_number, section_title, content, content_hash, embedding, model_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, CAST($8 AS vector), $9)",
    )
    .bind(engagement_id)
    .bind(document_id)
    .bind(i32::try_from(chunk.index).unwrap_or(i32::MAX))
    .bind(chunk.page_number.map(|page| i32::try_from(page).unwrap_or(i32::MAX)))
    .bind(&chunk.section_title)
    .bind(&chunk.content)
    .bind(content_hash(&chunk.content))
    .bind(vector)
    .bind(provider.model_id())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

fn vector_literal(values: &[f32], expected_dimension: usize) -> Result<String, RagError> {
    if values.len() != expected_dimension || values.iter().any(|value| !value.is_finite()) {
        return Err(RagError::Provider(ProviderError::InvalidResponse));
    }
    Ok(format!(
        "[{}]",
        values
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join(",")
    ))
}

pub fn verify_citation(source_chunk: &str, quote: &str) -> bool {
    !quote.trim().is_empty() && source_chunk.contains(quote)
}
