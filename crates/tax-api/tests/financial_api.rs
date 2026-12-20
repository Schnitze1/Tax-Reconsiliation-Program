use std::{env, future::Future, net::IpAddr, sync::Arc};

use anyhow::{Context, Result, bail};
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use chrono::Duration;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tax_api::{AuthServices, RagServices, app, authenticated_app, demo_state};
use tax_auth::{OidcConfig, OidcService, SessionService};
use tax_persistence::EngagementRepository;
use tax_rag::{provider::DeterministicEmbeddingProvider, repository::RagRepository};
use tokio::sync::Mutex;
use tower::ServiceExt;
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
const TEST_DATABASE_PREFIX: &str = "tax_api_financial_test_";
const BOOTSTRAP_SQL: &str = include_str!("../../../db/bootstrap.sql");
const ISSUER: &str = "http://127.0.0.1:8081/realms/tax-reconciliation";
const CLIENT_ID: &str = "tax-reconciliation-web";
const CALLBACK_URL: &str = "http://127.0.0.1:8080/auth/callback";
const APP_URL: &str = "http://127.0.0.1:5173/";
const FIXTURE_CSV: &str = include_str!("../../../fixtures/trial-balance-2025-26.csv");
const AUTHENTICATED_POSTGRESQL_WARNING: &str = "Authenticated local demonstration using OIDC sessions and PostgreSQL/RLS; not production-hardened.";
const LEGACY_LOCAL_DEVELOPMENT_WARNING: &str =
    "Local-development demo only: unauthenticated, in-memory, and not production security.";
const EXPECTED_DRAFT_RULE_WARNING: &str =
    "Draft tax rules: Tax Rule Owner approval is required; not a lodgement conclusion.";

static TEST_DATABASE_LOCK: Mutex<()> = Mutex::const_new(());

struct Seed {
    engagement: Uuid,
    client_user: Uuid,
    viewer_user: Uuid,
    other_user: Uuid,
    auditor_user: Uuid,
}

struct TestContext {
    admin: PgPool,
    auth: PgPool,
    app: PgPool,
    app_url: String,
    seed: Seed,
}

struct TestSession {
    cookie: String,
    csrf: String,
}

