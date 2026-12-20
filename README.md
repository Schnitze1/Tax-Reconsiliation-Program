# TaxCut

**An Australian company tax reconciliation workpaper, built in Rust.**

TaxCut explores a traceable path from a company trial balance to taxable income before brought-forward losses. The workspace combines a deterministic reconciliation engine, an Axum/PostgreSQL local-development vertical slice, and a polished Dioxus browser walkthrough for demonstrating the intended preparer and reviewer experience.

The repository is **working demonstration software, not a production tax product**. In particular, the guided browser demo and the connected local vertical slice have different persistence, authentication, and calculation boundaries; the sections below distinguish them rather than treating every screen as a production implementation.

> **DEMONSTRATION ONLY — SYNTHETIC DATA AND UNSIGNED DRAFT RULES**
>
> - Use synthetic information only. Do not enter real client, employee, credential, or tax information into the guided demo.
> - The browser guided demo is a **client-side walkthrough**. Its sign-in, MFA, recovery-code, assistant, approval, snapshot, and audit presentations are not production security or production services.
> - The Tax Rule Owner is **UNASSIGNED**. The `au-bre-2024-25-draft` and `au-bre-2025-26-draft` evaluators have no production tax-rule approval or tax/legal sign-off.
> - Outputs are not final tax payable, are not ATO lodgements, and do not apply brought-forward losses or offsets.
> - No production AI treatment generation, OCR pipeline, production authentication/persistence, production deployment, or validated tax/legal correctness is claimed.

## Contents

