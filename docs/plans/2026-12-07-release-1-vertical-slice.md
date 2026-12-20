# Release 1 Deterministic Vertical Slice Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Build a runnable Rust browser/API vertical slice that imports a 2025–26 standalone private-company trial balance, records evidence-linked reconciliation adjustments, assesses BRE with explicit insufficient-evidence outcomes, and calculates a reconciliation plus prima facie rate comparison.

**Architecture:** A dependency-light `tax-domain` crate owns all money, sign, scope, reconciliation, and BRE behavior. An Axum `tax-api` crate exposes a explicitly unauthenticated local-development engagement API backed by an in-memory demo repository. A Dioxus 0.7.x `tax-web` crate provides the browser-first MYOB/Xero-style workpaper UI. Production persistence, identity, RLS, and AI remain separate gated tracks and are not faked in this slice.

**Tech Stack:** Rust 1.98, Cargo workspace, `rust_decimal`, `serde`, `thiserror`, `chrono`, `csv`, Axum 0.8, Tokio, Dioxus stable 0.7.x, `reqwest`, Rust `cargo test`/`clippy`.

**Constraints:**
- Follow `docs/release-1.md`; it overrides broader design scope where they conflict.
- Follow TDD: write each behavioural test, watch it fail for the expected reason, then write minimal production code and watch it pass.
- No Git initialisation, commits, or other Git mutations without explicit user permission; this workspace is not a repository.
- No AI/OCR model download or GPU procurement. AI is not on the critical path.
- No claim of production security, persistence, tax sign-off, or ATO lodgement.
- Standard 1 July 2025–30 June 2026 period, AUD, standalone private corporate tax entities only. Everything else returns an explicit unsupported error.

---

### Task 1: Workspace and Release-1 scope guard

**Files:**
- Create: `Cargo.toml`
- Create: `rustfmt.toml`
- Create: `clippy.toml`
- Create: `crates/tax-domain/Cargo.toml`
- Create: `crates/tax-domain/src/lib.rs`
- Create: `crates/tax-domain/src/scope.rs`
- Test: `crates/tax-domain/src/scope.rs` (`#[cfg(test)]`)

**Step 1: Write the failing tests**

Create tests for these behaviours:

```rust
#[test]
fn accepts_only_standard_2025_26_period() {
    let input = EngagementScopeInput::standalone_private_company(
        date(2025, 7, 1),
        date(2026, 6, 30),
        Currency::Aud,
    );
    assert!(ReleaseOneScope::validate(input).is_ok());
}

#[test]
fn rejects_tax_consolidated_group_as_unsupported() {
    let mut input = valid_scope_input();
    input.group_status = GroupStatus::TaxConsolidated;
    assert_eq!(
        ReleaseOneScope::validate(input),
        Err(ScopeError::Unsupported("tax-consolidated groups"))
    );
}

#[test]
fn rejects_non_aud_and_non_standard_periods() {
    // Assert explicit unsupported errors, never fallback to another year/currency.
}
```

**Step 2: Create the minimal workspace scaffolding and run RED**

Run: `cargo test -p tax-domain scope::tests`

Expected: FAIL because `ReleaseOneScope`, `EngagementScopeInput`, and the scope types do not exist.

**Step 3: Implement the minimal scope types**

Implement `ReleaseOneScope::validate`, `GroupStatus`, `EntityKind`, `Currency`, `IncomePeriod`, and `ScopeError`. Validate entity kind, standalone/private status, exact dates, AUD, and unsupported group/consolidation status. Keep unsupported messages specific.

**Step 4: Run GREEN and workspace lint**

Run: `cargo test -p tax-domain scope::tests`
Expected: PASS.

Run: `cargo clippy -p tax-domain --all-targets -- -D warnings`
Expected: PASS without warnings.

---

### Task 2: Money, source units, and canonical signs

**Files:**
- Create: `crates/tax-domain/src/money.rs`
- Modify: `crates/tax-domain/src/lib.rs`
- Test: `crates/tax-domain/src/money.rs`

**Step 1: Write failing tests**

Cover:

```rust
#[test]
fn whole_thousands_normalise_to_aud_dollars() {
    let source = SourceAmount::new(dec!(125.5), SourceUnit::WholeThousands);
    assert_eq!(source.normalise().amount(), dec!(125500));
}

#[test]
fn accounting_expense_is_positive_and_credit_expense_is_negative() {
    assert_eq!(StatementSection::Expense.canonical_sign(dec!(1000)), dec!(1000));
    assert_eq!(StatementSection::Expense.canonical_sign(dec!(-250)), dec!(-250));
}

#[test]
fn display_rounding_does_not_change_stored_calculation_value() {
    let money = Money::aud(dec!(1000.005));
    assert_eq!(money.amount(), dec!(1000.005));
    assert_eq!(money.display_dollars(), "$1,000.01");
}
```

Also test parenthesised negative parsing and rejection of ambiguous unit input.

**Step 2: Run RED**

Run: `cargo test -p tax-domain money::tests`
Expected: FAIL because money/source-unit types do not exist.

**Step 3: Implement minimal money behaviour**

Use `Decimal`, not `f32`/`f64`. Store original source amount/unit and normalised AUD separately. Do not round stored calculation values.

**Step 4: Run GREEN**

Run: `cargo test -p tax-domain money::tests`
Expected: PASS.

---

### Task 3: Trial-balance import and complete account disposition

**Files:**
- Create: `crates/tax-domain/src/trial_balance.rs`
- Create: `crates/tax-domain/src/validation.rs`
- Create: `fixtures/trial-balance-2025-26.csv`
- Test: `crates/tax-domain/src/trial_balance.rs`

CSV contract:

```text
account_code,description,section,current_amount,comparative_amount,unit,note_reference
4000,Sales,income,1250000,1100000,dollars,3
5000,Cost of sales,expense,720000,650000,dollars,
6000,Accounting depreciation,expense,40000,35000,dollars,7
6100,Fines and penalties,expense,5000,0,dollars,9
```

**Step 1: Write failing tests**

- Import preserves source values and normalises dollars/thousands.
- Debit/credit input maps to canonical statement signs.
- Unmapped accounts produce `UnresolvedAccount` and block submission.
- Explicit exclusion requires non-empty reason.
- Duplicate source rows produce an actionable error instead of double counting.
- Profit equals total income minus total expenses.
- Unsupported/mixed units and GST bases block rather than silently normalising.

**Step 2: Run RED**

Run: `cargo test -p tax-domain trial_balance::tests`
Expected: FAIL because parser/model is absent.

**Step 3: Implement minimal importer and validation**

Implement `TrialBalance`, `TrialBalanceRow`, `StatementSection`, `AccountDisposition::{Included, Excluded { reason }, Unresolved}`, and `CompletenessReport`. Do not infer tax treatment from an account label. The importer maps source rows; tax treatment remains explicit.

**Step 4: Run GREEN**

Run: `cargo test -p tax-domain trial_balance::tests`
Expected: PASS.

---

### Task 4: Atomic adjustment groups and reconciliation bridge

**Files:**
- Create: `crates/tax-domain/src/adjustment.rs`
- Create: `crates/tax-domain/src/reconciliation.rs`
- Test: `crates/tax-domain/src/adjustment.rs`
- Test: `crates/tax-domain/src/reconciliation.rs`

**Step 1: Write failing tests**

Use one test per behaviour:

- `AdjustmentKind` contains all eight requested kinds plus `OtherAdjustment`.
- Amounts are nonnegative; direction produces signed effect `+amount` or `−amount`.
- Accounting depreciation add-back and tax depreciation deduction are separate components of one group.
- Accounting gain removal is a deduction; accounting loss removal is an add-back.
- Capital, depreciating-asset balancing, and revenue disposal components remain distinct.
- Incomplete mandatory legs block bridge approval.
- Permanent/timing classification belongs to each component.
- Bridge computes `accounting_profit + add_backs − deductions`.
- A manual evidence-linked amount is labelled `ManualEvidenceLinked`, not system-calculated.
- Unrelated evidence changes do not stale a group; a dependent rule/source/fact change does.

