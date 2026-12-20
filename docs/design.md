# Australian Tax Reconciliation Platform — Proposed Design

- **Date:** 2026-12-06
- **Revision:** 0.4 — Skeptic, Constraint Guardian, and User Advocate objections incorporated
- **Status:** APPROVED for implementation planning by the independent Integrator/Arbiter after sequential Skeptic, Constraint Guardian, and User Advocate reviews. This is not a tax-validated, security-validated, feasibility-passed, or production-validated design.
- **Review log:** `docs/design-review.md`
- **Release 1 override:** `docs/release-1.md` — approved narrower contract for the first deterministic browser-first release

## 1. Product intent

Build a connected Australian tax-reconciliation platform for small, medium, large, and global private/public businesses and independent audit teams.

The platform will:

- Capture organisation, entity, group, income-period, financial statement, note, and source-document information.
- Reconcile accounting profit/loss to taxable income/loss through traceable add-backs and deductions.
- Assist eight common adjustment categories: accounting depreciation, tax depreciation, fines and penalties, entertainment, leave provisions, prepayments, accounting disposal gains/losses, and taxable disposal gains/losses.
- Support reviewed other adjustments where required. The eight categories are not represented as an exhaustive Australian tax-reconciliation ruleset.
- Assess Base Rate Entity (BRE) eligibility for an applicable period and compare corporate rate treatment without confusing rate eligibility with taxable-income arithmetic.
- Give auditors portfolio summaries, full detail, source evidence, modification, approval, rejection, comments, and attributed decision history.
- Use first-party Rust code for the application, agents, RAG, embeddings, and model serving on controlled infrastructure.
- Treat AI output as evidence-linked proposals requiring human review, never autonomous tax treatments or auditor decisions.

## 2. Technical boundary of “Rust”

All first-party desktop, backend, domain, worker, agent, retrieval, and model-serving code is Rust. Self-hosted model inference uses a Rust serving layer, targeted for Candle after feasibility testing.

Third-party infrastructure and runtimes—including PostgreSQL/pgvector, S3-compatible storage, operating-system webviews, GPU drivers, and native acceleration libraries—are explicit dependencies. The design does **not** claim a literal all-Rust runtime. If “entirely Rust” is intended to prohibit those dependencies, the selected architecture does not satisfy that requirement and must be reopened.

No confidential financial content is sent to an external model API.

## 3. Users and organisational access

### Business users

Business preparers and viewers manage entity and group details, financial statements, supporting schedules, documents, reconciliation inputs, BRE evidence, validation, submission, and auditor queries.

### Audit users

Auditors, audit managers, and partners review authorised engagements, inspect evidence, request information, modify proposals with reasons, approve or reject treatments, review BRE outcomes, and export working papers.

### Organisation and engagement model

A client organisation and an audit firm are separate organisations; they are not forced into one ambiguous tenant.

- An engagement is owned by a client organisation.
- An auditor organisation receives an explicit, time-bounded engagement grant.
- Users receive roles within their organisation and engagement-specific assignments.
- Authorisation evaluates the principal, organisation, engagement grant, role, action, and record state.
- Every data query and object/retrieval access is constrained to authorised engagement identifiers.
- Cross-engagement group evidence requires an explicit additional grant.

Derived documents, embeddings, caches, staging proposals, and exports inherit the source engagement’s access policy. Revocation prevents new authorised views and invalidates server-side cached views. Already downloaded exports cannot be revoked; they are logged and watermarked.

Infrastructure, security, and key-administration duties are separated. Privileged content access requires just-in-time elevation and audited break-glass procedures. Policy alone is not claimed to prove that administrators or colluding operators can never access content.

### Review authority

- Authors cannot approve their own submission where four-eyes review is required.
- Configurable authority rules determine which roles may approve particular engagements or amounts.
- A later lower-authority decision cannot override a required higher-authority decision.
- Rejection or a request for information returns the relevant group to a non-approved state.
- Materiality policies may set workflow thresholds but cannot preserve an approval after its underlying facts change.

