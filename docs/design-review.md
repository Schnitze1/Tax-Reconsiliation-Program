# Independent Design Review Log

- **Design:** `docs/design.md`
- **Current revision:** 0.4
- **Review sequence:** Skeptic → Constraint Guardian → User Advocate → Integrator/Arbiter
- **Current state:** APPROVED for implementation planning by Integrator/Arbiter; all 59 objections upheld as adequately resolved or explicitly release-gated

Severity and initial disposition are recorded for every Skeptic objection. “Accepted” is the Primary Designer’s response, not final arbitration. Final accept/reject decisions remain with the Integrator/Arbiter.

## Phase 2A — Skeptic / Challenger

| # | Severity | Primary disposition | Resolution in design revision 0.2 |
|---|---|---|---|
| 1 | Blocker | Accepted | The eight categories are assisted common categories, not a complete tax reconciliation. Added explicit other/manual adjustments and an account-disposition completeness gate; unknown accounts block approval. |
| 2 | Blocker | Accepted | Added year-specific BRE assessable-income and passive-income schedules, classification evidence, distribution look-through inputs, and mandatory insufficient-evidence outcomes when facts are absent. |
| 3 | High | Accepted | Added entity-by-entity aggregated-turnover schedules, relationship effective dates, indirect interests, foreign entities, ordinary-income classification, and GST treatment under versioned rules. |
| 4 | High | Accepted | Separated legal-entity, residency, BRE, small-business/concession, accounting-group, and tax-consolidation classifications. BRE cannot be reused as a proxy for other statuses. |
| 5 | High | Accepted | Added a linked corporate-rate comparison using the same reviewed snapshot. It is explicitly not final tax payable and becomes stale when its reconciliation or BRE inputs change. |
| 6 | Medium | Accepted | Dividends paid remain source information only. Franking/imputation-rate determination is outside the first release and is never inferred from current-year BRE status. |
| 7 | Blocker | Accepted | Added asset-level tax-depreciation schedules. Without required facts, an amount may only be manual/evidence-linked and cannot be labelled system-calculated. |
| 8 | High | Accepted | Split capital, depreciating-asset balancing, and revenue-asset disposal calculations into separate typed components with separate passive-income treatment inputs. |
| 9 | Blocker | Accepted | Added a canonical section-aware sign contract, original-sign preservation, nonnegative adjustment amounts with direction, and explicit reversal operations. |
| 10 | High | Accepted | Added adjustment groups with dependent legs. Groups must be complete and reviewed atomically before contributing to an approved bridge. |
| 11 | High | Accepted | Moved permanent/timing/capital/non-assessable classification to each component/leg rather than the whole group. |
| 12 | High | Accepted | Added opening/closing linkage to the previously approved closing snapshot and explicit restatement/reopening workflows. |
| 13 | High | Accepted | Added leave-payment and prepayment service-period schedules. Balance-only inference is prohibited; missing facts produce unresolved calculations. |
| 14 | High | Accepted | Added fine/entertainment factual schedules and FBT linkage. Account labels alone cannot determine deductibility. |
| 15 | High | Accepted | Added statement/account GST-basis metadata, import normalisation, restricted-credit handling, and unresolved mixed-basis blocking. |
| 16 | High | Accepted | Added currency, source-unit scale, FX basis where applicable, calculation precision, and explicit rounding boundaries. Display rounding cannot feed calculations. |
| 17 | Blocker | Accepted | Added a complete account-disposition ledger: included, explicitly excluded with reason/rule, or unresolved. Submission and approval require complete coverage and reconciled totals. |
| 18 | High | Accepted | Separated statutory accounting entities, accounting consolidation, and tax consolidation. Every adjustment and loss has a taxable-entity owner. |
| 19 | High | Accepted | Defined separate typed loss schedules and year-specific ordering. Capital losses are never generic deductions. Unsupported loss scenarios stop before a final after-loss result. |
| 20 | Medium | Accepted | Added explicit period start/end, short/long/transitional periods, incorporation/cessation, substituted periods, and comparative-period compatibility metadata. |
| 21 | High | Accepted | Reduced claims to tamper-evident controls and added object lock/versioning, signed manifests, separated audit administration, and periodic integrity verification. A SHA hash alone is not proof. |
| 22 | Blocker | Accepted | Approvals bind to exact input/evidence/rule digests. Any relevant change makes them stale automatically; no discretionary “materiality” loophole. |
| 23 | High | Accepted | Added no-self-approval, configurable authority thresholds, four-eyes rules, decision precedence, and rejection/RFI state transitions. |
| 24 | Blocker | Accepted | Replaced ambiguous tenant-only access with organisation-scoped engagements and explicit auditor-organisation engagement grants. Every principal is authorised at engagement scope. |
| 25 | High | Accepted | Added separation of infrastructure, security, and key administration; just-in-time access; and audited break-glass. Removed any claim that policy alone proves administrators cannot access content. |
| 26 | High | Accepted | Added source quote/hash verification, entity/year checks, contradictory-evidence handling, and human semantic-support review. Schema-valid citations are not called proof. |
| 27 | High | Accepted | Added table-structure, sign, units, note-link, and cross-foot validation. Uncertain OCR/table structure requires visual confirmation before staging acceptance. |
| 28 | High | Accepted | Added complete run/source/corpus/model manifests and persisted actual inputs/outputs. Reproducibility means explainable replay, not a false guarantee of bitwise GPU determinism. |
| 29 | High | Accepted | Derived content inherits source engagement grants; revocation invalidates cached authorised views. Downloaded exports are explicitly outside revocation control and therefore logged/watermarked. |
| 30 | Medium | Accepted | Added injection-resistant task prompts, source-first reviewer display, generated-narrative labels, and residual reviewer-deception risk. Staging is not claimed to solve injection. |
| 31 | High | Accepted | Added representative hidden benchmarks, severity-weighted measures, confidence intervals, and signed release thresholds. Until thresholds pass, AI remains preview-only with mandatory human acceptance. |
| 32 | Medium | Accepted | Clarified the Rust boundary: first-party application, agents, RAG, and model-serving code are Rust; third-party infrastructure and native/webview/GPU runtimes are dependencies. A literal all-Rust runtime is not claimed. |
| 33 | High | Accepted | Added production egress allow-listing, regional service pinning, subprocessor review, local malware/OCR processing, and deployment evidence as a release gate. |
| 34 | High | Accepted | Added Milestone 0 model/OCR/grid feasibility gates on representative data before broad implementation and procurement. |
| 35 | High | Accepted | Added semantic duplicate/overlap detection and source/run correlation keys in addition to technical idempotency. Suspected duplicates require human resolution. |
| 36 | High | Accepted | Added cross-store manifests, finalisation checks, rebuildable indexes, coordinated restore validation, orphan reconciliation, and approval quarantine after inconsistent recovery. |
| 37 | Medium | Accepted | Removed an unquantified firm-wide performance claim. Added a required signed workload envelope and route-specific SLOs before performance sign-off. |
| 38 | High | Accepted | Separated metadata-only operational logs, restricted encrypted audit records, and evidence-store run manifests. Each has explicit access and retention policy. |
| 39 | Medium | Accepted | Added artifact-specific retention schedules, legal-hold precedence, deletion/tombstone behavior, and organisation-exit/export rules. |
| 40 | High | Accepted | Added XLSX formula/cache/external-link/hidden-sheet diagnostics and locale/unit checks. Supported format is no longer equated with reliable value extraction. |
| 41 | High | Accepted | Architecture remains firm-wide, but release progression is gated by representative, tax-reviewed reconciliations before breadth and scale expansion. No universal automated coverage is claimed. |
| 42 | Medium | Accepted | Added a Dioxus complex-grid/accessibility proof gate. Failure returns the UI decision to the user rather than silently changing frameworks. |
| 43 | Medium | Accepted | Renamed the document to “Proposed Design — Scope Validated” and explicitly separated user scope approval from technical, tax, security, and production validation. |

