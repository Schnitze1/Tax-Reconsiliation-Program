use std::{env, future::Future, net::IpAddr};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal_macros::dec;
use sqlx::PgPool;
use tax_domain::{
    adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ReviewState, ValueOrigin,
    },
    bre::{BreInput, BreStatus},
    scope::{GroupStatus, IncomePeriod},
    trial_balance::{AccountDisposition, DispositionError, GstBasis},
};
use tax_persistence::{EngagementRepository, EngagementRepositoryError, SessionContext};
use tokio::sync::Mutex;
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
const TEST_DATABASE_PREFIX: &str = "tax_financial_test_";
const BOOTSTRAP_SQL: &str = include_str!("../../../db/bootstrap.sql");
const FIXTURE_CSV: &str = include_str!("../../../fixtures/trial-balance-2025-26.csv");

static TEST_DATABASE_LOCK: Mutex<()> = Mutex::const_new(());

struct TestLogin {
    name: String,
    password: String,
}

struct Seed {
    engagement: Uuid,
    grant: Uuid,
    client_user: Uuid,
    client_session: Uuid,
    viewer_user: Uuid,
    viewer_session: Uuid,
    other_org_user: Uuid,
    other_org_session: Uuid,
    auditor_users: [Uuid; 3],
    auditor_sessions: [Uuid; 3],
}

struct Harness {
    admin: PgPool,
    app: PgPool,
    app_url: String,
    seed: Seed,
}