## 4. Scope boundaries

### First-release non-goals

- ATO lodgement.
- General-ledger, payroll, or practice-management replacement.
- Franking/imputation-rate determination from dividends or current-year BRE status.
- Unsupervised filing-ready tax advice or autonomous auditor sign-off.
- Training a foundation model from scratch.
- Automatic coverage of every possible Australian tax adjustment.

Dividends paid remain source information only in this release.

## 5. Periods, entities, and groups

An income period has explicit start and end dates, period type, and rule-selection metadata. It supports standard years, substituted accounting periods, short/long transitional periods, incorporation, and cessation. Comparative periods carry their own dates and compatibility/restated status; a year-end label alone cannot select a rule pack.

The model distinguishes:

- Legal/statutory entities.
- Tax residency and taxable-entity status.
- Accounting groups and accounting eliminations.
- Tax-consolidated groups and their separate membership/allocation semantics.
- BRE eligibility.
- Small-business and other concession classifications required by particular adjustment rules.

BRE is never used as a proxy for another legal or concession status. Each adjustment and loss has a taxable-entity owner. Accounting consolidation entries cannot silently become tax adjustments.

## 6. Financial input model

### Company and group background

Capture legal/display names, entity and group relationships, period dates, business description, size, locations, private/public status, financial statements, ownership/control evidence, annual turnover, aggregated-turnover support, and BRE income classifications.

### Income statements

Each statement identifies entity, period, accounts, notes, current/comparative amounts, currency/unit basis, and source references.

The extensible catalogue includes:

- Sales, cost of sales, purchases, consultancy fees, wages, superannuation, and overtime meals.
- Gross profit and gross profit margin.
- Other income, including interest, FBT reimbursements, and accounting disposal gains/losses.
- Accounting fees; advertising/promotion; borrowing-cost amortisation; bad debts; bank fees; body corporate fees; bookkeeping; bonuses; computer expenses; consumables/small tools; depreciation; donations; electricity/gas; entertainment; FBT expenses; fees/permits; filing fees; fines/penalties; vehicle/equipment hire; insurance; legal expenses; annual and long-service leave; merchant fees; motor vehicles; office supplies; postage; rates/taxes; rent; repairs/maintenance; security; staff amenities; training/welfare; subscriptions/memberships; telephone; travel/tolls; uniforms; water charges; Workcover; and gifts.
- Total income/expenses, profit/loss before tax, dividends paid, and supporting notes.

### Balance sheets and notes

Capture current/non-current assets and liabilities, totals, net assets, equity, comparative values, and supporting schedules. Notes cover significant accounting policies, income tax, property/plant/equipment, receivables, payables, employee benefits, cash, revenue recognition, GST, GST payable, other payables, hire-purchase liabilities, employee provisions, and prepayments.

Unusual accounts remain explicit; they cannot be silently discarded or forced into an unsuitable category.

## 7. Monetary, unit, GST, and sign contracts

### Money and units

Every monetary value stores:

- Original amount and original sign presentation.
- Currency and source-unit scale, such as dollars or thousands.
- Normalised precision decimal value.
- Engagement currency and FX conversion basis/rate/date where conversion is required.
- Rounding policy and source.

Calculations retain unrounded values until defined statement, adjustment, and tax rounding boundaries. Display rounding never becomes a calculation input. Mixed currencies or unresolved unit scales block finalisation.

### GST

Statements and accounts record whether amounts are GST-inclusive, GST-exclusive, outside GST, or mixed/restricted-credit treatment. Import normalisation and GST control accounts are checked for consistency. Unresolved mixed bases block submission rather than being silently normalised.

### Canonical signs

Original source signs are preserved for display and audit. Normalisation follows a section-aware contract:

- Income/gain amounts are positive in their normal state; losses/contra income are negative.
- Expense amounts are positive magnitudes in their normal state; credit balances are negative and require review.
- Balance-sheet contra balances are negative relative to their section’s normal balance.
- Adjustment `amount` is nonnegative and `direction` is separately `add_back` or `deduction`.
- The signed tax effect is `+amount` for an add-back and `−amount` for a deduction.
- A correction reverses the original operation; it does not rely on an ambiguous negative amount.

