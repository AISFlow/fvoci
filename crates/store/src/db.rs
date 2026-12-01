//! The execution layer: one SQL text and one set of parameters for both databases.
//!
//! Queries are written once with `$n` placeholders, which SQLite and PostgreSQL both
//! accept. [`Sql`] builds the text and collects the parameters, [`Scope`] runs it on one
//! connection, and [`Row`] reads the result. The few places where the two databases
//! differ go through [`Dialect`].

use std::sync::atomic::AtomicBool;

use sqlx::postgres::PgConnection;
use sqlx::sqlite::SqliteConnection;
use sqlx::types::Uuid;

use crate::Tenant;
use crate::clock::Clock;
use crate::error::StoreError;

mod execute;
mod locks;
mod params;
mod scope;
mod sql_text;
mod statement;
mod time;

pub(crate) use locks::{
    DeletedContainersHeld, InstanceHeld, LockRank, OrganizationHeld, RowLock, Unranked,
};
pub(crate) use params::{Bound, Id, OptId, OptTime, Param, Time, to_json_text};
pub(crate) use sql_text::IntoSql;

/// The SQL dialect of the connected database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// SQLite: the database of a server of one organization.
    Sqlite,
    /// PostgreSQL.
    Postgres,
}

/// Compile-time-checked SQL text fragment built exclusively from `'static` SQL pieces
/// and validated table aliases. Prevents accidental `format!` runtime interpolation into
/// SQL statements (`H-6`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SqlFragment(String);

/// A SQL statement under construction: text with `$n` placeholders and their values.
#[derive(Debug, Clone)]
pub(crate) struct Sql {
    dialect: Dialect,
    text: String,
    params: Vec<Param>,
    /// The first bound value that had to be an identifier and was not.
    invalid_id: Option<String>,
    /// The first bound time that no database holds ([`Time`]).
    invalid_time: Option<i64>,
    /// Set by [`Self::changing_no_access`].
    changes_no_access: bool,
    /// Whether it may hold a locking clause: one [`Self::push_lock`] ended it with, or
    /// raw text of a test ([`locks::check_clause`]).
    may_lock: bool,
}

/// A borrowed connection to either database.
#[derive(Debug)]
pub(crate) enum ConnRef<'c> {
    Sqlite(&'c mut SqliteConnection),
    Postgres(&'c mut PgConnection),
}

/// One connection, or one transaction. Every query of an operation runs through the same
/// scope.
#[derive(Debug)]
pub(crate) struct Scope<'c> {
    conn: ConnRef<'c>,
    /// Whose rows the operation reaches. On PostgreSQL the transaction was told so when
    /// it began.
    tenant: Tenant,
    /// Whether `fvoci.system` is currently `'on'` in this PostgreSQL transaction.
    wall_open: bool,
    /// Monotonic clock shared with the owning [`crate::Store`].
    clock: Option<&'c Clock>,
    /// Whether a statement ran that may have changed something: anything but a plain
    /// `SELECT`. Set when the statement starts.
    wrote: bool,
    /// Told the same, as the statement starts, if the call is watched: so that a call
    /// given up while such a statement is under way is told as one that wrote
    /// ([`crate::observe::Watch`]).
    writes: Option<&'c AtomicBool>,
    visibility: Option<&'c crate::visibility::Writing<'c>>,
    /// How many versions are kept of a comment and of a card's body.
    versions_kept: VersionsKept,
    /// Whether the store notes changes for the search server
    /// ([`crate::Store::keep_search_outbox`]); `None` for a scope that notes none.
    search_outbox: Option<&'c AtomicBool>,
    /// Whether the writes of blocks of this scope note whom to tell
    /// ([`crate::Store::telling_nobody`], [`crate::Store::quietly`]).
    noting: Noting,
    /// The agent whose writes these are ([`crate::Store::by_agent`]).
    agent: Option<std::sync::Arc<crate::body_versions::AgentOfHandle>>,
    /// The cards this scope gave places anew to make room for a card it added last
    /// ([`crate::card_room`]).
    renumbered: std::collections::BTreeSet<String>,
    /// The locks taken in this scope, for debug lock-order assertions.
    #[cfg(debug_assertions)]
    locks: Vec<locks::TakenLock>,
}

/// Whom the writes of blocks of a handle, and of its scopes, note to be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Noting {
    /// Whom a write newly names: those its body mentions, those a card is given to.
    #[default]
    Named,
    /// Nobody, as its writer asked: what is written was said before (a copy, a change
    /// taken back or made again). Its writer watches what it writes new all the same.
    Quietly,
    /// Nobody, and nobody comes to watch what is written: for the fixtures of tests
    /// (`Store::telling_nobody`).
    #[cfg(feature = "test-util")]
    Nobody,
}

/// How many versions and how many body bytes the store keeps, as set when a scope begins.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VersionsKept {
    /// Earlier versions of a comment ([`crate::Store::set_comment_versions_kept`]).
    pub(crate) of_comments: u32,
    /// Versions of a card's body ([`crate::Store::set_body_versions_kept`]).
    pub(crate) of_bodies: u32,
    /// Maximum total serialized bytes of kept versions of a card's body
    /// ([`crate::Store::set_body_versions_max_bytes`]).
    pub(crate) body_max_bytes: u64,
}