#[tokio::test]
async fn financial_roundtrip_conflicts_staleness_bre_audit_and_restart() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;

        let empty = repository
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert_eq!(empty.trial_balance_revision, 0);
        assert!(empty.trial_balance.is_none());
        assert_eq!(empty.bre_assessment.status, BreStatus::InsufficientEvidence);
        assert_eq!(empty.scope.period.start, date(2025, 7, 1));
        assert_eq!(empty.scope.period.end, date(2026, 6, 30));

        let imported = repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        assert_eq!(imported.trial_balance_revision, 1);
        let trial_balance = imported.trial_balance.as_ref().expect("imported trial balance");
        assert_eq!(trial_balance.rows().len(), 4);
        assert_eq!(
            trial_balance
                .accounting_profit()?
                .amount(),
            dec!(485000)
        );
        assert_eq!(
            trial_balance
                .comparative_accounting_profit()?
                .expect("complete comparative amounts")
                .amount(),
            dec!(415000)
        );
        let sales = trial_balance.row("4000").expect("sales row");
        assert_eq!(sales.current_source_amount().amount(), dec!(1250000));
        assert_eq!(sales.current_amount().amount(), dec!(1250000));
        assert_eq!(
            sales
                .comparative_source_amount()
                .expect("source comparative")
                .amount(),
            dec!(1100000)
        );
        assert_eq!(sales.note_reference(), Some("3"));
        assert_eq!(
            trial_balance
                .completeness_report()
                .unresolved_account_codes(),
            &["4000".to_owned(), "5000".to_owned(), "6000".to_owned(), "6100".to_owned()]
        );

        // A fresh pool and repository prove that reconstruction does not rely on process memory.
        let restarted_pool = PgPool::connect(&harness.app_url).await?;
        let restarted = EngagementRepository::new(restarted_pool.clone());
        let reloaded = restarted
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert_eq!(reloaded.trial_balance_revision, 1);
        assert_eq!(
            reloaded
                .trial_balance
                .as_ref()
                .expect("reloaded trial balance")
                .row("6000")
                .expect("depreciation row")
                .comparative_amount()
                .expect("comparative")
                .amount(),
            dec!(35000)
        );
        restarted_pool.close().await;

        let updates = vec![
            (
                "4000".to_owned(),
                AccountDisposition::included("revenue.sales")?,
            ),
            (
                "5000".to_owned(),
                AccountDisposition::excluded("No further reconciliation treatment")?,
            ),
            (
                "6000".to_owned(),
                AccountDisposition::included("expense.depreciation")?,
            ),
            (
                "6100".to_owned(),
                AccountDisposition::included("expense.fines")?,
            ),
        ];
        let resolved = repository
            .update_dispositions(seed.client_session, seed.engagement, 1, updates.clone())
            .await?;
        let resolved_tb = resolved.trial_balance.as_ref().expect("resolved trial balance");
        assert!(resolved_tb.completeness_report().is_complete());
        assert_eq!(resolved_tb.completeness_report().included_count(), 3);
        assert_eq!(resolved_tb.completeness_report().excluded_count(), 1);
        assert_eq!(
            resolved_tb
                .row("5000")
                .expect("excluded row")
                .disposition()
                .exclusion_reason(),
            Some("No further reconciliation treatment")
        );

        let conflict = repository
            .update_dispositions(
                seed.client_session,
                seed.engagement,
                0,
                vec![updates[0].clone()],
            )
            .await
            .expect_err("an expected-revision mismatch must conflict");
        assert!(matches!(
            conflict,
            EngagementRepositoryError::RevisionConflict {
                expected: 0,
                actual: 1
            }
        ));

        let duplicate = repository
            .update_dispositions(
                seed.client_session,
                seed.engagement,
                1,
                vec![updates[0].clone(), updates[0].clone()],
            )
            .await
            .expect_err("duplicate accounts must reject the whole batch");
        assert!(matches!(
            duplicate,
            EngagementRepositoryError::DuplicateDispositionAccount(account)
                if account == "4000"
        ));

        let atomic_error = repository
            .update_dispositions(
                seed.client_session,
                seed.engagement,
                1,
                vec![
                    (
                        "4000".to_owned(),
                        AccountDisposition::included("revenue.changed")?,
                    ),
                    (
                        "not-in-source".to_owned(),
                        AccountDisposition::included("unknown")?,
                    ),
                ],
            )
            .await
            .expect_err("an unknown account must reject the entire disposition batch");
        assert!(matches!(
            atomic_error,
            EngagementRepositoryError::Disposition(
                DispositionError::UnknownAccountCode(account)
            ) if account == "not-in-source"
        ));
        let unchanged = repository
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert_eq!(
            unchanged
                .trial_balance
                .as_ref()
                .expect("unchanged trial balance")
                .row("4000")
                .expect("unchanged sales row")
                .disposition()
                .canonical_account_code(),
            Some("revenue.sales")
        );

        let stale_dependency = repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "stale-dependency",
                    DependencyRevision::new("trial-balance", 0),
                    "stale-dependency-component",
                    dec!(1),
                ),
                false,
            )
            .await
            .expect_err("a trial-balance dependency must match the current revision");
        assert!(matches!(
            stale_dependency,
            EngagementRepositoryError::DependencyRevisionMismatch {
                provided: 0,
                current: 1
            }
        ));

        let trial_group = accepted_group(
            "fines",
            DependencyRevision::new("trial-balance", 1),
            "fines-add-back",
            dec!(5000),
        );
        let created = repository
            .create_adjustment_group(seed.client_session, seed.engagement, trial_group, true)
            .await?;
        let stored_trial_group = created
            .groups
            .iter()
            .find(|stored| stored.group.key() == "fines")
            .expect("accepted trial-balance group");
        assert_eq!(stored_trial_group.group.review_state(), ReviewState::Accepted);
        assert_eq!(
            stored_trial_group.group.accepted_dependency(),
            Some(&DependencyRevision::new("trial-balance", 1))
        );
        assert_eq!(
            stored_trial_group.group.components()[0].evidence_reference(),
            Some("workpaper-fines")
        );
        let duplicate_group = repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "fines",
                    DependencyRevision::new("trial-balance", 1),
                    "different-component",
                    dec!(1),
                ),
                false,
            )
            .await
            .expect_err("group keys are unique within an engagement");
        assert!(matches!(
            duplicate_group,
            EngagementRepositoryError::DuplicateAdjustmentGroup(key) if key == "fines"
        ));

        let unrelated_group = accepted_group(
            "unrelated-evidence",
            DependencyRevision::new("evidence:fixed", 7),
            "other-add-back",
            dec!(25),
        );
        repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                unrelated_group,
                true,
            )
            .await?;

        let bre_input = BreInput {
            aggregated_turnover: Some(dec!(49999999.99)),
            assessable_income: Some(dec!(1000000)),
            bre_passive_income: Some(dec!(800000)),
            corporate_tax_entity_confirmed: Some(true),
            aggregation_complete: Some(true),
            passive_income_classification_complete: Some(true),
            period: IncomePeriod::new(date(2025, 7, 1), date(2026, 6, 30)),
            group_status: GroupStatus::Standalone,
        };
        let assessed = repository
            .assess_bre(seed.client_session, seed.engagement, bre_input)
            .await?;
        assert_eq!(assessed.bre_assessment.status, BreStatus::Eligible);
        assert_eq!(assessed.bre_assessment.passive_ratio, Some(dec!(0.8)));
        assert_eq!(
            assessed.bre_assessment.rule_version,
            "au-bre-2025-26-draft"
        );

        let statutory: (
            String,
            String,
            String,
            bool,
            bool,
            bool,
            Uuid,
            DateTime<Utc>,
        ) = sqlx::query_as(
            "SELECT aggregated_turnover, assessable_income, bre_passive_income, \
                    corporate_tax_entity_confirmed, aggregation_complete, \
                    passive_income_classification_complete, assessed_by, assessed_at \
             FROM public.bre_assessments WHERE engagement_id = $1",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(statutory.0, "49999999.99");
        assert_eq!(statutory.1, "1000000");
        assert_eq!(statutory.2, "800000");
        assert!(statutory.3 && statutory.4 && statutory.5);
        assert_eq!(statutory.6, seed.client_user);
        let bre_context: (NaiveDate, NaiveDate, String, String, String, Vec<String>) =
            sqlx::query_as(
                "SELECT period_start, period_end, group_status, rule_version, status, \
                        ARRAY(SELECT jsonb_array_elements_text(reasons)) AS reasons \
                 FROM public.bre_assessments WHERE engagement_id = $1",
            )
            .bind(seed.engagement)
            .fetch_one(&harness.admin)
            .await?;
        assert_eq!(bre_context.0, date(2025, 7, 1));
        assert_eq!(bre_context.1, date(2026, 6, 30));
        assert_eq!(bre_context.2, "standalone");
        assert_eq!(bre_context.3, "au-bre-2025-26-draft");
        assert_eq!(bre_context.4, "eligible");
        assert_eq!(bre_context.5.len(), 1);

        let second_csv = FIXTURE_CSV.replace("1250000,1100000", "1250000.01,1100000.25");
        let second = repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                &second_csv,
                GstBasis::Exclusive,
            )
            .await?;
        assert_eq!(second.trial_balance_revision, 2);
        assert_eq!(
            second
                .trial_balance
                .as_ref()
                .expect("second trial balance")
                .accounting_profit()?
                .amount(),
            dec!(485000.01)
        );
        assert_eq!(
            second
                .trial_balance
                .as_ref()
                .expect("second trial balance")
                .comparative_accounting_profit()?
                .expect("second comparative")
                .amount(),
            dec!(415000.25)
        );
        assert_eq!(
            second
                .trial_balance
                .as_ref()
                .expect("second trial balance")
                .completeness_report()
                .unresolved_account_codes()
                .len(),
            4,
            "a new import has its own unresolved dispositions"
        );

        let stale = second
            .groups
            .iter()
            .find(|stored| stored.group.key() == "fines")
            .expect("stale trial-balance group");
        assert_eq!(stale.dependency, DependencyRevision::new("trial-balance", 2));
        assert_eq!(stale.group.review_state(), ReviewState::Stale);
        assert_eq!(
            stale.group.accepted_dependency(),
            Some(&DependencyRevision::new("trial-balance", 1))
        );
        let unrelated = second
            .groups
            .iter()
            .find(|stored| stored.group.key() == "unrelated-evidence")
            .expect("unrelated group remains accepted");
        assert_eq!(unrelated.group.review_state(), ReviewState::Accepted);
        assert_eq!(unrelated.dependency, DependencyRevision::new("evidence:fixed", 7));
        assert_eq!(
            unrelated.group.accepted_dependency(),
            Some(&DependencyRevision::new("evidence:fixed", 7))
        );

        let original_source: String = sqlx::query_scalar(
            "SELECT source_csv FROM public.trial_balance_revisions \
             WHERE engagement_id = $1 AND revision = 1",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        let latest_source: String = sqlx::query_scalar(
            "SELECT source_csv FROM public.trial_balance_revisions \
             WHERE engagement_id = $1 AND revision = 2",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(original_source, FIXTURE_CSV);
        assert_eq!(latest_source, second_csv);
        let old_dispositions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.trial_balance_dispositions AS d \
             JOIN public.trial_balance_revisions AS r ON r.id = d.revision_id \
             WHERE r.engagement_id = $1 AND r.revision = 1 AND d.status <> 'unresolved'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(old_dispositions, 4, "revision-one dispositions are immutable history");

        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT event_type, count(*) FROM public.audit_events \
             WHERE engagement_id = $1 GROUP BY event_type ORDER BY event_type",
        )
        .bind(seed.engagement)
        .fetch_all(&harness.admin)
        .await?;
        assert_eq!(
            events,
            vec![
                ("adjustment_group.created".to_owned(), 2),
                ("bre.assessed".to_owned(), 1),
                ("trial_balance.dispositions_updated".to_owned(), 1),
                ("trial_balance.imported".to_owned(), 2),
            ]
        );
        let wrong_actor: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.audit_events \
             WHERE engagement_id = $1 AND actor_user_id <> $2",
        )
        .bind(seed.engagement)
        .bind(seed.client_user)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(wrong_actor, 0);

        for table in [
            "trial_balance_revisions",
            "trial_balance_dispositions",
            "adjustment_groups",
            "adjustment_components",
            "bre_assessments",
        ] {
            let (enabled, forced): (bool, bool) = sqlx::query_as(
                "SELECT relrowsecurity, relforcerowsecurity FROM pg_class WHERE oid = $1::regclass",
            )
            .bind(format!("public.{table}"))
            .fetch_one(&harness.admin)
            .await?;
            assert!(enabled && forced, "RLS must be enabled and forced on {table}");
        }
        for function in [
            "app_can_write_engagement",
            "app_can_accept_management",
        ] {
            let (owner, search_path, public_execute): (String, Option<String>, i64) = sqlx::query_as(
                "SELECT owner.rolname::text, array_to_string(procedure.proconfig, ','), \
                        (SELECT count(*) FROM aclexplode(procedure.proacl) AS acl \
                         WHERE acl.grantee = 0 AND acl.privilege_type = 'EXECUTE') \
                 FROM pg_proc AS procedure \
                 JOIN pg_namespace AS namespace ON namespace.oid = procedure.pronamespace \
                 JOIN pg_roles AS owner ON owner.oid = procedure.proowner \
                 WHERE namespace.nspname = 'public' AND procedure.proname = $1",
            )
            .bind(function)
            .fetch_one(&harness.admin)
            .await?;
            assert_eq!(owner, "tax_security_owner");
            assert_eq!(search_path.as_deref(), Some("search_path=public, pg_temp"));
            assert_eq!(public_execute, 0, "PUBLIC EXECUTE must be revoked for {function}");
            let app_execute: bool = sqlx::query_scalar(
                "SELECT has_function_privilege('tax_app', format('public.%s(uuid)', $1), 'EXECUTE')",
            )
            .bind(function)
            .fetch_one(&harness.admin)
            .await?;
            assert!(app_execute);
        }

        // Reload once more after every mutation, including persisted stale review metadata.
        let final_pool = PgPool::connect(&harness.app_url).await?;
        let final_state = EngagementRepository::new(final_pool.clone())
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert_eq!(final_state.trial_balance_revision, 2);
        assert_eq!(final_state.groups.len(), 2);
        assert_eq!(final_state.bre_assessment.status, BreStatus::Eligible);
        assert!(final_state.groups.iter().any(|stored| {
            stored.group.key() == "fines" && stored.group.review_state() == ReviewState::Stale
        }));
        final_pool.close().await;
        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn financial_role_matrix_and_revocation_are_enforced() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;

        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        repository
            .update_dispositions(
                seed.client_session,
                seed.engagement,
                1,
                vec![(
                    "4000".to_owned(),
                    AccountDisposition::included("revenue.sales")?,
                )],
            )
            .await?;
        repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "client-accepted",
                    DependencyRevision::new("trial-balance", 1),
                    "client-component",
                    dec!(10),
                ),
                true,
            )
            .await?;

        let auditor = seed.auditor_sessions[0];
        let proposal = repository
            .create_adjustment_group(
                auditor,
                seed.engagement,
                accepted_group(
                    "auditor-proposal",
                    DependencyRevision::new("trial-balance", 1),
                    "auditor-component",
                    dec!(20),
                ),
                false,
            )
            .await?;
        let proposed = proposal
            .groups
            .iter()
            .find(|stored| stored.group.key() == "auditor-proposal")
            .expect("auditor proposal");
        assert_eq!(proposed.group.review_state(), ReviewState::Unreviewed);
        assert!(proposed.group.accepted_dependency().is_none());

        let error = repository
            .create_adjustment_group(
                auditor,
                seed.engagement,
                accepted_group(
                    "auditor-must-not-accept",
                    DependencyRevision::new("trial-balance", 1),
                    "auditor-acceptance-component",
                    dec!(30),
                ),
                true,
            )
            .await
            .expect_err("an auditor must never apply management acceptance");
        assert!(matches!(
            error,
            EngagementRepositoryError::ManagementAcceptanceDenied
        ));
        let forged_groups: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.adjustment_groups WHERE key = 'auditor-must-not-accept'",
        )
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(
            forged_groups, 0,
            "a denied group and its audit event roll back"
        );

        let mut direct = SessionContext::new(auditor).begin(&harness.app).await?;
        let error = sqlx::query(
            "INSERT INTO public.adjustment_groups \
             (engagement_id, key, dependency_key, dependency_revision, accepted_revision, \
              management_accepted, review_state, created_by) \
             VALUES ($1, 'direct-auditor-acceptance', 'trial-balance', 1, 1, true, 'accepted', $2)",
        )
        .bind(seed.engagement)
        .bind(seed.auditor_users[0])
        .execute(&mut *direct)
        .await
        .expect_err("RLS must independently reject direct auditor acceptance");
        assert!(error.as_database_error().is_some());
        direct.rollback().await?;

        assert_eq!(
            authorization(&harness.app, seed.client_session, seed.engagement).await?,
            (true, true)
        );
        assert_eq!(
            authorization(&harness.app, seed.viewer_session, seed.engagement).await?,
            (false, false)
        );
        for session in seed.auditor_sessions {
            assert_eq!(
                authorization(&harness.app, session, seed.engagement).await?,
                (true, false),
                "auditor, audit_manager, and partner can write but never accept for management"
            );
        }
        assert_eq!(
            authorization(&harness.app, seed.other_org_session, seed.engagement).await?,
            (false, false)
        );

        let viewer_state = repository
            .load_workspace(seed.viewer_session, seed.engagement)
            .await?;
        assert_eq!(viewer_state.trial_balance_revision, 1);
        let viewer_import = repository
            .import_trial_balance(
                seed.viewer_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await
            .expect_err("an ordinary client viewer cannot import");
        assert!(matches!(
            viewer_import,
            EngagementRepositoryError::AccessDenied
        ));
        let viewer_disposition = repository
            .update_dispositions(
                seed.viewer_session,
                seed.engagement,
                1,
                vec![(
                    "5000".to_owned(),
                    AccountDisposition::excluded("Viewer must not mutate")?,
                )],
            )
            .await
            .expect_err("an ordinary client viewer cannot update dispositions");
        assert!(matches!(
            viewer_disposition,
            EngagementRepositoryError::AccessDenied
        ));
        let viewer_group = repository
            .create_adjustment_group(
                seed.viewer_session,
                seed.engagement,
                accepted_group(
                    "viewer-draft",
                    DependencyRevision::new("trial-balance", 1),
                    "viewer-component",
                    dec!(1),
                ),
                false,
            )
            .await
            .expect_err("an ordinary client viewer cannot create a draft");
        assert!(matches!(
            viewer_group,
            EngagementRepositoryError::AccessDenied
        ));

        let mut viewer_direct = SessionContext::new(seed.viewer_session)
            .begin(&harness.app)
            .await?;
        let error =
            sqlx::query("UPDATE public.engagements SET trial_balance_revision = 99 WHERE id = $1")
                .bind(seed.engagement)
                .execute(&mut *viewer_direct)
                .await
                .expect_err("direct revision writes are forbidden even before RLS filtering");
        assert!(error.as_database_error().is_some());
        viewer_direct.rollback().await?;

        let cross_tenant_read = repository
            .load_workspace(seed.other_org_session, seed.engagement)
            .await
            .expect_err("another client organisation cannot read the workspace");
        assert!(matches!(
            cross_tenant_read,
            EngagementRepositoryError::EngagementNotFound
        ));
        let cross_tenant_write = repository
            .import_trial_balance(
                seed.other_org_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await
            .expect_err("another client organisation cannot write the workspace");
        assert!(matches!(
            cross_tenant_write,
            EngagementRepositoryError::EngagementNotFound
        ));

        let auditor_import = repository
            .import_trial_balance(auditor, seed.engagement, FIXTURE_CSV, GstBasis::Exclusive)
            .await?;
        assert_eq!(auditor_import.trial_balance_revision, 2);
        assert!(auditor_import.groups.iter().any(|stored| {
            stored.group.key() == "client-accepted"
                && stored.group.review_state() == ReviewState::Stale
                && stored.group.accepted_dependency()
                    == Some(&DependencyRevision::new("trial-balance", 1))
        }));
        assert!(auditor_import.groups.iter().any(|stored| {
            stored.group.key() == "auditor-proposal"
                && stored.group.review_state() == ReviewState::Unreviewed
                && stored.dependency == DependencyRevision::new("trial-balance", 2)
        }));

        sqlx::query("UPDATE public.sessions SET revoked_at = now() WHERE id = $1")
            .bind(seed.client_session)
            .execute(&harness.admin)
            .await?;
        let revoked_session = repository
            .load_workspace(seed.client_session, seed.engagement)
            .await
            .expect_err("a revoked session must fail closed");
        assert!(matches!(
            revoked_session,
            EngagementRepositoryError::AccessDenied
        ));
        let revoked_session_write = repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await
            .expect_err("a revoked session must fail writes closed");
        assert!(matches!(
            revoked_session_write,
            EngagementRepositoryError::AccessDenied
        ));
        sqlx::query("UPDATE public.sessions SET revoked_at = NULL WHERE id = $1")
            .bind(seed.client_session)
            .execute(&harness.admin)
            .await?;

        sqlx::query("UPDATE public.engagement_grants SET revoked_at = now() WHERE id = $1")
            .bind(seed.grant)
            .execute(&harness.admin)
            .await?;
        let revoked_grant = repository
            .load_workspace(auditor, seed.engagement)
            .await
            .expect_err("a revoked auditor grant must remove access");
        assert!(matches!(
            revoked_grant,
            EngagementRepositoryError::EngagementNotFound
        ));
        let revoked_grant_write = repository
            .create_adjustment_group(
                auditor,
                seed.engagement,
                accepted_group(
                    "revoked-grant-draft",
                    DependencyRevision::new("trial-balance", 1),
                    "revoked-grant-component",
                    dec!(1),
                ),
                false,
            )
            .await
            .expect_err("a revoked auditor grant must remove write access");
        assert!(matches!(
            revoked_grant_write,
            EngagementRepositoryError::EngagementNotFound
        ));

        let audit_actors: Vec<(String, i64)> = sqlx::query_as(
            "SELECT actor_user_id::text, count(*) FROM public.audit_events \
             WHERE engagement_id = $1 GROUP BY actor_user_id ORDER BY actor_user_id",
        )
        .bind(seed.engagement)
        .fetch_all(&harness.admin)
        .await?;
        assert_eq!(audit_actors.len(), 2);
        assert!(
            audit_actors
                .iter()
                .any(|(actor, _)| actor == &seed.client_user.to_string())
        );
        assert!(
            audit_actors
                .iter()
                .any(|(actor, _)| actor == &seed.auditor_users[0].to_string())
        );
        let forbidden_actors: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.audit_events \
             WHERE engagement_id = $1 AND actor_user_id IN ($2, $3, $4)",
        )
        .bind(seed.engagement)
        .bind(seed.viewer_user)
        .bind(seed.other_org_user)
        .bind(seed.auditor_users[1])
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(forbidden_actors, 0);

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_auditor_cannot_rewrite_or_forge_management_acceptance() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;

        for key in [
            "accepted-attack",
            "client-stale",
            "client-clear",
            "auditor-stale-transition",
        ] {
            repository
                .create_adjustment_group(
                    seed.client_session,
                    seed.engagement,
                    accepted_group(
                        key,
                        DependencyRevision::new("evidence:review", 1),
                        &format!("{key}-component"),
                        dec!(10),
                    ),
                    true,
                )
                .await?;
        }
        for key in ["auditor-proposal", "client-acceptance-transition"] {
            repository
                .create_adjustment_group(
                    seed.client_session,
                    seed.engagement,
                    accepted_group(
                        key,
                        DependencyRevision::new("evidence:review", 1),
                        &format!("{key}-component"),
                        dec!(10),
                    ),
                    false,
                )
                .await?;
        }

        // Client preparers retain every authorized acceptance transition.
        let mut client = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        sqlx::query(
            "UPDATE public.adjustment_groups \
             SET dependency_revision = 2, review_state = 'stale', \
                 updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'client-stale'",
        )
        .bind(seed.engagement)
        .execute(&mut *client)
        .await?;
        sqlx::query(
            "UPDATE public.adjustment_groups \
             SET management_accepted = false, accepted_revision = NULL, \
                 review_state = 'modified', updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'client-clear'",
        )
        .bind(seed.engagement)
        .execute(&mut *client)
        .await?;
        sqlx::query(
            "UPDATE public.adjustment_groups \
             SET management_accepted = true, accepted_revision = 1, \
                 review_state = 'accepted', updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'client-acceptance-transition'",
        )
        .bind(seed.engagement)
        .execute(&mut *client)
        .await?;
        client.commit().await?;

        // The sole auditor exception is the exact dependency-only stale transition.
        let mut auditor_stale = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        sqlx::query(
            "UPDATE public.adjustment_groups \
             SET dependency_revision = 2, review_state = 'stale', \
                 updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'auditor-stale-transition'",
        )
        .bind(seed.engagement)
        .execute(&mut *auditor_stale)
        .await?;
        auditor_stale.commit().await?;

        let mut clear = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "UPDATE public.adjustment_groups \
             SET management_accepted = false, accepted_revision = NULL, \
                 review_state = 'unreviewed', updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'accepted-attack'",
        )
        .bind(seed.engagement)
        .execute(&mut *clear)
        .await
        .expect_err("an auditor must not erase client management acceptance");
        assert!(error.as_database_error().is_some());
        clear.rollback().await?;

        let mut clear_stale = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "UPDATE public.adjustment_groups \
             SET management_accepted = false, accepted_revision = NULL, \
                 review_state = 'unreviewed', updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'auditor-stale-transition'",
        )
        .bind(seed.engagement)
        .execute(&mut *clear_stale)
        .await
        .expect_err("stale acceptance evidence is immutable to auditors too");
        assert!(error.as_database_error().is_some());
        clear_stale.rollback().await?;

        let mut forge = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "UPDATE public.adjustment_groups \
             SET management_accepted = true, accepted_revision = 1, \
                 review_state = 'accepted', updated_at = statement_timestamp() \
             WHERE engagement_id = $1 AND key = 'auditor-proposal'",
        )
        .bind(seed.engagement)
        .execute(&mut *forge)
        .await
        .expect_err("an auditor must not forge management acceptance on a proposal");
        assert!(error.as_database_error().is_some());
        forge.rollback().await?;

        let attack_state: (bool, i64, String) = sqlx::query_as(
            "SELECT management_accepted, accepted_revision, review_state \
             FROM public.adjustment_groups WHERE engagement_id = $1 AND key = 'accepted-attack'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(attack_state, (true, 1, "accepted".to_owned()));
        let workspace = repository
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert!(workspace.groups.iter().any(|stored| {
            stored.group.key() == "client-stale"
                && stored.group.review_state() == ReviewState::Stale
        }));
        assert!(workspace.groups.iter().any(|stored| {
            stored.group.key() == "client-clear"
                && stored.group.review_state() == ReviewState::Modified
        }));
        assert!(workspace.groups.iter().any(|stored| {
            stored.group.key() == "client-acceptance-transition"
                && stored.group.review_state() == ReviewState::Accepted
        }));
        assert!(workspace.groups.iter().any(|stored| {
            stored.group.key() == "auditor-proposal"
                && stored.group.review_state() == ReviewState::Unreviewed
        }));

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_writer_cannot_jump_engagement_trial_balance_revision() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;

        let mut direct = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        let error =
            sqlx::query("UPDATE public.engagements SET trial_balance_revision = 99 WHERE id = $1")
                .bind(seed.engagement)
                .execute(&mut *direct)
                .await
                .expect_err("tax_app must not jump the engagement revision directly");
        assert!(error.as_database_error().is_some());
        direct.rollback().await?;
        let revision: i64 = sqlx::query_scalar(
            "SELECT trial_balance_revision FROM public.engagements WHERE id = $1",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(revision, 1);

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_writer_cannot_insert_out_of_order_source_revision() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;

        let mut direct = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "INSERT INTO public.trial_balance_revisions \
             (engagement_id, revision, source_csv, gst_basis, imported_by) \
             VALUES ($1, 9, $2, 'exclusive', $3)",
        )
        .bind(seed.engagement)
        .bind(FIXTURE_CSV)
        .bind(seed.client_user)
        .execute(&mut *direct)
        .await
        .expect_err("tax_app must not insert arbitrary source revisions");
        assert!(error.as_database_error().is_some());
        direct.rollback().await?;

        let mut forged_actor = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        let error =
            sqlx::query("SELECT * FROM public.import_trial_balance($1, $2, 'exclusive', $3)")
                .bind(seed.engagement)
                .bind(FIXTURE_CSV)
                .bind(seed.viewer_user)
                .execute(&mut *forged_actor)
                .await
                .expect_err("the privileged import must reject a forged actor");
        assert!(error.as_database_error().is_some());
        forged_actor.rollback().await?;

        let mut wrong_tenant = SessionContext::new(seed.other_org_session)
            .begin(&harness.app)
            .await?;
        let error =
            sqlx::query("SELECT * FROM public.import_trial_balance($1, $2, 'exclusive', $3)")
                .bind(seed.engagement)
                .bind(FIXTURE_CSV)
                .bind(seed.other_org_user)
                .execute(&mut *wrong_tenant)
                .await
                .expect_err("the privileged import must independently reject a non-writer");
        assert!(error.as_database_error().is_some());
        wrong_tenant.rollback().await?;

        let revisions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.trial_balance_revisions WHERE engagement_id = $1",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(revisions, 1);

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_writer_cannot_edit_historical_dispositions() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        repository
            .update_dispositions(
                seed.client_session,
                seed.engagement,
                1,
                vec![(
                    "4000".to_owned(),
                    AccountDisposition::included("revenue.original")?,
                )],
            )
            .await?;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        let historical_revision: Uuid = sqlx::query_scalar(
            "SELECT id FROM public.trial_balance_revisions \
             WHERE engagement_id = $1 AND revision = 1",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;

        let mut direct = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "UPDATE public.trial_balance_dispositions \
             SET canonical_account = 'revenue.forged', updated_at = statement_timestamp() \
             WHERE revision_id = $1 AND account_code = '4000'",
        )
        .bind(historical_revision)
        .execute(&mut *direct)
        .await
        .expect_err("historical dispositions must be immutable to tax_app");
        assert!(error.as_database_error().is_some());
        direct.rollback().await?;

        // The current-revision repository path remains available and audited.
        let current = repository
            .update_dispositions(
                seed.client_session,
                seed.engagement,
                2,
                vec![(
                    "4000".to_owned(),
                    AccountDisposition::included("revenue.current")?,
                )],
            )
            .await?;
        assert_eq!(current.trial_balance_revision, 2);
        let canonical: String = sqlx::query_scalar(
            "SELECT d.canonical_account FROM public.trial_balance_dispositions AS d \
             JOIN public.trial_balance_revisions AS r ON r.id = d.revision_id \
             WHERE r.engagement_id = $1 AND r.revision = 1 AND d.account_code = '4000'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(canonical, "revenue.original");
        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT event_type, count(*) FROM public.audit_events \
             WHERE engagement_id = $1 GROUP BY event_type ORDER BY event_type",
        )
        .bind(seed.engagement)
        .fetch_all(&harness.admin)
        .await?;
        assert_eq!(
            events,
            vec![
                ("trial_balance.dispositions_updated".to_owned(), 2),
                ("trial_balance.imported".to_owned(), 2),
            ]
        );

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_auditor_cannot_add_component_to_accepted_group() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "accepted-component-attack",
                    DependencyRevision::new("evidence:accepted", 1),
                    "initial-component",
                    dec!(10),
                ),
                true,
            )
            .await?;
        let group_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM public.adjustment_groups \
             WHERE engagement_id = $1 AND key = 'accepted-component-attack'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;

        let mut direct = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "INSERT INTO public.adjustment_components \
             (group_id, key, position, kind, amount, direction, classification, origin, \
              calculation_status, evidence_reference, disposal_type) \
             VALUES ($1, 'auditor-added', 1, 'fines_and_penalties', '7', 'add_back', \
                     'permanent', 'manual', 'manual_evidence_linked', 'evidence-direct', NULL)",
        )
        .bind(group_id)
        .execute(&mut *direct)
        .await
        .expect_err("an auditor must not add content to an accepted group");
        assert!(error.as_database_error().is_some());
        direct.rollback().await?;

        let (components, component_audits, total_audits): (i64, i64, i64) = sqlx::query_as(
            "SELECT \
                 (SELECT count(*) FROM public.adjustment_components WHERE group_id = $1), \
                 (SELECT count(*) FROM public.audit_events \
                  WHERE engagement_id = $2 AND event_type = 'adjustment_component.added'), \
                 (SELECT count(*) FROM public.audit_events WHERE engagement_id = $2)",
        )
        .bind(group_id)
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!((components, component_audits, total_audits), (1, 0, 1));
        let review: (bool, i64, String) = sqlx::query_as(
            "SELECT management_accepted, accepted_revision, review_state \
             FROM public.adjustment_groups WHERE id = $1",
        )
        .bind(group_id)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(review, (true, 1, "accepted".to_owned()));

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_auditor_cannot_add_component_to_stale_group() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "stale-component-attack",
                    DependencyRevision::new("trial-balance", 1),
                    "initial-component",
                    dec!(10),
                ),
                true,
            )
            .await?;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        let group_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM public.adjustment_groups \
             WHERE engagement_id = $1 AND key = 'stale-component-attack'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;

        let mut direct = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        let error = sqlx::query(
            "INSERT INTO public.adjustment_components \
             (group_id, key, position, kind, amount, direction, classification, origin, \
              calculation_status, evidence_reference, disposal_type) \
             VALUES ($1, 'auditor-added', 1, 'fines_and_penalties', '7', 'add_back', \
                     'permanent', 'manual', 'manual_evidence_linked', 'evidence-direct', NULL)",
        )
        .bind(group_id)
        .execute(&mut *direct)
        .await
        .expect_err("an auditor must not add content to a stale accepted group");
        assert!(error.as_database_error().is_some());
        direct.rollback().await?;

        let (components, component_audits, total_audits): (i64, i64, i64) = sqlx::query_as(
            "SELECT \
                 (SELECT count(*) FROM public.adjustment_components WHERE group_id = $1), \
                 (SELECT count(*) FROM public.audit_events \
                  WHERE engagement_id = $2 AND event_type = 'adjustment_component.added'), \
                 (SELECT count(*) FROM public.audit_events WHERE engagement_id = $2)",
        )
        .bind(group_id)
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!((components, component_audits, total_audits), (1, 0, 3));
        let review: (bool, i64, String) = sqlx::query_as(
            "SELECT management_accepted, accepted_revision, review_state \
             FROM public.adjustment_groups WHERE id = $1",
        )
        .bind(group_id)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(review, (true, 1, "stale".to_owned()));

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_auditor_same_transaction_stale_update_cannot_add_component() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        let created = repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "same-transaction-component-attack",
                    DependencyRevision::new("trial-balance", 1),
                    "initial-component",
                    dec!(10),
                ),
                true,
            )
            .await?;
        let initial = created
            .groups
            .iter()
            .find(|stored| stored.group.key() == "same-transaction-component-attack")
            .expect("genuine initial accepted-group creation");
        assert_eq!(initial.group.review_state(), ReviewState::Accepted);
        assert_eq!(initial.group.components().len(), 1);
        let initial_component_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.audit_events \
             WHERE engagement_id = $1 AND event_type = 'adjustment_component.added'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(initial_component_audits, 0);
        let group_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM public.adjustment_groups \
             WHERE engagement_id = $1 AND key = 'same-transaction-component-attack'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;

        // Reviewer's exact attack: the dependency-only accepted-to-stale update is
        // permitted, but it must not make the older parent a new initial group in
        // the same transaction. The subsequent component insert must be rejected.
        let mut attack = SessionContext::new(seed.auditor_sessions[0])
            .begin(&harness.app)
            .await?;
        sqlx::query(
            "UPDATE public.adjustment_groups \
             SET dependency_revision = 2, review_state = 'stale', \
                 updated_at = statement_timestamp() WHERE id = $1",
        )
        .bind(group_id)
        .execute(&mut *attack)
        .await?;
        let error = sqlx::query(
            "INSERT INTO public.adjustment_components \
             (group_id, key, position, kind, amount, direction, classification, origin, \
              calculation_status, evidence_reference, disposal_type) \
             VALUES ($1, 'same-transaction-added', 1, 'fines_and_penalties', '7', 'add_back', \
                     'permanent', 'manual', 'manual_evidence_linked', 'evidence-direct', NULL)",
        )
        .bind(group_id)
        .execute(&mut *attack)
        .await
        .expect_err("an accepted-to-stale UPDATE must not exempt a same-transaction component");
        assert!(error.as_database_error().is_some());
        attack.rollback().await?;

        let state: (bool, i64, String, i64, i64) = sqlx::query_as(
            "SELECT g.management_accepted, g.accepted_revision, g.review_state, \
                    g.dependency_revision, \
                    (SELECT count(*) FROM public.adjustment_components WHERE group_id = g.id) \
             FROM public.adjustment_groups AS g WHERE g.id = $1",
        )
        .bind(group_id)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(state, (true, 1, "accepted".to_owned(), 1, 1));
        let (component_audits, total_audits): (i64, i64) = sqlx::query_as(
            "SELECT \
                 (SELECT count(*) FROM public.audit_events \
                  WHERE engagement_id = $1 AND event_type = 'adjustment_component.added'), \
                 (SELECT count(*) FROM public.audit_events WHERE engagement_id = $1)",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!((component_audits, total_audits), (0, 2));

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_client_component_insert_reviews_audits_and_rolls_back() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        let created = repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "client-component-change",
                    DependencyRevision::new("evidence:accepted", 1),
                    "initial-component",
                    dec!(10),
                ),
                true,
            )
            .await?;
        let initial = created
            .groups
            .iter()
            .find(|stored| stored.group.key() == "client-component-change")
            .expect("accepted group with its initial component");
        assert_eq!(initial.group.review_state(), ReviewState::Accepted);
        assert_eq!(initial.group.components().len(), 1);
        let initial_component_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.audit_events \
             WHERE engagement_id = $1 AND event_type = 'adjustment_component.added'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(
            initial_component_audits, 0,
            "initial creation emits only its group audit"
        );

        repository
            .create_adjustment_group(
                seed.client_session,
                seed.engagement,
                accepted_group(
                    "client-component-rollback",
                    DependencyRevision::new("trial-balance", 1),
                    "initial-component",
                    dec!(10),
                ),
                true,
            )
            .await?;
        repository
            .import_trial_balance(
                seed.client_session,
                seed.engagement,
                FIXTURE_CSV,
                GstBasis::Exclusive,
            )
            .await?;
        let changed_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM public.adjustment_groups \
             WHERE engagement_id = $1 AND key = 'client-component-change'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;
        let rollback_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM public.adjustment_groups \
             WHERE engagement_id = $1 AND key = 'client-component-rollback'",
        )
        .bind(seed.engagement)
        .fetch_one(&harness.admin)
        .await?;

        let mut authorized = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        sqlx::query(
            "INSERT INTO public.adjustment_components \
             (group_id, key, position, kind, amount, direction, classification, origin, \
              calculation_status, evidence_reference, disposal_type) \
             VALUES ($1, 'client-added', 1, 'fines_and_penalties', '7', 'add_back', \
                     'permanent', 'manual', 'manual_evidence_linked', 'evidence-direct', NULL)",
        )
        .bind(changed_id)
        .execute(&mut *authorized)
        .await?;
        authorized.commit().await?;

        let mut rollback = SessionContext::new(seed.client_session)
            .begin(&harness.app)
            .await?;
        sqlx::query(
            "INSERT INTO public.adjustment_components \
             (group_id, key, position, kind, amount, direction, classification, origin, \
              calculation_status, evidence_reference, disposal_type) \
             VALUES ($1, 'must-rollback', 1, 'fines_and_penalties', '7', 'add_back', \
                     'permanent', 'manual', 'manual_evidence_linked', 'evidence-direct', NULL)",
        )
        .bind(rollback_id)
        .execute(&mut *rollback)
        .await?;
        let error = sqlx::query(
            "INSERT INTO public.adjustment_components \
             (group_id, key, position, kind, amount, direction, classification, origin, \
              calculation_status, evidence_reference, disposal_type) \
             VALUES ($1, 'invalid-later-component', 2, 'fines_and_penalties', '8', 'add_back', \
                     'permanent', 'manual', 'manual_evidence_linked', NULL, NULL)",
        )
        .bind(rollback_id)
        .execute(&mut *rollback)
        .await
        .expect_err("a later component validation failure must roll back the trigger changes");
        assert!(error.as_database_error().is_some());
        rollback.rollback().await?;

        let changed: (bool, Option<i64>, String, i64) = sqlx::query_as(
            "SELECT g.management_accepted, g.accepted_revision, g.review_state, \
                    (SELECT count(*) FROM public.adjustment_components WHERE group_id = g.id) \
             FROM public.adjustment_groups AS g WHERE g.id = $1",
        )
        .bind(changed_id)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(changed, (false, None, "modified".to_owned(), 2));
        let rolled_back: (bool, i64, String, i64) = sqlx::query_as(
            "SELECT g.management_accepted, g.accepted_revision, g.review_state, \
                    (SELECT count(*) FROM public.adjustment_components WHERE group_id = g.id) \
             FROM public.adjustment_groups AS g WHERE g.id = $1",
        )
        .bind(rollback_id)
        .fetch_one(&harness.admin)
        .await?;
        assert_eq!(rolled_back, (true, 1, "stale".to_owned(), 1));

        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT event_type, count(*) FROM public.audit_events \
             WHERE engagement_id = $1 GROUP BY event_type ORDER BY event_type",
        )
        .bind(seed.engagement)
        .fetch_all(&harness.admin)
        .await?;
        assert_eq!(
            events,
            vec![
                ("adjustment_component.added".to_owned(), 1),
                ("adjustment_group.created".to_owned(), 2),
                ("trial_balance.imported".to_owned(), 2),
            ]
        );
        let (actor, group_key, component_key, payload_actor): (Uuid, String, String, String) =
            sqlx::query_as(
                "SELECT actor_user_id, payload->>'group_key', payload->>'component_key', \
                        payload->>'actor_user_id' FROM public.audit_events \
                 WHERE engagement_id = $1 AND event_type = 'adjustment_component.added'",
            )
            .bind(seed.engagement)
            .fetch_one(&harness.admin)
            .await?;
        assert_eq!(actor, seed.client_user);
        assert_eq!(group_key, "client-component-change");
        assert_eq!(component_key, "client-added");
        assert_eq!(payload_actor, seed.client_user.to_string());

        let reloaded = repository
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert!(reloaded.groups.iter().any(|stored| {
            stored.group.key() == "client-component-change"
                && stored.group.review_state() == ReviewState::Modified
                && stored.group.components().len() == 2
        }));
        assert!(reloaded.groups.iter().any(|stored| {
            stored.group.key() == "client-component-rollback"
                && stored.group.review_state() == ReviewState::Stale
                && stored.group.components().len() == 1
        }));

        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn fy2024_25_bre_rule_version_survives_persistence_reload() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let harness = setup(&admin_url, &database).await?;
        let repository = EngagementRepository::new(harness.app.clone());
        let seed = &harness.seed;
        sqlx::query(
            "UPDATE public.engagements SET period_start = $1, period_end = $2 WHERE id = $3",
        )
        .bind(date(2024, 7, 1))
        .bind(date(2025, 6, 30))
        .bind(seed.engagement)
        .execute(&harness.admin)
        .await?;

        let assessed = repository
            .assess_bre(
                seed.client_session,
                seed.engagement,
                BreInput {
                    aggregated_turnover: Some(dec!(49999999.99)),
                    assessable_income: Some(dec!(1000000)),
                    bre_passive_income: Some(dec!(800000)),
                    corporate_tax_entity_confirmed: Some(true),
                    aggregation_complete: Some(true),
                    passive_income_classification_complete: Some(true),
                    period: IncomePeriod::new(date(2024, 7, 1), date(2025, 6, 30)),
                    group_status: GroupStatus::Standalone,
                },
            )
            .await?;
        assert_eq!(assessed.bre_assessment.status, BreStatus::Eligible);
        assert_eq!(assessed.bre_assessment.rule_version, "au-bre-2024-25-draft");
        assert_eq!(assessed.bre_assessment.passive_ratio, Some(dec!(0.8)));

        let restarted_pool = PgPool::connect(&harness.app_url).await?;
        let restarted = EngagementRepository::new(restarted_pool.clone());
        let reloaded = restarted
            .load_workspace(seed.client_session, seed.engagement)
            .await?;
        assert_eq!(reloaded.scope.period.start, date(2024, 7, 1));
        assert_eq!(reloaded.scope.period.end, date(2025, 6, 30));
        assert_eq!(reloaded.bre_assessment.status, BreStatus::Eligible);
        assert_eq!(reloaded.bre_assessment.rule_version, "au-bre-2024-25-draft");
        assert_eq!(reloaded.bre_assessment.passive_ratio, Some(dec!(0.8)));

        restarted_pool.close().await;
        harness.app.close().await;
        harness.admin.close().await;
        Ok(())
    })
    .await
}

