# RAG Retrieval Path

## Current implementation

The working vertical slice is intentionally limited to evidence retrieval, not autonomous tax generation:

`plain text/Markdown → bounded validation → financial-section chunks → embeddings → exact pgvector search → verified citations`

- `crates/tax-rag/src/chunk.rs` handles page and section-aware text ingestion.
- `crates/tax-rag/src/chunking.rs` provides the additional semantic chunk API and UTF-8 boundary handling.
- `crates/tax-rag/src/provider.rs` defines the replaceable embedding-provider interface and loopback-only Mistral.rs implementation.
- `crates/tax-rag/src/repository.rs` stores source text, chunks, model IDs, runs and citations, with exact cosine search and explicit `NaN` filtering.
- `crates/tax-api/src/rag_routes.rs` exposes the authenticated endpoints.

Every citation contains an exact quote from the source chunk, with page/section metadata where available. Missing evidence returns `insufficient_evidence`; there is no generated answer or tax-treatment approval.

## Local model

The verified live smoke uses Mistral.rs with `Qwen/Qwen3-Embedding-0.6B`, which returned a **1024-dimensional** vector. This is a candidate configuration, not an approved production model or a completed quality/cost evaluation.

Start it from the repository root:

```powershell
$env:HF_HOME = '.models/huggingface'
.\.tools\mistralrs\bin\mistralrs.exe serve -m Qwen/Qwen3-Embedding-0.6B
```

Model files remain under `.models/huggingface`. The server listens on port 1234.

The default retrieval threshold is **0.50** cosine similarity. This must be calibrated on a labelled engagement evaluation set before production use. Do not interpret a high similarity score as legal support; reviewers must confirm the evidence and classification.

## API endpoints

### Ingest a document

`POST /api/engagements/demo/documents`

```json
{
  "original_filename": "vera.md",
  "media_type": "text/markdown",
  "source_text": "## Page 2\n\n### Fines & Penalties\n\nTraffic infringement of $12,551."
}
```

### Retrieve evidence

`POST /api/engagements/demo/rag/retrieve`

```json
{"query":"fines and traffic infringement","top_k":2}
```

Both routes require a valid session cookie and CSRF token. Responses are `Cache-Control: no-store` and `Vary: Cookie`. Engagement access is enforced through the existing session-backed RLS rules.

## Verified live smoke

The real Mistral.rs/API workflow returned:

- a citation containing `Traffic infringement of $12,551.` with page `2` and section `Fines & Penalties`;
- `insufficient_evidence` for an unrelated query after the 0.50 threshold was applied.

The opt-in provider test is:

```powershell
$env:MISTRALRS_DIMENSION = '1024'
cargo test -p tax-rag --test live_embeddings -- --ignored --nocapture
```

## Remaining gates

- OCR/PDF extraction and scanned-table validation are not implemented.
- No reranker, generation, or autonomous adjustment writer is enabled.
- No production model approval, Australian GPU quote, retrieval evaluation, or cost envelope has been completed.
- RAG result quality must be measured separately from generation quality using labelled engagements and a sealed holdout.
- `insufficient_evidence` means retrieval did not meet the current threshold; it is not a conclusion that no evidence exists elsewhere.
