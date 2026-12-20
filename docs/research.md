# Research Register — 2026-12-06

This register separates verified source observations from decisions still requiring tax, legal, infrastructure, or benchmark validation. Web search integration returned no results; direct official-site requests to ATO were blocked with HTTP 403. ATO pages and snippets were therefore located through DuckDuckGo result pages, whose returned official URLs and excerpts are recorded below. Exact rule-pack content still requires Tax Rule Owner verification against the complete official documents.

## ATO and company-return sources

### Company tax return 2026 instructions

- Official URL: https://www.ato.gov.au/forms-and-instructions/company-tax-return-2026-instructions
- Completion instructions: https://www.ato.gov.au/forms-and-instructions/company-tax-return-2026-instructions/instructions-to-complete-the-company-tax-return-2026
- Search-result observation: the ATO page exists and includes “Worksheet 2: Other reconciliation items.”
- Implementation consequence: canonical mappings must be configuration reviewed against the full current-year instructions, not inferred from the sample account list in the original request.

### Company tax rates and BRE

- Official URLs:
  - https://www.ato.gov.au/tax-rates-and-codes/company-tax-rate-changes
  - https://www.ato.gov.au/tax-rates-and-codes/company-tax-rates/tax-rates-2025-26
  - https://www.ato.gov.au/law/view/document?docid=COG/LCR20195/NAT/ATO/00001 (LCR 2019/5)
- Search-result observations:
  - ATO provides a 2025–26 rate page and examples applying a 25% rate to base rate entities.
  - ATO states the 30% full company rate applies to entities not eligible for the lower rate.
  - LCR 2019/5 states an entity is not a BRE if BRE passive income is more than 80% of assessable income or aggregated turnover exceeds the applicable threshold.
- Implementation consequence for the 2025–26 draft rule pack: use a less-than-$50 million turnover boundary and a less-than-or-equal-to-80% passive-income boundary, with missing statutory inputs returning `insufficient_evidence`. The Tax Rule Owner must verify the threshold and all classifications against the full authorities before production.

### Record keeping

- Official URLs:
  - https://www.ato.gov.au/businesses-and-organisations/preparing-lodging-and-paying/record-keeping-for-business
  - https://www.ato.gov.au/businesses-and-organisations/preparing-lodging-and-paying/record-keeping-for-business/overview-of-record-keeping-rules-for-business/records-to-keep-longer-than-five-years
- Search-result observations: ATO describes a general five-year business-record period and exceptions requiring longer retention.
- Implementation consequence: no automatic deletion is enabled until counsel confirms all applicable periods and triggers, including any seven-year company financial-record requirement.

## Professional independence

- Official APESB source page: https://apesb.org.au/standards-guidance/apes-110-code-of-ethics/
- Current compiled-code search result located: https://apesb.org.au/wp-content/uploads/2025/11/Compiled_APES_110_July_25.pdf
- Implementation consequence: default auditor edits are proposed adjustments requiring attributed client-management acceptance. Ethics/legal review remains required for statutory-audit and tax-review authority policies; the application does not assert legal compliance from workflow design alone.

## Rust model-serving candidates

### Candle

- Source: https://github.com/huggingface/candle (README fetched from the `main` branch on 2026-12-06)
- Observed capabilities: Rust ML framework with CPU/CUDA/WASM support; safetensors/GGUF-related support; examples/models include LLaMA, Mistral, Mixtral, Qwen variants, BERT/JinaBERT embeddings, TrOCR, and other modalities.
- Constraint: repository capability lists are not evidence that a selected model meets financial-document accuracy, licence, serving, or cost requirements.

### mistral.rs

- Sources:
  - https://github.com/EricLBuehler/mistral.rs (README fetched from `master` on 2026-12-06)
  - https://docs.mistralrs.dev/reference/supported-models/
- Observed capabilities: Rust SDK, local server, multimodal and embedding support, quantization, continuous batching, paged attention, and a generated supported-model registry.
- Constraint: exact model/artifact/hardware combinations must pass quality, memory, concurrency, licence, and cost tests. The project also contains optional non-Rust tool integrations that are not required or endorsed for this platform.

### Fallback policy

A non-Rust inference engine inside the confidential boundary is only a fallback requiring explicit user amendment of the Rust-inference requirement. Extraction/classification-only is a separate reduced AI outcome. Neither is silently substituted after a failed Candle test.

## pgvector isolation and recall

- Source: https://github.com/pgvector/pgvector (README fetched from `master` on 2026-12-06)
- Observed current documentation:
  - Approximate-index filtering is applied after the index scan and can return too few rows.
  - Iterative index scans are available.
  - The multitenancy section recommends list partitioning or separate tables because shared approximate indexes allow one tenant’s vectors to affect recall and speed for another.
  - Recall can be measured against exact search.
- Implementation consequence: partition embeddings by engagement or another reviewed boundary, test filtered recall against exact search, and use PostgreSQL RLS as defence in depth rather than relying on application filters alone.

## Compliance sources still requiring direct review

The design register includes Privacy Act/APPs, Notifiable Data Breaches, ISO 27001/SOC 2 buyer mapping, and the ACSC Essential Eight. Direct OAIC/ACSC page retrieval was unsuccessful during this pass, so no detailed legal/control claim is treated as verified. These remain compliance-owner tasks, not reasons to invent policy text.
