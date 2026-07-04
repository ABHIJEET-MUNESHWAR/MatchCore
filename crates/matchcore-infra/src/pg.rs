//! A durable, range-partitioned Postgres write-ahead log. Enabled with the
//! `postgres` feature.
//!
//! The `wal_journal` table is `PARTITION BY RANGE (index)` so old segments can
//! be detached and archived without touching the hot tail (see
//! `migrations/0001_init.sql`). Each command is stored as `JSONB`, giving a
//! self-describing, replayable log.

use async_trait::async_trait;
use sqlx::postgres::PgPool;

use matchcore_core::{JournalEntry, PortError, WriteAheadLog};

/// A Postgres-backed command journal.
#[derive(Debug, Clone)]
pub struct PgWriteAheadLog {
    pool: PgPool,
}

impl PgWriteAheadLog {
    /// Wrap an existing connection pool.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        PgWriteAheadLog { pool }
    }
}

fn to_port_error(err: sqlx::Error) -> PortError {
    match err {
        sqlx::Error::PoolTimedOut => PortError::Timeout,
        sqlx::Error::PoolClosed | sqlx::Error::Io(_) => PortError::Unavailable(err.to_string()),
        other => PortError::Internal(other.to_string()),
    }
}

#[async_trait]
impl WriteAheadLog for PgWriteAheadLog {
    async fn append(&self, entry: &JournalEntry) -> Result<(), PortError> {
        let payload =
            serde_json::to_value(&entry.command).map_err(|e| PortError::Internal(e.to_string()))?;
        sqlx::query(
            "INSERT INTO wal_journal (index, command) VALUES ($1, $2) \
             ON CONFLICT (index) DO NOTHING",
        )
        .bind(entry.index as i64)
        .bind(payload)
        .execute(&self.pool)
        .await
        .map_err(to_port_error)?;
        Ok(())
    }

    async fn replay(&self) -> Result<Vec<JournalEntry>, PortError> {
        let rows: Vec<(i64, serde_json::Value)> =
            sqlx::query_as("SELECT index, command FROM wal_journal ORDER BY index ASC")
                .fetch_all(&self.pool)
                .await
                .map_err(to_port_error)?;
        rows.into_iter()
            .map(|(index, command)| {
                let command = serde_json::from_value(command)
                    .map_err(|e| PortError::Internal(e.to_string()))?;
                Ok(JournalEntry {
                    index: index as u64,
                    command,
                })
            })
            .collect()
    }

    async fn last_index(&self) -> Result<Option<u64>, PortError> {
        let row: Option<(i64,)> = sqlx::query_as("SELECT MAX(index) FROM wal_journal")
            .fetch_optional(&self.pool)
            .await
            .map_err(to_port_error)?;
        Ok(row.map(|(i,)| i as u64))
    }
}
