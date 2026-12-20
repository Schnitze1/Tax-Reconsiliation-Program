use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use tax_domain::{
    adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ReviewState, ValueOrigin,
    },
    bre::{BRE_2025_26_RULE_VERSION, Bre2025_26, BreInput, BreStatus},
    prima_facie::PrimaFacieComparison,
    reconciliation::{ApprovedReconciliation, Reconciliation},
    scope::{Currency, EngagementScopeInput, GroupStatus, ReleaseOneScope},
    trial_balance::{AccountDisposition, GstBasis, TrialBalance},
};

const GOLDEN_JSON: &str = include_str!("../../../fixtures/golden/private-company-2025-26.json");
const TRIAL_BALANCE_CSV: &str = include_str!("../../../fixtures/trial-balance-2025-26.csv");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenFixture {
    schema_version: u32,
    metadata: FixtureMetadata,
    scope: FixtureScope,
    trial_balance: FixtureTrialBalance,
    adjustment_groups: Vec<FixtureGroup>,
    expected_reconciliation: ExpectedReconciliation,
    bre_variants: Vec<BreVariant>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureMetadata {
    id: String,
    synthetic: bool,
    prior_engagement_back_test: bool,
    description: String,
    source: String,
    tax_rule_owner: String,
    approved_for_production: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureScope {
    entity_kind: String,
    group_status: String,
    period_start: String,
    period_end: String,
    currency: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureTrialBalance {
    source_csv: String,
    gst_basis: String,
    expected_total_income: String,
    expected_total_expenses: String,
    expected_accounting_profit: String,
    expected_comparative_income: String,
    expected_comparative_expenses: String,
    expected_comparative_profit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureGroup {
    key: String,
    dependency: FixtureDependency,
    management_accepted: bool,
    components: Vec<FixtureComponent>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureDependency {
    key: String,
    revision: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureComponent {
    key: String,
    kind: String,
    amount: String,
    direction: String,
    classification: String,
    origin: String,
    calculation_status: String,
    evidence_reference: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedReconciliation {
    accounting_profit: String,
    add_backs: String,
    deductions: String,
    taxable_income_before_losses: String,
    permanent: String,
    timing: String,
    capital: String,
    non_assessable: String,
    net_effect: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BreVariant {
    id: String,
    input: FixtureBreInput,
    expected: ExpectedBreOutcome,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureBreInput {
    aggregated_turnover: Option<String>,
    assessable_income: Option<String>,
    bre_passive_income: Option<String>,
    corporate_tax_entity_confirmed: Option<bool>,
    aggregation_complete: Option<bool>,
    passive_income_classification_complete: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedBreOutcome {
    status: String,
    missing_fields: Vec<String>,
    passive_ratio: Option<String>,
    corporate_rate: Option<String>,
    prima_facie_amount: Option<String>,
    not_final_tax_payable: bool,
    losses_applied: bool,
    offsets_applied: bool,
}

#[test]
fn synthetic_golden_workflow_and_bre_variants_match_domain_calculations() {
    let fixture = load_fixture(GOLDEN_JSON);
    let approved = build_approved_reconciliation(&fixture);

    assert_expected_bridge(&fixture, &approved);
    assert_eq!(fixture.bre_variants.len(), 5);
    assert_eq!(
        fixture
            .bre_variants
            .iter()
            .map(|variant| variant.id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "complete_eligible_25_percent",
            "missing_evidence_has_no_numeric_comparison",
            "turnover_49999999_99_and_exactly_80_percent_eligible",
            "turnover_exactly_50m_ineligible",
            "high_precision_5_vs_4_point_0000000000000000000000000001_ineligible",
        ]
    );
    for variant in &fixture.bre_variants {
        assert_bre_variant(&approved, variant);
    }
}

fn load_fixture(json: &str) -> GoldenFixture {
    let fixture: GoldenFixture = serde_json::from_str(json).expect("valid golden fixture JSON");
    assert_eq!(fixture.schema_version, 1);
    assert_eq!(fixture.metadata.id, "synthetic-private-company-2025-26");
    assert!(fixture.metadata.synthetic);
    assert!(!fixture.metadata.prior_engagement_back_test);
    assert!(fixture.metadata.description.contains("not a real"));
    assert!(fixture.metadata.source.contains("synthetic"));
    assert_eq!(fixture.metadata.tax_rule_owner, "UNASSIGNED");
    assert!(!fixture.metadata.approved_for_production);
    fixture
}

fn build_approved_reconciliation(fixture: &GoldenFixture) -> ApprovedReconciliation {
    assert_eq!(fixture.scope.entity_kind, "private_company");
    assert_eq!(fixture.scope.group_status, "standalone");
    assert_eq!(fixture.scope.currency, "AUD");
    let period_start = NaiveDate::parse_from_str(&fixture.scope.period_start, "%Y-%m-%d")
        .expect("valid fixture period start");
    let period_end = NaiveDate::parse_from_str(&fixture.scope.period_end, "%Y-%m-%d")
        .expect("valid fixture period end");
    ReleaseOneScope::validate(EngagementScopeInput::standalone_private_company(
        period_start,
        period_end,
        Currency::Aud,
    ))
    .expect("golden scope is supported");

    let csv = match fixture.trial_balance.source_csv.as_str() {
        "fixtures/trial-balance-2025-26.csv" => TRIAL_BALANCE_CSV,
        other => panic!("unexpected golden trial-balance source: {other}"),
    };
    let gst_basis = match fixture.trial_balance.gst_basis.as_str() {
        "exclusive" => GstBasis::Exclusive,
        other => panic!("unexpected golden GST basis: {other}"),
    };
    let mut trial_balance =
        TrialBalance::from_csv(csv, gst_basis).expect("existing four-row CSV imports");
    assert_eq!(trial_balance.rows().len(), 4);
    assert_eq!(
        trial_balance.total_income().expect("income total").amount(),
        decimal(&fixture.trial_balance.expected_total_income)
    );
    assert_eq!(
        trial_balance
            .total_expenses()
            .expect("expense total")
            .amount(),
        decimal(&fixture.trial_balance.expected_total_expenses)
    );
    assert_eq!(
        trial_balance
            .accounting_profit()
            .expect("accounting profit")
            .amount(),
        decimal(&fixture.trial_balance.expected_accounting_profit)
    );
    assert_eq!(
        trial_balance
            .comparative_total_income()
            .expect("comparative income")
            .map(|amount| amount.amount()),
        Some(decimal(&fixture.trial_balance.expected_comparative_income))
    );
    assert_eq!(
        trial_balance
            .comparative_total_expenses()
            .expect("comparative expenses")
            .map(|amount| amount.amount()),
        Some(decimal(
            &fixture.trial_balance.expected_comparative_expenses
        ))
    );
    assert_eq!(
        trial_balance
            .comparative_accounting_profit()
            .expect("comparative profit")
            .map(|amount| amount.amount()),
        Some(decimal(&fixture.trial_balance.expected_comparative_profit))
    );

    let account_codes = trial_balance
        .rows()
        .iter()
        .map(|row| row.account_code().to_owned())
        .collect::<Vec<_>>();
    for account_code in account_codes {
        trial_balance
            .set_disposition(
                &account_code,
                AccountDisposition::included(format!("canonical.{account_code}"))
                    .expect("valid canonical mapping"),
            )
            .expect("known fixture account");
    }
    trial_balance
        .validate_for_submission()
        .expect("all four accounts are resolved");

    let mut reconciliation = Reconciliation::from_trial_balance(&trial_balance)
        .expect("trial balance provides accounting profit");
    for fixture_group in &fixture.adjustment_groups {
        let components = fixture_group
            .components
            .iter()
            .map(build_component)
            .collect::<Vec<_>>();
        let mut group = AdjustmentGroup::new(
            &fixture_group.key,
            DependencyRevision::new(
                &fixture_group.dependency.key,
                fixture_group.dependency.revision,
            ),
            components,
        )
        .expect("valid golden adjustment group");
        if fixture_group.management_accepted {
            group.accept();
        }
        assert_eq!(
            group.review_state(),
            if fixture_group.management_accepted {
                ReviewState::Accepted
            } else {
                ReviewState::Unreviewed
            }
        );
        for (actual, expected) in group.components().iter().zip(&fixture_group.components) {
            assert_eq!(actual.key(), expected.key);
            assert_eq!(actual.amount(), decimal(&expected.amount));
            assert_eq!(
                actual.classification(),
                classification(&expected.classification)
            );
            assert_eq!(actual.origin(), ValueOrigin::Manual);
            assert_eq!(
                actual.calculation_status(),
                CalculationStatus::ManualEvidenceLinked
            );
            assert_eq!(
                actual.evidence_reference(),
                Some(expected.evidence_reference.as_str())
            );
            assert!(!actual.is_system_calculated());
        }
        reconciliation
            .add_group(group)
            .expect("unique golden adjustment group");
    }

    let draft = reconciliation.draft().expect("calculable golden draft");
    assert!(draft.validation_errors().is_empty());
    let expected = &fixture.expected_reconciliation;
    assert_eq!(
        draft.accounting_profit().amount(),
        decimal(&expected.accounting_profit)
    );
    assert_eq!(draft.add_backs().amount(), decimal(&expected.add_backs));
    assert_eq!(draft.deductions().amount(), decimal(&expected.deductions));
    assert_eq!(
        draft.taxable_income_before_losses().amount(),
        decimal(&expected.taxable_income_before_losses)
    );

    reconciliation
        .approve()
        .expect("accepted groups and complete dispositions approve")
}

fn build_component(fixture: &FixtureComponent) -> AdjustmentComponent {
    let kind = match fixture.kind.as_str() {
        "accounting_depreciation" => AdjustmentKind::AccountingDepreciation,
        "tax_depreciation" => AdjustmentKind::TaxDepreciation,
        "fines_and_penalties" => AdjustmentKind::FinesAndPenalties,
        other => panic!("unexpected golden adjustment kind: {other}"),
    };
    let direction = match fixture.direction.as_str() {
        "add_back" => AdjustmentDirection::AddBack,
        "deduction" => AdjustmentDirection::Deduction,
        other => panic!("unexpected golden adjustment direction: {other}"),
    };
    let classification = classification(&fixture.classification);
    let origin = match fixture.origin.as_str() {
        "manual" => ValueOrigin::Manual,
        other => panic!("unexpected golden value origin: {other}"),
    };
    let calculation_status = match fixture.calculation_status.as_str() {
        "manual_evidence_linked" => CalculationStatus::ManualEvidenceLinked,
        other => panic!("unexpected golden calculation status: {other}"),
    };
    let provenance = ComponentProvenance::new(
        origin,
        calculation_status,
        Some(fixture.evidence_reference.clone()),
    )
    .expect("valid manual evidence-linked provenance");

    AdjustmentComponent::new(
        &fixture.key,
        kind,
        decimal(&fixture.amount),
        direction,
        classification,
        provenance,
    )
    .expect("valid golden adjustment component")
}

fn assert_expected_bridge(fixture: &GoldenFixture, approved: &ApprovedReconciliation) {
    let expected = &fixture.expected_reconciliation;
    assert_eq!(
        approved.accounting_profit().amount(),
        decimal(&expected.accounting_profit)
    );
    assert_eq!(approved.add_backs().amount(), decimal(&expected.add_backs));
    assert_eq!(
        approved.deductions().amount(),
        decimal(&expected.deductions)
    );
    assert_eq!(
        approved.taxable_income_before_losses().amount(),
        decimal(&expected.taxable_income_before_losses)
    );

    let summary = approved.difference_summary();
    assert_eq!(summary.permanent().amount(), decimal(&expected.permanent));
    assert_eq!(summary.timing().amount(), decimal(&expected.timing));
    assert_eq!(summary.capital().amount(), decimal(&expected.capital));
    assert_eq!(
        summary.non_assessable().amount(),
        decimal(&expected.non_assessable)
    );
    assert_eq!(summary.net_effect().amount(), decimal(&expected.net_effect));
    assert_eq!(
        summary.permanent().amount()
            + summary.timing().amount()
            + summary.capital().amount()
            + summary.non_assessable().amount(),
        approved.add_backs().amount() - approved.deductions().amount()
    );

    assert_eq!(
        approved.accepted_groups().len(),
        fixture.adjustment_groups.len()
    );
    for group in &fixture.adjustment_groups {
        let approved_group = approved
            .accepted_groups()
            .iter()
            .find(|accepted| accepted.key() == group.key)
            .expect("accepted golden group snapshot");
        assert_eq!(
            approved_group.accepted_dependency(),
            &DependencyRevision::new(&group.dependency.key, group.dependency.revision)
        );
    }
    assert!(
        fixture
            .adjustment_groups
            .iter()
            .all(|group| group.management_accepted && !group.components.is_empty())
    );
}

fn classification(value: &str) -> DifferenceClassification {
    match value {
        "permanent" => DifferenceClassification::Permanent,
        "timing" => DifferenceClassification::Timing,
        "capital" => DifferenceClassification::Capital,
        "non_assessable" => DifferenceClassification::NonAssessable,
        other => panic!("unexpected golden difference classification: {other}"),
    }
}

fn assert_bre_variant(approved: &ApprovedReconciliation, variant: &BreVariant) {
    let input = &variant.input;
    let period_start = NaiveDate::from_ymd_opt(2025, 7, 1).expect("valid period start");
    let period_end = NaiveDate::from_ymd_opt(2026, 6, 30).expect("valid period end");
    let assessment = Bre2025_26::evaluate(&BreInput {
        aggregated_turnover: optional_decimal(&input.aggregated_turnover),
        assessable_income: optional_decimal(&input.assessable_income),
        bre_passive_income: optional_decimal(&input.bre_passive_income),
        corporate_tax_entity_confirmed: input.corporate_tax_entity_confirmed,
        aggregation_complete: input.aggregation_complete,
        passive_income_classification_complete: input.passive_income_classification_complete,
        period: tax_domain::scope::IncomePeriod::new(period_start, period_end),
        group_status: GroupStatus::Standalone,
    })
    .unwrap_or_else(|error| panic!("BRE variant {} evaluates: {error}", variant.id));

    let expected = &variant.expected;
    let expected_status = match expected.status.as_str() {
        "eligible" => BreStatus::Eligible,
        "ineligible" => BreStatus::Ineligible,
        "insufficient_evidence" => BreStatus::InsufficientEvidence,
        "unsupported" => BreStatus::Unsupported,
        other => panic!("unexpected expected BRE status: {other}"),
    };
    assert_eq!(assessment.status, expected_status, "variant {}", variant.id);
    assert_eq!(assessment.rule_version, BRE_2025_26_RULE_VERSION);
    assert_eq!(
        assessment.missing_fields, expected.missing_fields,
        "variant {}",
        variant.id
    );
    assert_eq!(
        assessment.passive_ratio,
        optional_decimal(&expected.passive_ratio),
        "variant {}",
        variant.id
    );
    assert!(!assessment.reasons.is_empty());

    let comparison = PrimaFacieComparison::new(approved, &assessment)
        .unwrap_or_else(|error| panic!("prima facie variant {} calculates: {error}", variant.id));
    assert_eq!(comparison.source_approved(), approved);
    assert_eq!(comparison.bre_status(), expected_status);
    assert_eq!(comparison.bre_rule_version(), BRE_2025_26_RULE_VERSION);
    assert_eq!(
        comparison.corporate_rate().map(|rate| rate.rate()),
        optional_decimal(&expected.corporate_rate),
        "variant {}",
        variant.id
    );
    assert_eq!(
        comparison
            .prima_facie_amount()
            .map(|amount| amount.amount()),
        optional_decimal(&expected.prima_facie_amount),
        "variant {}",
        variant.id
    );
    assert_eq!(
        comparison.not_final_tax_payable(),
        expected.not_final_tax_payable
    );
    assert_eq!(comparison.losses_applied(), expected.losses_applied);
    assert_eq!(comparison.offsets_applied(), expected.offsets_applied);
    assert!(!comparison.is_stale(approved, &assessment));
}

fn decimal(value: &str) -> Decimal {
    value
        .parse::<Decimal>()
        .unwrap_or_else(|error| panic!("invalid exact decimal `{value}`: {error}"))
}

fn optional_decimal(value: &Option<String>) -> Option<Decimal> {
    value.as_deref().map(decimal)
}
