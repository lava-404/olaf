//! Persistence layer: managed PostgreSQL lifecycle, migrations, repositories.

pub mod managed;
pub mod repo;

pub use managed::{AppPaths, ManagedPostgres, DB_NAME, PG_MAJOR};
pub use sqlx::PgPool;

use jobpilot_core::{Error, Result};

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Apply all pending migrations. Idempotent.
pub async fn migrate(pool: &PgPool) -> Result<()> {
    MIGRATOR.run(pool).await.map_err(|e| Error::Database(format!("migration failed: {e}")))
}

pub(crate) fn db_err(e: sqlx::Error) -> Error {
    match e {
        sqlx::Error::RowNotFound => Error::NotFound("row".into()),
        sqlx::Error::Database(d) if d.is_unique_violation() => Error::Conflict(d.message().to_string()),
        other => Error::Database(other.to_string()),
    }
}
