use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tax_api::{app, demo_state};
use tower::ServiceExt;

const TRIAL_BALANCE_CSV: &str = include_str!("../../../fixtures/trial-balance-2025-26.csv");

fn test_app() -> Router {
    app(demo_state())
}

async fn request(
    app: Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .oneshot(builder.body(body).expect("valid request"))
        .await
        .expect("infallible application response");
    let (parts, body) = response.into_parts();
    let bytes = body
        .collect()
        .await
        .expect("readable response body")
        .to_bytes()
        .to_vec();
    (parts.status, parts.headers, bytes)
}

async fn get(app: Router, uri: &str) -> (StatusCode, Value) {
    let (status, _, bytes) = request(app, Method::GET, uri, None).await;
    let value = serde_json::from_slice(&bytes).expect("JSON response");
    (status, value)
}

async fn post(app: Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let (status, _, bytes) = request(app, Method::POST, uri, Some(body)).await;
    let value = serde_json::from_slice(&bytes).expect("JSON response");
    (status, value)
}

async fn post_raw(app: Router, uri: &str, body: &str) -> (StatusCode, Value) {
    let response = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_owned()))
                .expect("valid raw request"),
        )
        .await
        .expect("infallible application response");
    let (parts, body) = response.into_parts();
    let bytes = body
        .collect()
        .await
        .expect("readable response body")
        .to_bytes();
    (
        parts.status,
        serde_json::from_slice(&bytes).expect("JSON error response"),
    )
}

async fn import_trial_balance(app: Router) -> Value {
    let (status, body) = post(
        app,
        "/api/engagements/demo/trial-balance/import",
        json!({"csv": TRIAL_BALANCE_CSV, "gst_basis": "exclusive"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "import failed: {body}");
    body
}

async fn resolve_all_accounts(app: Router) {
    let updates = ["4000", "5000", "6000", "6100"]
        .into_iter()
        .map(|account_code| {
            json!({
                "account_code": account_code,
                "status": "included",
                "canonical_account_code": format!("canonical.{account_code}"),
                "reason": null
            })
        })
        .collect::<Vec<_>>();
    let (status, body) = post(
        app,
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": updates}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "dispositions failed: {body}");
}

fn component(key: &str, kind: &str, amount: &str, direction: &str) -> Value {
    let disposal_type = if kind == "taxable_disposal_gain_loss" {
        json!("capital")
    } else {
        Value::Null
    };
    json!({
        "key": key,
        "kind": kind,
        "amount": amount,
        "direction": direction,
        "classification": if kind.contains("disposal") { "capital" } else { "timing" },
        "origin": "manual",
        "calculation_status": "manual_evidence_linked",
        "evidence_reference": format!("evidence-{key}"),
        "disposal_type": disposal_type
    })
}

fn group_request(key: &str, components: Vec<Value>, accepted: bool) -> Value {
    json!({
        "key": key,
        "dependency": {"key": "trial-balance", "revision": 1},
        "components": components,
        "management_accepted": accepted
    })
}

async fn post_group(app: Router, request: Value) -> (StatusCode, Value) {
    post(app, "/api/engagements/demo/adjustment-groups", request).await
}

fn complete_bre_request() -> Value {
    json!({
        "aggregated_turnover": "1000000",
        "assessable_income": "1000000",
        "bre_passive_income": "250000",
        "corporate_tax_entity_confirmed": true,
        "aggregation_complete": true,
        "passive_income_classification_complete": true
    })
}

async fn assess_bre(app: Router, request: Value) -> (StatusCode, Value) {
    post(app, "/api/engagements/demo/bre-assessment", request).await
}

#[tokio::test]
async fn health_reports_local_development_mode() {
    let (status, body) = get(test_app(), "/api/health").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"status": "ok", "mode": "local-development"}));
}

#[tokio::test]
async fn tech_demo_reset_requires_json_and_preserves_the_current_case() {
    let app = test_app();
    let (status, _) = post(
        app.clone(),
        "/api/engagements/demo/tech-demo/vera-valenta",
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/engagements/demo/tech-demo/vera-valenta")
                .header(header::CONTENT_TYPE, "text/plain")
                .header(header::ORIGIN, "https://example.com")
                .body(Body::empty())
                .expect("valid form request"),
        )
        .await
        .expect("form response");
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["scope"]["period"]["start"], "2024-07-01");
    assert_eq!(
        demo["bre_assessment"]["rule_version"],
        "au-bre-2024-25-draft"
    );
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(4));
}