Statement profit is total income minus total expenses under the canonical contract. Imported parentheses, debit/credit columns, and section mappings are validated before values enter staging.

## 8. Completeness and statement validation

Every source and manual account receives one disposition:

1. Included in accounting profit with its tax treatment.
2. Explicitly excluded with a reason and rule/version reference.
3. Unresolved.

Submission and approval require complete account disposition, reconciled statement totals, and no unresolved amounts. A mathematically balanced bridge is insufficient if amounts have disappeared through unmapped accounts.

Validation covers note references, totals, cross-footing, comparative columns, units, signs, currency, GST basis, and duplicate/overlapping evidence. Spreadsheet imports identify formulas versus cached values, stale external links, hidden sheets, merged cells, and locale-sensitive values. File-format support is not treated as proof that extracted values are reliable.

## 9. Reconciliation model

Canonical bridge:

> Taxable income before brought-forward losses = accounting profit/loss before tax + add-backs − deductions

Prior-year ordinary losses, capital losses, offsets, and final tax payable are separate typed steps. Capital losses are never inserted as generic deductions. Year-specific rules determine permissible ordering and application; unsupported scenarios stop before a final after-loss result rather than producing a legally dubious total.

### Adjustment groups and components

Related legs form an atomic `AdjustmentGroup`. For example:

- Accounting depreciation add-back plus tax depreciation deduction.
- Accounting disposal reversal plus the applicable typed tax disposal component(s).
- Deductible and non-deductible entertainment components.

Each component has its own amount, direction, classification, evidence, facts, and rule version. Classification is component-specific and may include permanent, timing, capital, or non-assessable treatment.

A group must be complete and internally consistent before review. Related legs cannot be independently approved into an incomplete bridge. A reviewer decision applies to the whole group or returns the entire group for correction.

### Opening and closing continuity

The opening position must reconcile to the previously approved closing snapshot or an explicitly reviewed restatement. Restatements create new revisions and explain the difference. Unapproved prior periods, changed mappings, and duplicated reversals block automatic timing-difference rollover.

### Duplicate prevention

Technical idempotency handles retries. Separate semantic controls identify repeated uploads, revised scans of the same evidence, repeated agent runs, and multiple documents supporting the same amount. Source/run correlation keys and overlap warnings require human resolution before approval.

## 10. Required supporting schedules and common adjustments

Calculators declare their required facts. Missing facts produce unresolved or insufficient-evidence results, not inferred precision.

### Accounting and tax depreciation

Tax depreciation requires an asset-level schedule with acquisition/disposal dates, cost, opening adjustable value, method, effective life, business-use proportion, concession eligibility, and other year-specific inputs. Without these facts, a user may enter an evidence-linked manual amount, but it cannot be labelled system-calculated.

Accounting depreciation and tax depreciation remain separate legs of one group.

### Fines and penalties

A factual schedule records the legal character of the amount and supporting evidence. Account labels alone do not determine deductibility. Only the rule-supported non-deductible component is added back.

### Entertainment and FBT

Supporting facts may include attendees, purpose, staff/client relationships, meal-entertainment status, FBT treatment, and related reimbursement/expense records. Partial components are explicit; narrative guesses cannot become precise deductions automatically.

### Leave provisions

Leave calculations require provision movements and eligible payment dates/amounts. Statement balances alone are insufficient. The group reconciles opening/closing provisions and paid amounts under the applicable-year rules.

### Prepayments

Prepayment schedules record expenditure, payment date, service period, opening balances, eligible incurrence, and applicable concession/status facts. Timing is not inferred solely from comparative balances.

### Asset disposals

The accounting gain/loss is reversed with the correct sign. Tax recognition is separated into typed calculations for:

- Capital disposals.
- Depreciating-asset balancing adjustments.
- Revenue-asset disposals.

