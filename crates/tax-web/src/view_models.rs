use rust_decimal::Decimal;
use std::{cell::Cell, rc::Rc, str::FromStr};
use tax_contracts::{
    AdjustmentDirectionDto, BreAssessmentDto, BreStatusDto, CalculationStatusDto, CorporateRateDto,
    DecimalString, DispositionStatusDto, PeriodDto, ReconciliationResponse, ReviewStateDto,
    SourceUnitDto, ValueOriginDto,
};

pub const NOT_FINAL_TAX_WARNING: &str =
    "Not final tax payable; brought-forward losses and offsets not applied.";
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimaFacieView {
    pub rate: String,
    pub rate_kind: String,
    pub amount: String,
    pub warning: String,
}

#[derive(Clone)]
pub struct BusyTracker {
    active: Rc<Cell<usize>>,
    on_change: Rc<dyn Fn(usize)>,
}

pub struct BusyGuard {
    tracker: BusyTracker,
}

impl BusyTracker {
    #[must_use]
    pub fn new(on_change: impl Fn(usize) + 'static) -> Self {
        Self {
            active: Rc::new(Cell::new(0)),
            on_change: Rc::new(on_change),
        }
    }

    #[must_use]
    pub fn begin(&self) -> BusyGuard {
        let next = self.active.get() + 1;
        self.active.set(next);
        (self.on_change)(next);
        BusyGuard {
            tracker: self.clone(),
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn active(&self) -> usize {
        self.active.get()
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        let next = self.tracker.active.get().saturating_sub(1);
        self.tracker.active.set(next);
        (self.tracker.on_change)(next);
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SnapshotGeneration {
    latest_requested: u64,
    published: Option<u64>,
    stale: bool,
}

impl SnapshotGeneration {
    pub fn begin_refresh(&mut self) -> u64 {
        self.latest_requested += 1;
        self.latest_requested
    }

    #[must_use]
    pub fn publish(&mut self, generation: u64) -> bool {
        if generation != self.latest_requested {
            return false;
        }
        self.published = Some(generation);
        self.stale = false;
        true
    }

    pub fn fail_refresh(&mut self, generation: u64) {
        if generation == self.latest_requested {
            self.stale = true;
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn has_retained_snapshot(&self) -> bool {
        self.published.is_some()
    }

    #[must_use]
    pub fn is_stale(&self) -> bool {
        self.stale
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackKind {
    Success,
    Recovery,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFeedback {
    pub kind: FeedbackKind,
    pub message: String,
}

#[must_use]
pub fn mutation_feedback(summary: &str, refresh_published: bool) -> WorkspaceFeedback {
    if refresh_published {
        WorkspaceFeedback {
            kind: FeedbackKind::Success,
            message: summary.to_owned(),
        }
    } else {
        WorkspaceFeedback {
            kind: FeedbackKind::Recovery,
            message: "The API accepted the change, but the subsequent refresh failed or was superseded. Retained data is stale and may not include the committed change. Retry Refresh before relying on it.".to_owned(),
        }
    }
}

#[must_use]
pub fn stale_snapshot_message(has_retained_snapshot: bool) -> &'static str {
    if has_retained_snapshot {
        "STALE DATA — refresh failed; retained values may be out of date. Retry Refresh."
    } else {
        "REFRESH FAILED — no current workspace snapshot is available. Retry Refresh."
    }
}

#[must_use]
pub fn default_engagement_period() -> PeriodDto {
    PeriodDto {
        start: "2025-07-01".to_owned(),
        end: "2026-06-30".to_owned(),
    }
}

fn display_year(period: &PeriodDto) -> String {
    match (period.start.get(..4), period.end.get(2..4)) {
        (Some(start_year), Some(end_year))
            if start_year.bytes().all(|byte| byte.is_ascii_digit())
                && end_year.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            format!("{start_year}–{end_year}")
        }
        _ => "unknown".to_owned(),
    }
}

#[must_use]
pub fn income_year_label(period: &PeriodDto) -> String {
    format!(
        "Income year {} · {} to {}",
        display_year(period),
        period.start,
        period.end
    )
}

#[must_use]
pub fn draft_rules_label(period: &PeriodDto) -> String {
    format!("Draft {} rules", display_year(period))
}

#[must_use]
pub fn development_warning_for_period(period: &PeriodDto) -> String {
    format!(
        "Draft {} rules · Tax Rule Owner approval required",
        display_year(period)
    )
}

#[must_use]
pub fn overview_text(period: &PeriodDto) -> String {
    format!(
        "Review the {} workpaper from source ledger to reconciliation. Resolve blockers in order; unsupported evidence is never treated as zero.",
        display_year(period)
    )
}

#[must_use]
pub fn reconciliation_warning() -> &'static str {
    NOT_FINAL_TAX_WARNING
}

#[must_use]
pub fn format_decimal(value: &DecimalString) -> String {
    let raw = value.amount().normalize().to_string();
    let (sign, unsigned) = raw
        .strip_prefix('-')
        .map_or(("", raw.as_str()), |value| ("-", value));
    let (whole, fraction) = unsigned
        .split_once('.')
        .map_or((unsigned, None), |(whole, fraction)| {
            (whole, Some(fraction))
        });
    let mut result = String::with_capacity(raw.len() + whole.len() / 3 + 1);
    result.push_str(sign);
    for (index, character) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            result.push(',');
        }
        result.push(character);
    }
    if let Some(fraction) = fraction {
        result.push('.');
        result.push_str(fraction);
    }
    result
}

#[must_use]
pub fn format_optional_money(value: Option<&DecimalString>, currency: &str) -> String {
    value.map_or_else(
        || "Not provided".to_owned(),
        |value| format_normalised_amount(value, currency),
    )
}

#[must_use]
pub fn format_optional_ratio(value: Option<&DecimalString>) -> String {
    value.map_or_else(|| "Not available".to_owned(), format_decimal)
}

#[must_use]
pub fn format_source_amount(value: &DecimalString, unit: SourceUnitDto) -> String {
    let unit = match unit {
        SourceUnitDto::Dollars => "dollars",
        SourceUnitDto::WholeThousands => "whole thousands",
    };
    format!("{} {unit}", format_decimal(value))
}

#[must_use]
pub fn format_normalised_amount(value: &DecimalString, currency: &str) -> String {
    format!("{} {currency}", format_decimal(value))
}

#[must_use]
pub fn format_percentage(value: &DecimalString) -> String {
    format_decimal(&DecimalString(value.amount() * Decimal::from(100))) + "%"
}

#[must_use]
pub fn direction_label(direction: AdjustmentDirectionDto) -> &'static str {
    match direction {
        AdjustmentDirectionDto::AddBack => "Add-back — increases taxable income",
        AdjustmentDirectionDto::Deduction => "Deduction — decreases taxable income",
    }
}

#[must_use]
pub fn signed_effect(direction: AdjustmentDirectionDto, amount: &DecimalString) -> DecimalString {
    match direction {
        AdjustmentDirectionDto::AddBack => *amount,
        AdjustmentDirectionDto::Deduction => DecimalString(-amount.amount()),
    }
}

#[must_use]
pub fn effect_summary(direction: AdjustmentDirectionDto, amount: &DecimalString) -> String {
    let formatted = format_decimal(amount);
    let effect = format_decimal(&signed_effect(direction, amount));
    match direction {
        AdjustmentDirectionDto::AddBack => {
            format!("Add-back of {formatted}: +{effect} to taxable income")
        }
        AdjustmentDirectionDto::Deduction => {
            format!("Deduction of {formatted}: {effect} from taxable income")
        }
    }
}

#[must_use]
pub fn origin_label(origin: ValueOriginDto) -> &'static str {
    match origin {
        ValueOriginDto::Manual => "Manually entered",
        ValueOriginDto::Imported => "Imported",
        ValueOriginDto::OcrAssisted => "OCR-assisted",
        ValueOriginDto::AiProposed => "AI proposed — review required",
        ValueOriginDto::DeterministicCalculation => "Deterministic system calculation",
    }
}

#[must_use]
pub fn review_state_label(state: ReviewStateDto) -> &'static str {
    match state {
        ReviewStateDto::Unreviewed => "Unreviewed — not management accepted",
        ReviewStateDto::Accepted => "Management acceptance recorded; reviewer unattributed",
        ReviewStateDto::Modified => "Modified — review required",
        ReviewStateDto::Rejected => "Rejected",
        ReviewStateDto::Stale => "Stale — dependency changed",
    }
}

#[must_use]
pub fn calculation_status_label(status: CalculationStatusDto) -> &'static str {
    match status {
        CalculationStatusDto::SystemCalculated => "System calculated",
        CalculationStatusDto::ManualEvidenceLinked => "Manual amount with linked evidence",
    }
}

