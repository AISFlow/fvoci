//! Fresh databases for tests, on PostgreSQL. Behind the `test-util` feature.
//!
//! Two URLs of one PostgreSQL server name who the tests are. `FVOCI_STORE_TEST_CONN_STRING`
//! is the role the tests run as, as a server does: no superuser, not exempt from
//! row-level security (`NOBYPASSRLS`), and owning no table of a test database, so
//! that the policies hold it whatever it reads and writes.
//! `FVOCI_STORE_TEST_SUPERUSER_CONN_STRING` is a superuser of the same server, as the
//! administrator who installs fvoci is: it makes the databases, owns their tables, and
//! is connected as by the few tests of what the server makes of a role the policies do
//! not hold. `cargo xtask test` sets both to the roles of its container.
//!
//! Every [`TestDatabase`] is a database of its own, made by the superuser as a copy of
//! a template (`CREATE DATABASE … TEMPLATE`): the schema of this build, migrated once
//! by the superuser, whose tables the role of the tests may read and write
//! (`ALTER DEFAULT PRIVILEGES`) and does not own. The template is named by a digest of
//! the migrations, so that the test runs of one build, in any process, share it, and a
//! build whose migrations differ makes its own.

mod databases;

use sqlx::types::Uuid;

pub use self::databases::{TableOwner, TestDatabase, connect_to_the_server, store_on_the_server};
use crate::Store;
use crate::error::StoreError;

/// The environment variable that holds the PostgreSQL URL of the role the tests run as.
pub const CONN_STRING_ENV: &str = "FVOCI_STORE_TEST_CONN_STRING";

/// The environment variable that holds the PostgreSQL URL of a superuser of the same
/// server, who makes the test databases and owns their tables.
pub const SUPERUSER_CONN_STRING_ENV: &str = "FVOCI_STORE_TEST_SUPERUSER_CONN_STRING";

/// A time, `millis` milliseconds since the Unix epoch, as a statement a test writes by
/// hand spells it: the `timestamptz` it is, counted exactly from the epoch; `i64::MAX`
/// and `i64::MIN` are its `infinity` and `-infinity`, as the store binds them.
#[must_use]
pub fn time_sql(millis: i64) -> String {
    match millis {
        i64::MAX => "TIMESTAMPTZ 'infinity'".to_owned(),
        i64::MIN => "TIMESTAMPTZ '-infinity'".to_owned(),
        _ => format!("(TIMESTAMPTZ 'epoch' + {millis} * INTERVAL '1 millisecond')"),
    }
}

/// A length of time of `millis` milliseconds, to add to a time or take from it in a
/// statement a test writes by hand: an `interval`.
#[must_use]
pub fn duration_sql(millis: i64) -> String {
    format!("({millis} * INTERVAL '1 millisecond')")
}

/// The time in `expression` as its milliseconds since the Unix epoch, a `BIGINT`, in a
/// statement a test writes by hand: its epoch counted down to the millisecond, as the
/// store reads a time.
#[must_use]
pub fn millis_sql(expression: &str) -> String {
    format!("CAST(FLOOR(EXTRACT(EPOCH FROM {expression}) * 1000) AS BIGINT)")
}

/// Removes the record of migration `version` from the database `database_connection`
/// connects to, as the owner of its tables: the database then reads as behind this
/// build while its tables are unchanged, for the tests of a migration asked for while a server serves it.
///
/// # Panics
///
/// Panics if the database cannot be reached or the record cannot be removed.
pub async fn forget_migration(database_connection: &str, version: i64) {
    let store = Store::open(database_connection)
        .await
        .unwrap_or_else(|error| panic!("connecting to the test database: {error}"));
    store
        .with_write_conn(async |scope| {
            let mut sql = scope.sql("DELETE FROM _sqlx_migrations WHERE version = ");
            sql.bind(version);
            scope.execute(sql).await
        })
        .await
        .unwrap_or_else(|error| panic!("removing the record of migration {version}: {error}"));
    store.close().await;
}

/// The tables that are no organization's; every other table of the schema is behind
/// the wall between organizations.
pub const GLOBAL_TABLES: &[&str] = crate::schema::GLOBAL_TABLES;

/// The tables that hold rows of organizations, and the organizations themselves, each
/// behind the wall.
pub const ORG_TABLES: &[&str] = crate::schema::ORG_TABLES;

/// The tables of an account's credentials: a cached read of them is current while no
/// write of them starts ([`crate::revisions`]).
pub const ACCOUNT_TABLES: [&str; 4] = crate::revisions::ACCOUNT_TABLES;

/// The table of an organization's boards, kept in step the same way.
pub const BOARD_TABLES: [&str; 1] = crate::revisions::BOARD_TABLES;

/// The tables of who may see what, whose writes move the revision of their
/// organization's access ([`crate::visibility`]).
pub const ACCESS_TABLES: [&str; 11] = crate::visibility::ACCESS_TABLES;

/// The tables a statement's text writes, as the store reads it to keep cached reads in
/// step: `None` for a text whose target it cannot place, which moves every revision.
#[must_use]
pub fn written_tables(text: &str) -> Option<Vec<String>> {
    match crate::sql_writes::written(text) {
        crate::sql_writes::Written::Tables(tables) => Some(tables),
        crate::sql_writes::Written::Unknown => None,
    }
}

/// Whether the cached reads of the credentials of two accounts are kept in step by one
/// count, so that a write of either moves both ([`crate::revisions`]).
///
/// # Panics
///
/// Panics if either is no identifier.
#[must_use]
pub fn share_a_count_of_accounts(one: &str, other: &str) -> bool {
    let bucket = |id: &str| crate::revisions::bucket_of(Uuid::parse_str(id).expect("an account"));
    bucket(one) == bucket(other)
}

