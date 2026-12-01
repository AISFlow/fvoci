//! Reading a database's migration record and role privileges before running or skipping
//! migrations.

use super::{A_SCHEMA_TABLE, MIGRATIONS_TABLE, Step, migrator};
use crate::Store;
use crate::db::{Dialect, Scope};
use crate::error::StoreError;

/// Where a database's schema stands against this build's migrations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SchemaState {
    /// Every migration of this build is recorded as applied, with this build's text,
    /// and no other: the database is opened without a statement that changes it.
    Current,
    /// Some of this build's migrations are not recorded yet (none, if the database is
    /// empty); what is recorded is this build's.
    Behind,
    /// The record is not this build's: why, as the migrator would say it.
    Foreign(String),
}

/// A row of the record of the migrations.
#[derive(Debug, PartialEq, Eq)]
struct Recorded {
    version: i64,
    /// The SHA-384 of the migration's file.
    checksum: Vec<u8>,
    /// Whether it was applied: `false` for one that failed.
    applied: bool,
}

/// Reads where the database's schema stands, from the record of the migrations.
///
/// # Errors
///
/// Returns [`StoreError::Schema`] if the record is there but the role may not read it
/// (it was not granted the tables), and [`StoreError::Database`] if it cannot be read.
pub(crate) async fn state(store: &Store, steps: &[Step]) -> Result<SchemaState, StoreError> {
    let migrator = migrator(store.dialect(), steps);
    let known: Vec<(i64, &[u8])> = migrator
        .iter()
        .map(|migration| (migration.version, migration.checksum.as_ref()))
        .collect();
    store
        .with_conn(async |scope| {
            if !has_record(scope).await? {
                return Ok(SchemaState::Behind);
            }
            let recorded = record(scope).await?;
            for Recorded {
                version,
                checksum,
                applied,
            } in &recorded
            {
                let reason = match known.iter().find(|(known, _)| known == version) {
                    None => format!(
                        "the database holds schema migration {version}, which this server \
                         does not know: it was last opened by a newer server"
                    ),
                    Some((_, known)) if *known != checksum.as_slice() => format!(
                        "schema migration {version} of the database differs from this \
                         server's: the database was created by a different build"
                    ),
                    Some(_) if !applied => {
                        format!("schema migration {version} failed when it was applied")
                    }
                    Some(_) => continue,
                };
                return Ok(SchemaState::Foreign(reason));
            }
            Ok(if recorded.len() == known.len() {
                SchemaState::Current
            } else {
                SchemaState::Behind
            })
        })
        .await
}

/// The record of the migrations, oldest first.
async fn record(scope: &mut Scope<'_>) -> Result<Vec<Recorded>, StoreError> {
    let sql = scope.sql("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version");
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            Ok(Recorded {
                version: row.int(0)?,
                checksum: row.bytes(1)?,
                applied: row.bool(2)?,
            })
        })
        .collect()
}

/// Whether the record of the migrations is in the schema the role works in. On
/// PostgreSQL it is found whatever the role was granted, and a record the role may not
/// read is an error that says what to grant.
async fn has_record(scope: &mut Scope<'_>) -> Result<bool, StoreError> {
    if scope.dialect() == Dialect::Sqlite {
        return Ok(table_names(scope)
            .await?
            .iter()
            .any(|table| table == MIGRATIONS_TABLE));
    }
    let sql = scope.sql(
        "SELECT record IS NOT NULL, COALESCE(has_table_privilege(record, 'SELECT'), false), \
           current_user::text, COALESCE(current_schema()::text, '') \
         FROM (SELECT to_regclass(quote_ident(current_schema()) || '._sqlx_migrations') \
           AS record) AS found",
    );
    let Some(row) = scope.fetch_optional(sql).await? else {
        return Ok(false);
    };
    let (found, readable) = (row.bool(0)?, row.bool(1)?);
    if found && !readable {
        return Err(StoreError::Schema(format!(
            "the role {} may not read the tables of the schema {}: grant it SELECT, INSERT, \
             UPDATE and DELETE on them, and USAGE and SELECT on the sequences, also by default \
             for the tables the role that migrates makes later",
            row.text(2)?,
            row.text(3)?
        )));
    }
    Ok(found)
}

