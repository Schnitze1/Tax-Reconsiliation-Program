# Release 1 verification evidence

- **Verification dates:** 2026-12-08 (Task 9 baseline); 2026-12-12 (Alpha recovery and applicable-year rule packs); 2026-12-15 (guided tech demo)
- **Environment:** Windows, `rustc 1.98.1`, `cargo 1.98.1`, Dioxus CLI `0.7.3` at `.tools/dioxus-cli/bin/dx.exe`
- **Draft rule versions:** `au-bre-2024-25-draft`, `au-bre-2025-26-draft`
- **Tax Rule Owner:** **UNASSIGNED — production promotion blocked**

This file distinguishes executed local-demo checks from tax, legal, security, and production release gates. Passing these checks is not production approval.

## Test accounting: approved baseline and Task 9 addition

The approved Tasks 1–8 baseline was run before the golden files were added:

```powershell
cargo test --workspace
```

It passed **155 tests: 112 domain unit tests, 23 API integration tests, and 20 web tests**. Contract-library and documentation test targets contain zero tests.

Task 9 adds one domain integration test containing the complete synthetic workflow and five BRE variants. The final workspace run therefore passed **156 tests: 113 domain tests (112 unit + 1 golden integration), 23 API tests, and 20 web tests**, with zero failures. The earlier 155 figure is baseline evidence, not a claim about the final count.

## Golden test TDD record

### RED — test before fixture loader implementation

The integration test was created first, referring to the not-yet-created fixture and loader functions:

```powershell
cargo test -p tax-domain --test golden_private_company
```

Expected RED occurred: compilation failed because `fixtures/golden/private-company-2025-26.json` did not exist and `load_fixture`, `build_approved_reconciliation`, `assert_expected_bridge`, and `assert_bre_variant` were not implemented (five compile errors). No production domain code was changed for Task 9.

### GREEN — JSON fixture and real-domain loader

The fixture, `serde`/`serde_json` development dependencies, and loader/assertions were then implemented:

```powershell
cargo test -p tax-domain --test golden_private_company
```

Result: **1 passed, 0 failed**. The test imports the existing four-row CSV with `TrialBalance::from_csv`, resolves dispositions, creates real `AdjustmentComponent`/`AdjustmentGroup` values, calls `Reconciliation::draft`/`approve`, evaluates `Bre2025_26`, and constructs `PrimaFacieComparison` values. It checks calculated outputs, provenance, review state, exact BRE outcomes, and warning flags rather than only reasserting fixture constants.

The JSON metadata explicitly records `synthetic: true`, `prior_engagement_back_test: false`, `approved_for_production: false`, and `tax_rule_owner: UNASSIGNED`.

## 2026-12-12 Alpha recovery — authenticated provenance

The authenticated PostgreSQL financial API tests were strengthened before the production metadata implementation. They require OIDC/PostgreSQL metadata across the workspace, nested and direct engagement responses, import, dispositions, adjustment-group creation, BRE, reconciliation, repository restart reconstruction, and CSV provenance. Legacy local-development assertions were retained.

### RED — authenticated metadata still used local-demo labels

```powershell
cargo test -p tax-api --test financial_api
```

Result: **3 passed, 1 failed**. `authenticated_postgresql_golden_workflow_survives_repository_restart` failed at `crates/tax-api/tests/financial_api.rs:555` with:

```text
left: String("local-development")
right: "oidc"
```

The new legacy local-development metadata regression passed, as did the authorization/revision and RAG workflow tests.

### GREEN — explicit authenticated PostgreSQL metadata

Authenticated responses and working-paper generation were changed to use the authenticated OIDC/PostgreSQL metadata while legacy response construction continued to use the unchanged local-development demo metadata. The focused checks then passed:

```powershell
cargo test -p tax-api --test financial_api
```

Result: **4 passed, 0 failed**.

```powershell
cargo test -p tax-api --test engagement_api
```

Result: **23 passed, 0 failed**, including the existing unauthenticated/in-memory demo and working-paper assertions.

These are authenticated local-demonstration checks only. They are not production, tax/legal, or security approval. No new browser smoke test was performed and no browser evidence is claimed for this recovery.

## Applicable-year draft rule packs

