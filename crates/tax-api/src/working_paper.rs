use crate::{
    error::ApiError,
    repository::{DemoEngagement, TRIAL_BALANCE_DEPENDENCY_KEY},
    views::{adjustment_group_dto, trial_balance_dto},
};
use chrono::Utc;
use serde::Serialize;
use tax_contracts::{
    AUTHENTICATED_POSTGRESQL_MODE, AdjustmentDirectionDto, BreAssessmentDto, DRAFT_RULE_WARNING,
    DispositionStatusDto, NOT_FINAL_TAX_PAYABLE_WARNING, ReconciliationResponse,
};
use tax_domain::company_rules::company_rule_packs;

const HEADERS: [&str; 12] = [
    "record_type",
    "key",
    "amount",
    "source",
    "disposition",
    "origin",
    "review_state",
    "dependency_key",
    "dependency_revision",
    "rule_version",
    "details",
    "warning",
];

pub fn generate(
    engagement: &DemoEngagement,
    reconciliation: &ReconciliationResponse,
) -> Result<String, ApiError> {
    let metadata = &reconciliation.local_development;
    let (authentication, persistence_details, snapshot_source) = if metadata.mode
        == AUTHENTICATED_POSTGRESQL_MODE
    {
        (
            "authenticated",
            "Authenticated OIDC sessions with PostgreSQL/RLS persistence; not production-hardened.",
            "current PostgreSQL/RLS persisted state",
        )
    } else {
        (
            "unauthenticated",
            "In-memory local demo; no production authentication or persistence.",
            "current in-memory demo state",
        )
    };
    let mut rows = Vec::new();
    let period = engagement.scope.period;
    let bre = &reconciliation.bre_assessment;
    let rule_pack = company_rule_packs()
        .iter()
        .find(|rule_pack| rule_pack.bre_rule_version() == bre.rule_version)
        .ok_or_else(ApiError::internal)?;
    rows.push(vec![
        "metadata".to_owned(),
        "generated_at_utc".to_owned(),
        Utc::now().to_rfc3339(),
        "demo".to_owned(),
        String::new(),
        "deterministic_calculation".to_owned(),
        "generation_snapshot".to_owned(),
        String::new(),
        String::new(),
        String::new(),
        "Generation time for this CSV snapshot; check current status in the application."
            .to_owned(),
        metadata.warning.clone(),
    ]);
    rows.push(vec![
        "metadata".to_owned(),
        "mode".to_owned(),
        metadata.mode.clone(),
        "demo".to_owned(),
        String::new(),
        "deterministic_calculation".to_owned(),
        authentication.to_owned(),
        String::new(),
        String::new(),
        String::new(),
        persistence_details.to_owned(),
        metadata.warning.clone(),
    ]);
    rows.push(vec![
        "metadata".to_owned(),
        "generation_snapshot".to_owned(),
        format!(
            "trial-balance-revision={};adjustment-groups={};bre-status={}",
            engagement.trial_balance_revision,
            engagement.groups.len(),
            enum_text(&bre.status)
        ),
        snapshot_source.to_owned(),
        String::new(),
        "deterministic_calculation".to_owned(),
        if reconciliation.validation_errors.is_empty() {
            "approved".to_owned()
        } else {
            "draft".to_owned()
        },
        TRIAL_BALANCE_DEPENDENCY_KEY.to_owned(),
        engagement.trial_balance_revision.to_string(),
        bre.rule_version.clone(),
        "Source and review snapshot used to generate this working paper.".to_owned(),
        DRAFT_RULE_WARNING.to_owned(),
    ]);
    rows.push(vec![
        "metadata".to_owned(),
        "scope".to_owned(),
        format!(
            "private_company|standalone|{}..{}|AUD",
            period.start, period.end
        ),
        "Release 1 demo".to_owned(),
        "fixed_demo_scope".to_owned(),
        "deterministic_calculation".to_owned(),
        "current".to_owned(),
        String::new(),
        String::new(),
        String::new(),
        "Other entity, period, group, and currency scopes are unsupported.".to_owned(),
        metadata.warning.clone(),
    ]);
    rows.push(vec![
        "metadata".to_owned(),
        "trial_balance_revision".to_owned(),
        engagement.trial_balance_revision.to_string(),
        "trial-balance import".to_owned(),
        String::new(),
        "imported".to_owned(),
        "current".to_owned(),
        TRIAL_BALANCE_DEPENDENCY_KEY.to_owned(),
        engagement.trial_balance_revision.to_string(),
        String::new(),
        "Reimporting resets imported account dispositions to unresolved.".to_owned(),
        metadata.warning.clone(),
    ]);
    rows.push(vec![
        "metadata".to_owned(),
        "draft_rule_version".to_owned(),
        bre.rule_version.clone(),
        format!("{} BRE draft rule pack", rule_pack.display_name()),
        String::new(),
        "deterministic_calculation".to_owned(),
        "draft".to_owned(),
        String::new(),
        String::new(),
        bre.rule_version.clone(),
        DRAFT_RULE_WARNING.to_owned(),
        DRAFT_RULE_WARNING.to_owned(),
    ]);

    add_trial_balance_rows(engagement, &mut rows);
    add_adjustment_rows(engagement, &mut rows);
    add_bridge_rows(reconciliation, &mut rows);
    add_bre_rows(bre, &mut rows);
    add_comparison_rows(reconciliation, &mut rows);

    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    writer
        .write_record(HEADERS)
        .map_err(|_| ApiError::internal())?;
    for row in rows {
        let record_type = row.first().map_or("", String::as_str);
        let key = row.get(1).map_or("", String::as_str);
        let trusted_decimal = (0..row.len())
            .map(|index| is_trusted_decimal_cell(record_type, key, index))
            .collect::<Vec<_>>();
        writer
            .write_record(
                row.into_iter()
                    .zip(trusted_decimal)
                    .map(|(cell, trusted)| sanitise_cell(cell, trusted)),
            )
            .map_err(|_| ApiError::internal())?;
    }
    let bytes = writer.into_inner().map_err(|_| ApiError::internal())?;
    String::from_utf8(bytes).map_err(|_| ApiError::internal())
}