Their cost, loss, reconciliation, and BRE passive-income inputs are not conflated. A grouped display may summarise them, but their legal types remain distinct.

### Other adjustments

Accounts such as superannuation, borrowing costs, bad debts, legal expenses, repairs, and donations may require treatment outside the eight assisted categories. Reviewed other-adjustment groups handle these without misclassification or omission.

## 11. BRE and corporate-rate comparison

BRE assessment uses versioned statutory tests and explicit schedules for:

- Entity and residency eligibility.
- Aggregated turnover, including entity-by-entity ordinary-income classification, GST treatment, connected entities, affiliates, indirect control, foreign entities, and relationship changes during the period.
- BRE passive income and the applicable assessable-income denominator.
- Distribution look-through and underlying character evidence where required.

Accounting amounts are not assumed to equal statutory tax amounts. Unresolved classifications, missing group members, or missing distribution evidence produce `insufficient_evidence`.

The three outcomes are `eligible`, `ineligible`, and `insufficient_evidence`. Every outcome is bound to a fact/rule snapshot and is separately reviewable.

A corporate-rate comparison uses the same reviewed reconciliation and BRE snapshot to show applicable rates and assumptions. BRE does not change the accounting-to-tax bridge. The comparison is not final tax payable and does not silently apply losses or offsets. Any relevant change marks both the reconciliation approval and comparison stale.

## 12. Approval binding and history

An approval binds to a manifest containing exact statement, supporting-schedule, evidence, adjustment, period, and rule-version digests. Any relevant edit, source replacement, new derivation, or rule-version change automatically makes the approval stale. There is no discretionary materiality exception that leaves a stale approval appearing current.

Revisions are attributed and append-only at the application layer. Source objects use versioning/object lock where supported, signed upload manifests, and restricted administration. Audit administration is separated from routine content administration, with periodic integrity verification.

These controls are described as **tamper-evident**, not mathematically immutable or proof against all privileged attackers. Retention schedules are artifact-specific. Legal holds override ordinary deletion according to approved policy; deletion and organisation exit produce explicit export/tombstone behavior rather than silently breaking working-paper history.

An approved lifecycle matrix covers original object versions, extracted text, OCR output, embeddings, indexes, caches, staging proposals, run manifests, exports, replicas, audit records, and backups. It specifies access while deletion is pending, legal-hold precedence, physical-erasure versus access tombstoning, maximum backup-erasure lag, restoration behavior, and deletion verification. Restores must reapply valid deletion tombstones so deleted derivatives are not resurrected; retained backups become inaccessible through ordinary production access after deletion even where physical backup erasure occurs only through scheduled expiry.

## 13. Architecture

### Client

Dioxus provides the Rust desktop UI and a possible browser path. A Milestone 0 proof must demonstrate complex-grid performance, accessibility, desktop integration, and deployment. Failure returns the UI decision to the user rather than silently switching frameworks.

### API and domain

An Axum modular monolith contains identity/organisation access, engagements, statements, schedules, documents/evidence, adjustments, reconciliation, BRE, review/exports, agents/retrieval, and audit modules.

A standalone Rust domain crate owns money, signs, periods, adjustments, calculations, and rule interfaces without UI, network, database, or AI dependencies.

### Data and jobs

PostgreSQL stores transactional records and pgvector embeddings. S3-compatible encrypted object storage retains versioned originals and derived documents. A transactional outbox and durable idempotent jobs coordinate asynchronous processing.

Cross-store manifests link originals, derivatives, metadata, indexes, and approvals. Object finalisation verifies content before metadata becomes available. Indexes are rebuildable. Restore procedures check cross-store consistency, reconcile orphans, and quarantine affected approvals until validated.

Stateless APIs scale behind a load balancer. Ingestion/OCR, embeddings, and model inference scale independently. Model access uses a versioned internal interface. Database changes follow expand/migrate/contract practices.

