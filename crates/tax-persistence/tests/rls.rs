use std::{env, future::Future, net::IpAddr};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use tax_persistence::SessionContext;
use tokio::sync::Mutex;
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
const TEST_DATABASE_PREFIX: &str = "tax_rls_test_";
const BOOTSTRAP_SQL: &str = include_str!("../../../db/bootstrap.sql");

// Cluster-wide roles and database names are serialized within this test binary.
static TEST_DATABASE_LOCK: Mutex<()> = Mutex::const_new(());

#[derive(Debug)]
struct MigrationProof {
    current_user: String,
    is_superuser: bool,
    bypass_rls: bool,
}

struct TestLogin {
    name: String,
    password: String,
}

struct Seed {
    client_a_org: Uuid,
    client_b_org: Uuid,
    auditor_org: Uuid,
    second_auditor_org: Uuid,
    client_a_user: Uuid,
    client_a_second_admin: Uuid,
    client_b_user: Uuid,
    auditor_user: Uuid,
    second_auditor_user: Uuid,
    engagement_a: Uuid,
    engagement_b: Uuid,
    grant_a: Uuid,
    grant_second_auditor: Uuid,
    client_a_session: Uuid,
    client_a_second_admin_session: Uuid,
    client_b_session: Uuid,
    auditor_session: Uuid,
    second_auditor_session: Uuid,
    expired_session: Uuid,
    idle_expired_session: Uuid,
    revoked_session: Uuid,
}