#[tokio::test]
async fn vera_valenta_tech_demo_seeds_a_complete_application_driven_showcase() {
    let app = test_app();

    let (status, _, bytes) = request(
        app.clone(),
        Method::POST,
        "/api/engagements/demo/tech-demo/vera-valenta",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "demo seed returned {status}");
    let demo: Value = serde_json::from_slice(&bytes).expect("JSON demo response");
    assert_eq!(demo["mode"], "local-development");
    assert_eq!(demo["scope"]["period"]["start"], "2024-07-01");
    assert_eq!(demo["scope"]["period"]["end"], "2025-06-30");
    assert_eq!(demo["trial_balance_revision"], 1);
    assert_eq!(
        demo["trial_balance"]["accounts"].as_array().map(Vec::len),
        Some(48)
    );
    assert_eq!(demo["trial_balance"]["completeness"]["is_complete"], true);
    assert_eq!(
        demo["trial_balance"]["completeness"]["unresolved_account_codes"],
        json!([])
    );
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(4));
    assert_eq!(demo["bre_assessment"]["status"], "eligible");
    assert_eq!(
        demo["bre_assessment"]["rule_version"],
        "au-bre-2024-25-draft"
    );

    let (status, workspace) = get(app.clone(), "/api/engagements/demo/workspace").await;
    assert_eq!(status, StatusCode::OK, "{workspace}");
    let reconciliation = &workspace["reconciliation"];
    assert_eq!(reconciliation["accounting_profit"], "190026");
    assert_eq!(reconciliation["add_backs"], "61953");
    assert_eq!(reconciliation["deductions"], "41730");
    assert_eq!(reconciliation["taxable_income_before_losses"], "210249");
    assert_eq!(
        reconciliation["validation_errors"],
        json!([]),
        "{reconciliation}"
    );
    assert_eq!(reconciliation["difference_summary"]["permanent"], "15286");
    assert_eq!(reconciliation["difference_summary"]["timing"], "4937");
    assert_eq!(reconciliation["difference_summary"]["net_effect"], "20223");
    assert_eq!(reconciliation["validation_errors"], json!([]));
    assert_eq!(
        reconciliation["prima_facie_comparison"]["corporate_rate_percentage"],
        "0.25"
    );
    assert_eq!(
        reconciliation["prima_facie_comparison"]["prima_facie_amount"],
        "52562.25"
    );

    let (status, _, bytes) = request(
        app,
        Method::GET,
        "/api/engagements/demo/working-paper.csv",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let csv = String::from_utf8(bytes).expect("UTF-8 working paper");
    assert!(csv.contains("2024-25 BRE draft rule pack"));
    assert!(csv.contains("210249"));
    assert!(csv.contains("52562.25"));
}

#[tokio::test]
async fn demo_engagement_warns_that_it_is_unauthenticated_and_fixed_to_release_one() {
    let (status, body) = get(test_app(), "/api/engagements/demo").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["mode"], "local-development");
    assert!(
        body["warning"]
            .as_str()
            .expect("warning text")
            .contains("unauthenticated")
    );
    assert!(body["draft_rule_warning"].as_str().is_some());
    assert_eq!(body["scope"]["entity_kind"], "private_company");
    assert_eq!(body["scope"]["group_status"], "standalone");
    assert_eq!(body["scope"]["period"]["start"], "2025-07-01");
    assert_eq!(body["scope"]["period"]["end"], "2026-06-30");
    assert_eq!(body["scope"]["currency"], "AUD");
    assert_eq!(body["trial_balance_revision"], 0);
    assert!(body["trial_balance"].is_null());
}

#[tokio::test]
async fn valid_import_commits_unresolved_accounts_and_exact_decimal_strings() {
    let app = test_app();

    let body = import_trial_balance(app.clone()).await;

    assert_eq!(body["mode"], "local-development");
    assert_eq!(body["trial_balance_revision"], 1);
    assert_eq!(body["trial_balance"]["revision"], 1);
    assert_eq!(body["trial_balance"]["gst_basis"], "exclusive");
    assert_eq!(body["trial_balance"]["unit"], "dollars");
    assert_eq!(
        body["trial_balance"]["completeness"]["unresolved_account_codes"],
        json!(["4000", "5000", "6000", "6100"])
    );
    assert_eq!(
        body["trial_balance"]["accounts"][0]["current_amount"],
        json!("1250000")
    );
    assert!(
        body["trial_balance"]["accounts"][0]["current_amount"].is_string(),
        "Decimal values must never become JSON floating-point numbers"
    );
    assert_eq!(
        body["trial_balance"]["accounts"][0]["disposition"]["status"],
        "unresolved"
    );

    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 1);
    assert_eq!(
        demo["trial_balance"]["accounts"].as_array().map(Vec::len),
        Some(4)
    );
}

#[tokio::test]
async fn malformed_import_returns_422_without_mutating_the_last_valid_revision() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let malformed = TRIAL_BALANCE_CSV.replace("1250000,1100000", "not-a-number,1100000");

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/import",
        json!({"csv": malformed, "gst_basis": "exclusive"}),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["status"], 422);
    assert_eq!(error["code"], "trial_balance_import_failed");
    assert!(error["message"].as_str().is_some());
    assert!(error["details"].is_object());
    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 1);
    assert_eq!(
        demo["trial_balance"]["accounts"][0]["current_amount"],
        "1250000"
    );
    assert_eq!(
        demo["trial_balance"]["completeness"]["unresolved_account_codes"],
        json!(["4000", "5000", "6000", "6100"])
    );
}

