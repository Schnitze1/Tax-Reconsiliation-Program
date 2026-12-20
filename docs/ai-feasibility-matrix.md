# AI Feasibility Matrix — Non-blocking Research Track

- **Date:** 2026-12-08
- **Status:** Review-ready candidate and gate definition; **no AI candidate is approved**
- **Scope:** Later extraction, classification, retrieval and OCR work only. Release 1 remains deterministic/manual and does not require Document AI/OCR (`docs/release-1.md`, sections 2, 4 and 11).

> **Evidence boundary:** No model or OCR benchmark, GPU quote, Australian deployment, or cost validation has been performed. No model artifacts were downloaded and no GPU was procured for this document. All measurements, thresholds, quotes and approvals below are `TBD`; nothing here is a performance, accuracy, residency, licence or cost claim.

## 1. Source observations versus assumptions

### Observed in official project sources

Official Candle, mistral.rs, supported-model registry and pgvector pages were accessible on 2026-12-08. They show only the following starting evidence:

- Candle's repository lists JinaBERT sentence-embedding, Mistral generation and TrOCR examples. The [JinaBERT example](https://github.com/huggingface/candle/tree/main/candle-examples/examples/jina-bert) links `jinaai/jina-embeddings-v2-base-en`; the [TrOCR example](https://github.com/huggingface/candle/tree/main/candle-examples/examples/trocr) links `microsoft/trocr-base-printed`. The current [Mistral example source](https://github.com/huggingface/candle/blob/main/candle-examples/examples/mistral/main.rs) contains a `7b-instruct-v0.1` selector mapped to `mistralai/Mistral-7B-Instruct-v0.1`.
- The mistral.rs README gives `mistralrs serve -m Qwen/Qwen3-4B --quant 4` as a quick-start. Its generated registry lists `Qwen/Qwen3-4B` under text and `Qwen/Qwen3-Embedding-0.6B` under embedding. The README says `--quant` can select a published artifact or apply quantization depending on the repository; it is **not** an immutable artifact revision.
- The reviewed mistral.rs registry lists multimodal and decision-model families, but that does not establish an exact OCR or reranker artifact, task behaviour, quality, or production support. Candle's JinaBERT similarity example is not evidence of a cross-encoder reranker.
- pgvector documents post-scan filtering, iterative scans, tenant effects on shared approximate indexes, partitioning for tenant isolation, and recall measurement against exact search. These are retrieval controls, not evidence of tenant isolation or recall in this system.

`docs/research.md` records the earlier source pass. Its ATO observations came from official URLs/excerpts found through search results after direct ATO retrieval was blocked; this matrix does not newly verify ATO rule text.

### Assumptions to test, not facts

- A supportable Rust serving stack, exact model/tokenizer/artifact, Australian GPU region and redundant capacity can be obtained together.
- Quantization and the selected GPU/CUDA/driver combination will preserve required quality and fit memory/concurrency targets.
- Example code can be adapted into a controlled, offline, production-suitable service without assuming production support.
- Model and dependency licences permit the intended confidential commercial use.
- AI quality, SLOs and total cost can fit ceilings that have not yet been supplied.

## 2. Exact candidate paths — all unverified

**Mandatory status for every row, including named artifacts:** exact model **and** engine-code revision `TBD—verify and pin`; registry/task support `TBD—verify`; licence and usage terms `TBD—legal review`; safe weight format `TBD—verify`; tokenizer/config/chat template/preprocessor compatibility `TBD—verify`; GPU/CUDA/driver/dtype/memory compatibility `TBD—benchmark`. Example or registry presence is not approval or proof of a deployable combination.

The commands are candidate identifiers copied or derived from official examples, **not commands executed for this research**. Evaluation must use controlled, pre-staged local artifacts rather than the examples' dynamic Hub downloads.