#[tokio::test]
async fn session_backed_rls_is_enforced_on_real_postgres() -> Result<()> {
    run_isolated(|admin_url, database| async move { run_scenario(&admin_url, &database).await })
        .await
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

#[tokio::test]
async fn stage_a_session_expiry_uses_statement_timestamp_in_open_transaction() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let session_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO public.sessions \
             (id, user_id, token_hash, expires_at, idle_expires_at) \
             VALUES ($1, $2, $3, now() + interval '2 seconds', now() + interval '1 hour')",
        )
        .bind(session_id)
        .bind(seed.client_a_user)
        .bind("stage-a-session".repeat(8))
        .execute(&admin)
        .await?;

        let mut transaction = session_transaction(&app, session_id).await?;
        let initial_user: Option<Uuid> = sqlx::query_scalar("SELECT public.app_current_user_id()")
            .fetch_one(&mut *transaction)
            .await?;
        assert_eq!(initial_user, Some(seed.client_a_user));
        let initial_engagements: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagements ORDER BY id")
                .fetch_all(&mut *transaction)
                .await?;
        assert_eq!(initial_engagements, vec![seed.engagement_a]);

        tokio::time::sleep(std::time::Duration::from_millis(2_300)).await;

        let expired_user: Option<Uuid> = sqlx::query_scalar("SELECT public.app_current_user_id()")
            .fetch_one(&mut *transaction)
            .await?;
        assert_eq!(
            expired_user, None,
            "identity must expire using the current statement timestamp"
        );
        let expired_engagements: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagements ORDER BY id")
                .fetch_all(&mut *transaction)
                .await?;
        assert!(
            expired_engagements.is_empty(),
            "access must expire in the same open transaction"
        );
        transaction.rollback().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_grant_expiry_uses_statement_timestamp_in_open_transaction() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        sqlx::query(
            "UPDATE public.engagement_grants \
             SET valid_from = now() - interval '1 hour', \
                 valid_until = now() + interval '2 seconds', revoked_at = NULL \
             WHERE id = $1",
        )
        .bind(seed.grant_a)
        .execute(&admin)
        .await?;

        let mut transaction = session_transaction(&app, seed.auditor_session).await?;
        let initial_engagements: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagements ORDER BY id")
                .fetch_all(&mut *transaction)
                .await?;
        assert_eq!(initial_engagements, vec![seed.engagement_a]);

        tokio::time::sleep(std::time::Duration::from_millis(2_300)).await;

        let current_user: Option<Uuid> = sqlx::query_scalar("SELECT public.app_current_user_id()")
            .fetch_one(&mut *transaction)
            .await?;
        assert_eq!(
            current_user,
            Some(seed.auditor_user),
            "the long-lived session itself must remain valid"
        );
        let expired_engagements: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagements ORDER BY id")
                .fetch_all(&mut *transaction)
                .await?;
        assert!(
            expired_engagements.is_empty(),
            "grant access must expire using the current statement timestamp"
        );
        transaction.rollback().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_grant_insert_rejects_cross_tenant_creator_spoofing() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let engagement_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO public.engagements (id, client_organisation_id, name, created_by) \
             VALUES ($1, $2, 'Stage A creator spoofing', $3)",
        )
        .bind(engagement_id)
        .bind(seed.client_a_org)
        .bind(seed.client_a_user)
        .execute(&admin)
        .await?;

        let mut transaction = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "INSERT INTO public.engagement_grants \
             (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
             VALUES ($1, $2, now() - interval '1 hour', now() + interval '1 hour', $3)",
        )
        .bind(engagement_id)
        .bind(seed.auditor_org)
        .bind(seed.client_b_user)
        .execute(&mut *transaction)
        .await
        .expect_err("a grant creator must be the current session user");
        assert_sqlstate(&error, "42501");
        transaction.rollback().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_second_org_admin_can_update_engagement() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let mut transaction = session_transaction(&app, seed.client_a_second_admin_session).await?;
        let changed = sqlx::query(
            "UPDATE public.engagements SET name = 'Updated by second admin' WHERE id = $1",
        )
        .bind(seed.engagement_a)
        .execute(&mut *transaction)
        .await
        .expect("an organisation admin must not need to be the original creator")
        .rows_affected();
        assert_eq!(changed, 1);
        let creator: Uuid =
            sqlx::query_scalar("SELECT created_by FROM public.engagements WHERE id = $1")
                .bind(seed.engagement_a)
                .fetch_one(&mut *transaction)
                .await?;
        assert_eq!(creator, seed.client_a_user);
        transaction.commit().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_engagement_creator_takeover_and_created_at_rewrite_are_blocked() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let original_created_at: DateTime<Utc> =
            sqlx::query_scalar("SELECT created_at FROM public.engagements WHERE id = $1")
                .bind(seed.engagement_a)
                .fetch_one(&admin)
                .await?;

        let mut takeover = session_transaction(&app, seed.client_a_second_admin_session).await?;
        let error = sqlx::query("UPDATE public.engagements SET created_by = $2 WHERE id = $1")
            .bind(seed.engagement_a)
            .bind(seed.client_a_second_admin)
            .execute(&mut *takeover)
            .await
            .expect_err("a second admin must not take over engagement creation provenance");
        assert!(error.to_string().contains("created_by is immutable"));
        takeover.rollback().await?;

        let mut date_rewrite = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "UPDATE public.engagements SET created_at = created_at - interval '1 day' WHERE id = $1",
        )
        .bind(seed.engagement_a)
        .execute(&mut *date_rewrite)
        .await
        .expect_err("engagement created_at must be immutable");
        assert!(error.to_string().contains("created_at is immutable"));
        date_rewrite.rollback().await?;

        let provenance: (Uuid, DateTime<Utc>) = sqlx::query_as(
            "SELECT created_by, created_at FROM public.engagements WHERE id = $1",
        )
        .bind(seed.engagement_a)
        .fetch_one(&admin)
        .await?;
        assert_eq!(provenance, (seed.client_a_user, original_created_at));
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_grant_creator_takeover_and_created_at_rewrite_are_blocked() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let original_created_at: DateTime<Utc> =
            sqlx::query_scalar("SELECT created_at FROM public.engagement_grants WHERE id = $1")
                .bind(seed.grant_a)
                .fetch_one(&admin)
                .await?;

        let mut takeover = session_transaction(&app, seed.client_a_second_admin_session).await?;
        let error = sqlx::query("UPDATE public.engagement_grants SET created_by = $2 WHERE id = $1")
            .bind(seed.grant_a)
            .bind(seed.client_a_second_admin)
            .execute(&mut *takeover)
            .await
            .expect_err("a second admin must not take over grant creation provenance");
        assert!(error.to_string().contains("created_by is immutable"));
        takeover.rollback().await?;

        let mut date_rewrite = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "UPDATE public.engagement_grants SET created_at = created_at - interval '1 day' WHERE id = $1",
        )
        .bind(seed.grant_a)
        .execute(&mut *date_rewrite)
        .await
        .expect_err("grant created_at must be immutable");
        assert!(error.to_string().contains("created_at is immutable"));
        date_rewrite.rollback().await?;

        let provenance: (Uuid, DateTime<Utc>) = sqlx::query_as(
            "SELECT created_by, created_at FROM public.engagement_grants WHERE id = $1",
        )
        .bind(seed.grant_a)
        .fetch_one(&admin)
        .await?;
        assert_eq!(provenance, (seed.client_a_user, original_created_at));
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_audit_insert_rejects_forged_id() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let mut transaction = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "INSERT INTO public.audit_events (id, engagement_id, actor_user_id, event_type) \
             VALUES ($1, $2, $3, 'rls.forged_id')",
        )
        .bind(9_000_000_000_000_000_000_i64)
        .bind(seed.engagement_a)
        .bind(seed.client_a_user)
        .execute(&mut *transaction)
        .await
        .expect_err("tax_app must not assign audit identities");
        assert_sqlstate(&error, "42501");
        transaction.rollback().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_audit_insert_rejects_forged_created_at() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let mut transaction = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "INSERT INTO public.audit_events \
             (engagement_id, actor_user_id, event_type, created_at) \
             VALUES ($1, $2, 'rls.forged_created_at', '2000-01-01T00:00:00Z')",
        )
        .bind(seed.engagement_a)
        .bind(seed.client_a_user)
        .execute(&mut *transaction)
        .await
        .expect_err("tax_app must not assign audit timestamps");
        assert_sqlstate(&error, "42501");
        transaction.rollback().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_referenced_organisation_kind_cannot_be_changed_by_tax_app() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let mut transaction = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "UPDATE public.organisations SET organisation_kind = 'auditor' WHERE id = $1",
        )
        .bind(seed.client_a_org)
        .execute(&mut *transaction)
        .await
        .expect_err("tax_app must not change a referenced organisation kind");
        assert_sqlstate(&error, "42501");
        transaction.rollback().await?;

        let kind: String =
            sqlx::query_scalar("SELECT organisation_kind FROM public.organisations WHERE id = $1")
                .bind(seed.client_a_org)
                .fetch_one(&admin)
                .await?;
        assert_eq!(kind, "client");
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_two_auditor_grant_visibility_is_isolated_by_organisation() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;

        let mut first = session_transaction(&app, seed.auditor_session).await?;
        let first_grants: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagement_grants ORDER BY id")
                .fetch_all(&mut *first)
                .await?;
        assert_eq!(first_grants, vec![seed.grant_a]);
        first.rollback().await?;

        let mut second = session_transaction(&app, seed.second_auditor_session).await?;
        let second_grants: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagement_grants ORDER BY id")
                .fetch_all(&mut *second)
                .await?;
        assert_eq!(second_grants, vec![seed.grant_second_auditor]);
        second.rollback().await?;

        let mut client_admin = session_transaction(&app, seed.client_a_session).await?;
        let mut admin_grants: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM public.engagement_grants ORDER BY id")
                .fetch_all(&mut *client_admin)
                .await?;
        let mut expected = vec![seed.grant_a, seed.grant_second_auditor];
        expected.sort();
        admin_grants.sort();
        assert_eq!(
            admin_grants, expected,
            "a client engagement admin must see every grant for the engagement"
        );
        client_admin.rollback().await?;
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_engagement_insert_rejects_backdating_and_uses_database_defaults() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let mut backdate = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "INSERT INTO public.engagements \
             (client_organisation_id, name, created_by, created_at) \
             VALUES ($1, 'Backdated engagement', $2, '2000-01-01T00:00:00Z')",
        )
        .bind(seed.client_a_org)
        .bind(seed.client_a_user)
        .execute(&mut *backdate)
        .await
        .expect_err("tax_app must not backdate an engagement");
        assert_sqlstate(&error, "42501");
        backdate.rollback().await?;

        let mut valid = session_transaction(&app, seed.client_a_session).await?;
        let authorization: (Option<Uuid>, bool) =
            sqlx::query_as("SELECT public.app_current_user_id(), public.app_is_org_admin($1)")
                .bind(seed.client_a_org)
                .fetch_one(&mut *valid)
                .await?;
        assert_eq!(authorization, (Some(seed.client_a_user), true));
        sqlx::query(
            "INSERT INTO public.engagements (client_organisation_id, name, created_by) \
             VALUES ($1, 'Database timestamped engagement', $2)",
        )
        .bind(seed.client_a_org)
        .bind(seed.client_a_user)
        .execute(&mut *valid)
        .await
        .expect("a valid engagement insert without id or created_at must succeed");
        let (generated_id, created_at, transaction_timestamp): (
            Uuid,
            DateTime<Utc>,
            DateTime<Utc>,
        ) = sqlx::query_as(
            "SELECT id, created_at, transaction_timestamp() FROM public.engagements \
                 WHERE client_organisation_id = $1 AND name = 'Database timestamped engagement'",
        )
        .bind(seed.client_a_org)
        .fetch_one(&mut *valid)
        .await?;
        assert!(!generated_id.is_nil());
        assert_eq!(
            created_at, transaction_timestamp,
            "created_at must come from the database default"
        );
        valid.commit().await?;

        let persisted: (Uuid, DateTime<Utc>) =
            sqlx::query_as("SELECT id, created_at FROM public.engagements WHERE id = $1")
                .bind(generated_id)
                .fetch_one(&admin)
                .await?;
        assert_eq!(persisted, (generated_id, created_at));
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_a_grant_insert_rejects_backdating_and_uses_database_defaults() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, seed) = stage_a_setup(&admin_url, &database).await?;
        let engagement_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO public.engagements (id, client_organisation_id, name, created_by) \
             VALUES ($1, $2, 'Grant timestamp regression', $3)",
        )
        .bind(engagement_id)
        .bind(seed.client_a_org)
        .bind(seed.client_a_user)
        .execute(&admin)
        .await?;

        let mut backdate = session_transaction(&app, seed.client_a_session).await?;
        let error = sqlx::query(
            "INSERT INTO public.engagement_grants \
             (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by, created_at) \
             VALUES ($1, $2, now() - interval '1 hour', now() + interval '1 hour', $3, \
                     '2000-01-01T00:00:00Z')",
        )
        .bind(engagement_id)
        .bind(seed.auditor_org)
        .bind(seed.client_a_user)
        .execute(&mut *backdate)
        .await
        .expect_err("tax_app must not backdate an engagement grant");
        assert_sqlstate(&error, "42501");
        backdate.rollback().await?;

        let mut valid = session_transaction(&app, seed.client_a_session).await?;
        let (generated_id, created_at): (Uuid, DateTime<Utc>) = sqlx::query_as(
            "INSERT INTO public.engagement_grants \
             (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
             VALUES ($1, $2, now() - interval '1 hour', now() + interval '1 hour', $3) \
             RETURNING id, created_at",
        )
        .bind(engagement_id)
        .bind(seed.auditor_org)
        .bind(seed.client_a_user)
        .fetch_one(&mut *valid)
        .await
        .expect("a valid grant insert without id or created_at must succeed");
        let transaction_timestamp: DateTime<Utc> =
            sqlx::query_scalar("SELECT transaction_timestamp()")
                .fetch_one(&mut *valid)
                .await?;
        assert!(!generated_id.is_nil());
        assert_eq!(
            created_at, transaction_timestamp,
            "created_at must come from the database default"
        );
        valid.commit().await?;

        let persisted: (Uuid, DateTime<Utc>) = sqlx::query_as(
            "SELECT id, created_at FROM public.engagement_grants WHERE id = $1",
        )
        .bind(generated_id)
        .fetch_one(&admin)
        .await?;
        assert_eq!(persisted, (generated_id, created_at));
        app.close().await;
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_b_migrations_complete_as_non_superuser_tax_migrator() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let admin_url = database_url(&admin_url, &database)?;
        let admin = PgPool::connect(&admin_url).await?;
        let proof = bootstrap_and_migrate(&admin, &database).await?;
        assert_eq!(proof.current_user, "tax_migrator");
        assert!(!proof.is_superuser);
        assert!(!proof.bypass_rls);
        admin.close().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_b_role_topology_ownership_and_execute_privileges_are_enforced() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let (admin, app, _seed) = stage_a_setup(&admin_url, &database).await?;
        let mut failures = Vec::new();

        let roles: Vec<(String, bool, bool, bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT rolname::text, rolcanlogin, rolsuper, rolbypassrls, rolinherit, \
                    rolcreatedb, rolcreaterole \
             FROM pg_roles \
             WHERE rolname IN ('tax_app', 'tax_migrator', 'tax_security_owner') \
             ORDER BY rolname",
        )
        .fetch_all(&admin)
        .await?;
        let expected_roles = vec![
            (
                "tax_app".to_string(),
                false,
                false,
                false,
                true,
                false,
                false,
            ),
            (
                "tax_migrator".to_string(),
                false,
                false,
                false,
                true,
                false,
                false,
            ),
            (
                "tax_security_owner".to_string(),
                false,
                false,
                true,
                true,
                false,
                false,
            ),
        ];
        if roles != expected_roles {
            failures.push(format!("role attributes differ: {roles:?}"));
        }

        let migrator_is_security_member: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
                 SELECT FROM pg_auth_members AS membership \
                 JOIN pg_roles AS parent ON parent.oid = membership.roleid \
                 JOIN pg_roles AS member ON member.oid = membership.member \
                 WHERE parent.rolname = 'tax_security_owner' \
                   AND member.rolname = 'tax_migrator' \
             )",
        )
        .fetch_one(&admin)
        .await?;
        if !migrator_is_security_member {
            failures.push("tax_migrator is not a tax_security_owner member".to_string());
        }

        let table_owners: Vec<(String, String)> = sqlx::query_as(
            "SELECT tablename::text, tableowner::text FROM pg_tables \
             WHERE schemaname = 'public' ORDER BY tablename",
        )
        .fetch_all(&admin)
        .await?;
        if table_owners.is_empty()
            || table_owners
                .iter()
                .any(|(_, owner)| owner != "tax_migrator")
        {
            failures.push(format!("table owners differ: {table_owners:?}"));
        }

        let definer_owners: Vec<(String, String)> = sqlx::query_as(
            "SELECT procedure.proname::text, owner.rolname::text \
             FROM pg_proc AS procedure \
             JOIN pg_namespace AS namespace ON namespace.oid = procedure.pronamespace \
             JOIN pg_roles AS owner ON owner.oid = procedure.proowner \
             WHERE namespace.nspname = 'public' AND procedure.prosecdef \
             ORDER BY procedure.proname",
        )
        .fetch_all(&admin)
        .await?;
        let expected_definers = vec![
            "app_can_accept_management",
            "app_can_write_engagement",
            "app_current_user_id",
            "app_has_engagement_access",
            "app_is_engagement_client_admin",
            "app_is_org_admin",
            "app_is_org_member",
            "enforce_grant_auditor_organisation",
            "import_trial_balance",
        ];
        let actual_definers: Vec<&str> = definer_owners
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        if actual_definers != expected_definers
            || definer_owners
                .iter()
                .any(|(_, owner)| owner != "tax_security_owner")
        {
            failures.push(format!(
                "SECURITY DEFINER ownership differs: {definer_owners:?}"
            ));
        }

        let security_select_grants: Vec<(String, String)> = sqlx::query_as(
            "SELECT table_name::text, privilege_type::text \
             FROM information_schema.role_table_grants \
             WHERE table_schema = 'public' AND grantee = 'tax_security_owner' \
             ORDER BY table_name, privilege_type",
        )
        .fetch_all(&admin)
        .await?;
        let expected_select_grants = vec![
            ("adjustment_groups".to_string(), "SELECT".to_string()),
            ("engagement_grants".to_string(), "SELECT".to_string()),
            ("engagements".to_string(), "SELECT".to_string()),
            ("organisation_memberships".to_string(), "SELECT".to_string()),
            ("organisations".to_string(), "SELECT".to_string()),
            ("sessions".to_string(), "SELECT".to_string()),
            ("trial_balance_revisions".to_string(), "SELECT".to_string()),
        ];
        if security_select_grants != expected_select_grants {
            failures.push(format!(
                "tax_security_owner table privileges differ: {security_select_grants:?}"
            ));
        }

        let public_execute: Vec<String> = sqlx::query_scalar(
            "SELECT procedure.proname::text \
             FROM pg_proc AS procedure \
             JOIN pg_namespace AS namespace ON namespace.oid = procedure.pronamespace \
             WHERE namespace.nspname = 'public' \
               AND ( \
                   procedure.proacl IS NULL \
                   OR EXISTS ( \
                       SELECT FROM aclexplode(procedure.proacl) AS acl \
                       WHERE acl.grantee = 0 AND acl.privilege_type = 'EXECUTE' \
                   ) \
               ) \
             ORDER BY procedure.proname",
        )
        .fetch_all(&admin)
        .await?;
        if !public_execute.is_empty() {
            failures.push(format!(
                "PUBLIC function EXECUTE remains: {public_execute:?}"
            ));
        }

        let app_execute: Vec<String> = sqlx::query_scalar(
            "SELECT procedure.oid::regprocedure::text \
             FROM pg_proc AS procedure \
             JOIN pg_namespace AS namespace ON namespace.oid = procedure.pronamespace \
             WHERE namespace.nspname = 'public' \
               AND has_function_privilege('tax_app', procedure.oid, 'EXECUTE') \
             ORDER BY procedure.proname",
        )
        .fetch_all(&admin)
        .await?;
        let expected_app_execute = vec![
            "app_can_accept_management(uuid)",
            "app_can_write_engagement(uuid)",
            "app_current_user_id()",
            "app_has_engagement_access(uuid)",
            "app_is_engagement_client_admin(uuid)",
            "app_is_org_admin(uuid)",
            "app_is_org_member(uuid)",
            "cosine_distance(vector,vector)",
            "import_trial_balance(uuid,text,text,uuid)",
            "vector(vector,integer,boolean)",
            "vector_in(cstring,oid,integer)",
            "vector_out(vector)",
        ];
        if app_execute != expected_app_execute {
            failures.push(format!("tax_app function EXECUTE differs: {app_execute:?}"));
        }

        app.close().await;
        admin.close().await;
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn stage_b_rebootstrap_restores_rag_execute_privileges_on_upgrade() -> Result<()> {
    run_isolated(|admin_url, database| async move {
        let admin_url = database_url(&admin_url, &database)?;
        let admin = PgPool::connect(&admin_url).await?;
        bootstrap_and_migrate(&admin, &database).await?;
        // Model an upgraded database whose vector access came from PUBLIC rather
        // than explicit tax_app grants before the bootstrap revoked PUBLIC.
        for function in [
            "public.vector_in(cstring, oid, integer)",
            "public.vector_out(vector)",
            "public.cosine_distance(vector, vector)",
            "public.vector(vector, integer, boolean)",
        ] {
            sqlx::query(&format!(
                "REVOKE EXECUTE ON FUNCTION {function} FROM tax_app"
            ))
            .execute(&admin)
            .await?;
        }
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 14")
            .execute(&admin)
            .await?;
        bootstrap_and_migrate(&admin, &database).await?;
        let app_execute: Vec<String> = sqlx::query_scalar(
            "SELECT procedure.oid::regprocedure::text \
             FROM pg_proc AS procedure \
             JOIN pg_namespace AS namespace ON namespace.oid = procedure.pronamespace \
             WHERE namespace.nspname = 'public' \
               AND has_function_privilege('tax_app', procedure.oid, 'EXECUTE') \
             ORDER BY procedure.proname",
        )
        .fetch_all(&admin)
        .await?;
        let expected_app_execute = vec![
            "app_can_accept_management(uuid)",
            "app_can_write_engagement(uuid)",
            "app_current_user_id()",
            "app_has_engagement_access(uuid)",
            "app_is_engagement_client_admin(uuid)",
            "app_is_org_admin(uuid)",
            "app_is_org_member(uuid)",
            "cosine_distance(vector,vector)",
            "import_trial_balance(uuid,text,text,uuid)",
            "vector(vector,integer,boolean)",
            "vector_in(cstring,oid,integer)",
            "vector_out(vector)",
        ];
        admin.close().await;
        assert_eq!(app_execute, expected_app_execute);
        Ok(())
    })
    .await
}