pub fn parse_optional_decimal(input: &str) -> Result<Option<DecimalString>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    Decimal::from_str(input)
        .map(|value| Some(DecimalString(value)))
        .map_err(|_| "Enter a valid exact decimal or leave the field blank.".to_owned())
}

pub fn parse_nonnegative_amount(input: &str) -> Result<DecimalString, String> {
    if input.trim().is_empty() {
        return Err("Amount is required.".to_owned());
    }
    let value = Decimal::from_str(input.trim())
        .map(DecimalString)
        .map_err(|_| "Enter a valid exact decimal amount.".to_owned())?;
    if value.amount() < Decimal::ZERO {
        return Err("Amount must be zero or greater.".to_owned());
    }
    Ok(value)
}

#[must_use]
pub fn bre_status_icon(status: BreStatusDto) -> &'static str {
    match status {
        BreStatusDto::Eligible => "✓",
        BreStatusDto::Ineligible => "✕",
        BreStatusDto::InsufficientEvidence => "?",
        BreStatusDto::Unsupported => "⊘",
    }
}

#[must_use]
pub fn bre_status_label(status: BreStatusDto) -> &'static str {
    match status {
        BreStatusDto::Eligible => "Eligible",
        BreStatusDto::Ineligible => "Ineligible",
        BreStatusDto::InsufficientEvidence => "Insufficient evidence",
        BreStatusDto::Unsupported => "Unsupported",
    }
}

