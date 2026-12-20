use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// A transaction-local session lookup key used by the database RLS policies.
///
/// The session secret is deliberately not handled here. The API must validate it
/// separately before relying on this context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionContext {
    session_id: Uuid,
}

impl SessionContext {
    pub const fn new(session_id: Uuid) -> Self {
        Self { session_id }
    }

    /// Starts a transaction whose identity can only come from the sessions table.
    pub async fn begin(self, pool: &PgPool) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        sqlx::query("SELECT set_config('app.session_id', $1, true)")
            .bind(self.session_id.to_string())
            .execute(&mut *transaction)
            .await?;
        Ok(transaction)
    }
}