The company rule-pack registry now selects `au-bre-2024-25-draft` only for the standard 2024-07-01 through 2025-06-30 period and `au-bre-2025-26-draft` only for the standard 2025-07-01 through 2026-06-30 period. Other periods remain unsupported. Both packs use the existing exact BigInt BRE comparisons, the `< 50,000,000` turnover threshold, the `<= 80%` passive-income threshold, and the 25%/30% corporate-rate outcomes. No final tax payable, losses, offsets, or ATO lodgement is calculated.

Persisted engagements reconstruct the applicable draft rule version from their exact period. Working-paper responses and CSV metadata use that version, and the web BRE component derives its displayed rule-pack label from the assessment rule version rather than assuming it matches the engagement period. A specification review initially identified a stale component label; later code-quality review also covered mixed engagement/assessment years. Cross-year in-memory and PostgreSQL-restart tests, working-paper provenance tests, and mixed-year web tests now pass, and both the independent specification reviewer and final code-quality reviewer approved the slice.

These are deterministic draft-rule implementation checks, not Tax Rule Owner approval or signed production rule packs. Complete official-authority review, mappings, golden cases, and production promotion remain blocked while the Tax Rule Owner is unassigned.

## Vera-inspired guided tech demo

`Start-TechDemo.ps1` builds and launches an explicitly local, in-memory presentation case on API port 8082 and web port 5174; `Stop-TechDemo.ps1` stops only the recorded processes. Both scripts were parsed and exercised successfully, including a clean stop that released both ports.

The source-only fixture `fixtures/vera-valenta-fy2025-presentation.csv` contains 48 current-year accounts derived from internally consistent FY2025 figures in `Testing/Vera_Valenta_FY2025.md`. It intentionally leaves comparatives blank and excludes uncertain disposal, leave, and prepayment treatments. The original source files and discrepancies are unchanged. This is a happy-path tech demo, not the complete Vera acceptance fixture or a prior-engagement back-test.

The API test `vera_valenta_tech_demo_seeds_a_complete_application_driven_showcase` first failed with HTTP 404 before the reset route existed. The implemented route drives the real trial-balance, disposition, adjustment, BRE, reconciliation, and export types. The passing test verifies all 48 resolved accounts, four valid adjustment groups, FY2024–25 eligible BRE, no validation blockers, and these application-calculated outputs:

| Measure | Result (AUD unless noted) |
|---|---:|
| Accounting profit | 190,026 |
| Add-backs / deductions | 61,953 / 41,730 |
| Taxable income before losses | 210,249 |
| Permanent / timing / net difference | 15,286 / 4,937 / 20,223 |
| Eligible corporate rate / prima facie | 25% / 52,562.25 |

A real Chromium walkthrough verified the automatic load and reset action, all five guided screens, completed source mappings, evidence-linked adjustments, the FY2024–25 BRE result, exact bridge and comparison, read-only review dependencies, and a successful `demo-working-paper.csv` download. BRE presentation inputs were pre-filled as `951071`, `558617`, `19657`, with all three confirmations set to `yes`. Desktop inspection at 1440×1000 showed the complete guided overview; at 390×844, `innerWidth` and document `scrollWidth` were both 390, with no horizontal page overflow.

The first browser load exposed a local-only credentialed-CORS mismatch. A regression test first failed with no `Access-Control-Allow-Credentials` header; the local API now allows credentials only for the four existing loopback origins on ports 5173 and 5174, and the focused test passes. No OIDC or production CORS behavior was changed.

Independent quality review subsequently identified a reset/assessment race and a simple-form reset risk. The BRE commit now compares the originally read engagement scope under the write lock and rejects a scope-changing reset with HTTP 409 instead of overwriting the new case. The reset route requires exactly `{}` through the JSON extractor, so a cross-site `text/plain` form receives HTTP 422 before mutation. Deterministic stale-commit and non-JSON-reset regressions pass, and the independent reviewer approved both fixes.

## Current quality gates

Fresh commands below were run from the repository root on **2026-12-15** after the applicable-year corrections and guided tech-demo implementation. The Task 9 commands and 155/156-test accounting above remain historical baseline evidence.