Example expected bridge:

```text
Accounting profit                    530,000
Accounting depreciation add-back      40,000
Tax depreciation deduction           (55,000)
Fines add-back                         5,000
Taxable income before losses         520,000
```

**Step 2: Run RED**

Run: `cargo test -p tax-domain adjustment::tests reconciliation::tests`
Expected: FAIL because types/calculations are absent.

**Step 3: Implement minimal adjustment and bridge model**

Implement `AdjustmentGroup`, `AdjustmentComponent`, `AdjustmentKind`, `AdjustmentDirection`, `DifferenceClassification`, `ValueOrigin`, `CalculationStatus`, `ReviewState`, and `Reconciliation`. Keep line-level queries separate from bridge-completeness validation.

**Step 4: Run GREEN**

Run: `cargo test -p tax-domain adjustment::tests reconciliation::tests`
Expected: PASS.

---

### Task 5: Signed 2025–26 BRE rule pack

**Files:**
- Create: `crates/tax-domain/src/bre.rs`
- Create: `rules/2025-26/README.md`
- Test: `crates/tax-domain/src/bre.rs`

**Step 1: Write failing boundary tests**

Use exact decimals:

- Turnover `$49,999,999.99` and passive ratio exactly `80%` can be eligible when all required facts are present.
- Turnover exactly `$50,000,000` is ineligible.
- Passive ratio `80.0001%` is ineligible.
- Missing turnover, assessable income, passive-income classification, or corporate-entity confirmation returns `insufficient_evidence`.
- Zero assessable income does not divide by zero; it returns `insufficient_evidence` pending Tax Rule Owner treatment.
- Unsupported year/entity/group returns `unsupported`, not ineligible.
- A negative or otherwise inconsistent statutory input is rejected.

**Step 2: Run RED**

Run: `cargo test -p tax-domain bre::tests`
Expected: FAIL because the rule pack does not exist.

**Step 3: Implement the minimal rule evaluator**

Implement `BreInput`, `BreStatus::{Eligible, Ineligible, InsufficientEvidence, Unsupported}`, and `BreAssessment` with rule version `au-bre-2025-26-draft`, reasons, and missing-field lists. Use the draft threshold from `docs/research.md`; production promotion requires Tax Rule Owner signature.

**Step 4: Document and run GREEN**

In `rules/2025-26/README.md`, record source URLs, boundary semantics, owner `UNASSIGNED — production blocked`, and required golden-case sign-off.

Run: `cargo test -p tax-domain bre::tests`
Expected: PASS.

---

### Task 6: Prima facie comparison and permanent/timing summary

**Files:**
- Modify: `crates/tax-domain/src/reconciliation.rs`
- Test: `crates/tax-domain/src/reconciliation.rs`

**Step 1: Write failing tests**

- Eligible BRE comparison uses 25%; ineligible comparison uses 30% for 2025–26.
- `insufficient_evidence` returns no numeric rate conclusion.
- Comparison uses the same reconciliation snapshot and says `not_final_tax_payable = true`.
- Losses/offsets are not applied.
- Permanent and timing subtotals reconcile to their source components.
- A dependent change stales the comparison.

**Step 2: Run RED**

Run: `cargo test -p tax-domain reconciliation::tests::prima_facie`
Expected: FAIL because comparison is absent.

**Step 3: Implement minimal comparison**

Add `PrimaFacieComparison`, `CorporateRate`, and difference summaries. Keep full deferred tax and final payable out of scope.

**Step 4: Run GREEN**

Run: `cargo test -p tax-domain`
Expected: PASS.

---

### Task 7: Axum local-development engagement API

**Files:**
- Create: `crates/tax-contracts/Cargo.toml`
- Create: `crates/tax-contracts/src/lib.rs`
- Create: `crates/tax-api/Cargo.toml`
- Create: `crates/tax-api/src/main.rs`
- Create: `crates/tax-api/src/repository.rs`
- Create: `crates/tax-api/src/routes.rs`
- Test: `crates/tax-api/tests/engagement_api.rs`

Endpoints:

```text
GET  /api/health
GET  /api/engagements/demo
POST /api/engagements/demo/trial-balance/import
POST /api/engagements/demo/adjustment-groups
POST /api/engagements/demo/bre-assessment
GET  /api/engagements/demo/reconciliation
GET  /api/engagements/demo/working-paper.csv
```

**Step 1: Write failing API integration tests**

- Health returns `{"status":"ok","mode":"local-development"}`.
- Demo engagement includes an explicit unauthenticated/local-mode warning.
- Valid CSV import replaces only the draft trial-balance revision and returns completeness status.
- Invalid scope returns `422` with an unsupported reason, not a generic 500.
- BRE and reconciliation responses include rule version, origins, review states, missing fields, and not-final-payable warning.
- Malformed CSV/adjustment requests leave the prior valid revision unchanged.

**Step 2: Run RED**

Run: `cargo test -p tax-api --test engagement_api`
Expected: FAIL because routes do not exist.

**Step 3: Implement minimal API**

Use `Arc<RwLock<DemoEngagement>>`. Return DTOs from `tax-contracts`. No production persistence/auth claims. Permit CORS only for configured local web origin; do not use wildcard production CORS.

**Step 4: Run GREEN and start smoke test**

Run: `cargo test -p tax-api`
Expected: PASS.

Run: `cargo run -p tax-api`
Expected: listens on `127.0.0.1:8080`; `GET /api/health` succeeds.

---

### Task 8: Dioxus browser workpaper UI

**Files:**
- Create: `crates/tax-web/Cargo.toml`
- Create: `crates/tax-web/Dioxus.toml`
- Create: `crates/tax-web/src/main.rs`
- Create: `crates/tax-web/src/api.rs`
- Create: `crates/tax-web/src/components/mod.rs`
- Create: `crates/tax-web/src/components/shell.rs`
- Create: `crates/tax-web/src/components/trial_balance.rs`
- Create: `crates/tax-web/src/components/adjustments.rs`
- Create: `crates/tax-web/src/components/reconciliation.rs`
- Create: `crates/tax-web/src/components/bre.rs`
- Create: `crates/tax-web/assets/tailwind.css`
- Create: `crates/tax-web/assets/workpaper.css`

**Step 1: Write failing contract/component tests**

Where practical, test DTO/view-model transformations in Rust:

- Unknown/missing evidence never formats as zero or `N/A`.
- Add-back/deduction labels and signed effects are correct.
- Source amount/unit and normalised amount remain distinct.
- Manual/imported/OCR/AI/deterministic origin labels persist.
- Rate comparison always carries “Not final tax payable; losses and offsets not applied.”

Run the new tests and confirm they fail before implementing view models.

**Step 2: Implement the minimal browser screens**

- Left navigation: Overview, Trial balance, Adjustments, BRE, Reconciliation, Review.
- Header: entity, 2025–26, draft rule-pack warning, local-development mode.
- Overview: progress, blockers, accounting profit, add-backs, deductions, pre-loss taxable income.
- Trial balance: CSV paste/import, current/comparative grid, source unit/sign, disposition/reason.
- Adjustments: all eight kinds plus other, grouped legs, origin/review state, evidence reference.
- BRE: required input form, missing fields, eligible/ineligible/insufficient result, 25%/30% comparison only where supported.
- Reconciliation: full bridge and permanent/timing summary.
- Review: proposed auditor change versus client-management accepted treatment; no self-approval or production-auth fiction.

Use accessible semantic tables/forms, visible focus, numeric alignment, text-plus-icon statuses, and responsive layout. Use original navy/slate/teal styling, not copied firm branding.

**Step 3: Verify browser compilation and tests**

Install no global tooling. If `dx` is needed, install Dioxus CLI 0.7.x under `.tools/` inside the workspace or use an existing compatible `dx`.

Run: `rustup target add wasm32-unknown-unknown`
Run: `cargo test -p tax-web`
Run: `.tools/bin/dx build --package tax-web --platform web` (adjust to the local CLI’s actual 0.7 syntax)
Expected: PASS and successful WASM bundle.

**Step 4: Run the end-to-end smoke path**

