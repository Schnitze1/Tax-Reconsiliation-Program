use std::{env, net::IpAddr};

use anyhow::{Context, Result, bail};
use sqlx::PgPool;
use url::{Host, Url};

const BOOTSTRAP_SQL: &str = include_str!("../../../../db/bootstrap.sql");

/// Applies additive migrations without dropping or resetting any database.
/// The administrator connection is used only for bootstrap/grants; every SQL
/// migration runs on the same connection under SET ROLE tax_migrator.
#[tokio::main]
async fn main() -> Result<()> {
    let admin_url = required_url("TAX_MIGRATION_DATABASE_URL")?;
    let database = database_name(&admin_url)?;
    let admin = PgPool::connect(admin_url.as_str())
        .await
        .with_context(|| format!("connect to migration database {database}"))?;
    let mut connection = admin.acquire().await?;

    sqlx::query(BOOTSTRAP_SQL)
        .execute(&mut *connection)
        .await
        .context("bootstrap NOLOGIN base roles")?;
    sqlx::query(&format!(
        "GRANT CONNECT ON DATABASE {} TO tax_app, tax_auth, tax_migrator",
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
            .context("apply additive migrations as tax_migrator")?;
        let current_user: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&mut *connection)
            .await?;
        if current_user != "tax_migrator" {
            bail!("migrations ran as {current_user}, not tax_migrator");
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;
    let reset_result = sqlx::query("RESET ROLE").execute(&mut *connection).await;
    migration_result?;
    reset_result?;

    let versions: Vec<(i64, String, bool)> = sqlx::query_as(
        "SELECT version, description, success FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut *connection)
    .await?;
    println!("Applied migration versions in {database}:");
    for (version, description, success) in versions {
        println!("  {version}: {description} (success={success})");
    }

    let ownership: Vec<(String, String)> = sqlx::query_as(
        "SELECT procedure.proname::text, owner.rolname::text \
         FROM pg_proc AS procedure \
         JOIN pg_namespace AS namespace ON namespace.oid = procedure.pronamespace \
         JOIN pg_roles AS owner ON owner.oid = procedure.proowner \
         WHERE namespace.nspname = 'public' AND procedure.prosecdef \
         ORDER BY procedure.proname",
    )
    .fetch_all(&mut *connection)
    .await?;
    println!("SECURITY DEFINER ownership:");
    for (function, owner) in ownership {
        println!("  {function}: {owner}");
    }
    drop(connection);
    admin.close().await;
    Ok(())
}

fn required_url(name: &str) -> Result<Url> {
    let raw = env::var(name).with_context(|| format!("missing required {name}"))?;
    let url = Url::parse(&raw).context("invalid migration database URL")?;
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
        bail!("{name} must use a loopback host and explicit port 55432");
    }
    Ok(url)
}

fn database_name(url: &Url) -> Result<&str> {
    let database = url.path().trim_start_matches('/');
    if database.is_empty() || database.contains('/') {
        bail!("migration URL must identify exactly one database");
    }
    Ok(database)
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}