#[test]
fn stage_b_test_admin_url_rejects_non_loopback_and_wrong_port_before_mutation() {
    let invalid_urls = [
        "postgres://tax_admin:password@192.0.2.1:55432/tax_reconciliation",
        "postgres://tax_admin:password@127.0.0.1:55433/tax_reconciliation",
    ];
    let mut failures = Vec::new();
    for url in invalid_urls {
        match validate_test_admin_url(url) {
            Ok(_) => failures.push(format!("unsafe admin URL was accepted: {url}")),
            Err(error) if !error.to_string().contains("loopback") => {
                failures.push(format!("wrong validation error for {url}: {error}"));
            }
            Err(_) => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

async fn run_scenario(admin_url: &str, database: &str) -> Result<()> {
    let admin_url = database_url(admin_url, database)?;
    let admin = PgPool::connect(&admin_url).await?;

    bootstrap_and_migrate(&admin, database).await?;

    let (login, bypass_rls, superuser, createdb, createrole): (bool, bool, bool, bool, bool) =
        sqlx::query_as(
            "SELECT rolcanlogin, rolbypassrls, rolsuper, rolcreatedb, rolcreaterole \
             FROM pg_roles WHERE rolname = 'tax_app'",
        )
        .fetch_one(&admin)
        .await?;
    assert!(!login, "migrations must create tax_app as NOLOGIN");
    assert!(!bypass_rls, "tax_app must not bypass RLS");
    assert!(!superuser, "tax_app must not be a superuser");
    assert!(!createdb, "tax_app must not create databases");
    assert!(!createrole, "tax_app must not create roles");

    for table in [
        "organisations",
        "users",
        "oidc_identities",
        "organisation_memberships",
        "engagements",
        "engagement_grants",
        "sessions",
        "audit_events",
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
        .fetch_one(&admin)
        .await?;
        assert!(enabled, "RLS is not enabled on {table}");
        assert!(forced, "RLS is not forced on {table}");
    }

    let owned_by_app: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_class c \
         JOIN pg_roles r ON r.oid = c.relowner WHERE r.rolname = 'tax_app'",
    )
    .fetch_one(&admin)
    .await?;
    assert_eq!(owned_by_app, 0, "tax_app must not own tables");

    let seed = seed(&admin).await?;
    let app = connect_test_application(&admin, &admin_url, database).await?;

    assert_eq!(
        visible_engagements(&app, seed.client_a_session).await?,
        vec![seed.engagement_a],
        "client A must see only its own engagement"
    );
    assert_eq!(
        visible_engagements(&app, seed.client_b_session).await?,
        vec![seed.engagement_b],
        "client B must see only its own engagement"
    );
    assert_eq!(
        visible_engagements(&app, seed.auditor_session).await?,
        vec![seed.engagement_a],
        "the auditor must see only the granted engagement"
    );

    let mut spoof = session_transaction(&app, seed.client_a_session).await?;
    sqlx::query("SELECT set_config('app.current_user_id', $1, true)")
        .bind(seed.client_b_user.to_string())
        .execute(&mut *spoof)
        .await?;
    let spoofed_user: Option<Uuid> = sqlx::query_scalar("SELECT public.app_current_user_id()")
        .fetch_one(&mut *spoof)
        .await?;
    assert_eq!(spoofed_user, Some(seed.client_a_user));
    let spoofed_engagements: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM public.engagements ORDER BY id")
            .fetch_all(&mut *spoof)
            .await?;
    assert_eq!(spoofed_engagements, vec![seed.engagement_a]);
    spoof.rollback().await?;

    let mut no_session = app.begin().await?;
    sqlx::query("SELECT set_config('app.current_user_id', $1, true)")
        .bind(seed.client_a_user.to_string())
        .execute(&mut *no_session)
        .await?;
    let no_session_user: Option<Uuid> = sqlx::query_scalar("SELECT public.app_current_user_id()")
        .fetch_one(&mut *no_session)
        .await?;
    assert_eq!(no_session_user, None);
    let no_session_engagements: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM public.engagements")
        .fetch_all(&mut *no_session)
        .await?;
    assert!(no_session_engagements.is_empty());
    no_session.rollback().await?;

    assert!(visible_engagements(&app, Uuid::new_v4()).await?.is_empty());
    let mut invalid_session = app.begin().await?;
    sqlx::query("SELECT set_config('app.session_id', 'not-a-uuid', true)")
        .execute(&mut *invalid_session)
        .await?;
    let invalid_session_user: Option<Uuid> =
        sqlx::query_scalar("SELECT public.app_current_user_id()")
            .fetch_one(&mut *invalid_session)
            .await?;
    assert_eq!(invalid_session_user, None);
    invalid_session.rollback().await?;

    assert!(
        visible_engagements(&app, seed.expired_session)
            .await?
            .is_empty()
    );
    assert!(
        visible_engagements(&app, seed.idle_expired_session)
            .await?
            .is_empty()
    );
    assert!(
        visible_engagements(&app, seed.revoked_session)
            .await?
            .is_empty()
    );

    let mut own_sessions = session_transaction(&app, seed.client_a_session).await?;
    let session_users: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT user_id FROM public.sessions ORDER BY user_id")
            .fetch_all(&mut *own_sessions)
            .await?;
    assert_eq!(session_users, vec![seed.client_a_user]);
    own_sessions.rollback().await?;

    sqlx::query("UPDATE public.engagement_grants SET revoked_at = now() WHERE id = $1")
        .bind(seed.grant_a)
        .execute(&admin)
        .await?;
    assert!(
        visible_engagements(&app, seed.auditor_session)
            .await?
            .is_empty()
    );

    sqlx::query("UPDATE public.engagement_grants SET revoked_at = NULL WHERE id = $1")
        .bind(seed.grant_a)
        .execute(&admin)
        .await?;
    sqlx::query("UPDATE public.engagement_grants SET valid_until = now() - interval '1 second' WHERE id = $1")
        .bind(seed.grant_a)
        .execute(&admin)
        .await?;
    assert!(
        visible_engagements(&app, seed.auditor_session)
            .await?
            .is_empty()
    );

    sqlx::query("UPDATE public.engagement_grants SET valid_until = now() + interval '2 hours' WHERE id = $1")
        .bind(seed.grant_a)
        .execute(&admin)
        .await?;
    assert_eq!(
        visible_engagements(&app, seed.auditor_session).await?,
        vec![seed.engagement_a]
    );

    let mut non_admin_org = session_transaction(&app, seed.client_b_session).await?;
    let changed =
        sqlx::query("UPDATE public.organisations SET name = name || '-blocked' WHERE id = $1")
            .bind(seed.client_b_org)
            .execute(&mut *non_admin_org)
            .await?
            .rows_affected();
    assert_eq!(changed, 0, "non-admin organisation update must be denied");
    non_admin_org.rollback().await?;

    let mut non_admin_membership = session_transaction(&app, seed.client_b_session).await?;
    let changed = sqlx::query(
        "UPDATE public.organisation_memberships SET role = 'org_admin' WHERE organisation_id = $1 AND user_id = $2",
    )
    .bind(seed.client_b_org)
    .bind(seed.client_b_user)
    .execute(&mut *non_admin_membership)
    .await?
    .rows_affected();
    assert_eq!(changed, 0, "members must not escalate their own role");
    non_admin_membership.rollback().await?;

    let mut non_admin_grant = session_transaction(&app, seed.auditor_session).await?;
    let changed = sqlx::query(
        "UPDATE public.engagement_grants SET valid_until = now() + interval '1 day' WHERE id = $1",
    )
    .bind(seed.grant_a)
    .execute(&mut *non_admin_grant)
    .await?
    .rows_affected();
    assert_eq!(changed, 0, "auditor must not mutate its own grant");
    non_admin_grant.rollback().await?;

    let mut admin_mutations = session_transaction(&app, seed.client_a_session).await?;
    let changed =
        sqlx::query("UPDATE public.organisations SET name = name || '-updated' WHERE id = $1")
            .bind(seed.client_a_org)
            .execute(&mut *admin_mutations)
            .await?
            .rows_affected();
    assert_eq!(changed, 1, "client org admin must update its organisation");
    let changed = sqlx::query(
        "UPDATE public.engagement_grants SET valid_until = now() + interval '3 hours' WHERE id = $1",
    )
    .bind(seed.grant_a)
    .execute(&mut *admin_mutations)
    .await?
    .rows_affected();
    assert_eq!(changed, 1, "client org admin must update its grant");
    admin_mutations.commit().await?;

    let mut audit_insert = session_transaction(&app, seed.client_a_session).await?;
    let audit_id: i64 = sqlx::query_scalar(
        "INSERT INTO public.audit_events (engagement_id, actor_user_id, event_type, payload) \
         VALUES ($1, $2, 'rls.test', $3) RETURNING id",
    )
    .bind(seed.engagement_a)
    .bind(seed.client_a_user)
    .bind(serde_json::json!({ "source": "integration-test" }))
    .fetch_one(&mut *audit_insert)
    .await?;
    audit_insert.commit().await?;

    let mut wrong_engagement = session_transaction(&app, seed.client_b_session).await?;
    let error = sqlx::query(
        "INSERT INTO public.audit_events (engagement_id, actor_user_id, event_type) \
         VALUES ($1, $2, 'rls.cross_tenant')",
    )
    .bind(seed.engagement_a)
    .bind(seed.client_b_user)
    .execute(&mut *wrong_engagement)
    .await
    .expect_err("cross-tenant audit insert must fail");
    assert!(error.as_database_error().is_some());
    wrong_engagement.rollback().await?;

    let mut wrong_actor = session_transaction(&app, seed.client_a_session).await?;
    let error = sqlx::query(
        "INSERT INTO public.audit_events (engagement_id, actor_user_id, event_type) \
         VALUES ($1, $2, 'rls.wrong_actor')",
    )
    .bind(seed.engagement_a)
    .bind(seed.client_b_user)
    .execute(&mut *wrong_actor)
    .await
    .expect_err("audit actor must be the session user");
    assert!(error.as_database_error().is_some());
    wrong_actor.rollback().await?;

    let mut audit_update = session_transaction(&app, seed.client_a_session).await?;
    sqlx::query("UPDATE public.audit_events SET event_type = 'rls.mutated' WHERE id = $1")
        .bind(audit_id)
        .execute(&mut *audit_update)
        .await
        .expect_err("application audit update must fail");
    audit_update.rollback().await?;

    let mut audit_delete = session_transaction(&app, seed.client_a_session).await?;
    sqlx::query("DELETE FROM public.audit_events WHERE id = $1")
        .bind(audit_id)
        .execute(&mut *audit_delete)
        .await
        .expect_err("application audit delete must fail");
    audit_delete.rollback().await?;

    let error =
        sqlx::query("UPDATE public.audit_events SET event_type = 'owner.mutated' WHERE id = $1")
            .bind(audit_id)
            .execute(&admin)
            .await
            .expect_err("the append-only trigger must also block the table owner");
    assert!(error.to_string().contains("append-only"));
    let error = sqlx::query("DELETE FROM public.audit_events WHERE id = $1")
        .bind(audit_id)
        .execute(&admin)
        .await
        .expect_err("the append-only trigger must block owner deletes");
    assert!(error.to_string().contains("append-only"));

    let error = sqlx::query(
        "INSERT INTO public.engagements (id, client_organisation_id, name, created_by) \
         VALUES ($1, $2, 'invalid owner', $3)",
    )
    .bind(Uuid::new_v4())
    .bind(seed.auditor_org)
    .bind(seed.client_a_user)
    .execute(&admin)
    .await
    .expect_err("an auditor organisation must not own an engagement");
    assert!(error.to_string().contains("client organisation"));

    let grant_engagement = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO public.engagements (id, client_organisation_id, name, created_by) \
         VALUES ($1, $2, 'Grant creation regression', $3)",
    )
    .bind(grant_engagement)
    .bind(seed.client_a_org)
    .bind(seed.client_a_user)
    .execute(&admin)
    .await?;

    let mut grant_creation = session_transaction(&app, seed.client_a_session).await?;
    let visible_auditor_orgs: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM public.organisations WHERE id = $1")
            .bind(seed.auditor_org)
            .fetch_all(&mut *grant_creation)
            .await?;
    assert!(
        visible_auditor_orgs.is_empty(),
        "grant creation must not expose the auditor organisation"
    );
    let inserted_grant: Uuid = sqlx::query_scalar(
        "INSERT INTO public.engagement_grants \
         (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
         VALUES ($1, $2, now() - interval '1 hour', now() + interval '1 hour', $3) \
         RETURNING id",
    )
    .bind(grant_engagement)
    .bind(seed.auditor_org)
    .bind(seed.client_a_user)
    .fetch_one(&mut *grant_creation)
    .await
    .expect("a client admin must create a valid grant for an auditor organisation");
    assert!(!inserted_grant.is_nil());
    grant_creation.commit().await?;

    let mut rejected_creation = session_transaction(&app, seed.client_a_session).await?;
    let error = sqlx::query(
        "INSERT INTO public.engagement_grants \
         (engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
         VALUES ($1, $2, now() - interval '1 hour', now() + interval '1 hour', $3)",
    )
    .bind(grant_engagement)
    .bind(seed.client_b_org)
    .bind(seed.client_a_user)
    .execute(&mut *rejected_creation)
    .await
    .expect_err("a client organisation must be rejected as a grant target");
    assert!(error.to_string().contains("auditor organisation"));
    rejected_creation.rollback().await?;

    let grants_persisted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.engagement_grants WHERE engagement_id = $1",
    )
    .bind(grant_engagement)
    .fetch_one(&admin)
    .await?;
    assert_eq!(grants_persisted, 1, "only the valid grant may persist");

    let error = sqlx::query(
        "INSERT INTO public.engagement_grants \
         (id, engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
         VALUES ($1, $2, $3, now() - interval '1 hour', now() + interval '1 hour', $4)",
    )
    .bind(Uuid::new_v4())
    .bind(seed.engagement_a)
    .bind(seed.client_b_org)
    .bind(seed.client_a_user)
    .execute(&admin)
    .await
    .expect_err("a grant must target an auditor organisation");
    assert!(error.to_string().contains("auditor organisation"));

    app.close().await;
    admin.close().await;
    Ok(())
}