| Engine | Task | Exact starting path | Evidence and explicit limitation |
|---|---|---|---|
| Candle | Embeddings | Example `candle-examples/examples/jina-bert`; artifact `jinaai/jina-embeddings-v2-base-en`; command lead `cargo run --example jina-bert --release -- --prompt "<replay-prompt>"` | Official example computes sentence embeddings and links that model card. Exact revision, safe local files, tokenizer, dimension/normalisation, pgvector recall and hardware remain unverified. |
| Candle | Reranking | **TBD — no exact artifact or implementation path selected** | Reviewed Candle pages do not establish a cross-encoder reranking candidate. Do not relabel JinaBERT cosine similarity as reranking; establish exact task support before benchmarking. |
| Candle | Generation | Example `candle-examples/examples/mistral`; artifact `mistralai/Mistral-7B-Instruct-v0.1`; selector `--which 7b-instruct-v0.1`; command lead `cargo run --example mistral --release -- --which 7b-instruct-v0.1 --model-id mistralai/Mistral-7B-Instruct-v0.1 --revision <IMMUTABLE-REVISION> --prompt "<replay-prompt>"` | Current example source maps the selector to that model ID. Its floating default revision is unacceptable. Production serving, citation behaviour, safe local artifact set and hardware compatibility remain unverified. |
| Candle | OCR | Example `candle-examples/examples/trocr`; artifact `microsoft/trocr-base-printed`; command lead `cargo run --example trocr --release -- --which base-printed --image <replay-image>` | Official example supports a printed-text transcription path. Financial-document layout, tables, poor scans, exact digits/signs, evidence coordinates and throughput are entirely unverified. |
| mistral.rs | Embeddings | Registry-derived command lead `mistralrs serve -m Qwen/Qwen3-Embedding-0.6B` | Registry lists this model as an embedding example. Exact resolved revision, local artifact/tokenizer set, pooling/normalisation, API behaviour, recall and hardware remain unverified. |
| mistral.rs | Reranking | **TBD — no exact artifact or invocation selected** | No exact reranker path is established by the reviewed registry/README. Embedding and decision-model entries must not be represented as verified reranker support. |
| mistral.rs | Generation | README quick-start `mistralrs serve -m Qwen/Qwen3-4B --quant 4` | Exact README candidate. Record what `--quant 4` actually resolves or applies, including weights, tokenizer/config/chat template and engine revision; the flag itself does not make the run immutable or prove hardware support. |
| mistral.rs | OCR | **TBD — no exact OCR artifact or invocation selected** | Multimodal registry entries are not an OCR benchmark or proof of OCR support. Select and verify an exact OCR path before making any capability claim. |

**Unverified-candidate conclusion:** every named candidate above is unverified. Candle reranking and mistral.rs reranking/OCR do not yet have an exact source-backed candidate path; Candle TrOCR is only an example lead, not validated financial-document OCR.

## 3. Provenance, intake and replay controls

All controls are mandatory before a quality or production pass:

1. **Immutable identity:** pin the engine source/release and exact model registry commit/revision; never use `main`, `master`, a floating tag or an unresolved `--quant` selection. Record every weight, index, tokenizer, config, chat template, preprocessor, adapter and multimodal-projector filename and version.
2. **Independent hashes:** record size and SHA-256 for every file. A second authorised reviewer must independently recompute and corroborate them against publisher-signed/attested metadata or separate trusted provenance. A hash taken only from the same unverified download proves copy integrity, not provenance; unresolved provenance blocks the candidate.
3. **Safe, offline artifacts:** prefer safetensors or GGUF. Reject pickle/executable weight formats and `trust_remote_code`; disable remote code, telemetry and runtime Hub/dynamic downloads. Intake through a controlled staging process, then serve with network egress disabled and only approved local files.
4. **Security and licence review:** scan engine/dependency and artifact supply chains for vulnerabilities; review model, tokenizer, adapter and dataset licences, notices, use restrictions and redistribution terms. Security and compliance/legal sign-off is required before confidential data is used.
5. **Replay bundle:** retain the artifact manifest/hashes, engine/container/dependency digests, CUDA/driver/OS and GPU details, prompt/chat templates, decoding/seed settings, dataset IDs and hashes, redaction record, raw inputs/outputs, evidence spans/citations, logs, latency/memory/concurrency measurements, cost inputs and reviewer signatures. Apply the approved privacy and retention policy to replay data.
6. **Reproducibility check:** a clean offline replay must load the identical manifest and reproduce the recorded outputs/metrics within a pre-registered tolerance. No silent artifact substitution or result mixing across revisions.

## 4. Cheapest first kill test — currently blocked before execution

**Question:** can one exact, approved Rust-served artifact stack, in an available Australian GPU region, meet required quality and SLOs **and** remain below an approved cost ceiling simultaneously?

**The test cannot run yet.** The user/finance must first supply (a) an approved cost ceiling and (b) a minimum/expected/peak workload envelope. Before iterative testing, the Tax Rule Owner/product owner must pre-register quality, numeric/sign and citation criteria; the Operations owner must pre-register availability, concurrency, latency/SLO, workload-completion-window, retention-execution and recovery (backup/restore and RPO/RTO) acceptance criteria; Compliance/privacy/legal owns retention/deletion policy. No thresholds are invented here.

