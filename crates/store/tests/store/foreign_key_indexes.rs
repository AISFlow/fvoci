//! Every foreign key has an index on its own side. When a row is deleted, or the key it
//! is referred to by changes, the database looks for the rows that refer to it: without
//! an index that serves the lookup it reads the whole table, and holds the deletion's
//! lock meanwhile. The keys and indexes are read from the catalog of a database the
//! store migrated, on either database.

use std::collections::{BTreeMap, BTreeSet};

use fvoci_store::DbType;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions as _, Connection as _};

use crate::common;

/// A foreign key as the catalog has it.
#[derive(Debug)]
struct ForeignKey {
    table: String,
    /// The key's columns, in the key's order.
    columns: Vec<String>,
    parent: String,
    /// The columns of the parent the key's columns refer to, in the same order.
    parent_columns: Vec<String>,
}

/// An index as the catalog has it; one on an expression is left out.
#[derive(Debug, Clone)]
struct Index {
    name: String,
    table: String,
    /// Its key columns, in order.
    columns: Vec<String>,
    unique: bool,
    /// The condition of a partial index, as the catalog writes it; empty for a whole one.
    condition: String,
}

impl Index {
    /// Whether the index holds every row that refers to a parent by `columns`: a whole
    /// index, or a partial one that keeps the rows where one of them is not null (a row
    /// where one is null refers to nothing).
    fn holds_every_row_referring_by(&self, columns: &[String]) -> bool {
        self.condition.is_empty()
            || not_null_of(&self.condition).is_some_and(|kept| columns.iter().any(|c| c == kept))
    }
}