#[tokio::test]
async fn disposition_validation_is_atomic_and_success_marks_canonical_or_excluded_accounts() {
    let app = test_app();
    import_trial_balance(app.clone()).await;

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": "4000", "status": "included", "canonical_account_code": "revenue.sales"},
            {"account_code": "5000", "status": "included", "canonical_account_code": "   "}
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "invalid_disposition");
    let (_, demo) = get(app.clone(), "/api/engagements/demo").await;
    assert_eq!(
        demo["trial_balance"]["accounts"][0]["disposition"]["status"],
        "unresolved"
    );
    assert_eq!(
        demo["trial_balance"]["accounts"][1]["disposition"]["status"],
        "unresolved"
    );

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": "4000", "status": "included", "canonical_account_code": "revenue.sales"},
            {"account_code": "unknown", "status": "excluded", "reason": "not part of this engagement"}
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "invalid_disposition");
    let (_, demo) = get(app.clone(), "/api/engagements/demo").await;
    assert_eq!(
        demo["trial_balance"]["accounts"][0]["disposition"]["status"],
        "unresolved"
    );

    let (status, body) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": "4000", "status": "included", "canonical_account_code": "revenue.sales"},
            {"account_code": "5000", "status": "included", "canonical_account_code": "expense.cost_of_sales"},
            {"account_code": "6000", "status": "excluded", "reason": "handled in the depreciation group"},
            {"account_code": "6100", "status": "included", "canonical_account_code": "expense.fines"}
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "valid dispositions failed: {body}");
    assert_eq!(body["trial_balance"]["completeness"]["included_count"], 3);
    assert_eq!(body["trial_balance"]["completeness"]["excluded_count"], 1);
    assert_eq!(body["trial_balance"]["completeness"]["is_complete"], true);
    assert_eq!(
        body["trial_balance"]["accounts"][0]["disposition"]["canonical_account_code"],
        "revenue.sales"
    );
    assert_eq!(
        body["trial_balance"]["accounts"][2]["disposition"]["status"],
        "excluded"
    );
    assert_eq!(
        body["trial_balance"]["accounts"][2]["disposition"]["reason"],
        "handled in the depreciation group"
    );
}

#[tokio::test]
async fn missing_prerequisites_are_409_while_malformed_requests_are_consistent_422_errors() {
    let app = test_app();

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": []}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["status"], 409);
    assert_eq!(error["code"], "missing_trial_balance");

    let (status, error) = get(app.clone(), "/api/engagements/demo/reconciliation").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "missing_trial_balance");

    let (status, error) = get(app.clone(), "/api/engagements/demo/working-paper.csv").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "missing_trial_balance");

    let (status, error) = post_raw(
        app,
        "/api/engagements/demo/trial-balance/import",
        "{not-json",
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["status"], 422);
    assert_eq!(error["code"], "malformed_request");
    assert!(error["message"].as_str().is_some());
    assert!(error["details"].is_object());
}

#[tokio::test]
async fn duplicate_malformed_and_provenance_invalid_groups_return_422_without_partial_mutation() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let valid = group_request(
        "fines",
        vec![component(
            "fines-add-back",
            "fines_and_penalties",
            "5000",
            "add_back",
        )],
        true,
    );
    let (status, body) = post_group(app.clone(), valid.clone()).await;
    assert_eq!(status, StatusCode::OK, "valid group failed: {body}");
    assert_eq!(body["group"]["review_state"], "accepted");
    assert_eq!(body["group"]["components"][0]["amount"], "5000");

    let (status, error) = post_group(app.clone(), valid).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "duplicate_adjustment_group");

    let mut invalid_provenance = group_request(
        "bad-provenance",
        vec![component(
            "bad-component",
            "other_adjustment",
            "1",
            "add_back",
        )],
        false,
    );
    invalid_provenance["components"][0]["calculation_status"] = json!("system_calculated");
    invalid_provenance["components"][0]["evidence_reference"] = Value::Null;
    let (status, error) = post_group(app.clone(), invalid_provenance).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "invalid_adjustment_provenance");

    let negative = group_request(
        "negative",
        vec![component(
            "negative-component",
            "other_adjustment",
            "-0.01",
            "add_back",
        )],
        false,
    );
    let (status, error) = post_group(app.clone(), negative).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "invalid_adjustment_component");

    let mut numeric_amount = group_request(
        "numeric-amount",
        vec![component(
            "numeric-component",
            "other_adjustment",
            "1",
            "add_back",
        )],
        false,
    );
    numeric_amount["components"][0]["amount"] = json!(1.25);
    let (status, error) = post_group(app.clone(), numeric_amount).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "malformed_request");

    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(1));
    assert_eq!(demo["adjustment_groups"][0]["key"], "fines");
    assert_eq!(demo["adjustment_groups"][0]["review_state"], "accepted");
}