## Decision-log additions from Phase 2A

| Decision | Objection addressed | Resolution and rationale |
|---|---|---|
| Common eight categories are not exhaustive | 1, 17 | Preserve the requested workflows while requiring explicit disposition of every account and allowing reviewed other adjustments. |
| Tax calculations require fact schedules | 2–4, 7, 13–16, 18–20 | Calculations expose their required facts and return unresolved/insufficient-evidence instead of guessing from labels or totals. |
| Adjustment groups are atomic | 10–12 | Related legs are classified separately but approved as a complete group with prior-period continuity. |
| Approval is digest-bound | 21–23, 28 | Any relevant source, fact, evidence, or rule change invalidates current approval automatically. |
| Access is engagement-grant based | 24–25, 29 | Independent client and auditor organisations receive explicit scoped grants; infrastructure administration is separately controlled. |
| AI remains preview until measured acceptance gates pass | 26–31, 34–35, 40 | Citation syntax and file readability are insufficient; release depends on labelled accuracy and human review. |
| Rust means first-party Rust code, not all third-party runtime code | 32 | Makes the technical boundary accurate and verifiable. |
| Feasibility precedes broad rollout | 33–34, 37, 41–43 | Model, OCR, UI, deployment, and workload claims must be demonstrated before production claims are made. |

