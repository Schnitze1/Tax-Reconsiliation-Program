# Vera & Valenta FY2025 — Application Simulation Result

## Outcome

**BLOCKED — the current application cannot process this case.**

The submitted financial year is 1 July 2024–30 June 2025. The implemented BRE rule evaluator accepts only 1 July 2025–30 June 2026. No tax-reconciliation or BRE conclusion was produced for the document.

This is an application coverage limitation. It is not evidence that the submitted document is correct or incorrect.

## Step 1 — BRE/period evaluation

Request scope:

```json
{
  "aggregated_turnover": null,
  "assessable_income": null,
  "bre_passive_income": null,
  "corporate_tax_entity_confirmed": true,
  "aggregation_complete": true,
  "passive_income_classification_complete": true,
  "period": {
    "start": "2024-07-01",
    "end": "2025-06-30"
  },
  "group_status": "standalone"
}
```

Actual API response:

```json
{
  "mode": "local-development",
  "warning": "Local-development demo only: unauthenticated, in-memory, and not production security.",
  "draft_rule_warning": "Draft tax rules: Tax Rule Owner approval is required; not a lodgement conclusion.",
  "status": "unsupported",
  "reasons": [
    "only the 2025-07-01 to 2026-06-30 income period is supported by this draft rule"
  ],
  "missing_fields": [],
  "rule_version": "au-bre-2025-26-draft",
  "passive_ratio": null
}
```

## Step 2 — Reconciliation endpoint after the rejection

Actual response:

```json
{
  "status": 409,
  "code": "missing_trial_balance",
  "message": "Import a valid trial balance before using this endpoint.",
  "details": {
    "prerequisite": "trial_balance_import"
  }
}
```

No trial balance was imported after the period was rejected. The 409 therefore describes the simulation state, not a defect in the source document.

## Identified issues

1. **Release coverage blocker:** FY2024–25 is unsupported by the current FY2025–26-only rule pack.
2. **No validated case result:** the current tools did not evaluate the document's accounting arithmetic, eight adjustment categories, taxable income, or BRE eligibility.
3. **Alpha-readiness blocker:** a real case cannot be processed end-to-end until the applicable-year rule pack and a tax-reviewed import path for this document are available.

No manual calculations or unsupported tax conclusions were substituted for the application's output.