fn add_trial_balance_rows(engagement: &DemoEngagement, rows: &mut Vec<Vec<String>>) {
    let Some(trial_balance) = engagement.trial_balance.as_ref() else {
        return;
    };
    let trial_balance = trial_balance_dto(engagement.trial_balance_revision, trial_balance);
    for account in trial_balance.accounts {
        let disposition = match account.disposition.status {
            DispositionStatusDto::Included => format!(
                "included:{}",
                account
                    .disposition
                    .canonical_account_code
                    .unwrap_or_default()
            ),
            DispositionStatusDto::Excluded => format!(
                "excluded:{}",
                account.disposition.reason.unwrap_or_default()
            ),
            DispositionStatusDto::Unresolved => "unresolved".to_owned(),
        };
        let comparative = account
            .comparative_source_amount
            .map(|amount| amount.amount().to_string())
            .unwrap_or_else(|| "missing".to_owned());
        rows.push(vec![
            "trial_balance_account".to_owned(),
            account.account_code,
            account.current_amount.amount().to_string(),
            format!(
                "source_amount={} {}; comparative_source={}; note_reference={}; gst_basis={}",
                account.current_source_amount.amount(),
                enum_text(&trial_balance.unit),
                comparative,
                account
                    .note_reference
                    .unwrap_or_else(|| "missing".to_owned()),
                enum_text(&trial_balance.gst_basis)
            ),
            disposition.clone(),
            "imported".to_owned(),
            if disposition == "unresolved" {
                "unresolved".to_owned()
            } else {
                "resolved".to_owned()
            },
            TRIAL_BALANCE_DEPENDENCY_KEY.to_owned(),
            engagement.trial_balance_revision.to_string(),
            String::new(),
            account.description,
            String::new(),
        ]);
    }
}

fn add_adjustment_rows(engagement: &DemoEngagement, rows: &mut Vec<Vec<String>>) {
    for stored in &engagement.groups {
        let group = adjustment_group_dto(stored);
        for component in group.components {
            let signed_effect = match component.direction {
                AdjustmentDirectionDto::AddBack => component.amount.amount(),
                AdjustmentDirectionDto::Deduction => -component.amount.amount(),
            };
            rows.push(vec![
                "adjustment_component".to_owned(),
                format!("{}/{}", group.key, component.key),
                signed_effect.to_string(),
                component.evidence_reference.unwrap_or_default(),
                format!(
                    "{}|{}|{}",
                    enum_text(&component.kind),
                    enum_text(&component.direction),
                    enum_text(&component.classification)
                ),
                enum_text(&component.origin),
                enum_text(&group.review_state),
                group.dependency.key.clone(),
                group.dependency.revision.to_string(),
                String::new(),
                format!(
                    "nonnegative_amount={}; calculation_status={}; disposal_type={}",
                    component.amount.amount(),
                    enum_text(&component.calculation_status),
                    component
                        .disposal_type
                        .map(|disposal| enum_text(&disposal))
                        .unwrap_or_else(|| "not_applicable".to_owned())
                ),
                String::new(),
            ]);
        }
    }
}

