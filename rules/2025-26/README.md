# 2025–26 base rate entity draft rule pack

- **Rule version:** `au-bre-2025-26-draft`
- **Tax Rule Owner:** `UNASSIGNED — production blocked`
- **Status:** Draft domain evaluator only. This is not an approved production tax rule or a lodgement conclusion.

## Official sources

The following official URLs are recorded in `docs/research.md`. The research pass could retrieve only official-page URLs and search-result excerpts, not complete direct ATO documents; the Tax Rule Owner must review the complete authorities before approval.

- ATO, company tax rate changes: https://www.ato.gov.au/tax-rates-and-codes/company-tax-rate-changes
- ATO, tax rates 2025–26: https://www.ato.gov.au/tax-rates-and-codes/company-tax-rates/tax-rates-2025-26
- ATO, Law Companion Ruling LCR 2019/5: https://www.ato.gov.au/law/view/document?docid=COG/LCR20195/NAT/ATO/00001

## Draft threshold semantics

- Aggregated turnover must be **strictly less than AUD 50,000,000**. AUD 49,999,999.99 can be eligible when every other requirement is satisfied; exactly AUD 50,000,000 is ineligible.
- BRE passive income divided by assessable income must be **less than or equal to 0.80**. Exactly 80% can be eligible; 80.0001% (ratio 0.800001) is ineligible.
- Corporate-tax-entity status, complete turnover aggregation, and complete BRE passive-income classification must all be positively confirmed.
- A known decisive failure, such as turnover at or above AUD 50,000,000 or a passive ratio above 80%, returns `Ineligible` even when unrelated evidence is missing.
- Missing required facts or incomplete aggregation/classification evidence return `InsufficientEvidence` with named `missing_fields` and reasons when no decisive failure is known.
- Zero assessable income returns `InsufficientEvidence` without attempting division or emitting a ratio, pending Tax Rule Owner treatment.
- Negative statutory amounts and BRE passive income greater than assessable income are actionable input errors, not tax conclusions.
- Only the exact 1 July 2025 to 30 June 2026 period and standalone scope are supported. Other periods and consolidated, global, or tax-consolidated scopes return `Unsupported`.
- The legal passive-income threshold is decided by exact arbitrary-precision integer arithmetic, never by a rounded division result. For passive mantissa `P` with scale `Ps` and assessable-income mantissa `A` with scale `As`, the evaluator uses `num_bigint::BigInt` to test `5 * P * 10^As > 4 * A * 10^Ps`. Equality is eligible; greater is ineligible. This is exactly equivalent to comparing `bre_passive_income * 5` with `assessable_income * 4` without fixed-width overflow or Decimal multiplication rescaling.
- `passive_ratio` is optional display metadata calculated with checked `Decimal` division. It is never used for the legal threshold decision, and an unavailable rounded ratio cannot turn a decisive exact outcome into an error.

## Required approval and golden cases

A named, qualified **Tax Rule Owner** must verify the complete official sources, threshold semantics, entity and aggregation scope, assessable-income denominator, passive-income classifications, missing-evidence behavior, and zero-denominator treatment. The owner must sign the rule pack and its golden cases, including:

1. Turnover AUD 49,999,999.99 with passive ratio exactly 80%: eligible when all facts are complete and confirmed.
2. Turnover exactly AUD 50,000,000: ineligible.
3. Passive ratio 80.0001%: ineligible.
4. Every missing required fact and each incomplete completeness confirmation: insufficient evidence with the expected field names and reasons.
5. Decisive failures coexisting with unrelated missing evidence: ineligible.
6. Zero assessable income: insufficient evidence without division by zero.
7. Negative and internally inconsistent statutory inputs: actionable errors rather than tax conclusions.
8. Unsupported periods and group scopes: unsupported rather than ineligible.

**Production promotion remains blocked until the Tax Rule Owner's golden-case sign-off is recorded.**