- [What is in the repository](#what-is-in-the-repository)
- [Current guided browser demo](#current-guided-browser-demo)
- [Run and stop the guided demo](#run-and-stop-the-guided-demo)
- [Reconciliation scope and domain model](#reconciliation-scope-and-domain-model)
- [Architecture](#architecture)
- [Connected local-development vertical slice](#connected-local-development-vertical-slice)
- [Fixtures and worked calculations](#fixtures-and-worked-calculations)
- [Tests and verification](#tests-and-verification)
- [AI and retrieval status](#ai-and-retrieval-status)
- [Limitations and release gates](#limitations-and-release-gates)
- [Documentation map](#documentation-map)
- [License](#license)

## What is in the repository

TaxCut is aimed at the working-paper needs of preparers, client management, and reviewers dealing with a **standalone Australian private company** in a standard **2024–25 or 2025–26 income year**, using AUD.

| Evaluation path | What it demonstrates | Important boundary |
| --- | --- | --- |
| **Guided browser demo** | Authentication walkthrough, engagement scope, overview, trial-balance import/mapping, evidence adjustments, assistant, taxable bridge, BRE/rate comparison, snapshots, review, CSV export, and audit presentation | Client-side demo state and presentation logic. No real accounts, MFA, AI answers, durable approvals, or immutable audit log. |
| **Connected local vertical slice** | Real domain APIs with Axum and Dioxus, exact-decimal domain calculations, CSV import, dispositions, adjustments, BRE assessment, reconciliation, working-paper export, and local OIDC/PostgreSQL/RLS integration | A local development environment only. Its OIDC and persistence implementation is not a production-hardened or production-approved deployment. |
| **Domain and retrieval crates** | Deterministic money/rule behavior, synthetic golden cases, RLS tests, and an optional authenticated evidence-retrieval path using local Mistral.rs embeddings and exact pgvector search | No autonomous tax-treatment writer, OCR pipeline, production model approval, or completed quality/cost evaluation. |

The central product idea is traceability: imported source values remain distinguishable from canonical mappings and tax dispositions; manual adjustments carry evidence and review provenance; the taxable-income bridge and corporate-rate comparison are tied to a reviewed snapshot rather than presented as unexplained totals.

## Current guided browser demo

The launcher builds the web application with `TAX_DEMO_MODE=true`, which selects `DemoExperience` in `crates/tax-web/src/demo/mod.rs`. The visible TaxCut walkthrough then runs from browser-local signals and sample data. The launcher also starts the local Axum API for the demo environment, but the guided screens must not be interpreted as a production authenticated or persistent application.

### Feature tour

| Area | Current walkthrough behavior |
| --- | --- |
| **Authentication walkthrough** | Sign in with any syntactically valid email and a non-empty placeholder password, then enter **`123456`**. Separate screens demonstrate account creation, password rules, two-step setup, a presented QR/setup key, recovery codes, organisation sign-in, password reset, and sign-out. These interactions are simulated in the browser; no account is created, no reset email is sent, and the QR/recovery material is demonstration content. |
| **Scope** | Edit the entity, standalone-company type, 2024–25/2025–26 year, standard dates, AUD currency, source units, and GST basis. Local scope checks reject unsupported selections before continuing. Save, undo, and confirmation are walkthrough state changes, not durable engagement administration. |
| **Overview** | Presents engagement metrics, an issues-by-step chart, a profit-to-taxable-income waterfall, engagement/task lists, recent activity, a new-engagement dialog, and configurable panels. Metrics and activity are sample presentation data. |
| **Trial balance** | Select or paste a CSV, use the supplied sample, add accounts, search/filter, change visible columns and density, inspect source details, map accounts to canonical labels, or exclude them with a reason. Account **6900** initially needs mapping and blocks Continue until resolved. This is a small presentation parser/editor, not the full validating domain importer. |
| **Evidence adjustments** | Starts with accounting depreciation (`40,000` add-back, Timing), tax depreciation (`10,000` deduction, Timing), and fines and penalties (`5,000` add-back, Permanent). Add or edit adjustments, attach a local evidence filename, move between proposed/management/reviewed/approved views, and mark the fines item reviewed after attaching evidence. Attachment and review state are browser-local. |
| **Assistant** | A context-aware panel explains pages, identifies review blockers, suggests evidence, and demonstrates an evidence discrepancy: a synthetic infringement notice totals **$12,551** while the workpaper line is **$5,000**. Responses are deterministic, rule-based demo responses in `assistant.rs`; this panel is not connected to an LLM, OCR, or the repository's RAG service. |
| **Taxable income, BRE, and rates** | Displays the bridge, difference breakdown, changed values, a sample eligible BRE result, 25%/30% comparisons, and a v2/v3 snapshot comparison. Recalculate uses the current browser-local adjustment amounts. BRE inputs and eligibility on this screen are sample presentation values, not a fresh legal assessment. |
| **Snapshots, review, and export** | Review checks cover unresolved accounts, adjustment acceptance, and acknowledgement of draft rule ownership. Add notes, run the presented prior-year check, approve the walkthrough's read-only **v4** snapshot presentation, choose CSV metadata sections, enter **`123456`** for the simulated step-up check, and download `taxcut-working-paper.csv` generated in the browser. |
| **Audit trail** | Search and filter five fixed example events by user, source, and date presentation, then download `taxcut-audit-log.csv`. It is not an append-only backend event store or a tamper-evident audit facility. |
| **Workpaper shell** | Includes responsive navigation, engagement/profile/help menus, a command palette, print action, skip link, labelled dialogs, and keyboard shortcuts such as **Ctrl+K** and **Ctrl+E**. |

### A short happy-path walkthrough

1. Start the demo and sign in with `demo@example.com`, any non-empty placeholder password, and code `123456`.
2. Review **Scope**, then confirm the supported standalone private-company settings.
3. Open **Trial balance**, select account **6900**, and either map it or exclude it with a documented reason.
4. Open **Adjustments**, attach synthetic evidence to **Fines and penalties**, inspect the deliberate document/workpaper amount discrepancy, and mark the item reviewed.
5. Inspect **Taxable income**, its bridge, sample BRE outcome, rate comparison, and snapshot comparison.
6. In **Review and export**, acknowledge the draft rule ownership for the walkthrough, confirm the review declaration, approve the reconciliation if the required checks are green, and export with code `123456`.
7. Inspect **Audit trail** to understand the intended provenance presentation, remembering that its entries are fixed sample events.

### Initial sample outputs

With the initial browser-local values, the walkthrough presents:

| Measure | Demonstration result (AUD unless noted) |
| --- | ---: |
| Accounting profit | 485,000.00 |
| Add-backs / deductions | 45,000.00 / 10,000.00 |
| **Taxable income before losses** | **520,000.00** |
| Permanent / timing differences | 5,000.00 / 30,000.00 |
| Capital and non-assessable presentation | 0.00 |
| Net difference | 35,000.00 |
| Sample BRE outcome | Eligible |
| 25% / 30% prima facie comparisons | **130,000.00 / 156,000.00** |

These are illustrative workpaper calculations, not final tax payable or a lodgement conclusion. Editing browser-local adjustment amounts can change the totals.

## Run and stop the guided demo

### Prerequisites

- Windows PowerShell, Rust **1.98 or newer**, and Cargo. The recorded verification environment used Rust/Cargo **1.98.1**.
- The `wasm32-unknown-unknown` target:

  ```powershell
  rustup target add wasm32-unknown-unknown
  ```

- Dioxus CLI **0.7.3**. The repository already carries the expected executable at `.\.tools\dioxus-cli\bin\dx.exe`; no global `dx` installation is required.
- Ports **8082** and **5174** available on loopback.

Docker, PostgreSQL, and Keycloak are **not required** for this guided walkthrough.

### Start

Run from the repository root:

```powershell
.\Start-TechDemo.ps1
```

To start without opening a browser automatically:

```powershell
.\Start-TechDemo.ps1 -NoBrowser
```

The script:

1. checks that ports 8082 and 5174 are free;
2. runs `cargo build -p tax-api`;
3. sets `AUTH_MODE=local-development`, `TAX_API_PORT=8082`, `TAX_DEMO_MODE=true`, and the demo API base URL;
4. starts `target\debug\tax-api.exe` on `127.0.0.1:8082`;
5. serves the Dioxus web application on `127.0.0.1:5174`; and
6. waits for both HTTP checks before opening **http://127.0.0.1:5174**.

Optional API health check:

```powershell
Invoke-RestMethod http://127.0.0.1:8082/api/health
```

### Stop

From the repository root:

```powershell
.\Stop-TechDemo.ps1
```

The stop script reads `target\vera-demo-api.pid` and `target\vera-demo-web.pid`, verifies that each PID still belongs to the expected executable, and stops only those recorded demo processes. Browser-local walkthrough state is not durable; restart or reload the walkthrough to begin again with fresh demo state.

Launcher logs are written under `target\vera-demo-api.*.log` and `target\vera-demo-web.*.log`. If either port is already occupied, stop the existing demo with the script or stop the other application using that port before retrying.

## Reconciliation scope and domain model

The following describes the deterministic `tax-domain`/connected API implementation. It must not be read as a claim that every polished guided-demo screen invokes the same engine: the guided demo intentionally contains simpler client-side presentation calculations and sample values.

### Supported boundary

- Standalone Australian private companies; AUD; standard 1 July–30 June periods for **2024–25** and **2025–26** only.
- CSV trial-balance import with exact decimal values, source-unit/sign preservation, optional comparatives, explicit GST basis, and duplicate/mixed-unit validation.
- Every source account must be **included**, **explicitly excluded with a reason**, or **unresolved**. Unresolved accounts block approval.
- Nine assisted adjustment kinds:
  1. accounting depreciation;
  2. tax depreciation;
  3. fines and penalties;
  4. entertainment;
  5. leave provisions;
  6. prepayments;
  7. accounting disposal gain/loss;
  8. taxable disposal gain/loss; and
  9. reviewed other adjustment.
- Nonnegative adjustment amounts with direction supplying the signed effect; manual evidence-linked values are identified as manual, not system-calculated.
- Management acceptance, reviewer provenance, dependency-based staleness, and line-level review queries. A local checkbox alone is not evidence of identity, independence, or legal compliance.
- Reconciliation to **taxable income before brought-forward losses**, including permanent, timing, capital, and non-assessable subtotals.

Unsupported input is blocked or reported explicitly; it is not silently converted to zero, `N/A`, ineligible, or approved.

### BRE and corporate-rate comparison

The applicable draft evaluator is selected from the exact engagement period:

- `au-bre-2024-25-draft` for 1 July 2024–30 June 2025;
- `au-bre-2025-26-draft` for 1 July 2025–30 June 2026.

The domain implementation returns `eligible`, `ineligible`, `insufficient_evidence`, or `unsupported` as appropriate. It names missing evidence fields and does not invent a numeric comparison when the result is not decisive.

The BRE logic uses exact integer cross-products for the threshold decisions rather than a rounded display ratio:

- aggregated turnover must be **less than 50,000,000 AUD**; and
- BRE passive income must be **at most 80%** of assessable income, with the required entity/aggregation/classification confirmations.

A decisive eligible result selects the 25% comparison; an ineligible result selects 30%. The calculation is:

```text
accounting profit + add-backs − deductions
    = taxable income before brought-forward losses

taxable income before losses × applicable comparison rate
    = prima facie comparison
```

The comparison uses the same reviewed reconciliation snapshot. It does **not** apply brought-forward losses, capital-loss ordering, offsets, franking/imputation, or other payable/refund steps.

## Architecture

### Technology

- **Language:** Rust 2024 edition, minimum Rust 1.98
- **HTTP:** Axum 0.8 and Tokio
- **Browser:** Dioxus 0.7.3, WebAssembly
- **Persistence:** PostgreSQL 17 with SQLx and row-level security; pgvector for retrieval
- **Local identity:** Keycloak with OIDC authorization code flow + PKCE, opaque sessions, CSRF controls, and MFA assurance checks in the connected local slice
- **Arithmetic:** `rust_decimal` plus exact `BigInt` comparisons where rounded decimal display is insufficient
- **Optional retrieval:** local Mistral.rs embedding provider, exact pgvector cosine search, and source-linked citations

### Crate and directory map

| Path | Responsibility |
| --- | --- |
| `crates/tax-domain` | Scope guard, exact money/source signs, CSV trial balance, dispositions, adjustment groups, reconciliation, BRE evaluators, and prima facie comparison. |
| `crates/tax-contracts` | Shared API DTOs. Decimal values cross the connected API as strings rather than JSON floating-point numbers. |
| `crates/tax-persistence` | Additive PostgreSQL migrations, session-scoped RLS, isolated RLS test support, migration/local-demo CLIs, and the financial engagement repository. |
| `crates/tax-auth` | OIDC validation, assurance policy, opaque session handling, and associated integration tests for the connected local mode. |
| `crates/tax-api` | Axum routes for local-development and OIDC modes, financial workflows, working-paper CSV generation, and authenticated RAG endpoints. Defaults to `127.0.0.1:8080`; the guided launcher uses 8082. |
| `crates/tax-web` | Dioxus browser application, connected workpaper components, asynchronous workspace recovery, and the separate client-side `src/demo` guided experience. |
| `crates/tax-rag` | Plain-text/Markdown chunking, provider abstraction, local Mistral.rs embeddings, source/citation persistence, and exact pgvector retrieval. |
| `fixtures` | Explicitly synthetic source CSVs and the golden reconciliation/BRE fixture. |
| `rules/2025-26` | Draft rule sources, semantics, and the ownership gate. Applicable-year behavior and both draft versions are covered in code/tests and documented in `docs/verification.md`. |
| `db`, `infra`, `compose.yml` | Loopback-only PostgreSQL/Keycloak development infrastructure. |
| `docs` | Scope contract, design/research, implementation status, authentication/RAG notes, and executed verification evidence. |

### Two distinct browser paths

```text
Guided demo (TAX_DEMO_MODE=true)
PowerShell launcher → Dioxus DemoExperience → browser-local demo state
                                              → browser-generated CSV downloads

Connected local slice (without that compile-time setting)
Dioxus workpaper → Axum API → tax-domain calculations
                          → tax-persistence → PostgreSQL/RLS
                          → optional tax-rag → exact pgvector retrieval
OIDC login/step-up → Keycloak → opaque session + CSRF → protected Axum routes
```

The API fails closed at startup unless `AUTH_MODE` is explicitly `local-development` or `oidc`. The former is an unauthenticated local-only exception; the latter requires the documented database and identity configuration.

## Connected local-development vertical slice

This is optional and separate from the quick guided walkthrough. It requires Docker and the local PostgreSQL/Keycloak services. It remains **local demonstration infrastructure**, not production deployment guidance.

The abbreviated commands below follow `docs/authentication.md`; read that document for migration, seed, assurance, and remaining-work details before using this mode.

### 1. Start infrastructure and prepare the local demo

```powershell
Copy-Item .env.example .env
docker compose --env-file .env up -d --wait

$env:TAX_MIGRATION_DATABASE_URL = 'postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation'
cargo run -p tax-persistence --bin migrate
cargo run -p tax-persistence --bin local_demo
```

The migration CLI is additive and does not intentionally drop/reset the main database or Docker volume. Fresh PostgreSQL volumes run the mounted bootstrap scripts once; existing volumes are not reinitialised.

### 2. Start the connected API

In a PowerShell terminal at the repository root:

```powershell
$env:AUTH_MODE = 'oidc'
$env:TAX_AUTH_DATABASE_URL = 'postgres://tax_auth_local_login:tax_auth_local_only_password@127.0.0.1:55432/tax_reconciliation'
$env:TAX_ENGAGEMENT_DATABASE_URL = 'postgres://tax_app_local_login:tax_app_local_only_password@127.0.0.1:55432/tax_reconciliation'
$env:TAX_ENGAGEMENT_ID = '00000000-0000-4000-8000-000000000201'
$env:TAX_OIDC_ISSUER_URL = 'http://127.0.0.1:8081/realms/tax-reconciliation'
$env:TAX_OIDC_CLIENT_ID = 'tax-reconciliation-web'
$env:TAX_OIDC_REDIRECT_URL = 'http://127.0.0.1:8080/auth/callback'
$env:TAX_APP_URL = 'http://127.0.0.1:5173/'
$env:TAX_OIDC_FLOW_SECONDS = '600'
$env:TAX_SESSION_ABSOLUTE_SECONDS = '3600'
$env:TAX_SESSION_IDLE_SECONDS = '900'
$env:TAX_SESSION_COOKIE_INSECURE_LOOPBACK = 'true'
cargo run -p tax-api
```

The API listens on `http://127.0.0.1:8080`. The credentials above are explicitly local-only development values; they are not production secrets or a secret-management design.

### 3. Start the connected browser

In a second PowerShell terminal:

```powershell
& '.\.tools\dioxus-cli\bin\dx.exe' serve --package tax-web --platform web --addr 127.0.0.1 --port 5173 --open false
```

Open **http://127.0.0.1:5173**. The connected browser requires OIDC mode; `AUTH_MODE=local-development` remains the explicit unauthenticated, in-memory API/demo path used by the guided launcher and legacy tests.

### 4. Stop

Press **Ctrl+C** in the API and web terminals, then stop the infrastructure without deleting its data:

```powershell
docker compose --env-file .env stop
```

## Fixtures and worked calculations

### Fixture inventory

| Fixture | Purpose and limitation |
| --- | --- |
| `fixtures/trial-balance-2025-26.csv` | Four-row synthetic source trial balance with comparatives: income 1,250,000, expenses 765,000, accounting profit 485,000 AUD. |
| `fixtures/golden/private-company-2025-26.json` | Synthetic expected bridge, provenance, review state, and five BRE/rate variants. Its metadata explicitly records `prior_engagement_back_test: false`, `approved_for_production: false`, and `tax_rule_owner: UNASSIGNED`. |
| `fixtures/vera-valenta-fy2025-presentation.csv` | Source-only 48-account FY2025 presentation subset for the separate API-driven Vera sample path. Comparatives are intentionally blank and uncertain disposal, leave, and prepayment treatments are excluded. It is not a prior-engagement back-test or the current client-side guided UI. |

### Synthetic golden workflow

The integration test parses the JSON fixture, imports the actual CSV through `TrialBalance::from_csv`, constructs real domain adjustment groups, approves the reconciliation, and evaluates the BRE/prima facie variants. It does not merely compare hardcoded JSON totals.

The accepted example adjustments are:

- accounting depreciation add-back **40,000** — Timing;
- tax depreciation deduction **10,000** — Timing;
- fines and penalties add-back **5,000** — Permanent.

That produces:

| Measure | Golden result (AUD unless noted) |
| --- | ---: |
| Accounting profit | 485,000 |
| Add-backs / deductions | 45,000 / 10,000 |
| **Taxable income before losses** | **520,000** |
| Permanent / timing / capital / non-assessable | 5,000 / 30,000 / 0 / 0 |
| Net difference effect | 35,000 |
| Eligible 25% prima facie | **130,000** |
| Ineligible 30% prima facie | **156,000** |

BRE cases also verify:

- all six required inputs absent → `insufficient_evidence`, all fields named, no numeric comparison;
- turnover `49,999,999.99` and exactly 80% passive income → eligible;
- turnover exactly `50,000,000` → ineligible;
- passive `4.0000000000000000000000000001` against assessable `5` → ineligible even though the display ratio rounds to `0.8`.

Every numeric comparison asserts that it is not final tax payable and that losses and offsets were not applied.

## Tests and verification

Run commands from the repository root:

```powershell
# Full Rust workspace
cargo test --workspace

# Synthetic golden integration test
cargo test -p tax-domain --test golden_private_company

# Focused connected API and web suites
cargo test -p tax-api --test engagement_api
cargo test -p tax-api --test financial_api
cargo test -p tax-api --test auth_api
cargo test -p tax-web

# Formatting, lint, browser target, and bundle
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p tax-web --target wasm32-unknown-unknown
& '.\.tools\dioxus-cli\bin\dx.exe' build --package tax-web --platform web
```

The debug Dioxus bundle is written under `target/dx/tax-web/debug/web/public`.

For the isolated RLS suite, first start the local PostgreSQL service and configure the loopback-only test administrator URL as shown in `.env.example`:

```powershell
cargo test -p tax-persistence --test rls -- --nocapture
```

The harness rejects non-loopback/other-port configuration and creates and drops only uniquely named test databases and roles; it does not reset the main database.

### Recorded evidence, not a fresh release certification

`docs/verification.md` records that on **2026-12-15** the following passed in the documented environment:

- `cargo fmt --all -- --check`;
- `cargo clippy --workspace --all-targets -- -D warnings`;
- workspace tests: **263 passed, 0 failed, 1 ignored** (264 discovered);
- the ignored test was `live_mistralrs_embedding_smoke`, which requires an explicitly started local embedding server.

The same document records targeted API, browser, responsive-layout, accessibility, migration, OIDC, and guided-demo checks. These are historical local-development results, not a claim that tests were rerun for this README, a complete WCAG audit, a security review, or production approval.

## AI and retrieval status

The optional retrieval implementation is intentionally narrower than an AI tax adviser:

```text
plain text/Markdown
  → bounded validation
  → financial-section chunks
  → embeddings
  → exact pgvector search
  → source-linked citations or insufficient_evidence
```

`docs/rag.md` documents authenticated endpoints, exact source quotations, page/section metadata, and the candidate local `Qwen/Qwen3-Embedding-0.6B` configuration through Mistral.rs. That model/configuration is not production-approved, and the default cosine threshold still requires labelled engagement evaluation and a sealed holdout.

There is no enabled reranker, answer generator, autonomous adjustment writer, OCR/PDF extraction pipeline, or production AI evaluation. The client-side guided **Assistant** does not call this retrieval path or any external model API.

## Limitations and release gates

### Functional limits

The current deterministic slice does not provide:

- public-company, global, consolidated, or tax-consolidated-group calculations;
- non-AUD calculations, substituted/non-standard periods, or years outside 2024–25 and 2025–26;
- exhaustive source-account mappings or a complete Australian company tax reconciliation;
- brought-forward loss utilisation, capital-loss ordering, offsets, franking/imputation, or final tax payable;
- full AASB 112 deferred-tax measurement;
- transfer pricing, thin capitalisation, foreign-income attribution, foreign-currency translation, or other cross-border calculations;
- ATO lodgement, accounting-ledger replacement, or autonomous tax/audit approval.

Division 7A, trading stock, and Division 43 capital works are documented as high-priority candidates for promotion beyond `other_adjustment`; a reviewed generic field is not represented as adequate long-term coverage.

### Demonstration, identity, and data limits

- Guided-demo account details, mappings, attachments, approvals, and audit events are sample/browser-local state, not durable production records.
- The separate local OIDC/PostgreSQL path does not establish production security, production identity migration, tenant-isolation approval, secret management, backup/retention compliance, or a production-hardened deployment.
- Windows Hello/passkey material in `docs/authentication.md` is an approved design with explicit acceptance gates, not evidence of a completed real Windows Hello ceremony or production enablement.
- The golden and presentation fixtures are synthetic. They are not actual or anonymised prior-engagement back-tests.
- No qualified Tax Rule Owner has signed the complete official authorities, mappings, formulas, golden cases, or late/retrospective rule changes.

### Before any real pilot or production claim

The repository's own release contract requires, among other things:

1. a named qualified Australian Tax Rule Owner and approval of applicable rule packs and mappings;
2. anonymised prior-year engagements already signed off by qualified accountants, with differences reproduced or explained and a hidden holdout reserved before tuning;
3. security review of RLS, engagement grants, identity, audit events, and tenant isolation;
4. representative-volume and keyboard/accessibility validation;
5. explicit resolution of unsupported facts rather than inference from labels or silent zero values; and
6. separate evaluation and approval for any AI/OCR capability.

## Documentation map

| Document | Use |
| --- | --- |
| `docs/release-1.md` | Governing Release-1 scope contract, exclusions, workflow, independence, and acceptance gates. |
| `docs/implementation-status.md` | Task-by-task implementation state and historical review results. |
| `docs/verification.md` | Executed test evidence, exact calculations, browser checks, and unvalidated areas. |
| `docs/authentication.md` | Local OIDC/PostgreSQL setup, session/MFA behavior, and remaining identity work. |
| `docs/rag.md` | Evidence-retrieval implementation, local model smoke test, citations, and remaining gates. |
| `docs/design.md` and `docs/research.md` | Broader product/design context; where broader plans conflict with the implemented slice, the current code and Release-1 contract govern. |
| `crates/tax-web/src/demo` | Source of truth for the current client-side guided walkthrough described above. |

## License

Copyright in this project's original material is made available under the **Creative Commons Attribution-NonCommercial-NoDerivatives 4.0 International Public License (CC BY-NC-ND 4.0)**.

You may reproduce and share the unmodified material for noncommercial purposes with appropriate attribution and license notice. You may produce adaptations privately for noncommercial purposes, but **you may not share adapted material**. The complete legal text, including the disclaimer of warranties and limitation of liability, is in [`LICENSE`](LICENSE). License information: <https://creativecommons.org/licenses/by-nc-nd/4.0/>.

Third-party dependencies, fonts, images, and other separately supplied materials remain subject to their own licenses and terms.