#[tokio::test]
async fn authenticated_postgresql_golden_workflow_survives_repository_restart() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let router = build_router(&context, context.app.clone()).await?;
        let session = issue_session(&context, &router, context.seed.client_user).await?;

        let (status, headers, initial) = request(
            &router,
            Method::GET,
            "/api/engagements/demo/workspace",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_protected_headers(&headers)?;
        assert_eq!(initial["engagement"]["trial_balance_revision"], 0);
        assert!(initial["engagement"]["trial_balance"].is_null());
        assert_authenticated_postgresql_metadata(&initial);
        assert_authenticated_postgresql_metadata(&initial["engagement"]);

        let (status, _, demo) = request(
            &router,
            Method::GET,
            "/api/engagements/demo",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{demo}");
        assert_authenticated_postgresql_metadata(&demo);

        let (status, headers, imported) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(json!({"csv": FIXTURE_CSV, "gst_basis": "exclusive"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{imported}");
        assert_protected_headers(&headers)?;
        assert_eq!(imported["trial_balance_revision"], 1);
        assert_authenticated_postgresql_metadata(&imported);
        assert_eq!(
            imported["trial_balance"]["accounts"][0]["current_source_amount"],
            "1250000"
        );
        assert_eq!(
            imported["trial_balance"]["accounts"][0]["comparative_source_amount"],
            "1100000"
        );

        let updates = ["4000", "5000", "6000", "6100"]
            .into_iter()
            .map(|account_code| {
                json!({
                    "account_code": account_code,
                    "status": "included",
                    "canonical_account_code": format!("canonical.{account_code}")
                })
            })
            .collect::<Vec<_>>();
        let (status, _, resolved) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/dispositions",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(json!({"expected_trial_balance_revision": 1, "updates": updates})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{resolved}");
        assert_authenticated_postgresql_metadata(&resolved);
        assert_eq!(
            resolved["trial_balance"]["completeness"]["is_complete"],
            true
        );

        for group in [depreciation_group(), fines_group()] {
            let (status, _, body) = request(
                &router,
                Method::POST,
                "/api/engagements/demo/adjustment-groups",
                Some(&session.cookie),
                Some(&session.csrf),
                Some(group),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_authenticated_postgresql_metadata(&body);
            assert_eq!(body["group"]["review_state"], "accepted");
        }

        let (status, _, bre) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/bre-assessment",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(complete_bre()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{bre}");
        assert_authenticated_postgresql_metadata(&bre);
        assert_eq!(bre["status"], "eligible");
        assert_eq!(bre["passive_ratio"], "0.25");

        let (status, _, reconciliation) = request(
            &router,
            Method::GET,
            "/api/engagements/demo/reconciliation",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{reconciliation}");
        assert_golden_reconciliation(&reconciliation);

        let (status, headers, csv) = request_bytes(
            &router,
            Method::GET,
            "/api/engagements/demo/working-paper.csv",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_protected_headers(&headers)?;
        let csv = String::from_utf8(csv)?;
        assert!(csv.contains("taxable_income_before_losses"));
        assert!(csv.contains("520000"));
        assert!(csv.contains("130000"));
        assert!(csv.contains(AUTHENTICATED_POSTGRESQL_WARNING));
        let lowercase_csv = csv.to_lowercase();
        assert!(!lowercase_csv.contains("unauthenticated"));
        assert!(!lowercase_csv.contains("in-memory"));
        let records = csv::ReaderBuilder::new()
            .from_reader(csv.as_bytes())
            .records()
            .map(|record| {
                record
                    .expect("valid authenticated CSV record")
                    .iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let metadata = |key: &str| {
            records
                .iter()
                .find(|record| record[0] == "metadata" && record[1] == key)
                .unwrap_or_else(|| panic!("missing authenticated metadata/{key}"))
        };
        assert_eq!(metadata("mode")[2], "oidc");
        assert_eq!(metadata("mode")[6], "authenticated");
        assert_eq!(metadata("mode")[11], AUTHENTICATED_POSTGRESQL_WARNING);
        assert!(metadata("generation_snapshot")[3].contains("PostgreSQL"));
        assert!(metadata("generation_snapshot")[3].contains("persist"));
        assert_eq!(
            metadata("generation_snapshot")[11],
            EXPECTED_DRAFT_RULE_WARNING
        );

        // A new application pool and router must reconstruct the same workpaper;
        // no state from the first in-memory demo or repository is reused.
        let restarted_pool = PgPool::connect(&context.app_url).await?;
        let restarted = build_router(&context, restarted_pool.clone()).await?;
        let (status, _, workspace) = request(
            &restarted,
            Method::GET,
            "/api/engagements/demo/workspace",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{workspace}");
        assert_authenticated_postgresql_metadata(&workspace);
        assert_authenticated_postgresql_metadata(&workspace["engagement"]);
        assert_eq!(workspace["engagement"]["trial_balance_revision"], 1);
        assert_eq!(
            workspace["engagement"]["adjustment_groups"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        assert_golden_reconciliation(&workspace["reconciliation"]);
        restarted_pool.close().await;

        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT event_type, count(*) FROM public.audit_events \
             WHERE engagement_id = $1 GROUP BY event_type ORDER BY event_type",
        )
        .bind(context.seed.engagement)
        .fetch_all(&context.admin)
        .await?;
        assert_eq!(
            events,
            vec![
                ("adjustment_group.created".to_owned(), 2),
                ("bre.assessed".to_owned(), 1),
                ("trial_balance.dispositions_updated".to_owned(), 1),
                ("trial_balance.imported".to_owned(), 1),
            ]
        );
        let source: String = sqlx::query_scalar(
            "SELECT source_csv FROM public.trial_balance_revisions WHERE engagement_id = $1",
        )
        .bind(context.seed.engagement)
        .fetch_one(&context.admin)
        .await?;
        assert_eq!(source, FIXTURE_CSV);

        context.app.close().await;
        context.auth.close().await;
        context.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn authenticated_postgresql_cross_year_bre_provenance_survives_restart() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let router = build_router(&context, context.app.clone()).await?;
        let session = issue_session(&context, &router, context.seed.client_user).await?;

        let (status, _, imported) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(json!({"csv": FIXTURE_CSV, "gst_basis": "exclusive"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{imported}");
        let updates = ["4000", "5000", "6000", "6100"]
            .into_iter()
            .map(|account_code| {
                json!({
                    "account_code": account_code,
                    "status": "included",
                    "canonical_account_code": format!("canonical.{account_code}")
                })
            })
            .collect::<Vec<_>>();
        let (status, _, resolved) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/dispositions",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(json!({"expected_trial_balance_revision": 1, "updates": updates})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{resolved}");
        let (status, _, group) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(fines_group()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{group}");

        let mut bre_request = complete_bre();
        bre_request["period"] = json!({"start": "2024-07-01", "end": "2025-06-30"});
        let (status, _, bre) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/bre-assessment",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(bre_request),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{bre}");
        assert_eq!(bre["rule_version"], "au-bre-2024-25-draft");

        let (status, _, reconciliation) = request(
            &router,
            Method::GET,
            "/api/engagements/demo/reconciliation",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{reconciliation}");
        assert_eq!(
            reconciliation["prima_facie_comparison"]["bre_rule_version"],
            "au-bre-2024-25-draft"
        );

        let restarted_pool = PgPool::connect(&context.app_url).await?;
        let restarted = build_router(&context, restarted_pool.clone()).await?;
        let (status, _, csv) = request_bytes(
            &restarted,
            Method::GET,
            "/api/engagements/demo/working-paper.csv",
            Some(&session.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let csv = String::from_utf8(csv)?;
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

        restarted_pool.close().await;
        context.app.close().await;
        context.auth.close().await;
        context.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn authenticated_postgresql_authorization_and_revision_errors_are_mapped() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let router = build_router(&context, context.app.clone()).await?;
        let client = issue_session(&context, &router, context.seed.client_user).await?;
        let viewer = issue_session(&context, &router, context.seed.viewer_user).await?;
        let other = issue_session(&context, &router, context.seed.other_user).await?;
        let auditor = issue_session(&context, &router, context.seed.auditor_user).await?;
        let import = json!({"csv": FIXTURE_CSV, "gst_basis": "exclusive"});

        let (status, _, _) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&client.cookie),
            Some(&client.csrf),
            Some(import.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, _) = request(
            &router,
            Method::GET,
            "/api/engagements/demo/workspace",
            Some(&viewer.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, viewer_error) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&viewer.cookie),
            Some(&viewer.csrf),
            Some(import.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{viewer_error}");
        assert_eq!(viewer_error["code"], "engagement_access_denied");

        let (status, _, other_error) = request(
            &router,
            Method::GET,
            "/api/engagements/demo/workspace",
            Some(&other.cookie),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{other_error}");
        assert_eq!(other_error["code"], "engagement_not_found");
        let (status, _, other_error) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/import",
            Some(&other.cookie),
            Some(&other.csrf),
            Some(import),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{other_error}");

        let proposal = group_request("auditor-proposal", false);
        let (status, _, proposed) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&auditor.cookie),
            Some(&auditor.csrf),
            Some(proposal),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{proposed}");
        assert_eq!(proposed["group"]["review_state"], "unreviewed");
        let (status, _, denied) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&auditor.cookie),
            Some(&auditor.csrf),
            Some(group_request("auditor-acceptance", true)),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(denied["code"], "management_acceptance_denied");

        let (status, _, conflict) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/dispositions",
            Some(&client.cookie),
            Some(&client.csrf),
            Some(json!({
                "expected_trial_balance_revision": 0,
                "updates": [{
                    "account_code": "4000",
                    "status": "included",
                    "canonical_account_code": "revenue.sales"
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
        assert_eq!(conflict["code"], "stale_trial_balance_revision");
        assert_eq!(conflict["details"]["current_revision"], 1);

        let (status, _, invalid) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/trial-balance/dispositions",
            Some(&client.cookie),
            Some(&client.csrf),
            Some(json!({
                "expected_trial_balance_revision": 1,
                "updates": [{
                    "account_code": "4000",
                    "status": "included",
                    "canonical_account_code": " "
                }]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{invalid}");
        assert_eq!(invalid["code"], "invalid_disposition");

        let mut stale_dependency = group_request("stale-dependency", false);
        stale_dependency["dependency"]["revision"] = json!(0);
        let (status, _, dependency_error) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&client.cookie),
            Some(&client.csrf),
            Some(stale_dependency),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{dependency_error}"
        );
        assert_eq!(dependency_error["code"], "dependency_revision_mismatch");

        let (status, _, duplicate) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/adjustment-groups",
            Some(&auditor.cookie),
            Some(&auditor.csrf),
            Some(group_request("auditor-proposal", false)),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{duplicate}");
        assert_eq!(duplicate["code"], "duplicate_adjustment_group");

        context.app.close().await;
        context.auth.close().await;
        context.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rag_ingestion_and_cited_retrieval_workflow() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let context = setup(&admin_url, &database).await?;
        let router = build_router(&context, context.app.clone()).await?;
        let session = issue_session(&context, &router, context.seed.client_user).await?;
        let document = json!({
            "original_filename": "vera.md",
            "media_type": "text/markdown",
            "source_text": "## Page 2\n\n### Fines & Penalties\n\nTraffic infringement of $12,551."
        });
        let (status, _, ingested) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/documents",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(document),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ingested}");
        assert_eq!(ingested["chunk_count"], 1);

        let (status, headers, answer) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/rag/retrieve",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(json!({"query": "fines and traffic infringement", "top_k": 2})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_protected_headers(&headers)?;
        assert_eq!(answer["status"], "success");
        assert_eq!(answer["citations"][0]["page_number"], 2);
        assert!(
            answer["citations"][0]["quote"]
                .as_str()
                .context("citation quote")?
                .contains("Traffic infringement")
        );

        let (status, _, missing) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/rag/retrieve",
            Some(&session.cookie),
            Some(&session.csrf),
            Some(json!({"query": "unrelated unsupported concept", "top_k": 2})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{missing}");
        assert_eq!(missing["status"], "insufficient_evidence");
        assert_eq!(missing["citations"], json!([]));

        let other = issue_session(&context, &router, context.seed.other_user).await?;
        let (status, _, denied) = request(
            &router,
            Method::POST,
            "/api/engagements/demo/rag/retrieve",
            Some(&other.cookie),
            Some(&other.csrf),
            Some(json!({"query": "fines", "top_k": 2})),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(denied["code"], "rag_access_denied");

        context.app.close().await;
        context.auth.close().await;
        context.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn legacy_local_development_metadata_remains_unauthenticated_and_in_memory() -> Result<()> {
    let router = app(demo_state());
    let (status, _, body) = request(
        &router,
        Method::GET,
        "/api/engagements/demo",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["mode"], "local-development");
    assert_eq!(body["warning"], LEGACY_LOCAL_DEVELOPMENT_WARNING);
    assert!(
        body["warning"]
            .as_str()
            .expect("warning")
            .contains("unauthenticated")
    );
    assert!(
        body["warning"]
            .as_str()
            .expect("warning")
            .contains("in-memory")
    );
    assert_eq!(body["draft_rule_warning"], EXPECTED_DRAFT_RULE_WARNING);
    Ok(())
}

fn assert_authenticated_postgresql_metadata(value: &Value) {
    assert_eq!(value["mode"], "oidc");
    assert_eq!(value["warning"], AUTHENTICATED_POSTGRESQL_WARNING);
    assert_eq!(value["draft_rule_warning"], EXPECTED_DRAFT_RULE_WARNING);
    let warning = value["warning"].as_str().expect("authenticated warning");
    assert!(!warning.contains("unauthenticated"));
    assert!(!warning.contains("in-memory"));
}

fn assert_golden_reconciliation(value: &Value) {
    assert_authenticated_postgresql_metadata(value);
    assert_eq!(value["accounting_profit"], "485000");
    assert_eq!(value["add_backs"], "45000");
    assert_eq!(value["deductions"], "10000");
    assert_eq!(value["taxable_income_before_losses"], "520000");
    assert_eq!(value["difference_summary"]["permanent"], "5000");
    assert_eq!(value["difference_summary"]["timing"], "30000");
    assert_eq!(value["difference_summary"]["net_effect"], "35000");
    assert_eq!(value["validation_errors"], json!([]));
    assert_eq!(
        value["prima_facie_comparison"]["corporate_rate_percentage"],
        "0.25"
    );
    assert_eq!(
        value["prima_facie_comparison"]["prima_facie_amount"],
        "130000"
    );
}

fn component(key: &str, kind: &str, amount: &str, direction: &str, classification: &str) -> Value {
    json!({
        "key": key,
        "kind": kind,
        "amount": amount,
        "direction": direction,
        "classification": classification,
        "origin": "manual",
        "calculation_status": "manual_evidence_linked",
        "evidence_reference": format!("evidence-{key}")
    })
}

fn group_request(key: &str, accepted: bool) -> Value {
    json!({
        "key": key,
        "dependency": {"key": "trial-balance", "revision": 1},
        "components": [component(
            &format!("{key}-component"),
            "other_adjustment",
            "1",
            "add_back",
            "permanent"
        )],
        "management_accepted": accepted
    })
}

fn depreciation_group() -> Value {
    json!({
        "key": "depreciation",
        "dependency": {"key": "trial-balance", "revision": 1},
        "components": [
            component("accounting-depreciation", "accounting_depreciation", "40000", "add_back", "timing"),
            component("tax-depreciation", "tax_depreciation", "10000", "deduction", "timing")
        ],
        "management_accepted": true
    })
}

fn fines_group() -> Value {
    json!({
        "key": "fines",
        "dependency": {"key": "trial-balance", "revision": 1},
        "components": [component(
            "fines-add-back",
            "fines_and_penalties",
            "5000",
            "add_back",
            "permanent"
        )],
        "management_accepted": true
    })
}

fn complete_bre() -> Value {
    json!({
        "aggregated_turnover": "1000000",
        "assessable_income": "1000000",
        "bre_passive_income": "250000",
        "corporate_tax_entity_confirmed": true,
        "aggregation_complete": true,
        "passive_income_classification_complete": true
    })
}

fn assert_protected_headers(headers: &HeaderMap) -> Result<()> {
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .context("Cache-Control")?,
        "no-store"
    );
    let vary = headers
        .get_all(header::VARY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|value| value.trim().eq_ignore_ascii_case("cookie"));
    assert!(vary, "protected response must Vary by Cookie");
    Ok(())
}

async fn build_router(context: &TestContext, engagement_pool: PgPool) -> Result<Router> {
    let oidc = OidcService::discover(context.auth.clone(), oidc_config()?).await?;
    let engagement_repository = EngagementRepository::new(engagement_pool);
    let services = AuthServices::new(oidc, session_service(context)?, APP_URL, CALLBACK_URL, true)?
        .with_engagement_repository(engagement_repository.clone(), context.seed.engagement)
        .with_rag(RagServices::new(
            RagRepository::new(engagement_repository.pool().clone()),
            Arc::new(DeterministicEmbeddingProvider::default()),
        ));
    Ok(authenticated_app(demo_state(), services))
}

async fn issue_session(
    context: &TestContext,
    router: &Router,
    user_id: Uuid,
) -> Result<TestSession> {
    let issued = session_service(context)?
        .issue_password_only_session_for_test(user_id)
        .await?;
    sqlx::query(
        "UPDATE public.sessions SET amr = '[\"otp\"]', auth_time = statement_timestamp(), \
         mfa_satisfied_at = statement_timestamp() WHERE id = $1",
    )
    .bind(issued.session().session_id)
    .execute(&context.admin)
    .await?;
    let cookie = format!("tax_session={}", issued.session_token());
    let (status, _, me) = request(router, Method::GET, "/auth/me", Some(&cookie), None, None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    let csrf = me["csrf_token"].as_str().context("CSRF token")?.to_owned();
    Ok(TestSession { cookie, csrf })
}

fn oidc_config() -> Result<OidcConfig> {
    Ok(OidcConfig::new(
        ISSUER,
        CLIENT_ID,
        CALLBACK_URL,
        Duration::minutes(10),
    )?)
}

fn session_service(context: &TestContext) -> Result<SessionService> {
    Ok(SessionService::new(
        context.auth.clone(),
        Duration::hours(1),
        Duration::minutes(15),
    )?)
}

async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let (status, headers, bytes) =
        request_bytes(app, method.clone(), uri, cookie, csrf, body).await;
    let value = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        panic!("expected JSON response from {method} {uri}: {error}; body={bytes:?}")
    });
    (status, headers, value)
}

async fn request_bytes(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        builder = builder.header("x-csrf-token", csrf);
    }
    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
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

async fn run_isolated<F, Fut>(scenario: F) -> Result<()>
where
    F: FnOnce(String, String) -> Fut + 'static,
    Fut: Future<Output = Result<()>> + 'static,
{
    let _guard = TEST_DATABASE_LOCK.lock().await;
    let admin_url = env::var("TAX_TEST_ADMIN_URL").unwrap_or_else(|_| DEFAULT_ADMIN_URL.into());
    let admin_url = validate_test_admin_url(&admin_url)?;
    let database = format!("{TEST_DATABASE_PREFIX}{}", Uuid::new_v4().simple());
    let admin = PgPool::connect(&admin_url).await?;
    sqlx::query(&format!("CREATE DATABASE {database}"))
        .execute(&admin)
        .await?;
    admin.close().await;

    let scenario = scenario(admin_url.clone(), database.clone());
    let scenario = tokio::task::LocalSet::new()
        .run_until(async move { tokio::task::spawn_local(scenario).await })
        .await;
    let cleanup = cleanup_test_database(&admin_url, &database).await;
    match scenario {
        Ok(Ok(())) => cleanup,
        Ok(Err(error)) => {
            if let Err(cleanup_error) = cleanup {
                return Err(error.context(format!("cleanup also failed: {cleanup_error:#}")));
            }
            Err(error)
        }
        Err(join_error) => {
            cleanup?;
            std::panic::resume_unwind(join_error.into_panic());
        }
    }
}

async fn setup(admin_url: &str, database: &str) -> Result<TestContext> {
    let database_admin_url = database_url(admin_url, database)?;
    let admin = PgPool::connect(&database_admin_url).await?;
    bootstrap_and_migrate(&admin, database).await?;
    let seed = seed(&admin).await?;
    let (auth, _) =
        connect_runtime_role(&admin, &database_admin_url, database, "auth", "tax_auth").await?;
    let (app, app_url) =
        connect_runtime_role(&admin, &database_admin_url, database, "app", "tax_app").await?;
    Ok(TestContext {
        admin,
        auth,
        app,
        app_url,
        seed,
    })
}

async fn bootstrap_and_migrate(admin: &PgPool, database: &str) -> Result<()> {
    let mut connection = admin.acquire().await?;
    sqlx::query(BOOTSTRAP_SQL).execute(&mut *connection).await?;
    sqlx::query(&format!(
        "GRANT CONNECT ON DATABASE {} TO tax_migrator",
        quote_identifier(database)
    ))
    .execute(&mut *connection)
    .await?;
    sqlx::query("REVOKE CREATE ON SCHEMA public FROM PUBLIC")
        .execute(&mut *connection)
        .await?;
    sqlx::query("GRANT USAGE ON SCHEMA public TO tax_app")
        .execute(&mut *connection)
        .await?;
    sqlx::query("GRANT USAGE, CREATE ON SCHEMA public TO tax_migrator WITH GRANT OPTION")
        .execute(&mut *connection)
        .await?;
    let migration_result = async {
        sqlx::query("SET ROLE tax_migrator")
            .execute(&mut *connection)
            .await?;
        sqlx::migrate!("../tax-persistence/migrations")
            .run(&mut *connection)
            .await
            .context("run API financial migrations as tax_migrator")
    }
    .await;
    let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
    migration_result?;
    reset_result?;
    Ok(())
}

async fn connect_runtime_role(
    admin: &PgPool,
    database_admin_url: &str,
    database: &str,
    suffix: &str,
    base_role: &str,
) -> Result<(PgPool, String)> {
    let role = format!("{database}_{suffix}");
    let password = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(&format!(
        "CREATE ROLE {role} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE \
         NOBYPASSRLS INHERIT PASSWORD '{password}'"
    ))
    .execute(admin)
    .await?;
    sqlx::query(&format!("GRANT {base_role} TO {role}"))
        .execute(admin)
        .await?;
    let mut url = Url::parse(database_admin_url)?;
    url.set_username(&role)
        .map_err(|_| anyhow::anyhow!("could not set runtime username"))?;
    url.set_password(Some(&password))
        .map_err(|_| anyhow::anyhow!("could not set runtime password"))?;
    let url = url.to_string();
    let pool = PgPool::connect(&url).await?;
    Ok((pool, url))
}

async fn seed(pool: &PgPool) -> Result<Seed> {
    let client_org = Uuid::new_v4();
    let other_org = Uuid::new_v4();
    let auditor_org = Uuid::new_v4();
    for (id, name, kind) in [
        (client_org, "API Financial Client", "client"),
        (other_org, "API Other Client", "client"),
        (auditor_org, "API Financial Auditor", "auditor"),
    ] {
        sqlx::query(
            "INSERT INTO public.organisations (id, name, organisation_kind) VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(name)
        .bind(kind)
        .execute(pool)
        .await?;
    }
    let client_user = Uuid::new_v4();
    let viewer_user = Uuid::new_v4();
    let other_user = Uuid::new_v4();
    let auditor_user = Uuid::new_v4();
    for (id, email) in [
        (client_user, "preparer@api-client.test"),
        (viewer_user, "viewer@api-client.test"),
        (other_user, "preparer@api-other.test"),
        (auditor_user, "auditor@api-auditor.test"),
    ] {
        sqlx::query("INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, $2)")
            .bind(id)
            .bind(email)
            .execute(pool)
            .await?;
    }
    for (org, user, role) in [
        (client_org, client_user, "preparer"),
        (client_org, viewer_user, "viewer"),
        (other_org, other_user, "preparer"),
        (auditor_org, auditor_user, "auditor"),
    ] {
        sqlx::query(
            "INSERT INTO public.organisation_memberships (organisation_id, user_id, role) \
             VALUES ($1, $2, $3)",
        )
        .bind(org)
        .bind(user)
        .bind(role)
        .execute(pool)
        .await?;
    }
    let engagement = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.engagements \
         (id, client_organisation_id, name, entity_name, entity_kind, group_status, \
          period_start, period_end, currency, created_by) \
         VALUES ($1, $2, 'API Financial Engagement', 'API Financial Entity Pty Ltd', \
                 'private_company', 'standalone', '2025-07-01', '2026-06-30', 'AUD', $3)",
    )
    .bind(engagement)
    .bind(client_org)
    .bind(client_user)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO public.engagement_grants \
         (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
         VALUES ($1, $2, now() - interval '1 hour', now() + interval '2 hours', $3)",
    )
    .bind(engagement)
    .bind(auditor_org)
    .bind(client_user)
    .execute(pool)
    .await?;
    Ok(Seed {
        engagement,
        client_user,
        viewer_user,
        other_user,
        auditor_user,
    })
}

async fn cleanup_test_database(admin_url: &str, database: &str) -> Result<()> {
    if !database.starts_with(TEST_DATABASE_PREFIX) || database == "tax_reconciliation" {
        bail!("refusing to drop a non-test database: {database}");
    }
    let admin = PgPool::connect(admin_url).await?;
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = $1 AND pid <> pg_backend_pid()",
    )
    .bind(database)
    .execute(&admin)
    .await?;
    let drop_result = sqlx::query(&format!("DROP DATABASE {database}"))
        .execute(&admin)
        .await;
    let role_result = async {
        for suffix in ["auth", "app"] {
            sqlx::query(&format!("DROP ROLE IF EXISTS {database}_{suffix}"))
                .execute(&admin)
                .await?;
        }
        Ok::<(), sqlx::Error>(())
    }
    .await;
    admin.close().await;
    drop_result?;
    role_result?;
    Ok(())
}

fn validate_test_admin_url(admin_url: &str) -> Result<String> {
    let url = Url::parse(admin_url)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(domain)) => {
            domain.eq_ignore_ascii_case("localhost")
                || domain
                    .parse::<IpAddr>()
                    .is_ok_and(|address| address.is_loopback())
        }
        _ => false,
    };
    if !loopback || url.port() != Some(55_432) {
        bail!("TAX_TEST_ADMIN_URL must use a loopback host and explicit port 55432");
    }
    Ok(url.into())
}

fn database_url(admin_url: &str, database: &str) -> Result<String> {
    let mut url = Url::parse(admin_url)?;
    url.set_path(database);
    Ok(url.into())
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}