/// Whether the cached reads of the boards of two organizations are kept in step by one
/// count.
///
/// # Panics
///
/// Panics if either is no identifier.
#[must_use]
pub fn share_a_count_of_boards(one: &str, other: &str) -> bool {
    share_a_count_of_accounts(one, other)
}

impl Store {
    /// A handle to the same database whose writes of blocks note nothing to tell
    /// anybody, and make nobody watch anything, not even their writer: for a fixture
    /// that sets the scene of a test, whose writes are nobody's words.
    #[must_use]
    pub fn telling_nobody(&self) -> Self {
        Self {
            noting: crate::db::Noting::Nobody,
            ..self.clone()
        }
    }

    /// What the idle connections of the store carry of an organization, read past the
    /// store's own transactions: for each connection the settings `fvoci.org` and
    /// `fvoci.system` as it has them, empty for none.
    ///
    /// # Panics
    ///
    /// Panics if a connection cannot be taken or read.
    pub async fn settings_left_on_the_connections(&self) -> Vec<(String, String)> {
        let pool = &self.inner.pool;
        // All of them at once, so that each is looked at.
        let mut connections = Vec::new();
        for _ in 0..pool.size() {
            let connection = pool
                .acquire()
                .await
                .unwrap_or_else(|error| panic!("taking a connection: {error}"));
            connections.push(connection);
        }
        let mut settings = Vec::new();
        for connection in &mut connections {
            let left: (String, String) = sqlx::query_as(
                "SELECT COALESCE(current_setting('fvoci.org', true), ''), \
                 COALESCE(current_setting('fvoci.system', true), '')",
            )
            .fetch_one(&mut **connection)
            .await
            .unwrap_or_else(|error| panic!("reading the settings of a connection: {error}"));
            settings.push(left);
        }
        settings
    }

    /// Whether the handle's organization is the instance's own, asked in a transaction
    /// as a change of a role asks it, and how many organizations that transaction
    /// reaches afterwards: for the test that the wall is closed again after it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub async fn instances_organization_and_reach(&self) -> Result<(bool, i64), StoreError> {
        self.transaction(async |scope| {
            let answer = crate::directory::is_the_instances_organization(scope).await?;
            let sql = scope.sql("SELECT count(*) FROM organizations");
            let reached = scope.fetch_optional(sql).await?;
            Ok((answer, reached.map_or(Ok(0), |row| row.int(0))?))
        })
        .await
    }

    /// What the reach of a transaction of this handle is after it asked, with its wall
    /// open already, whether its organization is the instance's own: for the test that
    /// a read past the wall leaves the reach as it found it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub async fn reach_after_asking_with_the_wall_open(&self) -> Result<String, StoreError> {
        self.transaction(async |scope| {
            let wall = crate::directory::open_wall(scope).await?;
            crate::directory::is_the_instances_organization(scope).await?;
            let sql = scope.sql("SELECT current_setting('fvoci.system', true)");
            let reach: String = scope.first(sql).await?.unwrap_or_default();
            crate::directory::close_wall(scope, wall).await?;
            Ok(reach)
        })
        .await
    }

    /// How many organizations the account made, asked in a transaction of this
    /// handle as the start of an organization asks it: for the test of what a handle
    /// that names no organization is answered.
    ///
    /// # Errors
    ///
    /// As `directory::organizations_made_by`.
    pub async fn organizations_made_by(&self, user_id: &str) -> Result<i64, StoreError> {
        self.transaction(async |scope| {
            crate::directory::organizations_made_by(scope, user_id).await
        })
        .await
    }

    /// How many rows of a table this handle reaches, with no condition: for the tests
    /// of the wall between organizations.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn count_rows(&self, table: &str) -> Result<i64, StoreError> {
        self.with_conn(async |scope| {
            let sql = scope.sql_unchecked(&format!("SELECT count(*) FROM {table}"));
            Ok(scope.first(sql).await?.unwrap_or(0))
        })
        .await
    }

    /// Runs one query as this handle does its own, and returns the first column of
    /// every row, which is text (`CAST(… AS TEXT)` for one that is not): for the tests
    /// of what is in a table, such as that no token is. Nothing checks the text.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn texts_unchecked(&self, query: &str) -> Result<Vec<String>, StoreError> {
        self.with_conn(async |scope| {
            let sql = scope.sql_unchecked(query);
            scope.all(sql).await
        })
        .await
    }

    /// What a transaction's `lock_timeout` is after `Scope::wait_for_turn`
    /// takes `key`, starting from the store's own limit or from `before` if given: for
    /// the test that taking a turn leaves the transaction's limit as it found it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails.
    pub async fn lock_timeout_after_waiting_for_a_turn(
        &self,
        key: i64,
        before: Option<&str>,
    ) -> Result<String, StoreError> {
        self.transaction(async |scope| {
            if let Some(limit) = before {
                let mut sql = scope.sql("SELECT set_config('lock_timeout', ");
                sql.bind(limit).push(", true)");
                scope.fetch_optional(sql).await?;
            }
            scope.wait_for_turn(key).await?;
            let sql = scope.sql("SELECT current_setting('lock_timeout')");
            Ok(scope.first(sql).await?.unwrap_or_default())
        })
        .await
    }

    /// Runs one statement as this handle does its own, and returns how many rows it
    /// changed: for the tests of what the database refuses whatever the server asks.
    /// Nothing checks the text.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the statement fails.
    pub async fn execute_unchecked(&self, statement: &str) -> Result<u64, StoreError> {
        self.with_write_conn(async |scope| {
            let sql = scope.sql_unchecked(statement);
            scope.execute(sql).await
        })
        .await
    }
}