#[must_use]
pub fn disposition_status_icon(status: DispositionStatusDto) -> &'static str {
    match status {
        DispositionStatusDto::Included => "✓",
        DispositionStatusDto::Excluded => "✕",
        DispositionStatusDto::Unresolved => "•",
    }
}

#[must_use]
pub fn disposition_status_label(status: DispositionStatusDto) -> &'static str {
    match status {
        DispositionStatusDto::Included => "Included",
        DispositionStatusDto::Excluded => "Excluded",
        DispositionStatusDto::Unresolved => "Unresolved",
    }
}

#[must_use]
pub fn bre_ratio_display(assessment: &BreAssessmentDto) -> String {
    match assessment.status {
        BreStatusDto::Eligible | BreStatusDto::Ineligible => {
            assessment.passive_ratio.as_ref().map_or_else(
                || format_optional_ratio(None),
                |ratio| format!("{} (display-only ratio)", ratio.amount()),
            )
        }
        BreStatusDto::InsufficientEvidence | BreStatusDto::Unsupported => {
            "Not available while the assessment is unresolved".to_owned()
        }
    }
}

#[must_use]
pub fn prima_facie_view(reconciliation: &ReconciliationResponse) -> Option<PrimaFacieView> {
    if !reconciliation.validation_errors.is_empty() {
        return None;
    }
    if !matches!(
        reconciliation.bre_assessment.status,
        BreStatusDto::Eligible | BreStatusDto::Ineligible
    ) {
        return None;
    }
    let comparison = reconciliation.prima_facie_comparison.as_ref()?;
    if comparison.bre_status != reconciliation.bre_assessment.status
        || !matches!(
            comparison.bre_status,
            BreStatusDto::Eligible | BreStatusDto::Ineligible
        )
        || !comparison.not_final_tax_payable
        || comparison.losses_applied
        || comparison.offsets_applied
    {
        return None;
    }
    let rate_kind = match comparison.corporate_rate? {
        CorporateRateDto::BaseRateEntity => "Base rate entity",
        CorporateRateDto::StandardCorporate => "Standard corporate rate",
    };
    Some(PrimaFacieView {
        rate: format_percentage(comparison.corporate_rate_percentage.as_ref()?),
        rate_kind: rate_kind.to_owned(),
        amount: format_normalised_amount(comparison.prima_facie_amount.as_ref()?, "AUD"),
        warning: NOT_FINAL_TAX_WARNING.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use tax_contracts::{
        AdjustmentDirectionDto, BreAssessmentDto, BreStatusDto, CalculationStatusDto,
        CorporateRateDto, DecimalString, DispositionStatusDto, LocalDevelopmentMetadata, PeriodDto,
        PrimaFacieComparisonDto, ReconciliationResponse, ReconciliationValidationErrorDto,
        ReviewStateDto, SourceUnitDto, ValueOriginDto,
    };

    fn amount(value: &str) -> DecimalString {
        DecimalString(value.parse::<Decimal>().expect("valid test decimal"))
    }

    fn assessment(status: BreStatusDto, ratio: Option<&str>) -> BreAssessmentDto {
        BreAssessmentDto {
            status,
            reasons: vec!["Evidence assessment reason.".to_owned()],
            missing_fields: Vec::new(),
            rule_version: "au-bre-2025-26-draft".to_owned(),
            passive_ratio: ratio.map(amount),
        }
    }

    fn comparison(status: BreStatusDto, rate: &str) -> PrimaFacieComparisonDto {
        PrimaFacieComparisonDto {
            bre_status: status,
            bre_rule_version: "au-bre-2025-26-draft".to_owned(),
            corporate_rate: Some(if status == BreStatusDto::Eligible {
                CorporateRateDto::BaseRateEntity
            } else {
                CorporateRateDto::StandardCorporate
            }),
            corporate_rate_percentage: Some(amount(rate)),
            prima_facie_amount: Some(amount("130000")),
            not_final_tax_payable: true,
            losses_applied: false,
            offsets_applied: false,
            warning: NOT_FINAL_TAX_WARNING.to_owned(),
        }
    }

    fn reconciliation(
        status: BreStatusDto,
        comparison: Option<PrimaFacieComparisonDto>,
    ) -> ReconciliationResponse {
        ReconciliationResponse {
            local_development: LocalDevelopmentMetadata::demo(),
            trial_balance_revision: 1,
            accounting_profit: amount("485000"),
            add_backs: amount("45000"),
            deductions: amount("10000"),
            taxable_income_before_losses: amount("520000"),
            difference_summary: None,
            validation_errors: Vec::new(),
            bre_assessment: assessment(status, Some("0.25")),
            prima_facie_comparison: comparison,
        }
    }

    #[test]
    fn missing_amounts_and_ratios_are_explicit_not_zero_or_na() {
        assert_eq!(format_optional_money(None, "AUD"), "Not provided");
        assert_eq!(format_optional_ratio(None), "Not available");
        assert_eq!(format_optional_money(None, "AUD"), "Not provided");
        assert_ne!(format_optional_money(None, "AUD"), "0 AUD");
        assert_ne!(format_optional_ratio(None), "N/A");
    }

    #[test]
    fn source_and_normalised_amounts_keep_their_units_and_values_distinct() {
        let source = amount("1250");
        let normalised = amount("1250000");

        assert_eq!(
            format_source_amount(&source, SourceUnitDto::WholeThousands),
            "1,250 whole thousands"
        );
        assert_eq!(
            format_source_amount(&source, SourceUnitDto::Dollars),
            "1,250 dollars"
        );
        assert_eq!(
            format_normalised_amount(&normalised, "AUD"),
            "1,250,000 AUD"
        );
        assert_eq!(
            format_optional_money(Some(&normalised), "AUD"),
            "1,250,000 AUD"
        );
    }

    #[test]
    fn decimal_formatting_preserves_exact_fractions_and_signs() {
        assert_eq!(format_decimal(&amount("1234567.1200")), "1,234,567.12");
        assert_eq!(format_decimal(&amount("-0.005")), "-0.005");
        assert_eq!(format_percentage(&amount("0.25")), "25%");
        assert_eq!(format_percentage(&amount("0.30")), "30%");
    }

    #[test]
    fn add_back_has_plain_language_and_a_positive_signed_effect() {
        let value = amount("40000");

        assert_eq!(
            direction_label(AdjustmentDirectionDto::AddBack),
            "Add-back — increases taxable income"
        );
        assert_eq!(
            signed_effect(AdjustmentDirectionDto::AddBack, &value).amount(),
            Decimal::new(40000, 0)
        );
        assert_eq!(
            effect_summary(AdjustmentDirectionDto::AddBack, &value),
            "Add-back of 40,000: +40,000 to taxable income"
        );
    }

    #[test]
    fn deduction_has_plain_language_and_a_negative_signed_effect() {
        let value = amount("10000");

        assert_eq!(
            direction_label(AdjustmentDirectionDto::Deduction),
            "Deduction — decreases taxable income"
        );
        assert_eq!(
            signed_effect(AdjustmentDirectionDto::Deduction, &value).amount(),
            Decimal::new(-10000, 0)
        );
        assert_eq!(
            effect_summary(AdjustmentDirectionDto::Deduction, &value),
            "Deduction of 10,000: -10,000 from taxable income"
        );
    }

    #[test]
    fn every_origin_has_a_persistent_human_readable_label() {
        let cases = [
            (ValueOriginDto::Manual, "Manually entered"),
            (ValueOriginDto::Imported, "Imported"),
            (ValueOriginDto::OcrAssisted, "OCR-assisted"),
            (ValueOriginDto::AiProposed, "AI proposed — review required"),
            (
                ValueOriginDto::DeterministicCalculation,
                "Deterministic system calculation",
            ),
        ];

        for (origin, expected) in cases {
            assert_eq!(origin_label(origin), expected);
        }
    }

    #[test]
    fn review_labels_explain_management_acceptance_and_staleness() {
        assert_eq!(
            review_state_label(ReviewStateDto::Unreviewed),
            "Unreviewed — not management accepted"
        );
        assert_eq!(
            review_state_label(ReviewStateDto::Accepted),
            "Management acceptance asserted locally; unattributed"
        );
        assert_eq!(
            review_state_label(ReviewStateDto::Modified),
            "Modified — review required"
        );
        assert_eq!(review_state_label(ReviewStateDto::Rejected), "Rejected");
        assert_eq!(
            review_state_label(ReviewStateDto::Stale),
            "Stale — dependency changed"
        );
        assert_eq!(
            calculation_status_label(CalculationStatusDto::ManualEvidenceLinked),
            "Manual amount with linked evidence"
        );
        assert_eq!(
            calculation_status_label(CalculationStatusDto::SystemCalculated),
            "System calculated"
        );
    }

    #[test]
    fn optional_decimal_parser_distinguishes_blank_valid_and_malformed_input() {
        assert_eq!(parse_optional_decimal("  \t "), Ok(None));
        assert_eq!(
            parse_optional_decimal(" 0.001200 "),
            Ok(Some(amount("0.0012")))
        );
        assert_eq!(
            parse_optional_decimal("12,000"),
            Err("Enter a valid exact decimal or leave the field blank.".to_owned())
        );
        assert_eq!(
            parse_optional_decimal("not-a-number"),
            Err("Enter a valid exact decimal or leave the field blank.".to_owned())
        );
    }

    #[test]
    fn adjustment_amount_parser_requires_a_nonnegative_exact_decimal() {
        assert_eq!(parse_nonnegative_amount("0"), Ok(amount("0")));
        assert_eq!(parse_nonnegative_amount(" 12.50 "), Ok(amount("12.50")));
        assert_eq!(
            parse_nonnegative_amount(" "),
            Err("Amount is required.".to_owned())
        );
        assert_eq!(
            parse_nonnegative_amount("-0.01"),
            Err("Amount must be zero or greater.".to_owned())
        );
        assert_eq!(
            parse_nonnegative_amount("1,000"),
            Err("Enter a valid exact decimal amount.".to_owned())
        );
    }

    #[test]
    fn bre_and_disposition_statuses_have_visible_text_not_icon_or_colour_only() {
        for (status, icon, label) in [
            (BreStatusDto::Eligible, "✓", "Eligible"),
            (BreStatusDto::Ineligible, "✕", "Ineligible"),
            (
                BreStatusDto::InsufficientEvidence,
                "?",
                "Insufficient evidence",
            ),
            (BreStatusDto::Unsupported, "⊘", "Unsupported"),
        ] {
            assert_eq!(bre_status_icon(status), icon);
            assert_eq!(bre_status_label(status), label);
            assert!(!label.is_empty());
            assert_ne!(icon, label);
        }

        assert_eq!(disposition_status_icon(DispositionStatusDto::Included), "✓");
        assert_eq!(
            disposition_status_label(DispositionStatusDto::Included),
            "Included"
        );
        assert_eq!(disposition_status_icon(DispositionStatusDto::Excluded), "✕");
        assert_eq!(
            disposition_status_label(DispositionStatusDto::Excluded),
            "Excluded"
        );
        assert_eq!(
            disposition_status_icon(DispositionStatusDto::Unresolved),
            "•"
        );
        assert_eq!(
            disposition_status_label(DispositionStatusDto::Unresolved),
            "Unresolved"
        );
    }

    #[test]
    fn unresolved_bre_outcomes_never_show_a_numeric_ratio_even_if_payload_has_one() {
        assert_eq!(
            bre_ratio_display(&assessment(BreStatusDto::Eligible, Some("0.25"))),
            "0.25 (display-only ratio)"
        );
        assert_eq!(
            bre_ratio_display(&assessment(BreStatusDto::Ineligible, Some("0.90"))),
            "0.90 (display-only ratio)"
        );
        for status in [
            BreStatusDto::InsufficientEvidence,
            BreStatusDto::Unsupported,
        ] {
            assert_eq!(
                bre_ratio_display(&assessment(status, Some("0.25"))),
                "Not available while the assessment is unresolved"
            );
            assert_eq!(
                bre_ratio_display(&assessment(status, None)),
                "Not available while the assessment is unresolved"
            );
        }
        assert_eq!(
            bre_ratio_display(&assessment(BreStatusDto::Eligible, None)),
            "Not available"
        );
    }

    #[test]
    fn prima_facie_view_is_available_at_25_and_30_percent_only_for_decisive_outcomes() {
        let eligible = reconciliation(
            BreStatusDto::Eligible,
            Some(comparison(BreStatusDto::Eligible, "0.25")),
        );
        let eligible_view = prima_facie_view(&eligible).expect("eligible comparison");
        assert_eq!(eligible_view.rate, "25%");
        assert_eq!(eligible_view.amount, "130,000 AUD");
        assert_eq!(eligible_view.rate_kind, "Base rate entity");
        assert_eq!(eligible_view.warning, NOT_FINAL_TAX_WARNING);

        let ineligible = reconciliation(
            BreStatusDto::Ineligible,
            Some(comparison(BreStatusDto::Ineligible, "0.30")),
        );
        let ineligible_view = prima_facie_view(&ineligible).expect("ineligible comparison");
        assert_eq!(ineligible_view.rate, "30%");
        assert_eq!(ineligible_view.rate_kind, "Standard corporate rate");
    }

    #[test]
    fn unresolved_or_blocked_reconciliation_has_no_numeric_prima_facie_view() {
        for status in [
            BreStatusDto::InsufficientEvidence,
            BreStatusDto::Unsupported,
        ] {
            let value = reconciliation(status, Some(comparison(status, "0.25")));
            assert!(prima_facie_view(&value).is_none());
        }

        let mut blocked = reconciliation(
            BreStatusDto::Eligible,
            Some(comparison(BreStatusDto::Eligible, "0.25")),
        );
        blocked
            .validation_errors
            .push(ReconciliationValidationErrorDto {
                code: "review_requirements_unmet".to_owned(),
                group_key: Some("fines".to_owned()),
                unresolved_account_codes: Vec::new(),
                review_state: Some(ReviewStateDto::Unreviewed),
                reasons: vec!["Client management must accept the complete group.".to_owned()],
            });
        assert!(prima_facie_view(&blocked).is_none());
    }

    #[test]
    fn applicable_year_metadata_matches_the_engagement_period_for_both_years() {
        let fy2024_25 = PeriodDto {
            start: "2024-07-01".to_owned(),
            end: "2025-06-30".to_owned(),
        };
        assert_eq!(
            income_year_label(&fy2024_25),
            "Income year 2024–25 · 2024-07-01 to 2025-06-30"
        );
        assert_eq!(draft_rules_label(&fy2024_25), "Draft 2024–25 rules");
        assert_eq!(
            development_warning_for_period(&fy2024_25),
            "LOCAL DEVELOPMENT — authenticated PostgreSQL demo; draft 2024-25 rule pack"
        );
        assert_eq!(
            overview_text(&fy2024_25),
            "A source-to-reconciliation view of the local 2024–25 workpaper. Resolve blockers in order; unsupported evidence is never treated as zero."
        );

        let fy2025_26 = PeriodDto {
            start: "2025-07-01".to_owned(),
            end: "2026-06-30".to_owned(),
        };
        assert_eq!(
            income_year_label(&fy2025_26),
            "Income year 2025–26 · 2025-07-01 to 2026-06-30"
        );
        assert_eq!(draft_rules_label(&fy2025_26), "Draft 2025–26 rules");
        assert_eq!(
            development_warning_for_period(&fy2025_26),
            "LOCAL DEVELOPMENT — authenticated PostgreSQL demo; draft 2025-26 rule pack"
        );
        assert_eq!(
            overview_text(&fy2025_26),
            "A source-to-reconciliation view of the local 2025–26 workpaper. Resolve blockers in order; unsupported evidence is never treated as zero."
        );
    }

    #[test]
    fn development_and_not_final_tax_warnings_are_persistent_and_exact() {
        assert_eq!(
            development_warning_for_period(&default_engagement_period()),
            "LOCAL DEVELOPMENT — authenticated PostgreSQL demo; draft 2025-26 rule pack"
        );
        assert_eq!(
            reconciliation_warning(),
            "Not final tax payable; brought-forward losses and offsets not applied."
        );
        assert!(reconciliation_warning().contains("brought-forward losses"));
        assert!(reconciliation_warning().contains("offsets not applied"));
    }

    #[test]
    fn busy_guard_counts_overlap_and_releases_on_drop() {
        use std::{cell::RefCell, rc::Rc};

        let history = Rc::new(RefCell::new(Vec::new()));
        let recorded = history.clone();
        let tracker = BusyTracker::new(move |count| recorded.borrow_mut().push(count));
        let first = tracker.begin();
        let second = tracker.begin();
        assert_eq!(tracker.active(), 2);
        drop(first);
        assert_eq!(tracker.active(), 1);
        drop(second);
        assert_eq!(tracker.active(), 0);
        assert_eq!(*history.borrow(), vec![1, 2, 1, 0]);
    }

    #[test]
    fn only_latest_refresh_generation_can_publish_or_stale_a_snapshot() {
        let mut state = SnapshotGeneration::default();
        let first = state.begin_refresh();
        let second = state.begin_refresh();
        assert!(!state.publish(first));
        assert!(state.publish(second));
        assert!(state.has_retained_snapshot());
        state.fail_refresh(first);
        assert!(!state.is_stale());

        let third = state.begin_refresh();
        state.fail_refresh(third);
        assert!(state.is_stale());
        assert!(!state.publish(second));
        assert!(state.is_stale());
        let fourth = state.begin_refresh();
        assert!(state.publish(fourth));
        assert!(!state.is_stale());
    }

    #[test]
    fn mutation_success_requires_a_published_refresh_and_failure_has_exact_recovery_text() {
        let success = mutation_feedback("Created group 'fines'.", true);
        assert_eq!(success.kind, FeedbackKind::Success);
        assert_eq!(success.message, "Created group 'fines'.");

        let recovery = mutation_feedback("Created group 'fines'.", false);
        assert_eq!(recovery.kind, FeedbackKind::Recovery);
        assert_eq!(
            recovery.message,
            "The API accepted the change, but the subsequent refresh failed or was superseded. Retained data is stale and may not include the committed change. Retry Refresh before relying on it."
        );
        assert!(!recovery.message.contains("Created group 'fines'."));
        assert_eq!(
            stale_snapshot_message(true),
            "STALE DATA — refresh failed; retained values may be out of date. Retry Refresh."
        );
        assert_eq!(
            stale_snapshot_message(false),
            "REFRESH FAILED — no current workspace snapshot is available. Retry Refresh."
        );
    }

    #[test]
    fn bre_layout_uses_shrinkable_tracks_and_collapses_before_the_sidebar_breakpoint() {
        let css = include_str!("../assets/workpaper.css");
        assert!(!css.contains("minmax(320px, 0.95fr)"));
        assert!(css.contains("minmax(0, 0.95fr) minmax(0, 1.05fr)"));
        assert!(css.contains("@media (max-width: 1100px)"));
    }

    #[test]
    fn mobile_bre_values_wrap_and_placeholders_have_explicit_accessible_contrast() {
        let css = include_str!("../assets/workpaper.css");
        assert!(css.contains(".assessment-result .detail-list dd {\n  white-space: normal;\n}"));
        assert!(css.contains(".disposition-table input::placeholder"));
        assert!(css.contains("color: var(--slate-600);\n  opacity: 1;"));

        let placeholder = [0x4b, 0x5e, 0x72];
        assert!(contrast_ratio(placeholder, [0xff, 0xff, 0xff]) >= 4.5);
        assert!(contrast_ratio(placeholder, [0xf6, 0xf8, 0xfa]) >= 4.5);
    }

    fn contrast_ratio(foreground: [u8; 3], background: [u8; 3]) -> f64 {
        let foreground = relative_luminance(foreground);
        let background = relative_luminance(background);
        (foreground.max(background) + 0.05) / (foreground.min(background) + 0.05)
    }

    fn relative_luminance(colour: [u8; 3]) -> f64 {
        colour
            .into_iter()
            .map(|channel| {
                let channel = f64::from(channel) / 255.0;
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            })
            .zip([0.2126, 0.7152, 0.0722])
            .map(|(channel, weight)| channel * weight)
            .sum()
    }
}