| Command or check | Actual fresh result |
|---|---|
| `cargo fmt --all -- --check` | **PASS**; final check produced no diff/output. |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS**; no warnings. |
| `CARGO_TARGET_DIR=target/alpha-tests cargo test --workspace` | **PASS — 263 passed, 0 failed, 1 ignored** (264 discovered). The ignored test was `live_mistralrs_embedding_smoke`, which requires an explicitly started local Mistral.rs embedding server. |
| `cargo test -p tax-domain` (included in the workspace run above) | **PASS — 117 passed, 0 failed**: 116 unit tests and one golden integration test. |
| `cargo test -p tax-api --test engagement_api` (included in the workspace run above) | **PASS — 26 passed, 0 failed**. |
| `cargo test -p tax-api --test financial_api` (included in the workspace run above) | **PASS — 5 passed, 0 failed**. |
| `cargo test -p tax-api --test auth_api` (included in the workspace run above) | **PASS — 15 passed, 0 failed**. |
| `cargo test -p tax-web` (included in the workspace run above) | **PASS — 23 passed, 0 failed**. |
| Workspace `tests/rls.rs` (included in the workspace run above) | **PASS — 17 passed, 0 failed**. |
| Workspace `tax-rag` tests (included in the workspace run above) | **PASS — 12 passed, 0 failed, 1 ignored**: 3 chunking tests and 9 RAG tests passed; `live_mistralrs_embedding_smoke` was ignored. |
| Main additive-migration check through `0014` | **PASS** — **0 PUBLIC function grants** and exactly **12 `tax_app` function signatures**. |

## Passkey assurance TDD evidence

The WebAuthn acceptance test was run before the assurance predicate change:

```powershell
cargo test -p tax-auth assurance::tests::recent_webauthn_satisfies_mfa_without_any_acr_claim
```

Result: **RED — 0 passed, 1 failed, 6 filtered out**. `recent_webauthn_satisfies_mfa_without_any_acr_claim` failed with `verified WebAuthn and recent auth_time satisfy MFA: InsufficientAssurance`, confirming that the existing predicate accepted only `otp`.

The predicate was then changed minimally to accept exactly `otp` or `webauthn` by AMR membership, without changing age, ACR, or session behavior. The initial GREEN verification passed **26/26 tax-auth tests**: 7 assurance unit tests, 11 OIDC integration tests, and 8 session integration tests, with zero failures.

```powershell
cargo test -p tax-auth
cargo fmt --all -- --check
cargo clippy -p tax-auth --all-targets -- -D warnings
```

The initial format check passed with no output after formatting the new assertion, and the tax-auth Clippy check passed with warnings denied.

After the spec-review evidence split, malformed timestamp text is explicitly distinguished from missing typed evidence: malformed text is rejected at the parsing boundary before a `ValidatedOidcIdentity` can be constructed, while missing `auth_time` fails assurance with `InsufficientAssurance`. This test-only change did not alter production behavior. The same commands were rerun successfully: **28/28 tax-auth tests passed** (9 assurance unit tests, 11 OIDC integration tests, and 8 session integration tests), `cargo fmt --all -- --check` produced no output, and `cargo clippy -p tax-auth --all-targets -- -D warnings` passed with no warnings.

## 2026-12-14 WebAuthn realm configuration evidence

The focused realm JSON test first failed **RED** because the existing `webauthn-authenticator` requirement was `DISABLED` rather than `ALTERNATIVE` (**0 passed, 1 failed, 14 filtered out**). After the additive realm configuration changes, the same test passed **GREEN** with the requirement `ALTERNATIVE` (**1 passed, 0 failed, 14 filtered out**).

The full `cargo test -p tax-api --test auth_api` rerun passed **15/15 tests** with zero failures. `cargo fmt --all -- --check` passed with no output, and `cargo clippy -p tax-api --all-targets -- -D warnings` passed with no warnings.

Read-only inspection of the live local realm confirmed:

- `webauthn-authenticator` requirement: `ALTERNATIVE`.
- Attached AMR configuration: `tax-webauthn-amr`, config ID `4832bacf-2cf4-443a-8d71-7a15d2dc958c`.
- WebAuthn policy: RP ID `127.0.0.1`, attestation conveyance `none`, authenticator attachment `platform`, and user verification `required`.
- `alpha.mfa` required actions: `['webauthn-register']`.

An earlier `duplicate_session_cookies_reject_then_allow_legitimate_replacement` run returned HTTP 500 instead of HTTP 303. The failure did not reproduce in either the focused test rerun or the subsequent full-suite rerun, so no persistent root cause is claimed.

This evidence covers realm configuration and automated checks only. No actual passkey registration or authentication ceremony was performed, and no Windows Hello acceptance or sensitive access is claimed.

## Synthetic golden workflow totals

The existing CSV and the Task 9 integration test produced these exact decimal outcomes:

| Measure | Result (AUD unless noted) |
|---|---:|
| Current total income | 1,250,000 |
| Current total expenses | 765,000 |
| Accounting profit | 485,000 |
| Comparative income / expenses / profit | 1,100,000 / 685,000 / 415,000 |
| Accounting depreciation add-back (Timing) | 40,000 |
| Tax depreciation deduction (Timing) | 10,000 |
| Fines add-back (Permanent) | 5,000 |
| Total add-backs / deductions | 45,000 / 10,000 |
| **Taxable income before losses** | **520,000** |
| Permanent / Timing | 5,000 / 30,000 |
| Capital / Non-assessable | 0 / 0 |
| Net difference effect | 35,000 |
| Eligible corporate rate / prima facie | 25% / **130,000** |
| Ineligible corporate rate / prima facie | 30% / **156,000** |

Every comparison asserts `not_final_tax_payable = true`, `losses_applied = false`, and `offsets_applied = false`. The comparison uses the approved reconciliation snapshot; no final payable or refund is inferred.

### BRE missing and exact-threshold behavior

| Variant | Verified outcome |
|---|---|
| Complete turnover `1,000,000`, assessable `1,000,000`, passive `250,000` | `eligible`; display ratio `0.25`; 25%; prima facie `130,000`; no missing fields. |
| All six required inputs absent | `insufficient_evidence`; all six fields named in order (`aggregated_turnover`, `assessable_income`, `bre_passive_income`, `corporate_tax_entity_confirmed`, `aggregation_complete`, `passive_income_classification_complete`); no ratio, corporate rate, or prima facie amount. |
| Turnover `49,999,999.99`, assessable `5`, passive `4` | Exactly 80% is `eligible`; ratio `0.8`; 25%; prima facie `130,000`. |
| Turnover exactly `50,000,000` | Decisive `ineligible`; 30%; prima facie `156,000`; turnover short-circuit leaves display ratio unavailable. |
| Assessable `5`, passive `4.0000000000000000000000000001` | **Ineligible** even though checked display division rounds to `0.8`; 30%; prima facie `156,000`. |

The legal passive-ratio decision uses exact `BigInt` cross-products (`5P·10^As > 4A·10^Ps`), not the rounded `Decimal` ratio used for display. Existing domain tests also cover zero denominator, negative/inconsistent inputs, unsupported period/scope, and decisive failures coexisting with missing evidence.

## API integration evidence

`crates/tax-api/tests/engagement_api.rs` passed all **23 tests** in the final workspace run.

- `complete_workflow_returns_520000_and_an_exact_25_percent_comparison` independently drives the API through import, dispositions, accepted adjustments, BRE, and reconciliation. It verifies `485000`, `45000`, `10000`, `520000`, difference subtotals `5000`/`30000`/`0`/`0`/`35000`, no validation errors, and 25%/`130000` with all three warning flags.
- `stale_disposition_revision_is_a_conflict_and_does_not_mutate_the_new_import` verifies that revision 1 submitted against current revision 2 returns **409** with code `stale_trial_balance_revision`, reports expected/current revisions, and leaves the new import unresolved and unmodified. Submitting revision 2 then succeeds. Older/future adjustment dependency revisions also return atomic **422** `dependency_revision_mismatch` errors.
- `trial_balance_revision_stales_only_groups_with_the_matching_dependency_key` verifies a dependent accepted group becomes stale on reimport while an unrelated dependency remains accepted.
- `missing_and_unsupported_bre_evidence_never_produce_a_numeric_comparison` verifies missing/unsupported outcomes have no numeric comparison.
- Malformed imports, invalid dispositions/groups/provenance, duplicates, and malformed nested JSON preserve the last valid state and return actionable 4xx responses rather than silent partial mutation.

### Numeric CSV versus hostile text

`working_paper_contains_snapshot_provenance_full_bridge_warnings_and_safe_cells` verifies two deliberately different CSV behaviors:

- Trusted calculated negative decimals remain numeric. The tax-depreciation cell is exactly `-10000`, with no spreadsheet formula-escaping apostrophe, and every trusted decimal cell still parses as `Decimal`.
- Hostile **text** beginning with whitespace followed by `=`, `+`, `-`, or `@` is prefixed with an apostrophe. This includes imported descriptions and the evidence reference `@depreciation-evidence`. Non-decimal cells are checked so no unsafe spreadsheet prefix remains.

The export also preserves local-development/draft warnings, generation snapshot, revision, origin, review state, full bridge, BRE rule version, prima facie amount, and “Not final tax payable; losses and offsets are not applied.”