Run the cheapest eliminations in order:

1. Reject candidates with unresolved immutable provenance, unsafe/remote-code requirements, unacceptable licence or unsupported task path before requesting GPU time.
2. Obtain written Australian-region capacity and price quotes for the exact target configuration. Kill the path on paper if region, GPU quota/redundancy or ceiling cannot hold; do not benchmark first and discover cost failure later.
3. Only after those gates, run iterative kill tests on the designated validation/tuning set, then load-test the exact revision on the quoted GPU. Do not expose a hidden/sealed holdout for candidate selection. Measure total cost from primary allocated/billed instance hours (including idle) and separately billed failover capacity; keep busy/utilisation hours only as an efficiency metric.
4. Return an iterative **PASS** only if Rust serving + Australian deployment + real capacity + signed quality/SLO thresholds + cost ceiling all hold on the same configuration. Any breach is **FAIL**; any `TBD` is **NOT RUN**, never a pass. An iterative pass remains conditional on final frozen-configuration acceptance under section 7.

### Quote record — no prices obtained

| Required quote field | Value |
|---|---|
| Provider, legal entity, offer ID/date/currency/tax treatment | TBD |
| Australian region and confirmed processing, logs, replicas and backup locations | TBD |
| Exact GPU model/count/memory/interconnect, CPU/RAM and driver stack | TBD |
| Primary GPU allocated/billed instance hours (including idle), rate and billing unit, committed/on-demand terms and actual quota/capacity evidence | TBD |
| Separately billed failover GPU type, count, allocated instance hours, rate/billing unit and capacity evidence; busy/utilisation hours for efficiency only | TBD |
| OCR/preprocessing compute and page throughput assumptions | TBD |
| Source, OCR, index, manifest/replay, backup and egress/storage operations charges | TBD |
| Monitoring, support, security and engineering/operations effort | TBD |
| Monthly total and **cost per completed engagement**, with workload denominator | TBD |
| Finance/procurement reviewer, approved ceiling and decision | TBD |

## 5. Signed pass/fail benchmark matrix

Before an iterative run, owners must pre-register the designated validation/tuning dataset/version, exact thresholds and test harness. A sealed acceptance holdout is used only after the artifact, harness and thresholds are frozen; once exposed, it is marked unblinded and cannot be reused as a hidden set. `TBD` means unmeasured or unapproved. `N/A` is allowed only with a written owner rationale.

Operational definitions, without thresholds:

- **Exact numeric/sign accuracy:** exact gold match after the approved normalisation of value, sign, decimal representation and source units; OCR/extraction errors cannot be rounded away.
- **Citation correctness:** reviewed claims requiring support must resolve to the correct approved source and span/page/region that actually supports the claim.
- **Latency/memory/load:** p95 is end-to-end for the defined task; memory is peak host and GPU memory; report sustained concurrency and task throughput (and tokens/s or pages/hour where applicable).
- **Cost:** monthly all-in AI cost and cost per successfully completed AI-assisted engagement on the same run/envelope.

| Run / candidate | Exact artifact + engine revision | Target GPU / Australian region | Validation/tuning dataset ID/hash + sealed acceptance holdout ID/hash | Exact numeric/sign accuracy | Citation correctness | p95 latency | Peak memory | Concurrency | Throughput | Licence review | Cost total / engagement | Signed PASS/FAIL, names/date |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| CE-1 Candle JinaBERT embeddings | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| CR-1 Candle reranking — candidate TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| CG-1 Candle Mistral Instruct generation | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| CO-1 Candle TrOCR printed OCR | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| ME-1 mistral.rs Qwen3 embeddings | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| MR-1 mistral.rs reranking — candidate TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| MG-1 mistral.rs Qwen3-4B generation | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |
| MO-1 mistral.rs OCR — candidate TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | TBD | NOT RUN / TBD |

A signed overall pass additionally requires retrieval recall/isolation evidence, back-test acceptance and all role signatures below. Task-specific quality measures (for example retrieval recall@k, ranking quality, OCR character/field error and unsupported-conclusion rate) and their thresholds are `TBD` in the run plan.

## 6. Resource and cost envelopes

These are required planning envelopes, not sizing estimates. Minimum is the smallest representative non-production benchmark; expected is the proposed pilot; peak includes agreed load and failover conditions.