Independent scaling is paired with shared-resource protection: per-tenant and per-workload concurrency quotas, bounded queues, timeouts, memory/CPU/storage limits, separate database connection/capacity pools, and explicit backpressure. Admission control rejects or defers excess AI work before it exhausts shared PostgreSQL, object-storage, network, or queue capacity. Critical manual routes have reserved capacity. Overload tests must demonstrate bounded queues and continued critical-route SLO compliance at and beyond admitted AI capacity.

## 14. Ingestion, RAG, and agents

Pipeline:

> upload → quarantine/type/malware checks → immutable source revision → text/table extraction → OCR if needed → structural validation → staged candidates → embeddings → evidence index

All malware scanning, extraction, parsing, and OCR executes inside least-privilege isolated workers with no confidential-network egress and no ambient cloud credentials. Workers enforce file-size, page-count, image-dimension, decompression-ratio, CPU, memory, process, and wall-clock limits. Only validated derived artifacts cross the containment boundary. Malicious-parser exploits, decompression bombs, pathological OCR inputs, and resource-exhaustion cases are mandatory release tests.

Pages, rows, headings, notes, units, signs, and bounding boxes are preserved where supported. Table validation handles merged cells, continued tables, parentheses negatives, debit/credit columns, note references, comparative columns, and cross-footing. Uncertain structure requires visual confirmation before candidate acceptance.

Retrieval combines financial-meaning chunks, PostgreSQL full-text search, permission-filtered pgvector similarity, and reranking. Entity, period, document revision, and engagement grants are mandatory filters.

Bounded Rust state-machine agents handle extraction, mapping, adjustment proposals, BRE evidence collection, and missing-evidence explanations. Agents write only to staging and cannot modify canonical or approved records.

### Evidence verification

A citation stores document revision, page/region where available, exact extracted text, content hash, and entity/period linkage. Runtime checks verify that the quoted evidence exists and belongs to the correct engagement/entity/period.

A structurally valid citation is not represented as proof of semantic support. Contradictory evidence is retained and surfaced, and a reviewer must confirm that evidence supports the amount and legal classification.

### Run manifests and confidentiality

Each run records source revisions, OCR/parser versions, prompts, tool schemas, model-weight and tokenizer digests, preprocessing settings, retrieval corpus/index revision, retrieved candidates, runtime configuration, and actual inputs/outputs. This supports explanation and replay; bitwise deterministic GPU output is not falsely guaranteed.

Model weights, tokenizers, parsers, and runtime artifacts require independently verified hashes and provenance, licence and vulnerability approval, and safe weight formats before loading. Remote-code execution mechanisms and unpinned dynamic downloads are prohibited. Where replay is claimed, immutable references and retained copies of every required artifact are kept for the manifest retention period, and historical restoration/replay is tested rather than inferred from a digest.

Operational logs contain metadata and correlation IDs, not financial content. Restricted audit records contain necessary before/after values with controlled access. Full agent manifests live in the protected evidence store, not ordinary logs, and have explicit retention policy.

Uploaded content is untrusted. Agent tasks isolate document instructions from system instructions, label generated narratives, and show source evidence before AI explanations. Staging limits direct writes but cannot eliminate poisoned proposals or reviewer deception; this residual risk requires reviewer training and source-first UI.

## 15. Application experience

The original professional accounting-workpaper UI uses neutral navy, slate, and teal, aligned numeric grids, keyboard navigation, accessible contrast, and restrained status colours. It draws on MYOB/Xero-style clarity without copying vendor or Big Four branding.

### Applicability and completion flow

An applicability-driven flow progressively reveals only relevant schedules and conditional fields. Every schedule explains why it applies and labels inputs required, conditionally required, or optional. Simple engagements do not inherit the apparent workload of complex groups.

A preparer receives both an exception-oriented completion checklist and the full expert grid on demand. Partial drafts are preserved. The checklist states precisely what remains before calculation, submission, and approval without weakening evidence requirements. Detailed schedules are available for specialists but are not forced into the initial path.

### Business screens

