use std::{env, net::IpAddr};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_ISSUER: &str = "http://127.0.0.1:8081/realms/tax-reconciliation";
const DEFAULT_KEYCLOAK_ADMIN: &str = "http://127.0.0.1:8081";
const CLIENT_ORG: &str = "00000000-0000-4000-8000-000000000101";
const AUDITOR_ORG: &str = "00000000-0000-4000-8000-000000000102";
const PREPARER_USER: &str = "00000000-0000-4000-8000-000000000111";
const AUDITOR_USER: &str = "00000000-0000-4000-8000-000000000112";
const ENGAGEMENT: &str = "00000000-0000-4000-8000-000000000201";
const GRANT: &str = "00000000-0000-4000-8000-000000000301";

/// Creates only local runtime roles and demo records. Keycloak subject IDs are
/// fetched from the current installation; no provider subject UUID is hardcoded.
#[tokio::main]
async fn main() -> Result<()> {
    let admin_url = required_loopback_database_url()?;
    let issuer = env::var("TAX_OIDC_ISSUER_URL").unwrap_or_else(|_| DEFAULT_ISSUER.into());
    let keycloak_admin =
        env::var("KEYCLOAK_ADMIN_URL").unwrap_or_else(|_| DEFAULT_KEYCLOAK_ADMIN.into());
    validate_loopback_http(&keycloak_admin, "KEYCLOAK_ADMIN_URL")?;
    let admin_username =
        env::var("KEYCLOAK_ADMIN").unwrap_or_else(|_| "tax_keycloak_admin_local_only".to_owned());
    let admin_password = env::var("KEYCLOAK_ADMIN_PASSWORD")
        .unwrap_or_else(|_| "tax_keycloak_admin_dev_password".to_owned());
    let realm = env::var("KEYCLOAK_REALM").unwrap_or_else(|_| "tax-reconciliation".to_owned());

    let http = reqwest::Client::new();
    let preparer_subject = keycloak_subject(
        &http,
        &keycloak_admin,
        &admin_username,
        &admin_password,
        &realm,
        "alpha.mfa",
    )
    .await?;
    let auditor_subject = keycloak_subject(
        &http,
        &keycloak_admin,
        &admin_username,
        &admin_password,
        &realm,
        "alpha.tester",
    )
    .await?;

    let admin = PgPool::connect(admin_url.as_str()).await?;
    create_local_runtime_roles(&admin).await?;
    let mut transaction = admin.begin().await?;
    for (id, name, kind) in [
        (CLIENT_ORG, "Local Demo Client", "client"),
        (AUDITOR_ORG, "Local Demo Auditor", "auditor"),
    ] {
        sqlx::query(
            "INSERT INTO public.organisations (id, name, organisation_kind) \
             VALUES ($1, $2, $3) ON CONFLICT (id) DO NOTHING",
        )
        .bind(Uuid::parse_str(id)?)
        .bind(name)
        .bind(kind)
        .execute(&mut *transaction)
        .await?;
    }
    for (id, email, name) in [
        (PREPARER_USER, "preparer@local.test", "Local Demo Preparer"),
        (AUDITOR_USER, "auditor@local.test", "Local Demo Auditor"),
    ] {
        sqlx::query(
            "INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, $3) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(Uuid::parse_str(id)?)
        .bind(email)
        .bind(name)
        .execute(&mut *transaction)
        .await?;
    }
    for (org, user, role) in [
        (CLIENT_ORG, PREPARER_USER, "preparer"),
        (AUDITOR_ORG, AUDITOR_USER, "auditor"),
    ] {
        sqlx::query(
            "INSERT INTO public.organisation_memberships (organisation_id, user_id, role) \
             VALUES ($1, $2, $3) ON CONFLICT (organisation_id, user_id) DO NOTHING",
        )
        .bind(Uuid::parse_str(org)?)
        .bind(Uuid::parse_str(user)?)
        .bind(role)
        .execute(&mut *transaction)
        .await?;
    }
    sqlx::query(
        "INSERT INTO public.engagements \
         (id, client_organisation_id, name, entity_name, entity_kind, group_status, \
          period_start, period_end, currency, created_by) \
         VALUES ($1, $2, 'Local demo engagement', 'Local Demo Entity Pty Ltd', \
                 'private_company', 'standalone', '2025-07-01', '2026-06-30', 'AUD', $3) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(Uuid::parse_str(ENGAGEMENT)?)
    .bind(Uuid::parse_str(CLIENT_ORG)?)
    .bind(Uuid::parse_str(PREPARER_USER)?)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO public.engagement_grants \
         (id, engagement_id, auditor_organisation_id, valid_from, valid_until, created_by) \
         VALUES ($1, $2, $3, now() - interval '1 hour', now() + interval '10 years', $4) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(Uuid::parse_str(GRANT)?)
    .bind(Uuid::parse_str(ENGAGEMENT)?)
    .bind(Uuid::parse_str(AUDITOR_ORG)?)
    .bind(Uuid::parse_str(PREPARER_USER)?)
    .execute(&mut *transaction)
    .await?;
    seed_identities(
        &mut transaction,
        &issuer,
        &[
            (Uuid::parse_str(PREPARER_USER)?, preparer_subject),
            (Uuid::parse_str(AUDITOR_USER)?, auditor_subject),
        ],
    )
    .await?;
    transaction.commit().await?;
    admin.close().await;

    println!("Local-only demo roles and records are ready.");
    println!("TAX_ENGAGEMENT_ID={ENGAGEMENT}");
    println!("Preparer identity: alpha.mfa (OIDC subject fetched from Keycloak)");
    println!(
        "Auditor identity: alpha.tester (OIDC subject fetched from Keycloak; MFA enrollment is required before sensitive actions)"
    );
    Ok(())
}

async fn seed_identities(
    transaction: &mut Transaction<'_, Postgres>,
    issuer: &str,
    identities: &[(Uuid, String)],
) -> Result<()> {
    for (user, subject) in identities {
        sqlx::query(
            "INSERT INTO public.oidc_identities (user_id, issuer, subject) \
             VALUES ($1, $2, $3) ON CONFLICT (user_id, issuer) \
             DO UPDATE SET subject = EXCLUDED.subject",
        )
        .bind(user)
        .bind(issuer)
        .bind(subject)
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

async fn create_local_runtime_roles(admin: &PgPool) -> Result<()> {
    // LOCAL DEVELOPMENT ONLY. These credentials are deliberately not production
    // secrets and are limited to loopback PostgreSQL on port 55432.
    sqlx::query(
        "DO $roles$ \
         BEGIN \
             IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'tax_auth_local_login') THEN \
                 CREATE ROLE tax_auth_local_login WITH LOGIN NOSUPERUSER NOCREATEDB \
                     NOCREATEROLE NOBYPASSRLS INHERIT PASSWORD 'tax_auth_local_only_password'; \
             END IF; \
             IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'tax_app_local_login') THEN \
                 CREATE ROLE tax_app_local_login WITH LOGIN NOSUPERUSER NOCREATEDB \
                     NOCREATEROLE NOBYPASSRLS INHERIT PASSWORD 'tax_app_local_only_password'; \
             END IF; \
         END \
         $roles$",
    )
    .execute(admin)
    .await?;
    sqlx::query("GRANT tax_auth TO tax_auth_local_login")
        .execute(admin)
        .await?;
    sqlx::query("GRANT tax_app TO tax_app_local_login")
        .execute(admin)
        .await?;
    Ok(())
}

async fn keycloak_subject(
    http: &reqwest::Client,
    admin_url: &str,
    username: &str,
    password: &str,
    realm: &str,
    demo_username: &str,
) -> Result<String> {
    let token: Value = http
        .post(format!(
            "{admin_url}/realms/master/protocol/openid-connect/token"
        ))
        .form(&[
            ("grant_type", "password"),
            ("client_id", "admin-cli"),
            ("username", username),
            ("password", password),
        ])
        .send()
        .await
        .context("request Keycloak administrator token")?
        .error_for_status()
        .context("Keycloak administrator authentication failed")?
        .json()
        .await?;
    let access_token = token["access_token"]
        .as_str()
        .context("Keycloak token response omitted access_token")?;
    let users: Value = http
        .get(format!("{admin_url}/admin/realms/{realm}/users"))
        .bearer_auth(access_token)
        .query(&[("username", demo_username), ("exact", "true")])
        .send()
        .await
        .with_context(|| format!("look up Keycloak user {demo_username}"))?
        .error_for_status()?
        .json()
        .await?;
    users
        .as_array()
        .and_then(|users| users.first())
        .and_then(|user| user["id"].as_str())
        .map(str::to_owned)
        .with_context(|| format!("Keycloak demo user {demo_username} was not found"))
}

fn required_loopback_database_url() -> Result<Url> {
    let raw = env::var("TAX_MIGRATION_DATABASE_URL")
        .context("missing required TAX_MIGRATION_DATABASE_URL")?;
    let url = Url::parse(&raw)?;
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
        bail!("TAX_MIGRATION_DATABASE_URL must use a loopback host and explicit port 55432");
    }
    if url.path().trim_start_matches('/').is_empty() {
        bail!("TAX_MIGRATION_DATABASE_URL must identify the main database");
    }
    Ok(url)
}

fn validate_loopback_http(raw: &str, name: &str) -> Result<()> {
    let url = Url::parse(raw)?;
    if url.scheme() != "http" {
        bail!("{name} must use loopback HTTP for the local demo");
    }
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        _ => false,
    };
    if !loopback {
        bail!("{name} must be loopback-only for the local demo");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{env, future::Future, net::IpAddr};

    use anyhow::{Context, Result, bail};
    use sqlx::PgPool;
    use url::{Host, Url};
    use uuid::Uuid;

    use super::seed_identities;

    const DEFAULT_ADMIN_URL: &str =
        "postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation";
    const TEST_DATABASE_PREFIX: &str = "tax_local_demo_test_";
    const BOOTSTRAP_SQL: &str = include_str!("../../../../db/bootstrap.sql");
    const ISSUER: &str = "https://issuer.test";

    #[tokio::test]
    async fn reseeding_rotates_subject_and_rejects_cross_user_takeover() -> Result<()> {
        run_isolated(|admin_url, database| async move {
            let admin = PgPool::connect(&database_url(&admin_url, &database)?).await?;
            migrate_test_database(&admin, &database).await?;
            let first_user = Uuid::new_v4();
            let second_user = Uuid::new_v4();
            for (user, email) in [
                (first_user, "first@local-demo.test"),
                (second_user, "second@local-demo.test"),
            ] {
                sqlx::query(
                    "INSERT INTO public.users (id, email, display_name) VALUES ($1, $2, $2)",
                )
                .bind(user)
                .bind(email)
                .execute(&admin)
                .await?;
            }

            seed(
                &admin,
                &[
                    (first_user, "first-before-restart".to_owned()),
                    (second_user, "second-subject".to_owned()),
                ],
            )
            .await?;
            let original_identity_id: Uuid = sqlx::query_scalar(
                "SELECT id FROM public.oidc_identities WHERE user_id = $1 AND issuer = $2",
            )
            .bind(first_user)
            .bind(ISSUER)
            .fetch_one(&admin)
            .await?;

            seed(
                &admin,
                &[
                    (first_user, "first-after-restart".to_owned()),
                    (second_user, "second-subject".to_owned()),
                ],
            )
            .await?;
            let (rotated_identity_id, rotated_subject): (Uuid, String) = sqlx::query_as(
                "SELECT id, subject FROM public.oidc_identities \
                 WHERE user_id = $1 AND issuer = $2",
            )
            .bind(first_user)
            .bind(ISSUER)
            .fetch_one(&admin)
            .await?;
            assert_eq!(
                rotated_subject, "first-after-restart",
                "a second seed must rotate the existing user's subject"
            );
            assert_eq!(rotated_identity_id, original_identity_id);

            let mut takeover = admin.begin().await?;
            let error = seed_identities(
                &mut takeover,
                ISSUER,
                &[(second_user, "first-after-restart".to_owned())],
            )
            .await
            .expect_err("another user's subject must not be taken over");
            assert_sqlstate(
                error
                    .downcast_ref::<sqlx::Error>()
                    .expect("the takeover rejection must come from PostgreSQL"),
                "23505",
            );
            takeover.rollback().await?;

            let identities: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT user_id, subject FROM public.oidc_identities \
                 WHERE issuer = $1 ORDER BY subject",
            )
            .bind(ISSUER)
            .fetch_all(&admin)
            .await?;
            assert_eq!(
                identities,
                vec![
                    (first_user, "first-after-restart".to_owned()),
                    (second_user, "second-subject".to_owned()),
                ],
                "the rejected takeover must leave both ownership links unchanged"
            );
            admin.close().await;
            Ok(())
        })
        .await
    }

    async fn seed(pool: &PgPool, identities: &[(Uuid, String)]) -> Result<()> {
        let mut transaction = pool.begin().await?;
        seed_identities(&mut transaction, ISSUER, identities).await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn migrate_test_database(admin: &PgPool, database: &str) -> Result<()> {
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
        sqlx::query("SET ROLE tax_migrator")
            .execute(&mut *connection)
            .await?;
        let migration_result = sqlx::migrate!("./migrations").run(&mut *connection).await;
        let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
        migration_result.context("run local-demo test migrations")?;
        reset_result?;
        Ok(())
    }

    async fn run_isolated<F, Fut>(scenario: F) -> Result<()>
    where
        F: FnOnce(String, String) -> Fut + 'static,
        Fut: Future<Output = Result<()>> + 'static,
    {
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
        sqlx::query(&format!("DROP DATABASE {database}"))
            .execute(&admin)
            .await?;
        admin.close().await;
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
}
