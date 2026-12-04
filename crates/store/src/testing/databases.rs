//! The databases of the tests: one a test, copied from a template of this build's
//! schema, or empty for the tests of a migration ([`TestDatabase`]).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fvoci_model::new_id;
use sqlx::Connection as _;
use sqlx::postgres::PgConnection;
use sqlx::types::Uuid;

use super::{CONN_STRING_ENV, SUPERUSER_CONN_STRING_ENV};
use crate::Store;

/// A connection, as the role of the tests, to the database that [`CONN_STRING_ENV`]
/// names: for the tests of what a statement with no table answers.
///
/// # Panics
///
/// Panics if the variable is not set or the server cannot be reached.
pub async fn connect_to_the_server() -> PgConnection {
    connect(&url_of(CONN_STRING_ENV)).await
}

/// A store on the database that [`CONN_STRING_ENV`] names, as the role of the tests,
/// with its schema left as it is (none): for the tests of what needs a store and no
/// table of fvoci's.
///
/// # Panics
///
/// Panics if the variable is not set or the server cannot be reached.
pub async fn store_on_the_server() -> Store {
    Store::open(&url_of(CONN_STRING_ENV))
        .await
        .unwrap_or_else(|error| panic!("opening a store on the test server: {error}"))
}

/// A database that belongs to one test.
#[derive(Debug)]
pub struct TestDatabase {
    /// Its name on the server.
    name: String,
    /// The URL that connects to it as the role the test runs as.
    database_connection: String,
    /// The URL that connects to it as the role that owns its tables.
    owner_database_connection: String,
    /// A role made for this database alone, removed with it.
    made_role: Option<String>,
}

/// Who owns the tables of a database made by [`TestDatabase::create_owned_apart`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableOwner {
    /// The superuser of [`SUPERUSER_CONN_STRING_ENV`], as the administrator of a
    /// database container is.
    Superuser,
    /// A role made for the one test database that is no superuser and has no
    /// `BYPASSRLS`, as the master user of a managed database is: the policies, which
    /// are forced, hold it.
    Role,
}

impl TestDatabase {
    /// Creates a database with the schema of this build, as its administrator migrated
    /// it: a copy of the template, whose tables the superuser owns and the role of
    /// [`CONN_STRING_ENV`] may read and write. [`TestDatabase::database_connection`]
    /// connects as that role.
    ///
    /// # Panics
    ///
    /// Panics if either variable is not set, if the role of the tests is a superuser or
    /// has `BYPASSRLS`, or if the database cannot be made. This is test support; a
    /// broken setup should fail the test loudly.
    pub async fn create() -> Self {
        let tests_url = tests_url().await;
        let template = template().await;
        let name = database_name();
        server_statement(format!("CREATE DATABASE {name} TEMPLATE {template}")).await;
        Self {
            database_connection: url_with_database(&tests_url, &name),
            owner_database_connection: url_with_database(&url_of(SUPERUSER_CONN_STRING_ENV), &name),
            name,
            made_role: None,
        }
    }

    /// Creates an empty database, without a table, connected to as the superuser, whom
    /// no policy holds and who may make the tables: for the tests of what the server
    /// makes of such a role, and for nothing else.
    ///
    /// # Panics
    ///
    /// Panics as [`TestDatabase::create`] does.
    pub async fn create_as_superuser() -> Self {
        let mut database = Self::create_owned_apart(TableOwner::Superuser).await;
        database
            .database_connection
            .clone_from(&database.owner_database_connection);
        database
    }

