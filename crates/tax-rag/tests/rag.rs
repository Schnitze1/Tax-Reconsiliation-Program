use anyhow::{Context, Result};
use sqlx::PgPool;
use tax_rag::{
    chunk::{chunk_document, ingest_text},
    provider::{DeterministicEmbeddingProvider, MistralRsEmbeddingProvider},
    repository::{RagError, RagRepository, verify_citation},
};
use uuid::Uuid;

static TEST_DATABASE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const ORG_ID: &str = "10000000-0000-0000-0000-000000000001";
const USER_ID: &str = "10000000-0000-0000-0000-000000000002";
const ENGAGEMENT_ID: &str = "10000000-0000-0000-0000-000000000003";
const SESSION_ID: &str = "10000000-0000-0000-0000-000000000004";
const OTHER_USER_ID: &str = "10000000-0000-0000-0000-000000000005";
const OTHER_SESSION_ID: &str = "10000000-0000-0000-0000-000000000006";

const SAMPLE: &str = "## Page 1: Company Submission\n\nCompany Name: Example Pty Ltd\n\n## Page 2: Expenses\n\n### Fines & Penalties\n\nTraffic infringement of $12,551.\n\n### Depreciation\n\nAccounting depreciation of $46,667.\n";

#[test]
fn chunks_preserve_financial_sections_and_pages() {
    let chunks = chunk_document(SAMPLE).expect("valid markdown");
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[1].page_number, Some(2));
    assert_eq!(
        chunks[1].section_title.as_deref(),
        Some("Fines & Penalties")
    );
    assert!(chunks[1].content.contains("12,551"));
    assert_eq!(chunks[2].section_title.as_deref(), Some("Depreciation"));
}

#[test]
fn ingestion_rejects_invalid_utf8_nul_and_oversize() {
    assert!(ingest_text(&[0xff, 0xfe]).is_err());
    assert!(ingest_text("bad\0text".as_bytes()).is_err());
    assert!(ingest_text(vec![b'x'; 1_048_577].as_slice()).is_err());
}

#[test]
fn provider_rejects_non_loopback_http_and_bad_dimensions() {
    let error = MistralRsEmbeddingProvider::new("http://169.254.169.254", "model", 3)
        .expect_err("cloud metadata HTTP must be rejected");
    assert!(error.to_string().contains("loopback"));
    let error = MistralRsEmbeddingProvider::new("http://127.0.0.1:1234", "model", 0)
        .expect_err("zero dimension must be rejected");
    assert!(error.to_string().contains("dimension"));
}

#[test]
fn citation_verification_requires_an_exact_nonempty_substring() {
    assert!(verify_citation(
        "traffic infringement",
        "traffic infringement"
    ));
    assert!(!verify_citation("traffic infringement", "different text"));
    assert!(!verify_citation("traffic infringement", ""));
}