#[tokio::test]
async fn group_dtos_cover_all_nine_kinds_and_auditor_proposals_remain_unreviewed() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let groups = vec![
        group_request(
            "depreciation",
            vec![
                component(
                    "accounting-depreciation",
                    "accounting_depreciation",
                    "40000",
                    "add_back",
                ),
                component("tax-depreciation", "tax_depreciation", "10000", "deduction"),
            ],
            false,
        ),
        group_request(
            "fines",
            vec![component(
                "fines-leg",
                "fines_and_penalties",
                "1",
                "add_back",
            )],
            false,
        ),
        group_request(
            "entertainment",
            vec![component(
                "entertainment-leg",
                "entertainment",
                "2",
                "add_back",
            )],
            false,
        ),
        group_request(
            "leave",
            vec![component("leave-leg", "leave_provisions", "3", "add_back")],
            false,
        ),
        group_request(
            "prepayments",
            vec![component("prepayment-leg", "prepayments", "4", "deduction")],
            false,
        ),
        group_request(
            "disposal",
            vec![
                component(
                    "accounting-disposal",
                    "accounting_disposal_gain_loss",
                    "5",
                    "deduction",
                ),
                component(
                    "taxable-disposal",
                    "taxable_disposal_gain_loss",
                    "6",
                    "add_back",
                ),
            ],
            false,
        ),
        group_request(
            "other",
            vec![component(
                "other-leg",
                "other_adjustment",
                "0.1234567890123456789012345678",
                "add_back",
            )],
            false,
        ),
    ];

    for request in groups {
        let key = request["key"].as_str().expect("group key").to_owned();
        let (status, body) = post_group(app.clone(), request).await;
        assert_eq!(status, StatusCode::OK, "group {key} failed: {body}");
        assert_eq!(body["group"]["review_state"], "unreviewed");
        assert!(body["group"]["accepted_dependency"].is_null());
    }

    let (_, demo) = get(app, "/api/engagements/demo").await;
    let kinds = demo["adjustment_groups"]
        .as_array()
        .expect("groups")
        .iter()
        .flat_map(|group| group["components"].as_array().expect("components").iter())
        .map(|component| component["kind"].as_str().expect("kind").to_owned())
        .collect::<std::collections::BTreeSet<_>>();
    let expected = [
        "accounting_depreciation",
        "tax_depreciation",
        "fines_and_penalties",
        "entertainment",
        "leave_provisions",
        "prepayments",
        "accounting_disposal_gain_loss",
        "taxable_disposal_gain_loss",
        "other_adjustment",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(kinds, expected);
    let other = demo["adjustment_groups"]
        .as_array()
        .expect("groups")
        .iter()
        .find(|group| group["key"] == "other")
        .expect("other group");
    assert_eq!(
        other["components"][0]["amount"],
        "0.1234567890123456789012345678"
    );
    assert_eq!(
        demo["adjustment_groups"][5]["components"][1]["disposal_type"],
        "capital"
    );
}

#[tokio::test]
async fn trial_balance_revision_stales_only_groups_with_the_matching_dependency_key() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    for (key, dependency_key) in [
        ("dependent", "trial-balance"),
        ("unrelated", "evidence:other"),
    ] {
        let mut request = group_request(
            key,
            vec![component(
                &format!("{key}-leg"),
                "other_adjustment",
                "1",
                "add_back",
            )],
            true,
        );
        request["dependency"]["key"] = json!(dependency_key);
        let (status, body) = post_group(app.clone(), request).await;
        assert_eq!(status, StatusCode::OK, "group failed: {body}");
    }

    import_trial_balance(app.clone()).await;

    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 2);
    let groups = demo["adjustment_groups"].as_array().expect("groups");
    let dependent = groups
        .iter()
        .find(|group| group["key"] == "dependent")
        .expect("dependent");
    let unrelated = groups
        .iter()
        .find(|group| group["key"] == "unrelated")
        .expect("unrelated");
    assert_eq!(dependent["review_state"], "stale");
    assert_eq!(dependent["dependency"]["revision"], 2);
    assert_eq!(unrelated["review_state"], "accepted");
    assert_eq!(unrelated["dependency"]["revision"], 1);
}

#[tokio::test]
async fn complete_workflow_returns_520000_and_an_exact_25_percent_comparison() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    resolve_all_accounts(app.clone()).await;
    let (status, body) = post_group(
        app.clone(),
        group_request(
            "depreciation",
            vec![
                component(
                    "accounting-depreciation",
                    "accounting_depreciation",
                    "40000",
                    "add_back",
                ),
                component("tax-depreciation", "tax_depreciation", "10000", "deduction"),
            ],
            true,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "depreciation failed: {body}");
    let mut fines_component =
        component("fines-add-back", "fines_and_penalties", "5000", "add_back");
    fines_component["classification"] = json!("permanent");
    let (status, body) = post_group(
        app.clone(),
        group_request("fines", vec![fines_component], true),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "fines failed: {body}");

    let (status, bre) = assess_bre(app.clone(), complete_bre_request()).await;
    assert_eq!(status, StatusCode::OK, "BRE failed: {bre}");
    assert_eq!(bre["status"], "eligible");
    assert_eq!(bre["rule_version"], "au-bre-2025-26-draft");
    assert_eq!(bre["passive_ratio"], "0.25");
    assert!(bre["passive_ratio"].is_string());
    assert_eq!(bre["missing_fields"], json!([]));
    assert!(
        bre["warning"]
            .as_str()
            .expect("warning")
            .contains("unauthenticated")
    );

    let (status, reconciliation) = get(app, "/api/engagements/demo/reconciliation").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "reconciliation failed: {reconciliation}"
    );
    assert_eq!(reconciliation["mode"], "local-development");
    assert_eq!(reconciliation["accounting_profit"], "485000");
    assert_eq!(reconciliation["add_backs"], "45000");
    assert_eq!(reconciliation["deductions"], "10000");
    assert_eq!(reconciliation["taxable_income_before_losses"], "520000");
    assert_eq!(reconciliation["difference_summary"]["permanent"], "5000");
    assert_eq!(reconciliation["difference_summary"]["timing"], "30000");
    assert_eq!(reconciliation["difference_summary"]["capital"], "0");
    assert_eq!(reconciliation["difference_summary"]["non_assessable"], "0");
    assert_eq!(reconciliation["difference_summary"]["net_effect"], "35000");
    assert_eq!(reconciliation["validation_errors"], json!([]));
    assert_eq!(reconciliation["bre_assessment"]["status"], "eligible");
    assert_eq!(
        reconciliation["prima_facie_comparison"]["bre_status"],
        "eligible"
    );
    assert_eq!(
        reconciliation["prima_facie_comparison"]["corporate_rate"],
        "base_rate_entity"
    );
    assert_eq!(
        reconciliation["prima_facie_comparison"]["corporate_rate_percentage"],
        "0.25"
    );
    assert_eq!(
        reconciliation["prima_facie_comparison"]["prima_facie_amount"],
        "130000"
    );
    assert!(reconciliation["prima_facie_comparison"]["prima_facie_amount"].is_string());
    assert_eq!(
        reconciliation["prima_facie_comparison"]["not_final_tax_payable"],
        true
    );
    assert_eq!(
        reconciliation["prima_facie_comparison"]["losses_applied"],
        false
    );
    assert_eq!(
        reconciliation["prima_facie_comparison"]["offsets_applied"],
        false
    );
    assert!(
        reconciliation["prima_facie_comparison"]["warning"]
            .as_str()
            .expect("warning")
            .contains("Not final tax payable")
    );
}