/// The column of a condition that says only that it is not null, as in `modified_by IS
/// NOT NULL`, with the parentheses PostgreSQL writes around it.
fn not_null_of(condition: &str) -> Option<&str> {
    condition
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .strip_suffix(" IS NOT NULL")
        .filter(|column| {
            !column.is_empty()
                && column
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// The index that serves the lookup of `key`'s rows by one row of its parent, if one
/// does: its first columns are the key's columns in any order, or some of them that refer
/// to columns that alone name one row of the parent (a whole unique index of the
/// parent's is on them).
fn index_for<'a>(key: &ForeignKey, indexes: &'a [Index]) -> Option<&'a Index> {
    let names_one_row_of_the_parent = |columns: &BTreeSet<&str>| {
        indexes.iter().any(|index| {
            index.table == key.parent
                && index.unique
                && index.condition.is_empty()
                && index.columns.iter().all(|c| columns.contains(c.as_str()))
        })
    };
    indexes
        .iter()
        .filter(|index| index.table == key.table)
        .filter(|index| index.holds_every_row_referring_by(&key.columns))
        .find(|index| {
            let mut leading = BTreeSet::new();
            for column in &index.columns {
                let Some(position) = key.columns.iter().position(|c| c == column) else {
                    return false;
                };
                leading.insert(key.parent_columns[position].as_str());
                if leading.len() == key.columns.len() || names_one_row_of_the_parent(&leading) {
                    return true;
                }
            }
            false
        })
}

/// The keys and indexes of the test's schema on PostgreSQL.
async fn postgres_catalog(database_connection: &str) -> (Vec<ForeignKey>, Vec<Index>) {
    let mut conn = common::connect_past_the_store(database_connection).await;
    let keys: Vec<(String, Vec<String>, String, Vec<String>)> = sqlx::query_as(
        "SELECT c.conrelid::regclass::text, \
           ARRAY(SELECT a.attname::text FROM unnest(c.conkey) WITH ORDINALITY AS k (n, at) \
             JOIN pg_attribute AS a ON a.attrelid = c.conrelid AND a.attnum = k.n ORDER BY k.at), \
           c.confrelid::regclass::text, \
           ARRAY(SELECT a.attname::text FROM unnest(c.confkey) WITH ORDINALITY AS k (n, at) \
             JOIN pg_attribute AS a ON a.attrelid = c.confrelid AND a.attnum = k.n ORDER BY k.at) \
         FROM pg_constraint AS c \
         WHERE c.contype = 'f' AND c.connamespace = current_schema()::regnamespace \
         ORDER BY 1, 2",
    )
    .fetch_all(&mut conn)
    .await
    .expect("the keys are in the catalog");
    let indexes: Vec<(String, String, Vec<String>, bool, String)> = sqlx::query_as(
        "SELECT i.indexrelid::regclass::text, i.indrelid::regclass::text, \
           ARRAY(SELECT a.attname::text \
             FROM unnest(i.indkey[0:i.indnkeyatts - 1]) WITH ORDINALITY AS k (n, at) \
             JOIN pg_attribute AS a ON a.attrelid = i.indrelid AND a.attnum = k.n ORDER BY k.at), \
           i.indisunique, COALESCE(pg_get_expr(i.indpred, i.indrelid), '') \
         FROM pg_index AS i JOIN pg_class AS t ON t.oid = i.indrelid \
         WHERE t.relnamespace = current_schema()::regnamespace \
           AND i.indisvalid AND i.indexprs IS NULL",
    )
    .fetch_all(&mut conn)
    .await
    .expect("the indexes are in the catalog");
    conn.close().await.expect("the connection closes");
    let keys = keys
        .into_iter()
        .map(|(table, columns, parent, parent_columns)| ForeignKey {
            table,
            columns,
            parent,
            parent_columns,
        })
        .collect();
    let indexes = indexes
        .into_iter()
        .map(|(name, table, columns, unique, condition)| Index {
            name,
            table,
            columns,
            unique,
            condition,
        })
        .collect();
    (keys, indexes)
}

/// The keys and indexes of the test's database file on SQLite.
async fn sqlite_catalog(path: &str) -> (Vec<ForeignKey>, Vec<Index>) {
    let mut conn = SqliteConnectOptions::new()
        .filename(path)
        .connect()
        .await
        .expect("the test database file opens");
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' \
         AND name NOT LIKE 'sqlite%' AND name <> '_sqlx_migrations' ORDER BY name",
    )
    .fetch_all(&mut conn)
    .await
    .expect("the tables are in the catalog");
    let mut keys = Vec::new();
    let mut indexes = Vec::new();
    for table in tables {
        let references: Vec<(i64, String, String, String)> = sqlx::query_as(
            "SELECT id, \"table\", \"from\", \"to\" FROM pragma_foreign_key_list(?) \
             ORDER BY id, seq",
        )
        .bind(&table)
        .fetch_all(&mut conn)
        .await
        .expect("the keys of a table are in the catalog (each names the columns it refers to)");
        let mut of_the_table: BTreeMap<i64, ForeignKey> = BTreeMap::new();
        for (id, parent, column, parent_column) in references {
            let key = of_the_table.entry(id).or_insert_with(|| ForeignKey {
                table: table.clone(),
                columns: Vec::new(),
                parent,
                parent_columns: Vec::new(),
            });
            key.columns.push(column);
            key.parent_columns.push(parent_column);
        }
        keys.extend(of_the_table.into_values());
        let listed: Vec<(String, bool, bool, Option<String>)> = sqlx::query_as(
            "SELECT l.name, l.\"unique\", l.partial, m.sql FROM pragma_index_list(?) AS l \
             LEFT JOIN sqlite_master AS m ON m.type = 'index' AND m.name = l.name",
        )
        .bind(&table)
        .fetch_all(&mut conn)
        .await
        .expect("the indexes of a table are in the catalog");
        for (name, unique, partial, sql) in listed {
            let columns: Vec<Option<String>> =
                sqlx::query_scalar("SELECT name FROM pragma_index_info(?) ORDER BY seqno")
                    .bind(&name)
                    .fetch_all(&mut conn)
                    .await
                    .expect("the columns of an index are in the catalog");
            let Some(columns) = columns.into_iter().collect::<Option<Vec<_>>>() else {
                continue;
            };
            let condition = match (partial, sql.as_deref().and_then(|s| s.split_once("WHERE"))) {
                (true, Some((_, condition))) => condition.trim().to_owned(),
                (true, None) => panic!("the partial index {name} has a condition"),
                (false, _) => String::new(),
            };
            indexes.push(Index {
                name,
                table: table.clone(),
                columns,
                unique,
                condition,
            });
        }
    }
    conn.close().await.expect("the connection closes");
    (keys, indexes)
}