#[tokio::test]
async fn vector_cast_smoke() -> Result<()> {
    run_isolated(|db| async move {
        let value: String = sqlx::query_scalar("SELECT CAST($1 AS vector)::text")
            .bind("[1,0,0]")
            .fetch_one(&db.app_pool)
            .await?;
        assert_eq!(value, "[1,0,0]");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn real_pgvector_retrieval_is_ordered_and_tenant_scoped() -> Result<()> {
    run_isolated(|db| async move {
        let repository = RagRepository::new(db.app_pool.clone());
        let provider = DeterministicEmbeddingProvider::default();
        let engagement = Uuid::parse_str(ENGAGEMENT_ID)?;
        let session = Uuid::parse_str(SESSION_ID)?;
        let other_session = Uuid::parse_str(OTHER_SESSION_ID)?;

        let inserted = repository
            .ingest_document(
                session,
                engagement,
                "vera.md",
                "text/markdown",
                SAMPLE,
                &provider,
            )
            .await?;
        assert_eq!(inserted.chunk_count, 3);

        let answer = repository
            .retrieve(
                session,
                engagement,
                "fines and traffic infringement",
                2,
                &provider,
            )
            .await?;
        assert_eq!(answer.status, "success");
        assert!(!answer.citations.is_empty());
        assert_eq!(answer.citations[0].page_number, Some(2));
        assert!(answer.citations[0].quote.contains("12,551"));
        assert!(verify_citation(
            &answer.citations[0].quote,
            "Traffic infringement"
        ));

        let missing = repository
            .retrieve(
                session,
                engagement,
                "unknown concept with no supporting text",
                2,
                &provider,
            )
            .await?;
        assert_eq!(missing.status, "insufficient_evidence");
        assert!(missing.citations.is_empty());

        let denied = repository
            .retrieve(other_session, engagement, "fines", 2, &provider)
            .await;
        assert!(matches!(denied, Err(RagError::AccessDenied)));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn revoked_session_cannot_retrieve() -> Result<()> {
    run_isolated(|db| async move {
        let repository = RagRepository::new(db.app_pool.clone());
        let provider = DeterministicEmbeddingProvider::default();
        let engagement = Uuid::parse_str(ENGAGEMENT_ID)?;
        let session = Uuid::parse_str(SESSION_ID)?;
        repository
            .ingest_document(
                session,
                engagement,
                "vera.md",
                "text/markdown",
                SAMPLE,
                &provider,
            )
            .await?;
        sqlx::query("UPDATE sessions SET revoked_at = statement_timestamp() WHERE id = $1")
            .bind(session)
            .execute(&db.admin_pool)
            .await?;
        let result = repository
            .retrieve(session, engagement, "fines", 2, &provider)
            .await;
        assert!(matches!(result, Err(RagError::AccessDenied)));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn run_isolated_cleans_database_and_role_after_scenario_error() -> Result<()> {
    let captured = std::sync::Arc::new(std::sync::Mutex::new(None));
    let scenario_capture = captured.clone();
    let scenario_result = run_isolated(move |database| {
        *scenario_capture.lock().expect("capture RAG fixture") = Some(database.identity.clone());
        async move { Err(anyhow::anyhow!("intentional RAG scenario failure")) }
    })
    .await;
    let scenario_error = scenario_result.err().map(|error| format!("{error:#}"));
    let identity = captured
        .lock()
        .expect("read RAG fixture identity")
        .take()
        .context("scenario did not capture its database identity")?;
    let leaked = fixture_exists(&identity).await?;

    identity.cleanup().await?;

    assert_eq!(
        scenario_error.as_deref(),
        Some("intentional RAG scenario failure")
    );
    assert_eq!(leaked, (false, false), "scenario leaked database or role");
    Ok(())
}

#[tokio::test]
async fn setup_failure_cleans_database_and_role() -> Result<()> {
    let _guard = TEST_DATABASE_LOCK.lock().await;
    let identity = TestDatabaseIdentity::new();
    let setup_result = TestDatabase::new_with_setup_failure(identity.clone(), true).await;
    let setup_error = setup_result.err().map(|error| format!("{error:#}"));
    let leaked = fixture_exists(&identity).await?;

    identity.cleanup().await?;

    assert_eq!(
        setup_error.as_deref(),
        Some("intentional RAG setup failure after role creation")
    );
    assert_eq!(leaked, (false, false), "setup leaked database or role");
    Ok(())
}

const ADMIN_URL: &str =
    "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";

#[derive(Clone)]
struct TestDatabaseIdentity {
    name: String,
    role: String,
}

struct TestDatabase {
    identity: TestDatabaseIdentity,
    admin_pool: PgPool,
    app_pool: PgPool,
}

impl TestDatabaseIdentity {
    fn new() -> Self {
        let suffix = Uuid::new_v4().simple().to_string();
        Self {
            name: format!("tax_rag_test_{suffix}"),
            role: format!("rag_user_{suffix}"),
        }
    }

    async fn cleanup(&self) -> Result<()> {
        let database_result = drop_database(&self.name).await;
        let role_result = drop_role(&self.role).await;
        match (database_result, role_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
            (Err(database_error), Err(role_error)) => {
                Err(database_error.context(format!("role cleanup also failed: {role_error:#}")))
            }
        }
    }
}

impl TestDatabase {
    async fn new(identity: TestDatabaseIdentity) -> Result<Self> {
        Self::new_with_setup_failure(identity, false).await
    }

    async fn new_with_setup_failure(
        identity: TestDatabaseIdentity,
        fail_after_role_creation: bool,
    ) -> Result<Self> {
        match Self::setup(identity.clone(), fail_after_role_creation).await {
            Ok(database) => Ok(database),
            Err(error) => Err(with_cleanup_error(error, identity.cleanup().await)),
        }
    }

    async fn setup(identity: TestDatabaseIdentity, fail_after_role_creation: bool) -> Result<Self> {
        let admin_pool = PgPool::connect(ADMIN_URL).await?;
        let name = &identity.name;
        let role = &identity.role;
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&admin_pool)
            .await?;
        let database_url =
            format!("postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/{name}");
        let database_admin = PgPool::connect(&database_url).await?;
        let mut migration_connection = database_admin.acquire().await?;
        sqlx::query(include_str!("../../../db/bootstrap.sql"))
            .execute(&mut *migration_connection)
            .await?;
        sqlx::query(include_str!("../../../db/enable-vector.sql"))
            .execute(&mut *migration_connection)
            .await?;
        sqlx::query("GRANT CREATE ON SCHEMA public TO tax_migrator WITH GRANT OPTION")
            .execute(&mut *migration_connection)
            .await?;
        sqlx::query("SET ROLE tax_migrator")
            .execute(&mut *migration_connection)
            .await?;
        sqlx::migrate!("../tax-persistence/migrations")
            .run(&mut *migration_connection)
            .await?;
        sqlx::query("RESET ROLE")
            .execute(&mut *migration_connection)
            .await?;
        drop(migration_connection);
        sqlx::query(&format!(
            "CREATE ROLE {role} LOGIN PASSWORD 'local_test_password'"
        ))
        .execute(&database_admin)
        .await?;
        sqlx::query(&format!("GRANT tax_app TO {role}"))
            .execute(&database_admin)
            .await?;
        if fail_after_role_creation {
            anyhow::bail!("intentional RAG setup failure after role creation");
        }

        sqlx::query(
            "INSERT INTO organisations (id, name, organisation_kind) VALUES ($1, 'Client', 'client')",
        )
        .bind(Uuid::parse_str(ORG_ID)?)
        .execute(&database_admin)
        .await?;
        for user in [USER_ID, OTHER_USER_ID] {
            sqlx::query("INSERT INTO users (id, email, display_name) VALUES ($1, $2, 'Test')")
                .bind(Uuid::parse_str(user)?)
                .bind(format!("{user}@example.test"))
                .execute(&database_admin)
                .await?;
        }
        sqlx::query(
            "INSERT INTO organisation_memberships (organisation_id, user_id, role) VALUES ($1, $2, 'preparer')",
        )
        .bind(Uuid::parse_str(ORG_ID)?)
        .bind(Uuid::parse_str(USER_ID)?)
        .execute(&database_admin)
        .await?;
        sqlx::query(
            "INSERT INTO engagements (id, name, client_organisation_id, created_by, entity_name, entity_kind, group_status, period_start, period_end, currency) VALUES ($1, 'Demo', $2, $3, 'Demo Pty Ltd', 'private_company', 'standalone', '2025-07-01', '2026-06-30', 'AUD')",
        )
        .bind(Uuid::parse_str(ENGAGEMENT_ID)?)
        .bind(Uuid::parse_str(ORG_ID)?)
        .bind(Uuid::parse_str(USER_ID)?)
        .execute(&database_admin)
        .await?;
        for (session, user) in [(SESSION_ID, USER_ID), (OTHER_SESSION_ID, OTHER_USER_ID)] {
            sqlx::query(
                "INSERT INTO sessions (id, user_id, token_hash, csrf_token_hash, expires_at, idle_expires_at) VALUES ($1, $2, $3, $3, statement_timestamp() + interval '1 hour', statement_timestamp() + interval '1 hour')",
            )
            .bind(Uuid::parse_str(session)?)
            .bind(Uuid::parse_str(user)?)
            .bind(format!("{:a<64}", session.replace('-', "")))
            .execute(&database_admin)
            .await?;
        }
        let app_pool = PgPool::connect(&format!(
            "postgres://{role}:local_test_password@127.0.0.1:55432/{name}"
        ))
        .await?;
        Ok(Self {
            identity,
            admin_pool: database_admin,
            app_pool,
        })
    }
}

async fn run_isolated<F, Fut>(scenario: F) -> Result<()>
where
    F: FnOnce(TestDatabase) -> Fut + 'static,
    Fut: std::future::Future<Output = Result<()>> + 'static,
{
    let _guard = TEST_DATABASE_LOCK.lock().await;
    let identity = TestDatabaseIdentity::new();
    let setup_identity = identity.clone();
    let scenario = async move {
        let database = TestDatabase::new(setup_identity).await?;
        scenario(database).await
    };
    let scenario = tokio::task::LocalSet::new()
        .run_until(async move { tokio::task::spawn_local(scenario).await })
        .await;
    let cleanup = identity.cleanup().await;
    match scenario {
        Ok(Ok(())) => cleanup,
        Ok(Err(error)) => Err(with_cleanup_error(error, cleanup)),
        Err(join_error) => {
            if let Err(cleanup_error) = cleanup {
                eprintln!("cleanup also failed after scenario panic: {cleanup_error:#}");
            }
            std::panic::resume_unwind(join_error.into_panic());
        }
    }
}

async fn fixture_exists(identity: &TestDatabaseIdentity) -> Result<(bool, bool)> {
    let admin = PgPool::connect(ADMIN_URL).await?;
    let database_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM pg_catalog.pg_database WHERE datname = $1)")
            .bind(&identity.name)
            .fetch_one(&admin)
            .await?;
    let role_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM pg_catalog.pg_roles WHERE rolname = $1)")
            .bind(&identity.role)
            .fetch_one(&admin)
            .await?;
    admin.close().await;
    Ok((database_exists, role_exists))
}

async fn drop_database(name: &str) -> Result<()> {
    let admin = PgPool::connect(ADMIN_URL).await?;
    let result: Result<()> = async {
        sqlx::query(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = $1 AND pid <> pg_backend_pid()",
        )
        .bind(name)
        .execute(&admin)
        .await?;
        sqlx::query(&format!("DROP DATABASE IF EXISTS {name}"))
            .execute(&admin)
            .await?;
        Ok(())
    }
    .await;
    admin.close().await;
    result
}

async fn drop_role(role: &str) -> Result<()> {
    let admin = PgPool::connect(ADMIN_URL).await?;
    let result = sqlx::query(&format!("DROP ROLE IF EXISTS {role}"))
        .execute(&admin)
        .await;
    admin.close().await;
    result?;
    Ok(())
}

fn with_cleanup_error(error: anyhow::Error, cleanup: Result<()>) -> anyhow::Error {
    match cleanup {
        Ok(()) => error,
        Err(cleanup_error) => error.context(format!("cleanup also failed: {cleanup_error:#}")),
    }
}