Start `tax-api` and the Dioxus web server. Import `fixtures/trial-balance-2025-26.csv`, add the example adjustments, assess BRE with missing inputs, complete inputs, and verify the final bridge and export. Record the result in `docs/verification.md` with exact commands and any limitations.

---

### Task 9: Golden back-test and release evidence

**Files:**
- Create: `fixtures/golden/private-company-2025-26.json`
- Create: `crates/tax-domain/tests/golden_private_company.rs`
- Create: `docs/verification.md`
- Modify: `README.md`

**Step 1: Add a failing golden test**

Encode the worked example from Tasks 4–6 and exact expected totals/statuses. Include missing-evidence and exact-threshold variants. Run and watch it fail before wiring the fixture loader.

**Step 2: Implement the fixture loader and pass**

Run: `cargo test --workspace`
Expected: PASS.

**Step 3: Run quality gates**

Run: `cargo fmt --all -- --check`
Run: `cargo clippy --workspace --all-targets -- -D warnings`
Run: `cargo test --workspace`
Expected: all PASS with no warnings.

**Step 4: Document actual versus gated behaviour**

`README.md` must state how to run the slice, what works, that storage is in-memory/local development, that the rule pack is draft pending Tax Rule Owner approval, and that AI/OCR/production identity/PostgreSQL RLS are not part of this slice.

`docs/verification.md` records test output, browser smoke results, unsupported cases, and remaining release gates. Do not claim prior-engagement back-testing until a real anonymised signed-off engagement is supplied and reviewed.

---

### Task 10: Independent AI feasibility matrix — parallel, non-blocking

**Files:**
- Create: `docs/ai-feasibility-matrix.md`

Document, without downloading models or changing application behavior:

- Exact candidate Candle and `mistral.rs` model/artifact/hardware combinations for embeddings, reranking, generation, and OCR.
- Quality, memory, concurrency, licence, provenance, and safe-artifact requirements.
- Australian-region GPU quote/availability and minimum/expected/peak cost per completed engagement.
- The first kill test: Rust serving + Australian region + GPU availability + SLO + cost ceiling simultaneously.
- Outcomes for each candidate: proceed, benchmark another exact artifact, reduced extraction/classification-only track, or ask the user before any non-Rust inference fallback.

The deterministic vertical slice must not wait for this task.

## Completion evidence

The vertical slice is complete only when:

1. All workspace tests/clippy/format checks pass.
2. The browser smoke path works against the Axum API.
3. All eight adjustment kinds plus other are representable and correctly signed.
4. BRE exact-boundary and insufficient-evidence tests pass.
5. Unsupported scope is visibly blocked.
6. The UI/export preserve source, origin, review, rule-version, and warning metadata.
7. Documentation clearly distinguishes working local-demo behavior from unsigned tax rules and unbuilt production infrastructure.

---

# Windows Hello Passkey Implementation Addendum — 2026-12-12

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Add Windows Hello as an alternative Keycloak second factor while preserving existing TOTP, OIDC sessions, and sensitive-action assurance, with real WebAuthn and Windows Hello acceptance evidence before release.

**Architecture:** Keycloak owns passkey registration and authentication. The existing conditional 2FA branch offers TOTP or WebAuthn after password authentication. Rust accepts either `otp` or `webauthn` in the AMR array only with fresh `auth_time`; registration never counts as login and failed ceremonies never elevate sessions.

**Tech Stack:** Keycloak 26.8.2 WebAuthn, Rust 1.98, Axum, existing `tax-auth` assurance, `webauthn-authenticator-rs` 0.6.3 with `softtoken`, real Windows Hello for final acceptance.

**Constraints:** No passwordless login, general self-enrollment, custom Rust credential storage, hardware keys, production attestation, or biometric claims. Sensitive passkey access remains disabled until all design gates pass. No Git mutations or new documentation files.

### Task 1: Accept WebAuthn in the assurance policy

**Files:**
- Modify: `crates/tax-auth/src/assurance.rs`

**Step 1: Write the failing test**