#[tokio::test]
async fn every_foreign_key_has_an_index_on_its_side() {
    let test = common::setup().await;
    let connection = test.database_connection();
    let (keys, indexes) = match common::db_type() {
        DbType::Sqlite => sqlite_catalog(&connection).await,
        DbType::Postgres => postgres_catalog(&connection).await,
    };
    test.teardown().await;
    assert!(
        keys.len() > 70 && indexes.len() > 150,
        "the catalog is read whole: {} keys, {} indexes",
        keys.len(),
        indexes.len()
    );

    let unserved: Vec<String> = keys
        .iter()
        .filter(|key| index_for(key, &indexes).is_none())
        .map(|key| {
            format!(
                "{} ({}) refers to {} ({})",
                key.table,
                key.columns.join(", "),
                key.parent,
                key.parent_columns.join(", ")
            )
        })
        .collect();
    assert!(
        unserved.is_empty(),
        "foreign keys without an index that begins with their columns: {unserved:#?}"
    );
}

/// What serves a key and what does not: the columns of an index after its first do not
/// serve, a partial index serves only when it keeps every row that refers to anything,
/// and a column that alone names the parent's row serves without the organization.
#[test]
fn an_index_serves_a_key_by_its_first_columns() {
    let index = |name: &str, table: &str, columns: &[&str], unique: bool, condition: &str| Index {
        name: name.to_owned(),
        table: table.to_owned(),
        columns: columns.iter().map(|&c| c.to_owned()).collect(),
        unique,
        condition: condition.to_owned(),
    };
    let key = |columns: &[&str], parent_columns: &[&str]| ForeignKey {
        table: "files".to_owned(),
        columns: columns.iter().map(|&c| c.to_owned()).collect(),
        parent: "containers".to_owned(),
        parent_columns: parent_columns.iter().map(|&c| c.to_owned()).collect(),
    };
    let parent = index("containers_pkey", "containers", &["id"], true, "");
    let served = |key: &ForeignKey, candidate: Index| {
        index_for(key, &[parent.clone(), candidate]).map(|found| found.name.clone())
    };
    let by_board = key(&["org_id", "container_id"], &["org_id", "id"]);

    let second = index(
        "files_path_idx",
        "files",
        &["path", "container_id"],
        false,
        "",
    );
    assert_eq!(
        served(&by_board, second),
        None,
        "a column after the first serves nothing"
    );
    let flipped = index(
        "files_board_idx",
        "files",
        &["container_id", "org_id"],
        false,
        "",
    );
    assert_eq!(
        served(&by_board, flipped).as_deref(),
        Some("files_board_idx"),
        "in any order"
    );
    let alone = index(
        "files_board_idx",
        "files",
        &["container_id", "path"],
        false,
        "",
    );
    assert_eq!(
        served(&by_board, alone).as_deref(),
        Some("files_board_idx"),
        "the board's identifier alone names one board"
    );
    let org = index("files_org_idx", "files", &["org_id", "path"], false, "");
    assert_eq!(
        served(&by_board, org),
        None,
        "the organization alone names no board"
    );

    let by_editor = key(&["modified_by"], &["id"]);
    let kept = index(
        "files_m_idx",
        "files",
        &["modified_by"],
        false,
        "(modified_by IS NOT NULL)",
    );
    assert!(
        served(&by_editor, kept).is_some(),
        "the rows that refer to anything"
    );
    let some = index(
        "files_m_idx",
        "files",
        &["modified_by"],
        false,
        "(deleted_at IS NULL)",
    );
    assert_eq!(
        served(&by_editor, some),
        None,
        "a part of the rows that refer to something"
    );
}