fn add_bridge_rows(reconciliation: &ReconciliationResponse, rows: &mut Vec<Vec<String>>) {
    let review_state = if reconciliation.validation_errors.is_empty() {
        "approved"
    } else {
        "draft"
    };
    for (key, amount, details) in [
        (
            "accounting_profit",
            reconciliation.accounting_profit,
            "total income minus total expenses",
        ),
        (
            "add_backs",
            reconciliation.add_backs,
            "sum of nonnegative add-back components",
        ),
        (
            "deductions",
            reconciliation.deductions,
            "sum of nonnegative deduction components",
        ),
        (
            "taxable_income_before_losses",
            reconciliation.taxable_income_before_losses,
            "accounting profit plus add-backs minus deductions; losses and offsets not applied",
        ),
    ] {
        rows.push(vec![
            "bridge".to_owned(),
            key.to_owned(),
            amount.amount().to_string(),
            format!("trial-balance:{}", reconciliation.trial_balance_revision),
            "reconciliation_bridge".to_owned(),
            "deterministic_calculation".to_owned(),
            review_state.to_owned(),
            TRIAL_BALANCE_DEPENDENCY_KEY.to_owned(),
            reconciliation.trial_balance_revision.to_string(),
            String::new(),
            details.to_owned(),
            NOT_FINAL_TAX_PAYABLE_WARNING.to_owned(),
        ]);
    }
    if let Some(summary) = reconciliation.difference_summary.as_ref() {
        for (key, amount) in [
            ("permanent", summary.permanent),
            ("timing", summary.timing),
            ("capital", summary.capital),
            ("non_assessable", summary.non_assessable),
            ("net_effect", summary.net_effect),
        ] {
            rows.push(vec![
                "difference".to_owned(),
                key.to_owned(),
                amount.amount().to_string(),
                "approved adjustment components".to_owned(),
                "difference_summary".to_owned(),
                "deterministic_calculation".to_owned(),
                "approved".to_owned(),
                String::new(),
                String::new(),
                String::new(),
                "Signed classification subtotal; net effect equals add-backs minus deductions."
                    .to_owned(),
                String::new(),
            ]);
        }
    }
}

fn add_bre_rows(bre: &BreAssessmentDto, rows: &mut Vec<Vec<String>>) {
    rows.push(vec![
        "bre".to_owned(),
        "status".to_owned(),
        enum_text(&bre.status),
        "statutory BRE inputs".to_owned(),
        "base_rate_entity_assessment".to_owned(),
        "manual_evidence_linked".to_owned(),
        "assessed".to_owned(),
        String::new(),
        String::new(),
        bre.rule_version.clone(),
        format!(
            "reasons={}; missing_fields={}",
            bre.reasons.join(" | "),
            bre.missing_fields.join(" | ")
        ),
        DRAFT_RULE_WARNING.to_owned(),
    ]);
    if let Some(ratio) = bre.passive_ratio {
        rows.push(vec![
            "bre".to_owned(),
            "passive_ratio".to_owned(),
            ratio.amount().to_string(),
            "BRE passive income divided by assessable income".to_owned(),
            "display_metadata_only".to_owned(),
            "deterministic_calculation".to_owned(),
            "assessed".to_owned(),
            String::new(),
            String::new(),
            bre.rule_version.clone(),
            "Display ratio only; exact checked cross-products determine the legal threshold."
                .to_owned(),
            DRAFT_RULE_WARNING.to_owned(),
        ]);
    }
}