- Engagement dashboard prioritising completion blockers and auditor queries.
- Entity/group background and applicable BRE schedules.
- Statements, notes, mappings, supporting schedules, and documents.
- Reconciliation and adjustment groups.
- Validation, submission, and auditor-query responses.

Manual entry, spreadsheet paste, CSV/XLSX import, and assisted extraction are supported. Imported values and uncertain structures require review.

### Amount entry and normalisation

The source amount remains visible exactly as evidenced, including source sign/parentheses, unit, currency, and GST basis. The normalised value is separately labelled so users do not mistake conversion for alteration.

An adjustment is expressed in plain language—such as “Add back $1,000” or “Deduct $1,000”—beside its signed bridge effect. Incompatible amount/direction combinations produce inline guidance with an example rather than silent sign reversal. Rounded display totals are labelled, and the UI never implies that displayed rounded values drive calculations.

### Status and origin vocabulary

Statuses use consistent text and icons in dashboards, detail views, queries, and exports; colour is never the only indicator. The experience distinguishes:

- Draft, saved, processing, and action-required work.
- Unreviewed, accepted, modified, rejected, and stale review states.
- Missing facts, extraction defects, validation failures, unsupported periods/scenarios, and substantive ineligibility.
- `Eligible`, `ineligible`, and `insufficient_evidence` BRE outcomes.

Unknown or insufficient evidence never renders as zero, blank, “N/A,” or a successful numeric result. Each blocker states what is missing or failed, where it can be resolved, who can resolve it, and which action it blocks.

Every value carries persistent origin and review labels: manual, imported, OCR-assisted, AI-proposed, or deterministic calculation. Where applicable, calculation status explicitly says “manual evidence-linked; not system-calculated.” Labels survive in grids, history, and working-paper exports. AI proposals are unaccepted by default and cannot approve themselves, including after production AI quality gates pass.

### Auditor review

Auditor screens provide a filterable authorised portfolio, a summary with completion blockers/exceptions/missing evidence, complete statements and schedules, the reconciliation and BRE comparison, document history, and attributed working-paper export.

Proposal review is source-first:

1. Original source context, page/region, sign, and units.
2. Extracted values and proposed treatment beside the source.
3. Contradictions and missing facts at equal prominence.
4. Deterministic rule/version/calculation details separated from clearly subordinate AI-generated interpretation.

The reviewer separately confirms that evidence supports the amount/classification and then accepts, modifies, or rejects the treatment. No citation-valid badge or default-selected approval represents substantive correctness. Concise run information is routine; full manifests are available on demand.

Before a group decision, all component legs and their bridge effect are visible. Modification creates a new revision, identifies the modifier as author of the changed treatment, and displays the resulting four-eyes/authority requirement. Rejection or RFI text identifies the precise correction or missing evidence while making clear that the whole group returned. Queries deep-link the group, response, replacement evidence, and subsequent change comparison. Disabled actions explain why, identify the eligible next role, and describe resubmission scope.

### Stale approvals and recovery

A stale-approval view shows the previous approver/time, exactly which statement, fact, evidence, derivation, or rule version changed, a before/after comparison, affected adjustment groups/reconciliation/BRE/rate comparison, and required re-review authority. Prior approval remains visible only as clearly labelled history. Portfolio and export statuses reflect the same stale state.

User-facing job states distinguish saved, processing, action-required, and failed. Errors state what happened, what is blocked, whether retry/resume is safe, the next action, and a support correlation ID where needed. Entered work and source context are preserved. Deferred work is never shown complete, and AI degradation explicitly confirms that manual accounting remains available.

Concurrency conflicts show competing changes and require an explicit choice without silently discarding either version. Retry, resume, and recovery actions show subsequent revalidation outcomes.

### Summaries and exports

Each metric has a plain-language definition, formula or denominator, and as-of snapshot. Summary counts reconcile to filtered detail and distinguish not reviewed and insufficient evidence from zero exceptions. Unlabelled traffic-light risk indicators are prohibited.