#[tokio::test]
async fn cross_year_bre_assessment_keeps_rule_pack_provenance_consistent() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    resolve_all_accounts(app.clone()).await;
    let (status, body) = post_group(
        app.clone(),
        group_request(
            "fines",
            vec![component(
                "fines-add-back",
                "fines_and_penalties",
                "5000",
                "add_back",
            )],
            true,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "fines failed: {body}");

    let mut bre_request = complete_bre_request();
    bre_request["period"] = json!({"start": "2024-07-01", "end": "2025-06-30"});
    let (status, bre) = assess_bre(app.clone(), bre_request).await;
    assert_eq!(status, StatusCode::OK, "BRE failed: {bre}");
    assert_eq!(bre["rule_version"], "au-bre-2024-25-draft");

    let (status, reconciliation) = get(app.clone(), "/api/engagements/demo/reconciliation").await;
    assert_eq!(status, StatusCode::OK, "{reconciliation}");
    assert_eq!(
        reconciliation["prima_facie_comparison"]["bre_rule_version"],
        "au-bre-2024-25-draft"
    );

    let (status, _, bytes) = request(
        app,
        Method::GET,
        "/api/engagements/demo/working-paper.csv",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let csv = String::from_utf8(bytes).expect("UTF-8 working paper");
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
        "2024-25 BRE draft rule pack"
    );
    assert_eq!(&metadata("draft_rule_version")[9], "au-bre-2024-25-draft");
    assert_eq!(
        &metadata("scope")[2],
        "private_company|standalone|2025-07-01..2026-06-30|AUD"
    );
}

#[tokio::test]
async fn missing_and_unsupported_bre_evidence_never_produce_a_numeric_comparison() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    resolve_all_accounts(app.clone()).await;

    let (status, missing) = assess_bre(app.clone(), json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(missing["status"], "insufficient_evidence");
    assert!(missing["passive_ratio"].is_null());
    assert_eq!(
        missing["missing_fields"],
        json!([
            "aggregated_turnover",
            "assessable_income",
            "bre_passive_income",
            "corporate_tax_entity_confirmed",
            "aggregation_complete",
            "passive_income_classification_complete"
        ])
    );
    assert_eq!(missing["reasons"].as_array().map(Vec::len), Some(6));
    let (_, reconciliation) = get(app.clone(), "/api/engagements/demo/reconciliation").await;
    assert!(reconciliation["prima_facie_comparison"].is_null());

    for request in [
        json!({"period": {"start": "2026-07-01", "end": "2027-06-30"}}),
        json!({"group_status": "consolidated"}),
    ] {
        let (status, unsupported) = assess_bre(app.clone(), request).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(unsupported["status"], "unsupported");
        assert_eq!(unsupported["rule_version"], "au-bre-2025-26-draft");
        assert!(unsupported["passive_ratio"].is_null());
        assert!(
            !unsupported["reasons"]
                .as_array()
                .expect("reasons")
                .is_empty()
        );
        let (_, reconciliation) = get(app.clone(), "/api/engagements/demo/reconciliation").await;
        assert!(reconciliation["prima_facie_comparison"].is_null());
    }
}

#[tokio::test]
async fn invalid_bre_input_is_422_and_preserves_the_last_valid_assessment() {
    let app = test_app();
    let (status, _) = assess_bre(app.clone(), complete_bre_request()).await;
    assert_eq!(status, StatusCode::OK);

    let mut negative = complete_bre_request();
    negative["aggregated_turnover"] = json!("-1");
    let (status, error) = assess_bre(app.clone(), negative).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "invalid_bre_input");

    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["bre_assessment"]["status"], "eligible");
    assert_eq!(demo["bre_assessment"]["passive_ratio"], "0.25");
}

