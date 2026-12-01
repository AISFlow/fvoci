//! Running a statement on the connection of a [`Scope`]: the rows it finds or how
//! many it changed, and a plain `SELECT` that is stopped at a time.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use sqlx::AssertSqlSafe;
use sqlx::sqlite::SqliteConnection;

use super::{
    ConnRef, Dialect, Param, Row, Scope, Sql, is_plain_select, locks, postgres_id, postgres_time,
    sqlite_id, sqlite_time,
};
use crate::error::StoreError;

/// Binds every parameter of `$sql` to `$query` for one database. `$id` turns an
/// identifier into what that database's identifier columns hold, and `$time` a time
/// into what its time columns hold.
macro_rules! bind_params {
    ($query:expr, $params:expr, $id:expr, $time:expr) => {{
        let mut query = $query;
        for param in $params {
            query = match param {
                Param::Text(value) | Param::Jsonb(value) => query.bind(value),
                Param::Int(value) => query.bind(value),
                Param::Float(value) => query.bind(value),
                Param::Bool(value) => query.bind(value),
                Param::Id(value) => query.bind(value.map($id)),
                Param::OptJsonb(value) => query.bind(value),
                Param::OptInt(value) => query.bind(value),
                Param::OptText(value) => query.bind(value),
                Param::Bytes(value) => query.bind(value),
                Param::Time(value) => query.bind($time(value)),
                Param::OptTime(value) => query.bind(value.map($time)),
            };
        }
        query
    }};
}

impl Scope<'_> {
    /// Runs a query and returns all its rows.
    ///
    /// A value bound as an identifier that is not one matches no row.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::TimeOutOfRange`], without running the statement, if a
    /// value bound as a time is none that the database holds.
    pub(crate) async fn fetch_all(&mut self, sql: Sql) -> Result<Vec<Row>, StoreError> {
        if let Some(millis) = sql.invalid_time {
            return Err(StoreError::TimeOutOfRange(millis));
        }
        locks::check_clause(&sql);
        if !is_plain_select(&sql.text) {
            self.starts_writing(&sql);
        }
        // The text is built from literals in this crate; every value is a bound
        // parameter.
        let text = AssertSqlSafe(sql.text);
        match &mut self.conn {
            ConnRef::Sqlite(conn) => {
                let rows = bind_params!(sqlx::query(text), sql.params, sqlite_id, sqlite_time)
                    .fetch_all(&mut **conn)
                    .await?;
                Ok(rows.into_iter().map(Row::Sqlite).collect())
            }
            ConnRef::Postgres(conn) => {
                let rows = bind_params!(sqlx::query(text), sql.params, postgres_id, postgres_time)
                    .fetch_all(&mut **conn)
                    .await?;
                Ok(rows.into_iter().map(Row::Postgres).collect())
            }
        }
    }

    /// Runs a plain `SELECT` and returns all its rows, unless it runs past `by`: then
    /// the database is told to stop it, and `None` is returned. On PostgreSQL the
    /// statement runs under a `statement_timeout` of what is left of the time, in the
    /// scope's transaction; the transaction cannot be used after a timeout. On SQLite a
    /// progress handler stops it, and is taken off the connection again before it goes
    /// back to the pool (or left harmless, should the call be given up).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails otherwise.
    pub(crate) async fn fetch_all_by(
        &mut self,
        sql: Sql,
        by: Instant,
    ) -> Result<Option<Vec<Row>>, StoreError> {
        debug_assert!(is_plain_select(&sql.text), "{}", sql.text);
        let Some(left) = by
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        else {
            return Ok(None);
        };
        match self.dialect() {
            Dialect::Postgres => {
                // 0 would be no limit: a millisecond at least. Bound, so that the
                // statement is one, whatever time is left.
                let millis = left.as_millis().max(1);
                let mut setting = self.sql("SELECT set_config('statement_timeout', ");
                setting.bind(format!("{millis}ms")).push(", true)");
                self.fetch_all(setting).await?;
                match self.fetch_all(sql).await {
                    Err(StoreError::Database(error)) if is_query_canceled(&error) => Ok(None),
                    rows => rows.map(Some),
                }
            }
            Dialect::Sqlite => {
                let stop = SqliteStop::set(self.sqlite(), by).await?;
                let rows = self.fetch_all(sql).await;
                let stopped = stop.take_off(self.sqlite()).await?;
                match rows {
                    Err(StoreError::Database(_)) if stopped => Ok(None),
                    rows => rows.map(Some),
                }
            }
        }
    }

    /// The connection of a scope of SQLite.
    fn sqlite(&mut self) -> &mut SqliteConnection {
        let ConnRef::Sqlite(conn) = &mut self.conn else {
            unreachable!("a SQLite scope holds a SQLite connection");
        };
        conn
    }

    /// Runs a query and returns its first row, if any.
    pub(crate) async fn fetch_optional(&mut self, sql: Sql) -> Result<Option<Row>, StoreError> {
        Ok(self.fetch_all(sql).await?.into_iter().next())
    }

    /// Takes the turn `key` until the transaction ends, on PostgreSQL: an advisory lock
    /// of the whole database that transactions of the store take one after another
    /// (the built-in templates, the names of accounts, the links of several
    /// organizations). The wait is not held to the transaction's `lock_timeout`
    /// ([`crate::LOCK_TIMEOUT`]): those ahead are transactions of the store, each
    /// held to the limits itself, and a queue of them is the turn working, not a
    /// stuck lock. The prior limit is restored once the turn is taken. On SQLite, whose
    /// writers take turns anyway, nothing.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub(crate) async fn wait_for_turn(&mut self, key: i64) -> Result<(), StoreError> {
        if self.dialect() != Dialect::Postgres {
            return Ok(());
        }
        let sql = self.sql("SELECT current_setting('lock_timeout')");
        let previous: String = self
            .first(sql)
            .await?
            .unwrap_or_else(|| format!("{}ms", crate::LOCK_TIMEOUT.as_millis()));
        let sql = self.sql("SELECT set_config('lock_timeout', '0', true)");
        self.fetch_optional(sql).await?;
        let mut sql = self.sql("SELECT pg_advisory_xact_lock(");
        sql.bind(key).push(")");
        self.fetch_optional(sql).await?;
        let mut sql = self.sql("SELECT set_config('lock_timeout', ");
        sql.bind(previous).push(", true)");
        self.fetch_optional(sql).await?;
        Ok(())
    }

    /// Runs a statement that writes and returns the number of rows it affected.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidId`], without running the statement, if a value
    /// bound as an identifier is not one, and [`StoreError::TimeOutOfRange`] if one
    /// bound as a time is none that the database holds.
    pub(crate) async fn execute(&mut self, sql: Sql) -> Result<u64, StoreError> {
        if let Some(invalid) = sql.invalid_id {
            return Err(StoreError::InvalidId(invalid));
        }
        if let Some(millis) = sql.invalid_time {
            return Err(StoreError::TimeOutOfRange(millis));
        }
        locks::check_clause(&sql);
        self.starts_writing(&sql);
        let text = AssertSqlSafe(sql.text);
        match &mut self.conn {
            ConnRef::Sqlite(conn) => {
                Ok(
                    bind_params!(sqlx::query(text), sql.params, sqlite_id, sqlite_time)
                        .execute(&mut **conn)
                        .await?
                        .rows_affected(),
                )
            }
            ConnRef::Postgres(conn) => {
                Ok(
                    bind_params!(sqlx::query(text), sql.params, postgres_id, postgres_time)
                        .execute(&mut **conn)
                        .await?
                        .rows_affected(),
                )
            }
        }
    }
}