| Input / cost component | Minimum | Expected | Peak |
|---|---:|---:|---:|
| Completed AI-assisted engagements/month and active users | TBD | TBD | TBD |
| Documents, pages, OCR share, tokens and output length per engagement | TBD | TBD | TBD |
| Concurrent requests/jobs and required completion window/SLO | TBD | TBD | TBD |
| Primary serving GPU type/count and allocated/billed instance hours (including idle); busy/utilisation hours for efficiency only | TBD | TBD | TBD |
| Separately billed failover GPU type/count, allocated instance hours and rates/billing units | TBD | TBD | TBD |
| OCR preprocessing/inference CPU/GPU hours and temporary storage | TBD | TBD | TBD |
| Source documents, images, OCR text and derived-data online growth | TBD | TBD | TBD |
| Manifest/replay artifacts per engagement, retention and growth | TBD | TBD | TBD |
| Embedding rows/dimensions, vector storage, index size/build/rebuild effort | TBD | TBD | TBD |
| Backup capacity/frequency/retention, restore tests, RPO/RTO and restore effort | TBD | TBD | TBD |
| ML/engineering, security, Tax Rule Owner and compliance operations hours | TBD | TBD | TBD |
| Monthly all-in cost and cost per completed engagement | TBD | TBD | TBD |

Finance must calculate, rather than assume away:

- For each separate GPU type/rate bucket `g`: `primary GPU cost_g = primary allocated/billed instance-hours_g (including idle) × primary rate_g`; `failover GPU cost_g = separately billed failover allocated instance-hours_g × failover rate_g`. Hours are aggregated across instances in that type/rate bucket. `Total GPU cost = Σ_g (primary GPU cost_g + failover GPU cost_g)`. Never add idle hours again; busy/utilisation hours are efficiency metrics only, not another billing term.
- `Storage/operations = source + OCR + derived data + embeddings/indexes + manifests/replays + backups + monitoring/support + restore and operating effort`.
- `Cost per completed engagement = total monthly AI-attributable cost / completed AI-assisted engagements`; a zero or unrepresentative denominator is reported as such, not converted into a favourable unit cost.

## 7. Back-testing, holdout and retrieval acceptance

- Build the quality corpus from **anonymised, signed-off prior-year engagements**, with lawful-use and anonymisation review. Preserve the accountant-approved working papers, source evidence, numeric values/signs and explained differences as gold references; the Tax Rule Owner signs corpus version and exclusions.
- Use a designated **validation/tuning set** for iterative candidate selection and kill tests. Reserve a versioned, access-controlled sealed holdout before tuning; do not use it for model selection, prompts, few-shot examples, quantization choice, threshold tuning, repeated debugging or trying another candidate. Once any hidden holdout is exposed to a run or its results, mark it **unblinded** and retain its exposure history; it cannot provide hidden acceptance evidence for another candidate or configuration.
- Final frozen-configuration acceptance uses a sealed holdout untouched by selection. If any hidden holdout has already been exposed, final acceptance requires a **new or explicitly disjoint sealed holdout**. Freeze the artifact, harness and thresholds before that acceptance run and retain every run manifest. Back-tests must reproduce approved working-paper outputs or produce Tax Rule Owner-accepted explanations for every difference. A sealed-holdout acceptance result is separately signed; validation/tuning or unblinded results cannot be substituted.
- Include representative poor scans, rotations, tables, thousand/dollar units, parentheses/negative signs, decimals, comparative columns and evidence locations. Numeric/sign errors, unsupported conclusions and cross-tenant evidence exposure are severity-weighted blockers; AI never authors or approves a tax treatment autonomously.
- For pgvector, partition by engagement or another reviewed boundary, retain mandatory engagement/entity filters and PostgreSQL RLS as defence in depth, configure reviewed iterative scans, and measure filtered approximate recall against exact search at minimum/expected/peak data volumes. Test index build/rebuild, backup/restore and tenant-isolation behaviour; a shared approximate index is not isolation evidence.

## 8. Explicit outcomes