#[tokio::test]
async fn reconciliation_returns_validation_errors_and_no_comparison_when_approval_fails() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let (status, body) = post_group(
        app.clone(),
        group_request(
            "unreviewed-fines",
            vec![component(
                "fines-leg",
                "fines_and_penalties",
                "5000",
                "add_back",
            )],
            false,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "group failed: {body}");
    let (status, _) = assess_bre(app.clone(), complete_bre_request()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, reconciliation) = get(app, "/api/engagements/demo/reconciliation").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reconciliation["accounting_profit"], "485000");
    assert!(reconciliation["difference_summary"].is_null());
    assert!(reconciliation["prima_facie_comparison"].is_null());
    let codes = reconciliation["validation_errors"]
        .as_array()
        .expect("validation errors")
        .iter()
        .map(|error| error["code"].as_str().expect("code"))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        codes,
        std::collections::BTreeSet::from([
            "incomplete_account_disposition",
            "review_requirements_unmet",
        ])
    );
}

#[tokio::test]
async fn working_paper_contains_snapshot_provenance_full_bridge_warnings_and_safe_cells() {
    let app = test_app();
    let hostile_csv = TRIAL_BALANCE_CSV
        .replace("Sales", " \t=1+1")
        .replace("Cost of sales", " +2+2")
        .replace("Accounting depreciation", "\t-3+3")
        .replace("Fines and penalties", " @SUM");
    let (status, body) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/import",
        json!({"csv": hostile_csv, "gst_basis": "exclusive"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "hostile-text import failed: {body}");
    resolve_all_accounts(app.clone()).await;
    let mut accounting = component(
        "accounting-depreciation",
        "accounting_depreciation",
        "40000",
        "add_back",
    );
    accounting["evidence_reference"] = json!("@depreciation-evidence");
    let (status, body) = post_group(
        app.clone(),
        group_request(
            "depreciation",
            vec![
                accounting,
                component("tax-depreciation", "tax_depreciation", "10000", "deduction"),
            ],
            true,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "depreciation failed: {body}");
    let mut fines = component("fines-add-back", "fines_and_penalties", "5000", "add_back");
    fines["classification"] = json!("permanent");
    let (status, body) = post_group(app.clone(), group_request("fines", vec![fines], true)).await;
    assert_eq!(status, StatusCode::OK, "fines failed: {body}");
    let (status, _) = assess_bre(app.clone(), complete_bre_request()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, headers, bytes) = request(
        app,
        Method::GET,
        "/api/engagements/demo/working-paper.csv",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/csv; charset=utf-8")
    );
    let text = String::from_utf8(bytes).expect("UTF-8 working paper");
    assert!(text.contains("local-development"));
    assert!(text.contains("unauthenticated"));
    assert!(text.contains("Draft tax rules"));
    assert!(text.contains("Not final tax payable; losses and offsets are not applied."));

    let mut reader = csv::ReaderBuilder::new().from_reader(text.as_bytes());
    let headers = reader.headers().expect("CSV headers").clone();
    assert_eq!(headers.get(0), Some("record_type"));
    assert!(headers.iter().any(|header| header == "disposition"));
    assert!(headers.iter().any(|header| header == "origin"));
    assert!(headers.iter().any(|header| header == "review_state"));
    let records = reader
        .records()
        .map(|record| {
            record
                .expect("valid CSV record")
                .iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let find = |record_type: &str, key: &str| {
        records
            .iter()
            .find(|record| record[0] == record_type && record[1] == key)
            .unwrap_or_else(|| panic!("missing {record_type}/{key}: {records:?}"))
    };
    find("metadata", "generated_at_utc");
    find("metadata", "generation_snapshot");
    assert_eq!(find("metadata", "trial_balance_revision")[2], "1");
    assert_eq!(find("bridge", "accounting_profit")[2], "485000");
    assert_eq!(find("bridge", "add_backs")[2], "45000");
    assert_eq!(find("bridge", "deductions")[2], "10000");
    assert_eq!(find("bridge", "taxable_income_before_losses")[2], "520000");
    assert_eq!(find("difference", "net_effect")[2], "35000");
    assert_eq!(find("bre", "status")[2], "eligible");
    assert_eq!(find("bre", "status")[9], "au-bre-2025-26-draft");
    assert_eq!(find("comparison", "prima_facie_amount")[2], "130000");
    let account = find("trial_balance_account", "4000");
    assert_eq!(account[4], "included:canonical.4000");
    assert_eq!(account[5], "imported");
    assert_eq!(account[6], "resolved");
    let component = find(
        "adjustment_component",
        "depreciation/accounting-depreciation",
    );
    assert_eq!(component[3], "'@depreciation-evidence");
    assert_eq!(component[5], "manual");
    assert_eq!(component[6], "accepted");
    assert_eq!(component[7], "trial-balance");
    assert_eq!(component[8], "1");

    let deduction = find("adjustment_component", "depreciation/tax-depreciation");
    assert_eq!(
        deduction[2], "-10000",
        "trusted negative Decimal cells must not be formula-escaped"
    );

    for (account_code, prefix) in [("4000", "="), ("5000", "+"), ("6000", "-"), ("6100", "@")] {
        let description = &find("trial_balance_account", account_code)[10];
        assert!(description.starts_with('\''));
        assert!(
            description[1..].trim_start().starts_with(prefix),
            "whitespace-prefixed user text was not escaped: {description}"
        );
    }
    for record in &records {
        for (index, cell) in record.iter().enumerate() {
            let trusted_decimal = index == 2
                && (matches!(
                    record[0].as_str(),
                    "trial_balance_account" | "adjustment_component" | "bridge" | "difference"
                ) || (record[0] == "bre" && record[1] == "passive_ratio")
                    || (record[0] == "comparison" && record[1] != "status"));
            if trusted_decimal {
                assert!(
                    cell.parse::<rust_decimal::Decimal>().is_ok(),
                    "trusted Decimal was changed: {cell}"
                );
                continue;
            }
            let trimmed = cell.trim_start();
            assert!(
                !["=", "+", "-", "@"]
                    .iter()
                    .any(|prefix| trimmed.starts_with(prefix)),
                "unsafe spreadsheet cell remained: {cell}"
            );
        }
    }
}

#[tokio::test]
async fn cors_allows_only_the_four_configured_local_web_origins() {
    for origin in [
        "http://localhost:5173",
        "http://127.0.0.1:5173",
        "http://localhost:5174",
        "http://127.0.0.1:5174",
    ] {
        let response = test_app()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/api/health")
                    .header(header::ORIGIN, origin)
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
                    .body(Body::empty())
                    .expect("valid preflight"),
            )
            .await
            .expect("preflight response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|value| value.to_str().ok()),
            Some(origin)
        );
        assert_eq!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
                .and_then(|value| value.to_str().ok()),
            Some("true")
        );
    }

    let response = test_app()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/health")
                .header(header::ORIGIN, "https://example.com")
                .body(Body::empty())
                .expect("valid disallowed-origin request"),
        )
        .await
        .expect("disallowed-origin response");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none()
    );
    assert_ne!(
        response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|value| value.to_str().ok()),
        Some("*")
    );
}

