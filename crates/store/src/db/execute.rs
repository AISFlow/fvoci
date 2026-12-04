//! Running a statement on the connection of a [`Scope`]: the rows it finds or how
//! many it changed, and a plain `SELECT` that is stopped at a time.

use std::time::Instant;

use futures_util::TryStreamExt as _;
use sqlx::AssertSqlSafe;

use super::time::PgTime;
use super::{Param, Row, Scope, Sql, is_plain_select, locks};
use crate::error::StoreError;

/// Binds every parameter of `$params` to `$query`: an identifier as a `uuid`, a time as
/// a `timestamptz` ([`PgTime`]).
macro_rules! bind_params {
    ($query:expr, $params:expr) => {{
        let mut query = $query;
        for param in $params {
            query = match param {
                Param::Text(value) | Param::Jsonb(value) => query.bind(value),
                Param::Int(value) => query.bind(value),
                Param::Float(value) => query.bind(value),
                Param::Bool(value) => query.bind(value),
                Param::Id(value) => query.bind(value),
                Param::OptJsonb(value) => query.bind(value),
                Param::OptFloat(value) => query.bind(value),
                Param::OptInt(value) => query.bind(value),
                Param::OptText(value) => query.bind(value),
                Param::Bytes(value) => query.bind(value),
                Param::Time(value) => query.bind(PgTime(value)),
                Param::OptTime(value) => query.bind(value.map(PgTime)),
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
        let rows = bind_params!(sqlx::query(text), sql.params)
            .fetch_all(&mut *self.conn)
            .await?;
        Ok(rows.into_iter().map(Row).collect())
    }

    /// Runs a plain `SELECT` and streams each row to `on_row` without materializing the
    /// full result set in memory.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::TimeOutOfRange`] if a bound time is out of range,
    /// [`StoreError::Database`] if the query fails, or any error returned by `on_row`.
    pub(crate) async fn fetch_each(
        &mut self,
        sql: Sql,
        mut on_row: impl FnMut(Row) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        debug_assert!(is_plain_select(&sql.text), "{}", sql.text);
        if let Some(millis) = sql.invalid_time {
            return Err(StoreError::TimeOutOfRange(millis));
        }
        locks::check_clause(&sql);
        let text = AssertSqlSafe(sql.text);
        let mut stream = bind_params!(sqlx::query(text), sql.params).fetch(&mut *self.conn);
        while let Some(row) = stream.try_next().await? {
            on_row(Row(row))?;
        }
        Ok(())
    }

    /// Runs a plain `SELECT` and returns all its rows, unless it runs past `by`: then
    /// the database stops it, and `None` is returned. The statement runs under a
    /// `statement_timeout` of what is left of the time, local to the scope's
    /// transaction (`set_config(..., true)`); the transaction cannot be used after a
    /// timeout.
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
        // 0 would be no limit: a millisecond at least. Bound, so that the statement is
        // one, whatever time is left.
        let millis = left.as_millis().max(1);
        let mut setting = self.sql("SELECT set_config('statement_timeout', ");
        setting.bind(format!("{millis}ms")).push(", true)");
        self.fetch_all(setting).await?;
        match self.fetch_all(sql).await {
            Err(StoreError::Database(error)) if is_query_canceled(&error) => Ok(None),
            rows => rows.map(Some),
        }
    }

    /// Runs a query and returns its first row, if any.
    pub(crate) async fn fetch_optional(&mut self, sql: Sql) -> Result<Option<Row>, StoreError> {
        Ok(self.fetch_all(sql).await?.into_iter().next())
    }

    /// Takes the turn `key` until the transaction ends: an advisory lock
    /// of the whole database that transactions of the store take one after another
    /// (the built-in templates, the names of accounts, the links of several
    /// organizations). The wait is not held to the transaction's `lock_timeout`
    /// ([`crate::LOCK_TIMEOUT`]): those ahead are transactions of the store, each
    /// held to the limits itself, and a queue of them is the turn working, not a
    /// stuck lock. The prior limit is restored once the turn is taken.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub(crate) async fn wait_for_turn(&mut self, key: i64) -> Result<(), StoreError> {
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
        Ok(bind_params!(sqlx::query(text), sql.params)
            .execute(&mut *self.conn)
            .await?
            .rows_affected())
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
