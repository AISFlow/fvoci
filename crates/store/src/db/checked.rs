//! Reads whose SQL the compiler checks against the schema.
//!
//! `sqlx::query_as!` describes the statement to a PostgreSQL that has the migrations
//! applied, when `cargo sqlx prepare --workspace` runs, and keeps what it learnt in
//! `.sqlx/` at the root of the workspace; every other build reads that
//! (`SQLX_OFFLINE`, `.cargo/config.toml`). A column whose type or nullability the
//! schema changed, a parameter of another type, a table or a column that is gone fail
//! the build, where a statement of [`super::Sql`] fails when it runs. A `timestamptz`
//! is [`PgTime`] (`crates/store/sqlx.toml`), as every statement of the store binds and
//! reads a time.
//!
//! Such a read runs as every statement of the store does: on the connection of a
//! [`Scope`], in the transaction its handle began, behind the wall that transaction was
//! told of (`fvoci.org`, `fvoci.system`). [`checked_select!`] makes it, and refuses at
//! compile time any text but a plain `SELECT`: what writes is written with
//! [`super::Sql`], whose text the caches of what is visible and of the credentials read
//! ([`Scope::starts_writing`]). Only a static statement is checked: one whose text the
//! store puts together as it runs (a list of identifiers, a page, a clause it adds or
//! leaves out) stays a [`super::Sql`].

use sqlx::postgres::{PgArguments, PgRow, Postgres};
use sqlx::query::Map;
use sqlx::types::Uuid;

use super::time::{PgTime, holds};
use super::{Scope, Time, locks};
use crate::error::StoreError;

/// A plain `SELECT` that `sqlx::query_as!` checked against the schema when the crate
/// was built, and its text. Made by [`checked_select!`] alone.
#[derive(Debug)]
pub(crate) struct CheckedSelect<Q> {
    text: &'static str,
    query: Q,
}

impl<Q> CheckedSelect<Q> {
    /// The read `query` of `text`, which [`checked_select!`] has held to be a plain
    /// `SELECT`. Not for any other caller.
    #[doc(hidden)]
    pub(crate) const fn new(text: &'static str, query: Q) -> Self {
        Self { text, query }
    }
}

/// Whether `text` begins as a plain `SELECT` does, as the store writes one: `SELECT`
/// and a space, first thing. Checked when the crate is built, by [`checked_select!`];
/// a statement that begins otherwise (`WITH … DELETE`) is one that may write.
pub(crate) const fn is_plain_select_text(text: &str) -> bool {
    matches!(
        text.as_bytes(),
        [b'S', b'E', b'L', b'E', b'C', b'T', b' ', ..]
    )
}

/// A plain `SELECT` whose text, parameters and columns are checked against the schema
/// when the crate is built: `sqlx::query_as!` of the row type `$row` (a struct whose
/// fields are named and typed as the columns), the text `$sql` (a literal) and the
/// arguments, in the order of their placeholders. A [`Scope`] runs it
/// ([`Scope::checked_first`]).
///
/// An identifier is bound as [`super::Id::uuid`] binds it, a time as [`Time::checked`]
/// does.
macro_rules! checked_select {
    ($row:ident, $sql:literal $(, $arg:expr)* $(,)?) => {{
        const _: () = assert!(
            $crate::db::is_plain_select_text($sql),
            "a checked read is a plain SELECT"
        );
        $crate::db::CheckedSelect::new($sql, ::sqlx::query_as!($row, $sql $(, $arg)*))
    }};
}
pub(crate) use checked_select;

impl Scope<'_> {
    /// The first row `read` finds, if any.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails or a row does not decode.
    pub(crate) async fn checked_first<F, O>(
        &mut self,
        read: CheckedSelect<Map<'_, Postgres, F, PgArguments>>,
    ) -> Result<Option<O>, StoreError>
    where
        F: FnMut(PgRow) -> Result<O, sqlx::Error> + Send,
        O: Send + Unpin,
    {
        locks::check_read(read.text);
        Ok(read.query.fetch_optional(&mut *self.conn).await?)
    }

    /// The organization the operation reaches, as a parameter of a checked read.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the store's handle names none.
    pub(crate) fn org_uuid(&self) -> Result<Uuid, StoreError> {
        self.tenant.org_uuid().ok_or(StoreError::NoOrganization)
    }
}

impl Time {
    /// The time as a parameter of a checked read.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::TimeOutOfRange`] for a time no database holds, as a
    /// [`super::Sql`] that binds it is refused, before anything runs.
    pub(crate) fn checked(self) -> Result<PgTime, StoreError> {
        if holds(self.0) {
            Ok(PgTime(self.0))
        } else {
            Err(StoreError::TimeOutOfRange(self.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::time::{EARLIEST_MILLIS, LATEST_MILLIS};
    use super::*;

    /// A checked read begins `SELECT` and a space, first thing, in capitals; whatever
    /// begins otherwise may write, or is written otherwise than the store writes one.
    #[test]
    fn only_a_plain_select_is_taken_for_a_checked_read() {
        for text in ["SELECT 1", "SELECT id FROM users WHERE id = $1", "SELECT "] {
            assert!(is_plain_select_text(text), "{text}");
        }
        for text in [
            "WITH gone AS (DELETE FROM users RETURNING id) SELECT id FROM gone",
            " SELECT 1",
            "select 1",
            "SELECTx",
            "SELECT\n1",
            "SELECT",
            "",
            "UPDATE users SET name = '' RETURNING id",
        ] {
            assert!(!is_plain_select_text(text), "{text}");
        }
    }

    /// A time binds as a checked read's parameter where a `timestamptz` holds it, and its
    /// two ends; any other is refused, naming it, before anything runs.
    #[test]
    fn a_time_no_database_holds_is_refused_as_a_parameter() {
        for millis in [0, EARLIEST_MILLIS, LATEST_MILLIS, i64::MAX, i64::MIN] {
            assert_eq!(
                Time(millis).checked().ok(),
                Some(PgTime(millis)),
                "{millis}"
            );
        }
        for millis in [EARLIEST_MILLIS - 1, LATEST_MILLIS + 1] {
            assert!(
                matches!(Time(millis).checked(), Err(StoreError::TimeOutOfRange(at)) if at == millis),
                "{millis}"
            );
        }
    }
}
