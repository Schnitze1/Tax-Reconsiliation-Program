use tax_rag::provider::{EmbeddingProvider, MistralRsEmbeddingProvider};

#[tokio::test]
#[ignore = "requires an explicitly started local Mistral.rs embedding server"]
async fn live_mistralrs_embedding_smoke() {
    let url = std::env::var("MISTRALRS_URL").unwrap_or_else(|_| "http://127.0.0.1:1234".to_owned());
    let model =
        std::env::var("MISTRALRS_MODEL").unwrap_or_else(|_| "Qwen/Qwen3-Embedding-0.6B".to_owned());
    let dimension = std::env::var("MISTRALRS_DIMENSION")
        .expect("set MISTRALRS_DIMENSION to the exact model output dimension")
        .parse::<usize>()
        .expect("dimension must be a positive integer");
    let provider = MistralRsEmbeddingProvider::new(&url, &model, dimension)
        .expect("valid loopback provider configuration");
    let embedding = provider
        .embed("Fines and penalties in an Australian company reconciliation")
        .await
        .expect("live embedding endpoint must return a valid vector");
    assert_eq!(embedding.len(), dimension);
    assert!(embedding.iter().all(|value| value.is_finite()));
    assert!(embedding.iter().any(|value| *value != 0.0));
}