/// Whether the role the store connects as may change the schema: on PostgreSQL, the
/// role that owns the record of the migrations (and so the tables the migrations made),
/// a superuser, or, on an empty schema, a role that may make tables in it. A member of
/// the owner's role is not taken for it: what it made would be its own. SQLite has no
/// roles.
///
/// # Errors
///
/// Returns [`StoreError::Database`] if the catalog cannot be read.
pub(crate) async fn may_change(store: &Store) -> Result<bool, StoreError> {
    if store.dialect() == Dialect::Sqlite {
        return Ok(true);
    }
    store
        .with_conn(async |scope| {
            let sql = scope.sql(
                "SELECT COALESCE(( \
                   SELECT CASE WHEN record IS NULL \
                     THEN has_schema_privilege(current_schema(), 'CREATE') \
                     ELSE (SELECT rolsuper FROM pg_roles WHERE rolname = current_user) \
                       OR (SELECT relowner FROM pg_class WHERE oid = record) \
                         = (SELECT oid FROM pg_roles WHERE rolname = current_user) END \
                   FROM (SELECT to_regclass(quote_ident(current_schema()) \
                     || '._sqlx_migrations') AS record) AS found), false)",
            );
            Ok(scope.first(sql).await?.unwrap_or(false))
        })
        .await
}

/// The role and the schema the store works as and in, for what it says: on SQLite,
/// none.
pub(crate) async fn whereabouts(store: &Store) -> Result<(String, String), StoreError> {
    if store.dialect() == Dialect::Sqlite {
        return Ok((String::new(), String::new()));
    }
    store
        .with_conn(async |scope| {
            let sql =
                scope.sql("SELECT current_user::text, COALESCE(current_schema()::text, '(none)')");
            Ok(scope.first(sql).await?.unwrap_or_default())
        })
        .await
}

/// The tables of the schema the role may not read and write all of (of the record of
/// the migrations, read): a role that does not own them, on a schema that is up to
/// date, would otherwise start and fail its requests (the default privileges cover only
/// the tables made after them).
///
/// # Errors
///
/// Returns [`StoreError::Database`] if the catalog cannot be read.
pub(crate) async fn ungranted_tables(store: &Store) -> Result<Vec<String>, StoreError> {
    if store.dialect() == Dialect::Sqlite {
        return Ok(Vec::new());
    }
    store
        .with_conn(async |scope| {
            let sql = scope.sql(
                "SELECT c.relname::text FROM pg_class c \
                 WHERE c.relnamespace = (SELECT oid FROM pg_namespace \
                   WHERE nspname = current_schema()) \
                 AND c.relkind IN ('r', 'p') \
                 AND NOT (has_table_privilege(c.oid, 'SELECT') \
                   AND (c.relname = '_sqlx_migrations' \
                     OR (has_table_privilege(c.oid, 'INSERT') \
                       AND has_table_privilege(c.oid, 'UPDATE') \
                       AND has_table_privilege(c.oid, 'DELETE')))) \
                 ORDER BY c.relname",
            );
            scope.all(sql).await
        })
        .await
}

/// Refuses a database that has this server's tables but no record of the migrations
/// that made them, which the migrator would try to create again.
pub(crate) async fn refuse_unrecorded_schemas(scope: &mut Scope<'_>) -> Result<(), StoreError> {
    let tables = table_names(scope).await?;
    let has = |name: &str| tables.iter().any(|table| table == name);
    if has(A_SCHEMA_TABLE) && !has(MIGRATIONS_TABLE) {
        return Err(StoreError::Schema(format!(
            "the database has a {A_SCHEMA_TABLE} table but no record of schema migrations \
             ({MIGRATIONS_TABLE}); start with an empty database"
        )));
    }
    Ok(())
}

/// The names of the tables in the database (on PostgreSQL: in the current schema).
async fn table_names(scope: &mut Scope<'_>) -> Result<Vec<String>, StoreError> {
    let sql = match scope.dialect() {
        Dialect::Sqlite => scope.sql("SELECT name FROM sqlite_master WHERE type = 'table'"),
        Dialect::Postgres => scope.sql(
            "SELECT table_name::text FROM information_schema.tables \
             WHERE table_schema = current_schema()",
        ),
    };
    scope.all(sql).await
}