Add `recent_webauthn_satisfies_mfa_without_any_acr_claim`, using AMR `["pwd", "webauthn"]` and fresh `auth_time`. Add rejection coverage for `["pwd", "usb-key"]`, malformed/missing values, and stale/future WebAuthn timestamps.

Run: `cargo test -p tax-auth assurance::tests::recent_webauthn_satisfies_mfa_without_any_acr_claim`
Expected: FAIL because only `otp` is accepted.

**Step 2: Implement the minimal method acceptance**

Replace the OTP-only predicate with membership in exactly `otp` or `webauthn`; retain all existing age, ACR, and session behavior.

**Step 3: Verify**

Run `cargo test -p tax-auth` and expect all existing OTP tests plus the new WebAuthn cases to pass.

### Task 2: Add the realm’s WebAuthn second-factor and registration configuration

**Files:**
- Modify: `infra/keycloak/realm-tax-reconciliation.json`
- Test: `crates/tax-api/tests/auth_api.rs`

**Step 1: Write failing configuration tests**

Parse the realm JSON and assert:
- `webauthn-authenticator` is `ALTERNATIVE` in the conditional 2FA branch with `default.reference.value=webauthn` and `default.reference.maxAge=600`.
- WebAuthn policy requires user verification and platform attachment, uses RP ID `127.0.0.1`, and does not claim attestation.
- Only `alpha.mfa` has `webauthn-register`; `alpha.tester` does not.
- Existing OTP, password, PKCE, session, and conditional-flow settings remain unchanged.

Run the focused test and expect the current `DISABLED` WebAuthn execution and `CONFIGURE_TOTP` action to fail.

**Step 2: Implement minimal additive configuration**

Enable the existing WebAuthn execution with an AMR config, add the user-verification/platform/RP policy, and set only `alpha.mfa` to `webauthn-register`. Do not change the OTP algorithm, password flow, or any other account.

**Step 3: Apply and verify locally**

Start the existing Docker services without resetting volumes. Apply the configuration through the local admin API and verify the same values through read-only flow/policy queries. Do not enable sensitive access yet.

### Task 3: Prove real WebAuthn registration, login, and assurance semantics

**Files:**
- Modify: `crates/tax-api/Cargo.toml` for the test-only authenticator dependency
- Test: `crates/tax-api/tests/auth_api.rs` or a focused `crates/tax-api/tests/webauthn_api.rs`

**Step 1: Write failing integration scenarios**

Use `webauthn-authenticator-rs` with `softtoken` against real Keycloak:
- Registration is setup only and does not produce an application session or elevation.
- A separate fresh login produces AMR containing `webauthn` and fresh `auth_time`.
- A deliberately delayed second-factor ceremony gates sensitive export; a pre-existing session remains at its previous assurance level on cancellation/failure.
- Cross-user/direct-link/replayed registration, challenge replay, wrong origin/RP ID, and stale/future/malformed claims are rejected.
- Existing TOTP login and replacement-session revocation still pass.

Run the scenarios and document the exact failure before changing configuration or assurance behavior further. No secret values may appear in logs.

**Step 2: Make only evidence-driven corrections**

Adjust the realm flow, mapper, or assurance code only where the real output proves a mismatch. Do not invent AMR values or weaken failure assertions.

**Step 3: Verify**

Run the focused WebAuthn scenarios, full `auth_api`, and `tax-auth` suites. If a software-token ceremony cannot be made reliable, stop and report the exact protocol blocker instead of substituting mocked success.

### Task 4: Complete real Windows Hello acceptance

**Files:**
- Update existing: `docs/verification.md`

With all Task 3 scenarios green, the user completes Windows Hello registration for `alpha.mfa`, a separate fresh login, page reload/session restoration, sensitive export, cancellation/retry, and deliberate TOTP fallback. Record only redacted evidence and the actual outcome. An Opera/Windows Hello environment failure is a blocker, not a pass.

### Task 5: Final quality gates and reviews

Run:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `CARGO_TARGET_DIR=target/alpha-tests cargo test --workspace`

Complete spec-compliance and code-quality reviews. Do not claim passkey completion or Alpha completion unless the real WebAuthn and Windows Hello evidence, full suite, and all design gates pass.