    /// Creates an empty database, without a table, connected to as a role of its own
    /// that is no superuser and has `BYPASSRLS`, the other kind of role that no policy
    /// holds: for the tests of what the server makes of such a role. The role is made by
    /// the superuser and removed with the database.
    ///
    /// # Panics
    ///
    /// Panics as [`TestDatabase::create`] does.
    pub async fn create_as_role_with_bypassrls() -> Self {
        let mut database = Self::create_owned_apart(TableOwner::Superuser).await;
        // The role passes every policy of the server: its password is its own, made
        // here and kept nowhere but in the test's `database_connection`.
        let role = format!("r_{}", database.name);
        let password = new_id();
        server_statement(format!(
            "CREATE ROLE {role} LOGIN PASSWORD '{password}' NOSUPERUSER BYPASSRLS"
        ))
        .await;
        database.made_role = Some(role.clone());
        database.database_connection =
            url_as_role(&database.owner_database_connection, &role, &password);
        let (superuser, bypasses): (bool, bool) = sqlx::query_as(
            "SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user",
        )
        .fetch_one(&mut connect(&database.database_connection).await)
        .await
        .unwrap_or_else(|error| panic!("reading the role that was made: {error}"));
        assert!(
            !superuser && bypasses,
            "the role that was made is no superuser and has BYPASSRLS"
        );
        database
    }

    /// Creates an empty database, without a table, whose tables `owner` is to make,
    /// and in which the role of [`CONN_STRING_ENV`] may only use them (`SELECT`,
    /// `INSERT`, `UPDATE`, `DELETE`, and the sequences), as a server is installed apart
    /// from the administrator who migrates. [`TestDatabase::database_connection`]
    /// connects as the tests' role and [`TestDatabase::owner_database_connection`] as
    /// the owner.
    ///
    /// # Panics
    ///
    /// Panics as [`TestDatabase::create`] does.
    pub async fn create_owned_apart(owner: TableOwner) -> Self {
        let tests_url = tests_url().await;
        let superuser_url = url_of(SUPERUSER_CONN_STRING_ENV);
        let name = database_name();
        let (owner_role, owner_url, made_role) = match owner {
            TableOwner::Superuser => (role_of(&superuser_url).await, superuser_url.clone(), None),
            TableOwner::Role => {
                let role = format!("o_{name}");
                let password = new_id();
                server_statement(format!(
                    "CREATE ROLE {role} LOGIN PASSWORD '{password}' NOSUPERUSER \
                     NOBYPASSRLS NOCREATEDB NOCREATEROLE"
                ))
                .await;
                let url = url_as_role(&superuser_url, &role, &password);
                (role.clone(), url, Some(role))
            }
        };
        let tests_role = role_of(&tests_url).await;
        assert_ne!(owner_role, tests_role, "the tables' owner is another role");
        let (owner_role, tests_role) = (quoted(&owner_role), quoted(&tests_role));
        // The owner of the database owns its schema `public` (`pg_database_owner`), and
        // makes the tables there.
        server_statement(format!("CREATE DATABASE {name} OWNER {owner_role}")).await;
        let superuser_in_it = url_with_database(&superuser_url, &name);
        let mut connection = connect(&superuser_in_it).await;
        run(
            &mut connection,
            default_privileges(&owner_role, &tests_role),
        )
        .await;
        drop(connection.close().await);
        Self {
            database_connection: url_with_database(&tests_url, &name),
            owner_database_connection: url_with_database(&owner_url, &name),
            name,
            made_role,
        }
    }

    /// The URL that connects to this database as the role that owns its tables.
    pub fn owner_database_connection(&self) -> &str {
        &self.owner_database_connection
    }

    /// The URL that connects to this database as the role the test runs as.
    pub fn database_connection(&self) -> &str {
        &self.database_connection
    }

    /// Removes the database, and the role made for it. A store still connected to it
    /// is cut off.
    ///
    /// # Panics
    ///
    /// Panics if the database or the role cannot be removed.
    pub async fn remove(self) {
        server_statement(format!("DROP DATABASE {} WITH (FORCE)", self.name)).await;
        if let Some(role) = self.made_role {
            server_statement(format!("DROP ROLE {role}")).await;
        }
    }
}

/// The template that [`TestDatabase::create`] copies, made once by the first test of
/// this process that asks for it.
static TEMPLATE: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();

/// The name of the template of the test databases: made by this process, or by
/// another before it, of the same migrations.
async fn template() -> &'static str {
    TEMPLATE.get_or_init(make_template).await
}

