# Release 1 Contract — Deterministic Private-Company Reconciliation

- **Date:** 2026-12-06
- **Status:** User-directed scope amendment to `docs/design.md` revision 0.4
- **Rule period:** 2025–26 Australian income year (standard 1 July 2025–30 June 2026 period only)
- **Primary UI:** Browser

This contract narrows the first release. Where it conflicts with the broader target design, this contract governs Release 1. Later releases must reopen scope explicitly rather than silently accepting unsupported engagements.

## 1. Included

- Standalone private corporate tax entities preparing an Australian company-tax reconciliation.
- One standard income period: 1 July 2025–30 June 2026.
- AUD, dollars or explicitly selected whole-thousands source units; GST-exclusive normalisation or an explicitly resolved other basis.
- Manual entry and CSV/XLSX trial-balance import with source account, description, debit/credit or signed amount, note reference, and comparative amount where available.
- Extensible source-account mapping to a canonical accounting and reconciliation catalogue aligned with the 2026 company-return instructions. The initial mapping is tax-reviewer-controlled configuration, not a claim that the supplied sample account list is exhaustive.
- Complete account disposition: included, explicitly excluded with reason, or unresolved. Unresolved accounts block submission.
- The eight requested common adjustment groups plus a reviewed `other_adjustment` group.
- Evidence-linked manual amounts where a deterministic calculation lacks required facts. These are never labelled system-calculated.
- BRE assessment returning `eligible`, `ineligible`, or `insufficient_evidence`.
- Reconciliation to taxable income before brought-forward losses.
- A prima facie corporate-rate comparison and permanent/timing-difference summary using the same reviewed snapshot. It is not final tax payable and does not apply losses or offsets.
- Client management authorship/acceptance of treatments. Auditors create proposed adjustments and review outcomes; they do not silently author client management’s accepted treatment.
- Granular dependency-based stale status and line-level queries.
- CSV working-paper export with origin, review state, rule version, and source snapshot.

## 2. Explicitly unsupported and blocked

Release 1 rejects these at engagement creation or the relevant import/calculation boundary:

- Public companies, global groups, subsidiaries requiring consolidation, and tax-consolidated groups.
- Transfer pricing, thin capitalisation, foreign-income attribution, foreign-currency translation, and cross-border tax calculations.
- Non-standard/substituted accounting periods and any income year other than 2025–26.
- Brought-forward loss utilisation, capital-loss ordering, offsets, franking/imputation, and final tax payable.
- Full AASB 112 deferred-tax measurement. Release 1 provides the permanent/timing summary and prima facie comparison only.
- ATO lodgement, accounting-ledger replacement, and autonomous tax/audit approval.
- Document AI/OCR as a required workflow.

Unsupported does not mean zero, not applicable, ineligible, or approved. It is a visible blocking state with a reason.

## 3. Common private-company coverage

Division 7A, trading stock, and Division 43 capital works are recorded as high-priority candidates for promotion from `other_adjustment`. A qualified Australian tax reviewer must choose the next two or three assisted categories and approve their facts, formulas, authorities, and golden cases. Release 1 does not pretend that an `other_adjustment` text field is adequate long-term coverage.

## 4. Trial-balance-first workflow

1. Create an eligible standalone private-company engagement.
2. Import or manually enter a trial balance.
3. Resolve source units, signs, GST basis, duplicates, and comparative columns.
4. Map every account to the canonical catalogue or explicitly exclude it with a reason.
5. Complete only applicable factual schedules.
6. Record adjustment components and linked evidence.
7. Resolve all blocking exceptions.
8. Submit client-management treatment.
9. Auditor reviews/proposes changes; client management accepts material treatment changes.
10. Approve the reconciliation/BRE snapshot and export working papers.

XLSX import reports formulas versus cached values, external links, hidden sheets, merged cells, and ambiguous locale/unit values. OCR and document AI run only in a separate later track.

## 5. Authorship and independence

The default workflow is independence-conservative:

- Client management authors and accepts the accounting/tax treatment.
- Auditors may inspect, request information, reject, and create proposed adjustments.
- An auditor proposal becomes management’s treatment only through an attributed management-acceptance action.
- Statutory-audit independence and tax-review engagements use different configurable authority policies reviewed by the firm’s ethics/legal owner.
- The system does not claim legal compliance merely because a workflow button exists.