Every corporate-rate comparison, including exports, repeats that it is **not final tax payable** and does not apply losses or offsets. Exports identify generation time and source/review snapshot, preserve unresolved/insufficient/stale statuses, and state that current status must be checked in the application. Previously exported files are not represented as currently approved after later changes.

## 16. Security, deployment, and reliability

Enterprise OIDC/MFA and desktop PKCE are assumed. Desktop tokens use the operating-system credential vault. TLS, managed encryption keys, encrypted backups, protected object storage, rate limits, and health checks are mandatory.

Production deployment requires evidence for:

- Region-pinned compute, storage, backup, identity, and support services.
- A reviewed subprocessor and external-service inventory.
- Network egress allow-listing; confidential content cannot leave approved boundaries.
- Local/approved-boundary OCR and malware processing.
- Separation of infrastructure, security, and key administration.
- Backup restoration and cross-store consistency validation.

Australian residency is a mandatory production policy for this design, not merely a default that can be silently relaxed. Any exception requires explicit user/governance approval.

Reliability controls include idempotency, optimistic concurrency, outbox processing, bounded retries, dead-letter queues, and actionable exception states. AI failure does not block manual accounting. Proposed recovery targets are 15-minute RPO and four-hour RTO, subject to workload/infrastructure validation and restore drills.

Before performance sign-off, a signed SLO specification must enumerate critical routes and dependencies, SLI measurement rules and exclusions, availability/error targets, p95/p99 latency targets, throughput, asynchronous admission/queue-wait/completion targets, and recovery behavior. The proposed 99.9% target is not considered committed until that specification is approved. Interactive reranking and every required online dependency remain inside interactive measurements; they cannot be reclassified as asynchronous to avoid an SLO.

A signed workload envelope—concurrency, tenants, documents, index size, request mix, and data volumes—defines test input, while separate pass/fail thresholds define acceptance. Load, soak, overload, and degraded-AI tests must prove both the route SLOs and the asynchronous processing targets. Critical manual workflows must remain within SLO during AI saturation and failure.

## 17. Verification and release gates

### Deterministic verification

- Unit and golden tests for arithmetic, signs, units, GST, losses, rounding, timing/permanent components, opening balances, all eight categories, and other adjustments.
- Reviewed cases across entity sizes, private/public entities, subsidiaries, tax/accounting groups, comparative periods, partial deductibility, leave, prepayments, and disposal types.
- Property tests for sign safety, complete account disposition, atomic groups, stale approvals, idempotency, duplicate handling, and reconciliation totals.
- BRE tests for turnover/passive-income boundaries, connected/affiliated entities, distributions, foreign entities, missing facts, and unsupported periods.
- Integration tests for organisation/engagement grants, revocation, concurrency, outbox recovery, object access, and approval/reopening.

### AI acceptance gates

A representative, human-labelled corpus covers document types, layouts, entity sizes, periods, scan quality, and edge cases, with a hidden holdout set. Evaluation measures exact numeric extraction, sign/unit accuracy, account mapping, citation correctness, semantic support review, contradiction handling, abstention, duplicate detection, and prompt-injection resistance.

Results are severity-weighted and reported with confidence intervals. Tax and engagement owners must sign explicit per-document-class thresholds before assisted production rollout. Until then, AI is preview-only and every value requires human acceptance. No model can autonomously approve a number, BRE result, or reconciliation.

### Non-functional gates

Parser fuzzing, dependency/security scanning, tenant-isolation testing, penetration testing, accessibility, model/OCR benchmarks, restore drills, revocation tests, and workload-specific load tests are release blockers where applicable.

## 18. Delivery sequence