/// SQLite keeps identifiers as their canonical text.
fn sqlite_id(uuid: Uuid) -> String {
    uuid.hyphenated().to_string()
}

/// PostgreSQL has a type for them.
fn postgres_id(uuid: Uuid) -> Uuid {
    uuid
}

/// SQLite keeps a time as its milliseconds since the Unix epoch.
fn sqlite_time(millis: i64) -> i64 {
    millis
}

/// PostgreSQL keeps it as a `timestamptz`.
fn postgres_time(millis: i64) -> time::PgTime {
    time::PgTime(millis)
}

impl<'c> Scope<'c> {
    pub(crate) fn new(conn: ConnRef<'c>, tenant: Tenant, versions_kept: VersionsKept) -> Self {
        Self {
            conn,
            tenant,
            wall_open: matches!(tenant, Tenant::System),
            clock: None,
            wrote: false,
            writes: None,
            visibility: None,
            versions_kept,
            search_outbox: None,
            noting: Noting::Named,
            agent: None,
            renumbered: std::collections::BTreeSet::new(),
            #[cfg(debug_assertions)]
            locks: Vec::new(),
        }
    }

    pub(crate) fn is_wall_open(&self) -> bool {
        self.wall_open
    }

    pub(crate) fn open_wall(&mut self) {
        self.wall_open = true;
    }

    pub(crate) fn close_wall(&mut self) {
        self.wall_open = false;
    }

    /// The organization whose rows the operation reaches, as a query parameter: for
    /// the statements that name the organization themselves.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NoOrganization`] if the store's handle names none.
    pub(crate) fn org(&self) -> Result<Param, StoreError> {
        if let Tenant::Org(org_id) = self.tenant {
            Ok(Param::Id(Some(org_id)))
        } else {
            Err(StoreError::NoOrganization)
        }
    }

    /// The identifier of the organization the operation reaches, if it names one.
    pub(crate) fn org_id(&self) -> Option<String> {
        self.tenant.org_id()
    }

    /// Whether the store's handle names an organization.
    pub(crate) fn has_org(&self) -> bool {
        matches!(self.tenant, Tenant::Org(_))
    }

    /// Runs `operation` as the organization `org_id`, which this transaction makes, in
    /// place of the one the scope reaches: the scope names it, and on PostgreSQL the
    /// transaction's wall is moved to it and back, so that the rows `operation` stores
    /// are the new organization's, and nothing of any other is in its reach meanwhile
    /// unless the scope has the system's reach, which stays what it was: it is neither
    /// asked for nor given up here. Only inside a transaction, whose setting the wall
    /// is. Nothing here knows that the organization is new: the one caller makes its
    /// identifier (`accounts::make_own_space`), and a test of the sources holds it to
    /// be the only one.
    ///
    /// For an organization nobody read anything of yet: its writes move the revision
    /// of the scope's own organization, not the new one's, which has no cached read to
    /// throw away ([`crate::visibility`]).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidId`] if `org_id` is no identifier, the error of
    /// `operation`, and [`StoreError::Database`] if the wall cannot be moved. The wall
    /// is moved back whatever `operation` answered; where that fails after it failed,
    /// its error is the one returned, and the transaction is one PostgreSQL takes
    /// nothing more in.
    pub(crate) async fn in_new_organization<T>(
        &mut self,
        org_id: &str,
        operation: impl AsyncFnOnce(&mut Scope<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let within = Tenant::org(org_id)?;
        let outer = self.tenant;
        self.move_wall_to(within).await?;
        self.tenant = within;
        let result = operation(self).await;
        self.tenant = outer;
        let back = self.move_wall_to(outer).await;
        match (result, back) {
            (Ok(value), Ok(())) => Ok(value),
            (Err(error), _) | (Ok(_), Err(error)) => Err(error),
        }
    }

    /// Tells the policies of a PostgreSQL transaction which organization's rows it
    /// reaches from here on: `tenant`'s, or no single one's. SQLite has no wall.
    async fn move_wall_to(&mut self, tenant: Tenant) -> Result<(), StoreError> {
        if self.dialect() != Dialect::Postgres {
            return Ok(());
        }
        let mut sql = self.sql(["SELECT set_config('", crate::ORG_SETTING, "', "]);
        sql.bind(tenant.org_id().unwrap_or_default())
            .push(", true)");
        self.fetch_optional(sql).await?;
        Ok(())
    }
}

/// Whether a statement is a `SELECT` and nothing else, as this crate writes them: one
/// that changes nothing. A statement that begins otherwise (`WITH ... DELETE`, an
/// `UPDATE ... RETURNING`) counts as one that may write, whatever it does.
fn is_plain_select(text: &str) -> bool {
    text.trim_start().starts_with("SELECT ")
}

fn is_sql_ident(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

mod json;
mod reads;
mod row;
pub(crate) use row::{FromRow, Row};

#[cfg(test)]
mod tests;