async fn bootstrap_and_migrate(admin: &PgPool, database: &str) -> Result<MigrationProof> {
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

    let migration_result: Result<MigrationProof> = async {
        sqlx::query("SET ROLE tax_migrator")
            .execute(&mut *connection)
            .await?;
        sqlx::migrate!("./migrations")
            .run(&mut *connection)
            .await
            .context("run real SQL migrations as tax_migrator")?;
        let (current_user, is_superuser, bypass_rls): (String, bool, bool) = sqlx::query_as(
            "SELECT current_user::text, \
                    (SELECT rolsuper FROM pg_roles WHERE rolname = current_user), \
                    (SELECT rolbypassrls FROM pg_roles WHERE rolname = current_user)",
        )
        .fetch_one(&mut *connection)
        .await?;
        Ok(MigrationProof {
            current_user,
            is_superuser,
            bypass_rls,
        })
    }
    .await;
    let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
    match (migration_result, reset_result) {
        (Ok(proof), Ok(_)) => Ok(proof),
        (Err(error), Ok(_)) => Err(error),
        (Ok(_), Err(error)) => Err(error.into()),
        (Err(error), Err(reset_error)) => {
            Err(error.context(format!("RESET ROLE also failed: {reset_error}")))
        }
    }
}

async fn connect_test_application(
    admin: &PgPool,
    admin_url: &str,
    database: &str,
) -> Result<PgPool> {
    let login = TestLogin {
        name: test_login_role_name(database),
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

    let app = PgPool::connect(&application_database_url(admin_url, database, &login)?).await?;
    let current_user: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&app)
        .await?;
    assert_eq!(current_user, login.name);
    let (login_enabled, superuser, bypass_rls): (bool, bool, bool) = sqlx::query_as(
        "SELECT rolcanlogin, rolsuper, rolbypassrls FROM pg_roles WHERE rolname = 'tax_app'",
    )
    .fetch_one(admin)
    .await?;
    assert!(!login_enabled, "tax_app itself must remain NOLOGIN");
    assert!(!superuser && !bypass_rls);
    Ok(app)
}