#[tokio::test]
async fn older_trial_balance_dependency_revision_is_422_and_atomic() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let (status, body) = post_group(
        app.clone(),
        group_request(
            "baseline",
            vec![component(
                "baseline-leg",
                "other_adjustment",
                "1",
                "add_back",
            )],
            true,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "baseline group failed: {body}");
    let mut older = group_request(
        "older-dependency",
        vec![component("older-leg", "other_adjustment", "2", "add_back")],
        true,
    );
    older["dependency"]["revision"] = json!(0);

    let (status, error) = post_group(app.clone(), older).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "dependency_revision_mismatch");
    assert_eq!(error["details"]["provided_revision"], 0);
    assert_eq!(error["details"]["current_revision"], 1);
    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 1);
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(1));
    assert_eq!(demo["adjustment_groups"][0]["key"], "baseline");
    assert_eq!(demo["adjustment_groups"][0]["review_state"], "accepted");
}

#[tokio::test]
async fn future_trial_balance_dependency_revision_is_422_and_atomic() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let (status, body) = post_group(
        app.clone(),
        group_request(
            "baseline",
            vec![component(
                "baseline-leg",
                "other_adjustment",
                "1",
                "add_back",
            )],
            true,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "baseline group failed: {body}");
    let mut future = group_request(
        "future-dependency",
        vec![component("future-leg", "other_adjustment", "2", "add_back")],
        true,
    );
    future["dependency"]["revision"] = json!(2);

    let (status, error) = post_group(app.clone(), future).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "dependency_revision_mismatch");
    assert_eq!(error["details"]["provided_revision"], 2);
    assert_eq!(error["details"]["current_revision"], 1);
    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 1);
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(1));
    assert_eq!(demo["adjustment_groups"][0]["key"], "baseline");
    assert_eq!(demo["adjustment_groups"][0]["review_state"], "accepted");
}

#[tokio::test]
async fn dependency_key_whitespace_is_canonicalised_and_blank_keys_are_422() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let mut spaced = group_request(
        "spaced-dependency",
        vec![component("spaced-leg", "other_adjustment", "1", "add_back")],
        true,
    );
    spaced["dependency"]["key"] = json!(" trial-balance ");
    let (status, body) = post_group(app.clone(), spaced).await;
    assert_eq!(status, StatusCode::OK, "spaced dependency failed: {body}");
    assert_eq!(body["group"]["dependency"]["key"], "trial-balance");

    for (index, blank) in ["", " ", " \t\n "].into_iter().enumerate() {
        let mut invalid = group_request(
            &format!("blank-dependency-{index}"),
            vec![component(
                &format!("blank-leg-{index}"),
                "other_adjustment",
                "1",
                "add_back",
            )],
            false,
        );
        invalid["dependency"]["key"] = json!(blank);
        let (status, error) = post_group(app.clone(), invalid).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error["code"], "invalid_adjustment_group");
    }
    let (_, demo) = get(app.clone(), "/api/engagements/demo").await;
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(1));

    import_trial_balance(app.clone()).await;
    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 2);
    assert_eq!(
        demo["adjustment_groups"][0]["dependency"]["key"],
        "trial-balance"
    );
    assert_eq!(demo["adjustment_groups"][0]["dependency"]["revision"], 2);
    assert_eq!(demo["adjustment_groups"][0]["review_state"], "stale");
}

