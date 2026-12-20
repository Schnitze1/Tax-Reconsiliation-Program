use sqlx::{PgPool, migrate::MigrateError};

/// Applies the crate's versioned PostgreSQL migrations to an existing database.
/// pgvector is installed by the administrator bootstrap before this role-limited
/// migration runner is called; application roles never receive extension rights.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}