## Phase 2B — Constraint Guardian

The Constraint Guardian found no unconditional blocker to Milestone 0 or deterministic/manual application work, but withheld production clearance pending these controls.

| # | Severity | Primary disposition | Resolution in design revision 0.3 |
|---|---|---|---|
| CG-1 | High | Accepted | §16 now requires a signed SLO specification with critical routes/dependencies, SLI rules, availability/error and p95/p99 targets, asynchronous queue/completion targets, and explicit pass/fail criteria at the signed workload envelope. |
| CG-2 | High | Accepted | §§13 and 16 now require per-tenant/workload concurrency, bounded queues, timeouts, resource quotas, separate capacity pools, backpressure, and overload tests proving critical manual routes remain within SLO. |
| CG-3 | High | Accepted | §14 now confines extraction/OCR/malware processing to least-privilege isolated workers with denied confidential-network egress and file, decompression, CPU, memory, and wall-clock limits. Malicious-parser and resource-exhaustion tests are mandatory. |
| CG-4 | High | Accepted | §18 now requires a signed exact-model/artifact/hardware pass-fail matrix. Candle/OCR failure stops dependent AI rollout and returns the model-serving decision to the user; external or non-Rust substitutes cannot be adopted silently. |
| CG-5 | High | Accepted | §14 now requires pre-load artifact provenance/hash/licence/vulnerability approval, safe formats, no remote-code mechanisms, immutable artifact retention for replay claims, and tested historical restoration/replay. |
| CG-6 | Medium | Accepted | §12 now requires an artifact-by-artifact lifecycle matrix covering originals, derivatives, embeddings, indexes, caches, staging, manifests, exports, replicas, and backups, including erasure lag and restore behavior. |
| CG-7 | Medium | Accepted | §18 now requires measured minimum/expected/peak cost envelopes, an approved cost ceiling per document or completed engagement, redundant/idle GPU and operations costs, and budget alerting before procurement. |

### Decision-log additions from Phase 2B

| Decision | Objection addressed | Resolution and rationale |
|---|---|---|
| Availability requires measurable route and job SLOs | CG-1 | A workload envelope alone cannot establish availability or processing acceptability. |
| AI capacity is admitted and isolated | CG-2–3 | Backpressure and worker containment protect manual accounting and confidential infrastructure from overload and hostile files. |
| Failed Rust inference feasibility returns to the user | CG-4 | The self-hosted first-party Rust boundary cannot be silently relaxed. |
| Model artifacts are trusted and retained before replay is claimed | CG-5 | A run-time digest alone establishes neither provenance nor future replayability. |
| Lifecycle and cost controls are production gates | CG-6–7 | Retention and affordability must cover derived data, backups, operations, and peak workloads. |

## Phase 2C — User Advocate