#[tokio::test]
async fn unknown_dependency_revision_fields_are_422_without_group_mutation() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let mut malformed = group_request(
        "unknown-nested-field",
        vec![component("nested-leg", "other_adjustment", "1", "add_back")],
        true,
    );
    malformed["dependency"]["unexpected"] = json!(true);

    let (status, error) = post_group(app.clone(), malformed).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "malformed_request");
    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 1);
    assert_eq!(demo["adjustment_groups"].as_array().map(Vec::len), Some(0));
}

#[tokio::test]
async fn unknown_period_fields_are_422_without_bre_mutation() {
    let app = test_app();
    let (status, _) = assess_bre(app.clone(), complete_bre_request()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, error) = assess_bre(
        app.clone(),
        json!({
            "period": {
                "start": "2025-07-01",
                "end": "2026-06-30",
                "unexpected": "must-not-be-ignored"
            }
        }),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "malformed_request");
    let (_, demo) = get(app, "/api/engagements/demo").await;
    assert_eq!(demo["bre_assessment"]["status"], "eligible");
    assert_eq!(demo["bre_assessment"]["passive_ratio"], "0.25");
}

#[tokio::test]
async fn duplicate_disposition_account_codes_are_422_before_any_update() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    let (status, body) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": "4000", "status": "included", "canonical_account_code": "canonical.original"}
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "initial disposition failed: {body}");

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": "4000", "status": "included", "canonical_account_code": "canonical.changed"},
            {"account_code": " 4000 ", "status": "excluded", "reason": "conflicting duplicate"}
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "duplicate_disposition_account_code");
    assert_eq!(error["details"]["account_code"], "4000");
    let (_, demo) = get(app.clone(), "/api/engagements/demo").await;
    assert_eq!(
        demo["trial_balance"]["accounts"][0]["disposition"]["status"],
        "included"
    );
    assert_eq!(
        demo["trial_balance"]["accounts"][0]["disposition"]["canonical_account_code"],
        "canonical.original"
    );

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": "5000", "status": "included", "canonical_account_code": "expense.cost_of_sales"},
            {"account_code": " \t ", "status": "excluded", "reason": "blank account"}
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "invalid_disposition");
    let (_, demo) = get(app.clone(), "/api/engagements/demo").await;
    assert_eq!(
        demo["trial_balance"]["accounts"][1]["disposition"]["status"],
        "unresolved"
    );

    let (status, body) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({"expected_trial_balance_revision": 1, "updates": [
            {"account_code": " 5000 ", "status": "included", "canonical_account_code": " expense.cost_of_sales "}
        ]}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "trimmed account code failed: {body}"
    );
    assert_eq!(
        body["trial_balance"]["accounts"][1]["disposition"]["canonical_account_code"],
        "expense.cost_of_sales"
    );
}

#[tokio::test]
async fn workspace_endpoint_returns_engagement_and_reconciliation_from_one_snapshot() {
    let app = test_app();
    let (status, empty) = get(app.clone(), "/api/engagements/demo/workspace").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["engagement"]["trial_balance_revision"], 0);
    assert!(empty["reconciliation"].is_null());

    import_trial_balance(app.clone()).await;
    let (status, workspace) = get(app, "/api/engagements/demo/workspace").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(workspace["engagement"]["trial_balance_revision"], 1);
    assert_eq!(workspace["engagement"]["trial_balance"]["revision"], 1);
    assert_eq!(workspace["reconciliation"]["trial_balance_revision"], 1);
    assert_eq!(workspace["reconciliation"]["accounting_profit"], "485000");
    assert_eq!(
        workspace["engagement"]["trial_balance"]["completeness"]["unresolved_account_codes"],
        workspace["reconciliation"]["validation_errors"][0]["unresolved_account_codes"]
    );
}

#[tokio::test]
async fn stale_disposition_revision_is_a_conflict_and_does_not_mutate_the_new_import() {
    let app = test_app();
    import_trial_balance(app.clone()).await;
    import_trial_balance(app.clone()).await;

    let (status, error) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({
            "expected_trial_balance_revision": 1,
            "updates": [
                {"account_code": "4000", "status": "included", "canonical_account_code": "revenue.sales"}
            ]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "stale_trial_balance_revision");
    assert_eq!(error["details"]["expected_revision"], 1);
    assert_eq!(error["details"]["current_revision"], 2);
    let (_, demo) = get(app.clone(), "/api/engagements/demo").await;
    assert_eq!(demo["trial_balance_revision"], 2);
    assert_eq!(
        demo["trial_balance"]["accounts"][0]["disposition"]["status"],
        "unresolved"
    );

    let (status, body) = post(
        app.clone(),
        "/api/engagements/demo/trial-balance/dispositions",
        json!({
            "expected_trial_balance_revision": 2,
            "updates": [
                {"account_code": "4000", "status": "included", "canonical_account_code": "revenue.sales"}
            ]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "current revision failed: {body}");
    assert_eq!(
        body["trial_balance"]["accounts"][0]["disposition"]["canonical_account_code"],
        "revenue.sales"
    );
}