/// Makes the template, unless it is there: a database migrated by the superuser, whose
/// tables the role of the tests may use, and to which nobody connects any more, so
/// that it is copied.
async fn make_template() -> String {
    let superuser_url = url_of(SUPERUSER_CONN_STRING_ENV);
    let superuser = quoted(&role_of(&superuser_url).await);
    let tests_role = role_of(&url_of(CONN_STRING_ENV)).await;
    let digest = crate::schema::digest();
    // Its first eight bytes, of the 32 it has.
    let schema = digest
        .first_chunk::<8>()
        .copied()
        .map_or(0, u64::from_be_bytes);
    // The grants are the tests' role's: another role makes a template of its own.
    let name = format!(
        "fvoci_template_{schema:016x}_{:08x}",
        fnv1a(tests_role.as_bytes())
    );
    let mut server = connect(&superuser_url).await;
    // The test processes of a run share the server: the first makes the template, and
    // the others wait for it here, then find it made.
    run(
        &mut server,
        "SELECT pg_advisory_lock(hashtext('fvoci test template'))".to_owned(),
    )
    .await;
    let made: Option<bool> =
        sqlx::query_scalar("SELECT datistemplate FROM pg_database WHERE datname = $1")
            .bind(&name)
            .fetch_optional(&mut server)
            .await
            .unwrap_or_else(|error| panic!("looking for the template: {error}"));
    if made != Some(true) {
        if made.is_some() {
            // Left half made by a run that was stopped.
            run(&mut server, format!("DROP DATABASE {name} WITH (FORCE)")).await;
        }
        run(&mut server, format!("CREATE DATABASE {name}")).await;
        let in_template = url_with_database(&superuser_url, &name);
        let mut connection = connect(&in_template).await;
        run(
            &mut connection,
            default_privileges(&superuser, &quoted(&tests_role)),
        )
        .await;
        drop(connection.close().await);
        Store::connect(&in_template)
            .await
            .unwrap_or_else(|error| panic!("migrating the template: {error}"))
            .close()
            .await;
        run(
            &mut server,
            format!("ALTER DATABASE {name} WITH IS_TEMPLATE true ALLOW_CONNECTIONS false"),
        )
        .await;
    }
    remove_left_behind(&mut server).await;
    run(
        &mut server,
        "SELECT pg_advisory_unlock(hashtext('fvoci test template'))".to_owned(),
    )
    .await;
    drop(server.close().await);
    name
}

/// How old a test database is before a later run takes it for one left behind: by a
/// test that panicked, or ended without removing it.
const LEFT_BEHIND_AFTER: Duration = Duration::from_hours(1);

/// Removes the test databases left behind: older than [`LEFT_BEHIND_AFTER`] by the time
/// of the identifier their name ends with ([`database_name`]), and with no session
/// connected. One still in use, which `DROP DATABASE` refuses, is left alone.
async fn remove_left_behind(server: &mut PgConnection) {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT datname::text FROM pg_database \
         WHERE datname LIKE 'fvoci\\_test\\_%' AND NOT datistemplate",
    )
    .fetch_all(&mut *server)
    .await
    .unwrap_or_else(|error| panic!("listing the test databases: {error}"));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    for name in names {
        let Some(id) = name
            .strip_prefix("fvoci_test_")
            .and_then(|id| Uuid::parse_str(&id.replace('_', "-")).ok())
        else {
            continue;
        };
        // Only a name this file makes, written again from its identifier: nothing but
        // hex digits and underscores reaches the statement.
        if name != format!("fvoci_test_{}", id.hyphenated()).replace('-', "_") {
            continue;
        }
        let made = id.get_timestamp().map(|at| {
            let (seconds, nanos) = at.to_unix();
            Duration::new(seconds, nanos)
        });
        if made.is_some_and(|made| now.saturating_sub(made) > LEFT_BEHIND_AFTER) {
            // Refused while a session is connected: that one is in use after all.
            drop(
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE {name}")))
                    .execute(&mut *server)
                    .await,
            );
        }
    }
}

