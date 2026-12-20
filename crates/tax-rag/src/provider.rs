use async_trait::async_trait;
use serde::Deserialize;
use thiserror::Error;
use url::{Host, Url};

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("embedding provider URL must be loopback-only: {0}")]
    NonLoopbackUrl(String),
    #[error("embedding dimension must be greater than zero")]
    InvalidDimension,
    #[error("embedding provider failed: {0}")]
    Request(String),
    #[error("embedding provider returned an invalid response")]
    InvalidResponse,
}

#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    fn model_id(&self) -> &str;
    fn dimension(&self) -> usize;
    async fn embed(&self, text: &str) -> Result<Vec<f32>, ProviderError>;
}

#[derive(Clone, Debug)]
pub struct DeterministicEmbeddingProvider {
    model_id: String,
}

impl Default for DeterministicEmbeddingProvider {
    fn default() -> Self {
        Self {
            model_id: "deterministic-test-v1".to_owned(),
        }
    }
}

#[async_trait]
impl EmbeddingProvider for DeterministicEmbeddingProvider {
    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn dimension(&self) -> usize {
        3
    }

    async fn embed(&self, text: &str) -> Result<Vec<f32>, ProviderError> {
        let text = text.to_ascii_lowercase();
        let mut embedding = vec![
            keyword_score(&text, &["fine", "penalty", "traffic", "infringement"]),
            keyword_score(&text, &["depreciation", "amortisation"]),
            keyword_score(&text, &["entertainment", "meal"]),
        ];
        let norm = embedding
            .iter()
            .map(|value| value * value)
            .sum::<f32>()
            .sqrt();
        if norm > 0.0 {
            embedding.iter_mut().for_each(|value| *value /= norm);
        }
        Ok(embedding)
    }
}

fn keyword_score(text: &str, keywords: &[&str]) -> f32 {
    keywords
        .iter()
        .map(|keyword| text.matches(keyword).count() as f32)
        .sum()
}

#[derive(Clone, Debug)]
pub struct MistralRsEmbeddingProvider {
    base_url: Url,
    model: String,
    dimension: usize,
    client: reqwest::Client,
}

impl MistralRsEmbeddingProvider {
    pub fn new(base_url: &str, model: &str, dimension: usize) -> Result<Self, ProviderError> {
        if dimension == 0 {
            return Err(ProviderError::InvalidDimension);
        }
        let base_url =
            Url::parse(base_url).map_err(|_| ProviderError::NonLoopbackUrl(base_url.to_owned()))?;
        let loopback = matches!(base_url.host(), Some(Host::Ipv4(address)) if address.is_loopback())
            || matches!(base_url.host(), Some(Host::Ipv6(address)) if address.is_loopback())
            || matches!(base_url.host(), Some(Host::Domain(domain)) if domain == "localhost");
        if !loopback {
            return Err(ProviderError::NonLoopbackUrl(base_url.to_string()));
        }
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|error| ProviderError::Request(error.to_string()))?;
        Ok(Self {
            base_url,
            model: model.to_owned(),
            dimension,
            client,
        })
    }
}

#[derive(Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingItem>,
}

#[derive(Deserialize)]
struct EmbeddingItem {
    embedding: Vec<f32>,
}

#[async_trait]
impl EmbeddingProvider for MistralRsEmbeddingProvider {
    fn model_id(&self) -> &str {
        &self.model
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    async fn embed(&self, text: &str) -> Result<Vec<f32>, ProviderError> {
        let endpoint = self
            .base_url
            .join("v1/embeddings")
            .map_err(|_| ProviderError::InvalidResponse)?;
        let response = self
            .client
            .post(endpoint)
            .json(&serde_json::json!({"model": self.model, "input": text}))
            .send()
            .await
            .map_err(|error| ProviderError::Request(error.to_string()))?;
        if !response.status().is_success() {
            return Err(ProviderError::Request(format!(
                "embedding endpoint returned {}",
                response.status()
            )));
        }
        let payload: EmbeddingResponse = response
            .json()
            .await
            .map_err(|_| ProviderError::InvalidResponse)?;
        let embedding = payload
            .data
            .into_iter()
            .next()
            .ok_or(ProviderError::InvalidResponse)?
            .embedding;
        if embedding.len() != self.dimension
            || embedding.is_empty()
            || embedding.iter().any(|value| !value.is_finite())
        {
            return Err(ProviderError::InvalidResponse);
        }
        Ok(embedding)
    }
}