1. **Proceed with the exact artifact:** only the passed immutable model + tokenizer + engine + GPU + serving configuration may advance, with every required signature. A different revision is a new run, not an approved substitute.
2. **Test another artifact:** record the failed gate, select another exact source-backed candidate and repeat provenance, licence, validation/tuning quality, load and cost gates. Evaluate Candle before mistral.rs unless the owner records a reason to change order; never combine scores from different revisions. Do not use or reuse a hidden/sealed holdout across candidates. Any exposed holdout is unblinded; final frozen-configuration acceptance then requires a new or explicitly disjoint sealed holdout.
3. **Reduced extraction/classification-only release:** if generation is unsafe, inaccurate or uneconomic, limit scope to evidence-linked extraction/classification with human verification and **no generated tax treatment**. Do not auto-post extracted amounts or classifications; this outcome still requires its own quality, security and cost pass.
4. **Ask the user before any non-Rust inference fallback:** Rust orchestration with a non-Rust inference engine inside the confidential boundary requires an explicit user amendment of the Rust-inference requirement. It is never a silent fallback.

**External model APIs remain prohibited without separate explicit approval**, including for embeddings, reranking, OCR and generation. Any AI failure, unavailable GPU, unacceptable quote or withheld sign-off leaves the deterministic/manual accounting path unchanged and never blocks Release 1.

## 9. Roles and sign-off

Named people, decisions, dates and linked run evidence are all `TBD`; role names alone are not sign-off.

| Role | Required ownership / signature |
|---|---|
| Tax Rule Owner | Gold corpus and prior-year sign-off, sealed-holdout acceptance and exposure history, numeric/sign and citation criteria, supported scope, explained differences and any reduced-release tax boundary. |
| ML/engineering | Exact artifact/engine manifest, offline replay harness, dataset separation, quality/load/cost measurements, pgvector tests, retained evidence and rollback. Engineering cannot promote an unsigned result. |
| Operations owner | Availability, concurrency, latency/SLO, workload completion windows, capacity/monitoring/runbooks, retention execution, backup/restore recovery and RPO/RTO acceptance criteria, tests and operational evidence. |
| Security | Artifact/dependency vulnerability review, no-remote-code/no-egress enforcement, confidential-data controls, RLS/tenant isolation, audit/replay evidence and recovery security controls. |
| Finance/procurement | Workload/cost-ceiling approval with the user, written quotes and capacity terms, primary allocated/billed hours including idle, separately billed failover capacity, storage/operations inclusion, monthly total and cost-per-engagement validation. |
| Compliance/privacy/legal | Licence/usage terms, privacy and Australian data-residency review, anonymisation/lawful use, retention/deletion policy and professional-independence implications. |
| User / product owner | Product scope and workload-envelope approval with Operations; explicit separate decision for any non-Rust fallback or external model API. |

## 10. Official sources and project records

Capability references only; none supplies the missing benchmark, deployment or cost evidence:

- Candle: [repository/README](https://github.com/huggingface/candle), [JinaBERT example](https://github.com/huggingface/candle/tree/main/candle-examples/examples/jina-bert), [Mistral example](https://github.com/huggingface/candle/tree/main/candle-examples/examples/mistral), [TrOCR example](https://github.com/huggingface/candle/tree/main/candle-examples/examples/trocr).
- mistral.rs: [repository/README](https://github.com/EricLBuehler/mistral.rs), [generated supported-model registry](https://docs.mistralrs.dev/reference/supported-models/).
- pgvector: [repository/README](https://github.com/pgvector/pgvector), especially Filtering, Multitenancy, Iterative Index Scans and Monitoring.
- ATO links recorded in `docs/research.md`: [Company tax return 2026 instructions](https://www.ato.gov.au/forms-and-instructions/company-tax-return-2026-instructions), [completion instructions](https://www.ato.gov.au/forms-and-instructions/company-tax-return-2026-instructions/instructions-to-complete-the-company-tax-return-2026), [company tax rate changes](https://www.ato.gov.au/tax-rates-and-codes/company-tax-rate-changes), [2025–26 rates](https://www.ato.gov.au/tax-rates-and-codes/company-tax-rates/tax-rates-2025-26), [LCR 2019/5](https://www.ato.gov.au/law/view/document?docid=COG/LCR20195/NAT/ATO/00001), [record keeping](https://www.ato.gov.au/businesses-and-organisations/preparing-lodging-and-paying/record-keeping-for-business), and [records kept longer than five years](https://www.ato.gov.au/businesses-and-organisations/preparing-lodging-and-paying/record-keeping-for-business/overview-of-record-keeping-rules-for-business/records-to-keep-longer-than-five-years). Tax Rule Owner review of complete current authorities remains required.
- Project contracts: `docs/research.md` and `docs/release-1.md` (especially sections 10–12).

**Immediate non-blocking next action:** user/finance supplies the ceiling and workload envelope while the named owners complete exact artifact/provenance selection. No candidate proceeds on this document alone.