/// The statements by which the tables and sequences that `owner` makes in the schema
/// `public` are the tests' role's to read and write, not to change or own.
fn default_privileges(owner: &str, tests_role: &str) -> String {
    format!(
        "ALTER DEFAULT PRIVILEGES FOR ROLE {owner} IN SCHEMA public \
           GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO {tests_role}; \
         ALTER DEFAULT PRIVILEGES FOR ROLE {owner} IN SCHEMA public \
           GRANT USAGE, SELECT ON SEQUENCES TO {tests_role}"
    )
}

/// The 32-bit FNV-1a hash of `bytes`: a short, stable mark of a role's name.
fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// A new name of a test database: an identifier, whose hyphens no unquoted name takes.
fn database_name() -> String {
    format!("fvoci_test_{}", new_id().replace('-', "_"))
}

/// The URL of the variable `variable`.
///
/// # Panics
///
/// Panics if it is not set.
fn url_of(variable: &str) -> String {
    std::env::var(variable)
        .unwrap_or_else(|_| panic!("{variable} must hold the PostgreSQL URL of the tests"))
}

/// The URL of the tests' role, which is checked to be one the policies hold.
///
/// # Panics
///
/// Panics if it is a superuser's or a role's with `BYPASSRLS`.
async fn tests_url() -> String {
    let url = url_of(CONN_STRING_ENV);
    let past_the_wall: bool = sqlx::query_scalar(
        "SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&mut connect(&url).await)
    .await
    .unwrap_or_else(|error| panic!("reading the role of the test connection: {error}"));
    assert!(
        !past_the_wall,
        "{CONN_STRING_ENV} names a superuser or a role with BYPASSRLS. The tests need a \
         role that is neither; `cargo xtask test` makes one in its container"
    );
    url
}

/// The URL with the database `name` in place of the one it names.
///
/// # Panics
///
/// Panics if it is no URL.
fn url_with_database(url: &str, name: &str) -> String {
    let (scheme, rest) = url
        .split_once("://")
        .unwrap_or_else(|| panic!("a test PostgreSQL URL is no URL"));
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(authority_end);
    let query = after.find('?').map_or("", |at| &after[at..]);
    format!("{scheme}://{authority}/{name}{query}")
}

/// The URL with a role that a test database made for itself and the role's password,
/// in place of those it names.
///
/// # Panics
///
/// Panics if the URL names no role: one of a superuser does.
fn url_as_role(url: &str, role: &str, password: &str) -> String {
    let (scheme, rest) = url
        .split_once("://")
        .unwrap_or_else(|| panic!("{SUPERUSER_CONN_STRING_ENV} is no URL"));
    // The role and its password end at the last `@` before the path or the query.
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let at = rest[..authority_end]
        .rfind('@')
        .unwrap_or_else(|| panic!("{SUPERUSER_CONN_STRING_ENV} names no role"));
    format!("{scheme}://{role}:{password}@{}", &rest[at + 1..])
}

/// The role a URL connects as.
async fn role_of(url: &str) -> String {
    sqlx::query_scalar::<_, String>("SELECT current_user::text")
        .fetch_one(&mut connect(url).await)
        .await
        .unwrap_or_else(|error| panic!("reading the role of a test URL: {error}"))
}

/// A role's name as an identifier of a statement.
fn quoted(role: &str) -> String {
    format!("\"{}\"", role.replace('"', "\"\""))
}

async fn connect(url: &str) -> PgConnection {
    PgConnection::connect(url)
        .await
        .unwrap_or_else(|error| panic!("connecting to the test PostgreSQL server: {error}"))
}

/// Runs one statement as the superuser, on the database its URL names.
async fn server_statement(statement: String) {
    let mut connection = connect(&url_of(SUPERUSER_CONN_STRING_ENV)).await;
    run(&mut connection, statement).await;
    drop(connection.close().await);
}

/// Runs one statement.
async fn run(connection: &mut PgConnection, statement: String) {
    // The statement is built from generated identifiers, not from input.
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
        .execute(connection)
        .await
        .unwrap_or_else(|error| panic!("preparing the test database: {error}"));
}