async fn authorization(pool: &PgPool, session: Uuid, engagement: Uuid) -> Result<(bool, bool)> {
    let mut transaction = SessionContext::new(session).begin(pool).await?;
    let result = sqlx::query_as(
        "SELECT public.app_can_write_engagement($1), public.app_can_accept_management($1)",
    )
    .bind(engagement)
    .fetch_one(&mut *transaction)
    .await?;
    transaction.rollback().await?;
    Ok(result)
}

fn accepted_group(
    key: &str,
    dependency: DependencyRevision,
    component_key: &str,
    amount: rust_decimal::Decimal,
) -> AdjustmentGroup {
    let provenance = ComponentProvenance::new(
        ValueOrigin::Manual,
        CalculationStatus::ManualEvidenceLinked,
        Some("workpaper-fines".to_owned()),
    )
    .expect("valid test provenance");
    let component = AdjustmentComponent::new(
        component_key,
        AdjustmentKind::FinesAndPenalties,
        amount,
        AdjustmentDirection::AddBack,
        DifferenceClassification::Permanent,
        provenance,
    )
    .expect("valid test component");
    AdjustmentGroup::new(key, dependency, vec![component]).expect("valid test group")
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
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

async fn setup(admin_url: &str, database: &str) -> Result<Harness> {
    let database_admin_url = database_url(admin_url, database)?;
    let admin = PgPool::connect(&database_admin_url).await?;
    bootstrap_and_migrate(&admin, database).await?;
    let seed = seed(&admin).await?;
    let (app, app_url) = connect_test_application(&admin, &database_admin_url, database).await?;
    Ok(Harness {
        admin,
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
        sqlx::migrate!("./migrations")
            .run(&mut *connection)
            .await
            .context("run financial migrations as tax_migrator")
    }
    .await;
    let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
    migration_result?;
    reset_result?;
    Ok(())
}

async fn connect_test_application(
    admin: &PgPool,
    database_admin_url: &str,
    database: &str,
) -> Result<(PgPool, String)> {
    let login = TestLogin {
        name: format!("{database}_app"),
        password: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
    };
    sqlx::query(&format!(
        "CREATE ROLE {} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE \
         NOBYPASSRLS INHERIT PASSWORD '{}'",
        login.name, login.password
    ))
    .execute(admin)
    .await?;
    sqlx::query(&format!("GRANT tax_app TO {}", login.name))
        .execute(admin)
        .await?;
    let mut url = Url::parse(database_admin_url)?;
    url.set_username(&login.name)
        .map_err(|_| anyhow::anyhow!("could not set application username"))?;
    url.set_password(Some(&login.password))
        .map_err(|_| anyhow::anyhow!("could not set application password"))?;
    let app_url = url.to_string();
    let app = PgPool::connect(&app_url).await?;
    Ok((app, app_url))
}

async fn seed(pool: &PgPool) -> Result<Seed> {
    let client_org = Uuid::new_v4();
    let other_org = Uuid::new_v4();
    let auditor_org = Uuid::new_v4();
    for (id, name, kind) in [
        (client_org, "Financial Client", "client"),
        (other_org, "Other Client", "client"),
        (auditor_org, "Financial Auditor", "auditor"),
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
    let other_org_user = Uuid::new_v4();
    let auditor_users = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    for (id, email) in [
        (client_user, "preparer@financial-client.test"),
        (viewer_user, "viewer@financial-client.test"),
        (other_org_user, "preparer@other-client.test"),
        (auditor_users[0], "auditor@financial-auditor.test"),
        (auditor_users[1], "manager@financial-auditor.test"),
        (auditor_users[2], "partner@financial-auditor.test"),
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
        (other_org, other_org_user, "preparer"),
        (auditor_org, auditor_users[0], "auditor"),
        (auditor_org, auditor_users[1], "audit_manager"),
        (auditor_org, auditor_users[2], "partner"),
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
         VALUES ($1, $2, 'Financial engagement', 'Financial Entity Pty Ltd', 'private_company', \
                 'standalone', '2025-07-01', '2026-06-30', 'AUD', $3)",
    )
    .bind(engagement)
    .bind(client_org)
    .bind(client_user)
    .execute(pool)
    .await?;
    let grant = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.engagement_grants \
         (id, engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
         VALUES ($1, $2, $3, now() - interval '1 hour', now() + interval '2 hours', $4)",
    )
    .bind(grant)
    .bind(engagement)
    .bind(auditor_org)
    .bind(client_user)
    .execute(pool)
    .await?;

    let client_session = Uuid::new_v4();
    let viewer_session = Uuid::new_v4();
    let other_org_session = Uuid::new_v4();
    let auditor_sessions = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let future = Utc::now() + Duration::hours(2);
    for (session, user) in [
        (client_session, client_user),
        (viewer_session, viewer_user),
        (other_org_session, other_org_user),
        (auditor_sessions[0], auditor_users[0]),
        (auditor_sessions[1], auditor_users[1]),
        (auditor_sessions[2], auditor_users[2]),
    ] {
        sqlx::query(
            "INSERT INTO public.sessions \
             (id, user_id, token_hash, expires_at, idle_expires_at) \
             VALUES ($1, $2, $3, $4, $4)",
        )
        .bind(session)
        .bind(user)
        .bind(Uuid::new_v4().simple().to_string().repeat(2))
        .bind(future)
        .execute(pool)
        .await?;
    }

    Ok(Seed {
        engagement,
        grant,
        client_user,
        client_session,
        viewer_user,
        viewer_session,
        other_org_user,
        other_org_session,
        auditor_users,
        auditor_sessions,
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
    let role_result = sqlx::query(&format!("DROP ROLE IF EXISTS {database}_app"))
        .execute(&admin)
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