## 6. Granular review and staleness

- Each adjustment group approval binds only to its own facts, evidence, source accounts, and rule-version dependency subgraph.
- Bridge approval binds to all required groups plus complete account disposition and statement totals.
- Unrelated uploads cannot stale an adjustment group.
- Line-level information requests identify a component/asset/schedule row without discarding valid review work elsewhere.
- Bridge completeness still requires every mandatory component; line-level queries do not weaken that requirement.
- New rule packs first recompute in shadow. Only engagements with changed output or evidence requirements become stale, with before/after diffs and eligible bulk re-review.

## 7. Persistence and retrieval controls for the connected release

- Production PostgreSQL uses row-level security in addition to application authorisation. Database roles cannot bypass RLS by default; migrations and administrative roles are separated and tested.
- Cedar is a candidate for the Rust policy layer but is not mandatory for Release 1. Policy invariants and test cases come before library selection.
- When embeddings are introduced, partition by engagement (or another reviewed isolation boundary). Enable appropriate iterative scans and test recall against exact search under mandatory engagement/entity filters.
- Approximate shared indexes are not accepted as proof of isolation or recall.

## 8. Identity and browser delivery

- Dioxus stable 0.7.x is the initial browser proof target; 0.8 alpha is not a production dependency.
- Desktop packaging follows the browser proof rather than blocking SME access with an installer.
- SMEs receive a passwordless/email-based identity path with step-up MFA for sensitive actions; audit firms can use enterprise OIDC/MFA.
- Local developer demo mode is explicitly unauthenticated and must never be represented as production security.

## 9. Compliance and retention gates

The compliance register covers the Privacy Act/Australian Privacy Principles, Notifiable Data Breaches, employment/payroll personal information, professional independence, and buyer assurance expectations mapped to ISO 27001/SOC 2 and the Australian Cyber Security Centre Essential Eight. These are assessment frameworks, not certifications claimed by the software.

Provisional policy is to preserve working papers for the longest applicable approved period, using seven years as the initial configurable default pending counsel confirmation. ATO material reviewed during research describes a general five-year business-record period and exceptions requiring longer retention; company financial-record obligations may require seven years. Counsel and the tax reviewer must confirm event triggers, exceptions, legal holds, deletion, and backup expiry before automated destruction is enabled.

## 10. Rule-pack ownership and back-testing

- A named qualified Australian tax specialist is Tax Rule Owner, with a deputy and engineering release owner.
- The Tax Rule Owner signs sources, effective dates, mappings, formulas, golden cases, and late/retrospective changes.
- Engineering cannot promote an unsigned rule pack to production.
- Validation back-tests anonymised prior-year engagements already signed off by qualified accountants.
- A hidden holdout is reserved before tuning. Numeric/sign errors and unsupported conclusions are severity-weighted release blockers.

## 11. Parallel AI track

AI feasibility, OCR, extraction, and classification are independent of deterministic/manual delivery.

The cheapest kill test runs first: can an approved Rust-served model, in an Australian region on available GPU capacity, meet the quality/SLO target below the approved cost ceiling simultaneously?

Candidate paths, in evaluation order:

1. Candle with exact embedding/generation/OCR artifacts.
2. `mistral.rs` with exact supported models and its Rust SDK.
3. Rust orchestration with a non-Rust inference engine inside the confidential boundary, only if the user explicitly amends the self-hosted Rust-inference requirement.
4. A reduced AI release limited to extraction/classification, with no generated tax treatment.

Failure of one candidate does not block manual accounting. No external model API is used without separate explicit approval.

## 12. Release 1 acceptance

Release 1 is acceptable for a pilot only when:

- All domain and integration tests pass, including exact BRE threshold boundaries and insufficient-evidence cases.
- Every imported account is demonstrably included, excluded, or unresolved.
- Unsupported scope is blocked rather than approximated.
- A tax reviewer approves the 2025–26 rule pack, canonical mapping, and golden reconciliations.
- Prior-engagement back-tests reproduce approved working papers or produce explained differences.
- Security review covers RLS, engagement grants, identity, audit events, and tenant-isolation tests.
- The browser grid passes keyboard/accessibility and representative-volume checks.
- No AI feasibility result is needed for the deterministic pilot.