fn add_comparison_rows(reconciliation: &ReconciliationResponse, rows: &mut Vec<Vec<String>>) {
    if let Some(comparison) = reconciliation.prima_facie_comparison.as_ref() {
        for (key, amount) in [
            (
                "corporate_rate_percentage",
                comparison
                    .corporate_rate_percentage
                    .map(|rate| rate.amount().to_string())
                    .unwrap_or_default(),
            ),
            (
                "prima_facie_amount",
                comparison
                    .prima_facie_amount
                    .map(|amount| amount.amount().to_string())
                    .unwrap_or_default(),
            ),
        ] {
            rows.push(vec![
                "comparison".to_owned(),
                key.to_owned(),
                amount,
                "approved reconciliation and current BRE assessment".to_owned(),
                "prima_facie_comparison".to_owned(),
                "deterministic_calculation".to_owned(),
                "approved".to_owned(),
                TRIAL_BALANCE_DEPENDENCY_KEY.to_owned(),
                reconciliation.trial_balance_revision.to_string(),
                comparison.bre_rule_version.clone(),
                format!(
                    "bre_status={}; not_final_tax_payable={}; losses_applied={}; offsets_applied={}",
                    enum_text(&comparison.bre_status),
                    comparison.not_final_tax_payable,
                    comparison.losses_applied,
                    comparison.offsets_applied
                ),
                NOT_FINAL_TAX_PAYABLE_WARNING.to_owned(),
            ]);
        }
    } else {
        rows.push(vec![
            "comparison".to_owned(),
            "status".to_owned(),
            "unavailable".to_owned(),
            "current reconciliation and BRE assessment".to_owned(),
            "no_numeric_comparison".to_owned(),
            "deterministic_calculation".to_owned(),
            "blocked".to_owned(),
            String::new(),
            String::new(),
            reconciliation.bre_assessment.rule_version.clone(),
            "Approval is incomplete or BRE evidence is missing/unsupported; no numeric rate conclusion is emitted.".to_owned(),
            NOT_FINAL_TAX_PAYABLE_WARNING.to_owned(),
        ]);
    }
}

fn enum_text<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn is_trusted_decimal_cell(record_type: &str, key: &str, index: usize) -> bool {
    index == 2
        && (matches!(
            record_type,
            "trial_balance_account" | "adjustment_component" | "bridge" | "difference"
        ) || (record_type == "bre" && key == "passive_ratio")
            || (record_type == "comparison"
                && matches!(key, "corporate_rate_percentage" | "prima_facie_amount")))
}

fn sanitise_cell(value: String, trusted_decimal: bool) -> String {
    if trusted_decimal {
        return value;
    }
    let dangerous = value
        .trim_start()
        .chars()
        .next()
        .is_some_and(|character| matches!(character, '=' | '+' | '-' | '@'));
    if dangerous {
        format!("'{value}")
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::generate;
    use crate::{
        repository::{DemoEngagement, default_bre_input},
        views::bre_assessment_dto,
    };
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use tax_contracts::{LocalDevelopmentMetadata, ReconciliationResponse};
    use tax_domain::{bre::evaluate, scope::IncomePeriod};

    fn generate_for_period(start: NaiveDate, end: NaiveDate) -> String {
        let mut engagement = DemoEngagement::new();
        engagement.scope.period = IncomePeriod::new(start, end);
        engagement.bre_assessment =
            evaluate(&default_bre_input(engagement.scope)).expect("valid empty BRE input");
        let reconciliation = ReconciliationResponse {
            local_development: LocalDevelopmentMetadata::demo(),
            trial_balance_revision: 0,
            accounting_profit: Decimal::ZERO.into(),
            add_backs: Decimal::ZERO.into(),
            deductions: Decimal::ZERO.into(),
            taxable_income_before_losses: Decimal::ZERO.into(),
            difference_summary: None,
            validation_errors: Vec::new(),
            bre_assessment: bre_assessment_dto(&engagement.bre_assessment),
            prima_facie_comparison: None,
        };

        generate(&engagement, &reconciliation).expect("working paper CSV")
    }

    #[test]
    fn applicable_year_metadata_matches_each_registered_period() {
        for ((year, month, day), (end_year, end_month, end_day), display_name, rule_version) in [
            (
                (2024, 7, 1),
                (2025, 6, 30),
                "2024-25",
                "au-bre-2024-25-draft",
            ),
            (
                (2025, 7, 1),
                (2026, 6, 30),
                "2025-26",
                "au-bre-2025-26-draft",
            ),
        ] {
            let start = NaiveDate::from_ymd_opt(year, month, day).expect("valid start date");
            let end =
                NaiveDate::from_ymd_opt(end_year, end_month, end_day).expect("valid end date");
            let csv = generate_for_period(start, end);
            let records = csv::ReaderBuilder::new()
                .from_reader(csv.as_bytes())
                .records()
                .map(|record| record.expect("valid CSV record"))
                .collect::<Vec<_>>();
            let metadata = |key: &str| {
                records
                    .iter()
                    .find(|record| &record[0] == "metadata" && &record[1] == key)
                    .unwrap_or_else(|| panic!("missing metadata/{key}"))
            };

            assert_eq!(
                &metadata("draft_rule_version")[3],
                format!("{display_name} BRE draft rule pack")
            );
            assert_eq!(&metadata("draft_rule_version")[9], rule_version);
            assert_eq!(
                &metadata("scope")[2],
                format!("private_company|standalone|{start}..{end}|AUD")
            );
        }
    }
}