The User Advocate found no additional blocker to Milestone 0 or deterministic/manual development, but withheld application-UX sign-off pending these controls.

| # | Severity | Primary disposition | Resolution in design revision 0.4 |
|---|---|---|---|
| UA-1 | High | Accepted | §15 now requires applicability-driven progressive disclosure, explanations for conditional fields, required/conditional/optional labels, partial drafts, and exception-oriented checklists alongside expert grids. |
| UA-2 | High | Accepted | §15 defines source-versus-normalised amount presentation, plain-language adjustment direction and signed bridge effect, inline incompatible-input guidance, visible units/GST/currency, and labelled display rounding. |
| UA-3 | High | Accepted | §15 establishes an accessible shared status vocabulary. Unknowns never appear as zero/blank/N-A; each blocker states cause, resolver, resolution location, and blocked action consistently across screens and exports. |
| UA-4 | High | Accepted | §15 defines a source-first proposal hierarchy, prominent contradictions/missing facts, separate deterministic versus AI interpretation, and distinct evidence-support and treatment-decision confirmations. Citation validity is not a correctness badge. |
| UA-5 | High | Accepted | §15 adds persistent origin, review, and calculation-status labels in grids, history, and exports. AI remains unaccepted by default even after production quality gates pass. |
| UA-6 | High | Accepted | §15 requires stale-cause diffs, affected-scope/re-review guidance, historical-only prior approvals, equivalent portfolio/export states, and snapshot/time/current-status notices on exports. |
| UA-7 | High | Accepted | §15 clarifies whole-group decisions, modifier authorship and re-review authority, precise rejection/RFI deep links, response comparisons, and disabled-action/next-role explanations. |
| UA-8 | High | Accepted | §15 adds saved/processing/action-required/failed recovery states, safe retry guidance, conflict comparison without silent data loss, plain-language errors, and visible revalidation outcomes during AI degradation. |
| UA-9 | Medium | Accepted | §15 requires defined metric formulas/denominators/snapshots, detail-reconciled counts, distinct unreviewed/insufficient/zero states, blocker-first summaries, and repeated not-final-tax-payable comparison labels. |

### Decision-log additions from Phase 2C

| Decision | Objection addressed | Resolution and rationale |
|---|---|---|
| Progressive disclosure supplements expert grids | UA-1 | Evidence requirements remain unchanged while simple engagements see only applicable work. |
| Source, normalised value, origin, and review state remain distinct | UA-2, UA-5 | Users can calibrate trust without mistaking transformation or AI assistance for approval. |
| Missing facts and substantive conclusions use separate statuses | UA-3, UA-9 | Insufficient evidence cannot be confused with zero, ineligibility, or successful review. |
| Human evidence support and treatment decisions are separate | UA-4 | Citation existence cannot become a proxy for substantive correctness. |
| Recovery is explicit and role-aware | UA-6–8 | Users can understand stale scope, authority, conflicts, retries, and next actions without silent loss. |

## Phase 3 — Integration and arbitration

**Disposition: APPROVED (revision 0.4).** The Integrator/Arbiter upheld all 59 Primary Designer dispositions and found no unresolved design conflicts. Understanding Lock, reviewer invocation, objection resolution, and Decision Log criteria were met. Approval was for implementation planning only, not tax-rule correctness, security, feasibility-gate passage, or production readiness.

The Arbiter identified two editorial issues: the stale “pending” status corrected by this entry, and a minor title-wording mismatch that did not affect the substance of Skeptic 43’s resolution.

## Phase 4 — User-directed Release 1 amendment

The user subsequently required a thinner first release, browser-first proof, trial-balance-first input, independent AI feasibility, client-management treatment acceptance, granular staleness, database RLS, pgvector isolation/recall controls, compliance mapping, and back-testing.

The contract is recorded in `docs/release-1.md`; current-source observations are in `docs/research.md`.

**Arbiter disposition: APPROVED.** The Release 1 contract is internally consistent, narrower without misleading coverage claims, and suitable for implementation planning. Tax, legal, security, and production validation remain separate gates.