## Browser smoke and recovery evidence

The current application was run with:

```powershell
cargo build -p tax-api
& '.\target\debug\tax-api.exe'
& '.\.tools\dioxus-cli\bin\dx.exe' serve --package tax-web --platform web --port 5173 --addr 127.0.0.1 --open false --interactive false --watch false
```

Verified:

- `GET http://127.0.0.1:8080/api/health` returned `{"status":"ok","mode":"local-development"}`.
- `http://127.0.0.1:5173` returned HTTP 200 and the title `Tax Reconciliation Workpaper`.
- Browser actions imported the example CSV, resolved all four accounts, created accepted depreciation/fines groups, submitted blank BRE evidence and observed six missing fields, then completed BRE evidence.
- The browser displayed `485,000`, `45,000`, `10,000`, `520,000`, permanent `5,000`, timing `30,000`, capital/non-assessable `0`, net `35,000`, 25%, and `130,000 AUD`, with no validation blockers and persistent not-final/loss/offset warnings.

### Asynchronous stale/offline recovery

With the completed reconciliation visible, browser offline emulation was enabled and **Refresh reconciliation** was selected:

- The UI displayed `STALE DATA — refresh failed; retained values may be out of date. Retry Refresh.`
- The retained `520,000 AUD` bridge and `130,000 AUD` comparison stayed visible rather than being replaced by zero or blank values.

After offline emulation was disabled, Refresh succeeded: the stale/error alerts cleared and the same current totals remained. Web unit tests additionally verify that only the latest refresh generation may publish or stale a snapshot and that a mutation followed by a failed/superseded refresh produces explicit recovery text.

### Responsive widths

Each viewport was applied through browser emulation while the completed reconciliation remained visible. `scrollWidth` did not exceed `innerWidth`; the `520,000` and `130,000` results remained visible at every width.

| Requested/inner width (px) | Document `scrollWidth` (px) | Sidebar layout | Result |
|---:|---:|---|---|
| 901 | 886 | flex | PASS |
| 947 | 932 | flex | PASS |
| 948 | 933 | flex | PASS |
| 640 | 625 | block | PASS |
| 320 | 320 | block | PASS |

At 320 px the layout uses its 320 px minimum canvas; the vertical scrollbar leaves a 305 px client area. No width exceeded the viewport. Web tests separately guard shrinkable BRE tracks, collapse before the sidebar breakpoint, and mobile value wrapping.

### Focus, ARIA, and contrast

- Keyboard navigation produced a real `:focus-visible` match on the working-paper CSV link with a **3 px solid** outline (`rgb(22, 163, 168)`).
- Navigation exposes `aria-label="Workpaper sections"` and the active item `aria-current="page"`. The screen section uses `aria-labelledby="reconciliation-title"`; the bridge table has a programmatic caption; decorative icons are `aria-hidden`; offline/error states use alert semantics and visible text rather than icon/colour alone.
- The tested placeholder colour `[75, 94, 114]` has contrast **6.681:1 on white** and **6.276:1 on the `[246, 248, 250]` surface**, both above 4.5:1. The web suite runs the same contrast assertions.
- These are targeted checks, not a claim of a complete WCAG audit or certification.

## Process cleanup

The browser tab opened for verification was closed. The API process tree started for the smoke test (PID `18016`) and Dioxus server process tree (PID `12336`) were terminated with `taskkill /T /F`. A listener check then confirmed **no listeners on ports 8080 or 5173**. Temporary Task 9 PID/log files were removed. No API or web development server was left running.

## What is not validated by this evidence

- `fixtures/golden/private-company-2025-26.json` is **explicitly synthetic**. It is not a real prior-engagement back-test and must not be presented as one.
- A future validation back-test still requires anonymised prior-year engagements signed off by qualified accountants, reproduction or explanation of approved working papers, severity-weighted review of differences, and a hidden holdout reserved before tuning. No such engagement has been supplied or tested.
- The Tax Rule Owner remains **UNASSIGNED**. The owner must approve complete official authorities, mapping, formulas, golden cases, and late/retrospective rule changes before production promotion.
- No production tax/legal sign-off, ATO lodgement, final tax payable, losses/offsets, full AASB 112 measurement, production persistence, authentication/authorisation, PostgreSQL/RLS, tenant-isolation review, AI/OCR pipeline, or production deployment is claimed.