0. **Feasibility gates:** select the initial income period, representative anonymised cases, workload/SLO envelope, deployment boundary, and Dioxus grid proof. A signed Candle/OCR matrix identifies exact models and artifacts, target hardware, quality thresholds, memory, throughput/concurrency, and licence acceptance. Failure stops dependent AI rollout and returns the model-serving decision to the user; an external API or non-Rust serving substitute cannot be adopted silently. Manual accounting may proceed independently. Before procurement, measured minimum/expected/peak cost envelopes must include idle and redundant GPU capacity, OCR, storage/manifest growth, indexes, backup/restore, and operations effort. An approved cost ceiling per document or completed engagement and budget alerting are mandatory. No broad procurement or production claim precedes these gates.
1. **Foundation:** workspace, ADRs, design tokens, threat model, CI, and reproducible development environment.
2. **Deterministic core:** periods, money/signs, account disposition, supporting schedules, eight assisted categories plus other adjustments, reconciliation, BRE interfaces, and tests.
3. **Connected application:** organisation/engagement access, persistence, documents, Dioxus workflows, digest-bound review, and exports.
4. **Evidence automation:** validated ingestion/OCR, retrieval, Candle inference, bounded agents, staged proposals, citations, manifests, and evaluation.
5. **Representative validation:** prove tax-reviewed end-to-end engagements before expanding document classes and entity breadth.
6. **Production hardening:** scale, security, restoration, accessibility, rule/model sign-off, pilot, and phased rollout.

Unsupported periods and unverified treatments are blocked rather than mapped to the nearest rule pack.

## 19. Decision log

| Decision | Alternatives/objections considered | Resolution and rationale |
| --- | --- | --- |
| Connected client-server | Local exchange; auditor-only desktop | Shared workflows with explicit organisation/engagement access |
| Self-hosted Rust model serving | External API; hybrid routing | Confidentiality on controlled infrastructure |
| Firm-wide architecture target | Pilot/small-team targets; unquantified scale claims | Design for scale but require a signed workload envelope |
| Dioxus and modular Axum | Leptos/Tauri; Slint; microservices | One first-party Rust UI stack, subject to a grid/accessibility feasibility gate |
| Deterministic tax domain | LLM-calculated treatments | Reproducible rules with unresolved states |
| Eight assisted plus other adjustments | Treating eight as exhaustive | Complete account disposition without false coverage claims |
| Fact schedules for calculations | Infer from labels/totals | Required statutory facts and insufficient-evidence outcomes |
| Atomic adjustment groups | Independent approval of related legs | Component classification with complete-group review |
| Digest-bound approvals | Materiality-based retention of approval | Any relevant change makes approval stale |
| PostgreSQL/pgvector and object storage | Separate vector DB; database-only documents | Transactions with cross-store consistency controls |
| Bounded staged agents | Autonomous direct-write agents | Evidence, source verification, and human review |
| Tamper-evident history | Calling hashes append-only proof | Object/version controls, separated administration, and integrity checks |
| First-party Rust boundary | Literal all-runtime Rust claim | Accurate scope with explicit third-party dependencies |
| Feasibility before broad rollout | Build full breadth immediately | Model, OCR, UI, deployment, and representative tax proof gates |
| Production constraints are measurable gates | Unbounded AI work; unsigned SLOs; digest-only model trust; unspecified lifecycle/cost | Signed SLO/cost envelopes, admission control, isolated workers, trusted retained artifacts, and full lifecycle controls |
| Source-first progressive UX | Uniform schedules; citation badges; hidden origin/status; ambiguous recovery | Applicability-driven completion, persistent provenance/status, separate evidence/treatment review, and explicit recovery |

The detailed objection-by-objection record is maintained in `docs/design-review.md`.

## 20. Key residual risks and open gates

- Tax treatment remains fact- and period-specific and requires qualified specialist approval.
- OCR, spreadsheet semantics, and complex tables will produce errors; source comparison remains mandatory.
- Candle model coverage, OCR quality, GPU capacity, licences, and throughput are unproven until Milestone 0.
- Firm-wide isolation and operational security require independent testing and deployment evidence.
- The Dioxus financial-grid decision remains conditional on its proof of concept.
- Cross-store recovery, revocation of derived data, and exported-document control require operational validation.
- Initial rule period, representative corpus, identity provider, deployment environment, GPU inventory, and workload envelope remain explicit implementation gates.