fn test_login_role_name(database: &str) -> String {
    format!("{database}_app")
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

async fn stage_a_setup(admin_url: &str, database: &str) -> Result<(PgPool, PgPool, Seed)> {
    let admin_url = database_url(admin_url, database)?;
    let admin = PgPool::connect(&admin_url).await?;
    bootstrap_and_migrate(&admin, database).await?;
    let seed = seed(&admin).await?;
    let app = connect_test_application(&admin, &admin_url, database).await?;
    Ok((admin, app, seed))
}

fn assert_sqlstate(error: &sqlx::Error, expected: &str) {
    let actual = error
        .as_database_error()
        .and_then(|database_error| database_error.code());
    assert_eq!(
        actual.as_deref(),
        Some(expected),
        "unexpected database error: {error:#}"
    );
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
    let role_result = sqlx::query(&format!(
        "DROP ROLE IF EXISTS {}",
        test_login_role_name(database)
    ))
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

fn application_database_url(admin_url: &str, database: &str, login: &TestLogin) -> Result<String> {
    let mut url = Url::parse(&database_url(admin_url, database)?)?;
    url.set_username(&login.name)
        .map_err(|_| anyhow::anyhow!("could not set application username"))?;
    url.set_password(Some(&login.password))
        .map_err(|_| anyhow::anyhow!("could not set application password"))?;
    Ok(url.into())
}

async fn session_transaction(
    pool: &PgPool,
    session_id: Uuid,
) -> Result<Transaction<'static, Postgres>> {
    Ok(SessionContext::new(session_id).begin(pool).await?)
}

async fn visible_engagements(pool: &PgPool, session_id: Uuid) -> Result<Vec<Uuid>> {
    let mut transaction = session_transaction(pool, session_id).await?;
    let engagements = sqlx::query_scalar("SELECT id FROM public.engagements ORDER BY id")
        .fetch_all(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(engagements)
}

async fn seed(pool: &PgPool) -> Result<Seed> {
    let seed = Seed {
        client_a_org: Uuid::new_v4(),
        client_b_org: Uuid::new_v4(),
        auditor_org: Uuid::new_v4(),
        second_auditor_org: Uuid::new_v4(),
        client_a_user: Uuid::new_v4(),
        client_a_second_admin: Uuid::new_v4(),
        client_b_user: Uuid::new_v4(),
        auditor_user: Uuid::new_v4(),
        second_auditor_user: Uuid::new_v4(),
        engagement_a: Uuid::new_v4(),
        engagement_b: Uuid::new_v4(),
        grant_a: Uuid::new_v4(),
        grant_second_auditor: Uuid::new_v4(),
        client_a_session: Uuid::new_v4(),
        client_a_second_admin_session: Uuid::new_v4(),
        client_b_session: Uuid::new_v4(),
        auditor_session: Uuid::new_v4(),
        second_auditor_session: Uuid::new_v4(),
        expired_session: Uuid::new_v4(),
        idle_expired_session: Uuid::new_v4(),
        revoked_session: Uuid::new_v4(),
    };

    for (id, name, kind) in [
        (seed.client_a_org, "Client A", "client"),
        (seed.client_b_org, "Client B", "client"),
        (seed.auditor_org, "Auditor", "auditor"),
        (seed.second_auditor_org, "Second Auditor", "auditor"),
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

    for (id, email, name) in [
        (seed.client_a_user, "a@client-a.test", "Client A Admin"),
        (
            seed.client_a_second_admin,
            "second-admin@client-a.test",
            "Client A Second Admin",
        ),
        (seed.client_b_user, "b@client-b.test", "Client B Preparer"),
        (seed.auditor_user, "auditor@auditor.test", "Auditor User"),
        (
            seed.second_auditor_user,
            "auditor@second-auditor.test",
            "Second Auditor User",
        ),
    ] {
        sqlx::query("INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(email)
            .bind(name)
            .execute(pool)
            .await?;
        sqlx::query(
            "INSERT INTO public.oidc_identities (user_id, issuer, subject) VALUES ($1, 'https://issuer.test', $2)",
        )
        .bind(id)
        .bind(format!("subject-{id}"))
        .execute(pool)
        .await?;
    }

    for (org, user, role) in [
        (seed.client_a_org, seed.client_a_user, "org_admin"),
        (seed.client_a_org, seed.client_a_second_admin, "org_admin"),
        (seed.client_b_org, seed.client_b_user, "preparer"),
        (seed.auditor_org, seed.auditor_user, "auditor"),
        (seed.second_auditor_org, seed.second_auditor_user, "auditor"),
    ] {
        sqlx::query(
            "INSERT INTO public.organisation_memberships (organisation_id, user_id, role) VALUES ($1, $2, $3)",
        )
        .bind(org)
        .bind(user)
        .bind(role)
        .execute(pool)
        .await?;
    }

    for (id, org, user, name) in [
        (
            seed.engagement_a,
            seed.client_a_org,
            seed.client_a_user,
            "Engagement A",
        ),
        (
            seed.engagement_b,
            seed.client_b_org,
            seed.client_b_user,
            "Engagement B",
        ),
    ] {
        sqlx::query(
            "INSERT INTO public.engagements (id, client_organisation_id, name, created_by) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(org)
        .bind(name)
        .bind(user)
        .execute(pool)
        .await?;
    }

    for (grant_id, auditor_org) in [
        (seed.grant_a, seed.auditor_org),
        (seed.grant_second_auditor, seed.second_auditor_org),
    ] {
        sqlx::query(
            "INSERT INTO public.engagement_grants \
             (id, engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
             VALUES ($1, $2, $3, now() - interval '1 hour', now() + interval '1 hour', $4)",
        )
        .bind(grant_id)
        .bind(seed.engagement_a)
        .bind(auditor_org)
        .bind(seed.client_a_user)
        .execute(pool)
        .await?;
    }

    let now = Utc::now();
    let future = now + Duration::hours(2);
    for (id, user, hash) in [
        (seed.client_a_session, seed.client_a_user, "a".repeat(64)),
        (
            seed.client_a_second_admin_session,
            seed.client_a_second_admin,
            "g".repeat(64),
        ),
        (seed.client_b_session, seed.client_b_user, "b".repeat(64)),
        (seed.auditor_session, seed.auditor_user, "c".repeat(64)),
        (
            seed.second_auditor_session,
            seed.second_auditor_user,
            "h".repeat(64),
        ),
    ] {
        insert_session(pool, id, user, &hash, future, future, None).await?;
    }
    insert_session(
        pool,
        seed.expired_session,
        seed.client_a_user,
        &"d".repeat(64),
        now - Duration::minutes(1),
        future,
        None,
    )
    .await?;
    insert_session(
        pool,
        seed.idle_expired_session,
        seed.client_a_user,
        &"e".repeat(64),
        future,
        now - Duration::minutes(1),
        None,
    )
    .await?;
    insert_session(
        pool,
        seed.revoked_session,
        seed.client_a_user,
        &"f".repeat(64),
        future,
        future,
        Some(now),
    )
    .await?;

    Ok(seed)
}

#[allow(clippy::too_many_arguments)]
async fn insert_session(
    pool: &PgPool,
    id: Uuid,
    user_id: Uuid,
    token_hash: &str,
    expires_at: DateTime<Utc>,
    idle_expires_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO public.sessions \
         (id, user_id, token_hash, expires_at, idle_expires_at, revoked_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(user_id)
    .bind(token_hash)
    .bind(expires_at)
    .bind(idle_expires_at)
    .bind(revoked_at)
    .execute(pool)
    .await?;
    Ok(())
}