/// Whether PostgreSQL stopped the statement: its `statement_timeout` ran out
/// (`query_canceled`).
fn is_query_canceled(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == "57014")
}

/// How many virtual machine instructions of SQLite run between two looks at the clock.
const SQLITE_STEPS_A_LOOK: i32 = 1000;

/// The progress handler that stops a statement of SQLite at a time
/// ([`Scope::fetch_all_by`]). Dropped without [`SqliteStop::take_off`] (the call was
/// given up), it disarms the handler it left on the connection: that handler then lets
/// every statement run, until another takes its place.
struct SqliteStop {
    armed: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

impl SqliteStop {
    async fn set(conn: &mut SqliteConnection, by: Instant) -> Result<Self, StoreError> {
        let armed = Arc::new(AtomicBool::new(true));
        let stopped = Arc::new(AtomicBool::new(false));
        let handler = {
            let armed = Arc::clone(&armed);
            let stopped = Arc::clone(&stopped);
            move || {
                if !armed.load(Ordering::Relaxed) || Instant::now() < by {
                    return true;
                }
                stopped.store(true, Ordering::Relaxed);
                false
            }
        };
        conn.lock_handle()
            .await?
            .set_progress_handler(SQLITE_STEPS_A_LOOK, handler);
        Ok(Self { armed, stopped })
    }

    /// Takes the handler off the connection. Returns whether it stopped the statement.
    async fn take_off(self, conn: &mut SqliteConnection) -> Result<bool, StoreError> {
        conn.lock_handle().await?.remove_progress_handler();
        Ok(self.stopped.load(Ordering::Relaxed))
    }
}

impl Drop for SqliteStop {
    fn drop(&mut self) {
        self.armed.store(false, Ordering::Relaxed);
    }
}
