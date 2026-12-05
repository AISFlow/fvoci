//! `cargo xtask check`, in the step "layers": the migrations of the schema and the list
//! that applies them.
//!
//! The server applies the files that `STEPS` (`crates/store/src/schema/steps.rs`)
//! includes, and only those: a `.sql` file in `crates/store/schema/postgres/` that the
//! list does not name is never applied, and nothing else says so. The guard holds the
//! two together: every file of the directory is included once, every included file is
//! there, and the files are numbered `0001_`, `0002_`, … in the order of the list, as
//! its `version`s are.
//!
//! sqlx runs each file in one transaction, forward only. So a file holds no statement
//! that controls the transaction ([`TRANSACTION_CONTROL`]) or cannot run inside one
//! ([`OUTSIDE_A_TRANSACTION`]): `CREATE INDEX CONCURRENTLY` fails there, and a `COMMIT`
//! between batches would leave half a migration applied and recorded as none.
//! `REFRESH MATERIALIZED VIEW CONCURRENTLY` runs inside one and passes.

mod sql;

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};

pub(crate) const GUARD: Guard = Guard {
    name: "migrations and STEPS",
    switch: Switch::On,
    fix: "before launch fold the change into 0001_baseline.sql; after it, add the file to \
          STEPS in crates/store/src/schema/steps.rs, numbered after the last; a statement \
          that controls the transaction or cannot run in one (COMMIT, BEGIN, SAVEPOINT, \
          CONCURRENTLY) is dropped or becomes an operator's step outside the migrations",
};

/// The directory of the migrations and the file that lists them, from the root.
const DIRECTORY: &str = "crates/store/schema/postgres";
const LIST: &str = "crates/store/src/schema/steps.rs";

/// How the list includes a file, before its name.
const INCLUDED: &str = "/schema/postgres/";

/// The leading words of the statements that open, end or mark a transaction, which a
/// migration, run in one transaction of its own, may not hold. `COMMIT PREPARED` and
/// `ROLLBACK PREPARED` lead with `commit` and `rollback`; `WORK` and `TRANSACTION` may
/// follow any of them.
const TRANSACTION_CONTROL: [&[&str]; 9] = [
    &["begin"],
    &["start", "transaction"],
    &["commit"],
    &["end"],
    &["rollback"],
    &["abort"],
    &["savepoint"],
    &["release"],
    &["prepare", "transaction"],
];

/// The statements that cannot run inside a transaction block when they hold
/// `CONCURRENTLY`, by their leading words: building, dropping or rebuilding an index,
/// and `ALTER TABLE … DETACH PARTITION … CONCURRENTLY`.
const OUTSIDE_A_TRANSACTION: [&[&str]; 5] = [
    &["create", "index"],
    &["create", "unique", "index"],
    &["drop", "index"],
    &["reindex"],
    &["alter", "table"],
];

/// The word that takes the statements of [`OUTSIDE_A_TRANSACTION`] out of a transaction.
const CONCURRENTLY: &str = "concurrently";

/// The guard's places in the workspace.
///
/// # Errors
///
/// Fails if the directory or the list cannot be read.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let root = workspace.root();
    let list =
        std::fs::read_to_string(root.join(LIST)).with_context(|| format!("reading {LIST}"))?;
    let mut files = Vec::new();
    for entry in
        std::fs::read_dir(root.join(DIRECTORY)).with_context(|| format!("reading {DIRECTORY}"))?
    {
        let name = entry
            .with_context(|| format!("reading {DIRECTORY}"))?
            .file_name()
            .to_string_lossy()
            .into_owned();
        if Path::new(&name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("sql"))
        {
            files.push(name);
        }
    }
    let mut places = find(&files, &list);
    for file in &files {
        let path = format!("{DIRECTORY}/{file}");
        let text =
            std::fs::read_to_string(root.join(&path)).with_context(|| format!("reading {path}"))?;
        places.extend(transaction_places(&path, &text));
    }
    Ok((format!("{} migrations", files.len()), places))
}

/// The statements of a migration that control its transaction (their leading words are
/// one of [`TRANSACTION_CONTROL`]) or cannot run inside one (one of
/// [`OUTSIDE_A_TRANSACTION`] with `CONCURRENTLY`; `ALTER TABLE` only to detach), read after
/// comments, literals and dollar-quoted bodies are blanked, so a function's
/// `BEGIN … END` is no statement of the migration. Each is told at the line where it
/// starts.
pub(crate) fn transaction_places(path: &str, text: &str) -> Vec<Place> {
    let code = sql::code_of(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut places = Vec::new();
    for (line, statement) in sql::statements(&code) {
        let words = sql::words(statement);
        let leads = |leading: &[&str]| {
            words.len() >= leading.len()
                && words
                    .iter()
                    .zip(leading.iter())
                    .all(|(word, wanted)| word == wanted)
        };
        let has = |wanted: &str| words.iter().any(|word| word == wanted);
        let controls = TRANSACTION_CONTROL.iter().any(|leading| leads(leading));
        let outside = has(CONCURRENTLY)
            && OUTSIDE_A_TRANSACTION.iter().any(|leading| leads(leading))
            && (!leads(&["alter", "table"]) || has("detach"));
        if controls || outside {
            let shown = lines.get(line - 1).map_or("", |shown| shown.trim());
            places.push(Place::new(
                path,
                line,
                format!("`{shown}` cannot run in the one transaction of a migration"),
            ));
        }
    }
    places
}

/// The places where the files of the directory and the list disagree.
pub(crate) fn find(files: &[String], list: &str) -> Vec<Place> {
    let mut places = Vec::new();
    let included: Vec<(usize, &str)> = list
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let at = line.find(INCLUDED)?;
            let name = line[at + INCLUDED.len()..].split('"').next()?;
            Some((index + 1, name))
        })
        .collect();
    for file in files {
        if !included.iter().any(|(_, name)| name == file) {
            places.push(Place::new(
                &format!("{DIRECTORY}/{file}"),
                1,
                format!("{file} is not in STEPS, so it is never applied"),
            ));
        }
    }
    places.extend(version_places(list, included.len()));
    for (position, (line, name)) in included.iter().enumerate() {
        if !files.iter().any(|file| file == name) {
            places.push(Place::new(
                LIST,
                *line,
                format!("{name} is not in {DIRECTORY}"),
            ));
        }
        let number = format!("{:04}_", position + 1);
        if !name.starts_with(&number) {
            places.push(Place::new(
                LIST,
                *line,
                format!(
                    "{name} is migration {} of STEPS and is not numbered {number}",
                    position + 1
                ),
            ));
        }
    }
    places
}

/// The places where a step's `version` is not its place in the list, which numbers its
/// file: sqlx records a migration by its version, so two steps of one version are one.
fn version_places(list: &str, steps: usize) -> Vec<Place> {
    let versions: Vec<(usize, &str)> = list
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let value = line.trim().strip_prefix("version:")?;
            Some((index + 1, value.trim().trim_end_matches(',')))
        })
        .collect();
    let mut places: Vec<Place> = versions
        .iter()
        .enumerate()
        .filter(|(position, (_, version))| version.parse::<usize>() != Ok(position + 1))
        .map(|(position, (line, version))| {
            Place::new(
                LIST,
                *line,
                format!(
                    "migration {} of STEPS has the version {version}, not {}",
                    position + 1,
                    position + 1
                ),
            )
        })
        .collect();
    if versions.len() != steps {
        places.push(Place::new(
            LIST,
            1,
            format!("STEPS names {steps} files and {} versions", versions.len()),
        ));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a probe that passes finds.
    const NONE: [String; 0] = [];

    /// A list of steps, each the version and the file.
    fn list(steps: &[(usize, &str)]) -> String {
        steps
            .iter()
            .map(|(version, name)| {
                format!(
                    "    version: {version},\n    sql: include_str!(\"../../schema/postgres/{name}\"),"
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn found(files: &[&str], included: &[&str]) -> Vec<String> {
        let files: Vec<String> = files.iter().map(|file| (*file).to_owned()).collect();
        let steps: Vec<(usize, &str)> = included
            .iter()
            .enumerate()
            .map(|(position, name)| (position + 1, *name))
            .collect();
        find(&files, &list(&steps))
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_version_that_is_not_its_place_is_refused() {
        let files = ["0001_baseline.sql".to_owned(), "0002_extra.sql".to_owned()];
        let found: Vec<String> = find(
            &files,
            &list(&[(1, "0001_baseline.sql"), (1, "0002_extra.sql")]),
        )
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            found,
            ["crates/store/src/schema/steps.rs:3: migration 2 of STEPS has the version 1, not 2"]
        );
    }

    #[test]
    fn a_file_the_list_does_not_name_is_refused() {
        assert_eq!(
            found(
                &["0001_baseline.sql", "0002_extra.sql"],
                &["0001_baseline.sql"]
            ),
            [
                "crates/store/schema/postgres/0002_extra.sql:1: 0002_extra.sql is not in STEPS, so it is never applied"
            ]
        );
    }

    #[test]
    fn a_named_file_that_is_missing_or_misnumbered_is_refused() {
        assert_eq!(
            found(
                &["0001_baseline.sql"],
                &["0001_baseline.sql", "0002_gone.sql"]
            ),
            [
                "crates/store/src/schema/steps.rs:4: 0002_gone.sql is not in crates/store/schema/postgres"
            ]
        );
        assert_eq!(
            found(
                &["0001_baseline.sql", "0003_skip.sql"],
                &["0001_baseline.sql", "0003_skip.sql"]
            ),
            [
                "crates/store/src/schema/steps.rs:4: 0003_skip.sql is migration 2 of STEPS and is not numbered 0002_"
            ]
        );
    }

    /// The places of a migration, as text.
    fn statement_places(text: &str) -> Vec<String> {
        transaction_places("x.sql", text)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_statement_that_controls_the_transaction_is_refused() {
        for statement in [
            "BEGIN;",
            "begin work;",
            "BEGIN TRANSACTION ISOLATION LEVEL SERIALIZABLE;",
            "START TRANSACTION;",
            "COMMIT;",
            "COMMIT ;",
            "COMMIT WORK;",
            "commit transaction;",
            "COMMIT PREPARED 'x';",
            "END;",
            "end work;",
            "ROLLBACK;",
            "ROLLBACK TO SAVEPOINT a;",
            "ROLLBACK PREPARED 'x';",
            "ABORT;",
            "SAVEPOINT a;",
            "RELEASE SAVEPOINT a;",
            "RELEASE a;",
            "PREPARE TRANSACTION 'x';",
            "CREATE INDEX CONCURRENTLY a ON b (c);",
        ] {
            let found = statement_places(&format!("SELECT 1;\n{statement}\n"));
            assert_eq!(found.len(), 1, "{statement}: {found:?}");
            assert!(found[0].starts_with("x.sql:2: `"), "{statement}: {found:?}");
        }
        assert_eq!(
            statement_places("UPDATE t SET a = 1; COMMIT;\nCOMMIT\n  WORK\n;\n"),
            [
                "x.sql:1: `UPDATE t SET a = 1; COMMIT;` cannot run in the one transaction of a migration",
                "x.sql:2: `COMMIT` cannot run in the one transaction of a migration",
            ],
            "a statement after another on its line, and one over several lines"
        );
    }

    #[test]
    fn bodies_comments_and_literals_hold_no_statement() {
        let text = "CREATE FUNCTION f() RETURNS trigger LANGUAGE plpgsql AS $$\nBEGIN\n  \
                    SAVEPOINT_COUNT := 1;\n  RETURN NEW;\nEND;\n$$;\n\
                    DO $body$ BEGIN PERFORM 1; END $body$;\n\
                    /* Build this index non-concurrently: the server is stopped.\nCOMMIT;\n*/\n\
                    COMMENT ON TABLE t IS 'Updated concurrently; COMMIT; it''s said';\n\
                    CREATE INDEX \"concurrently\" ON t (c);\n\
                    -- ROLLBACK;\n\
                    CREATE TABLE u (begin_at timestamptz, ended boolean);\n\
                    SELECT CASE WHEN true THEN 1 END;\n";
        assert_eq!(statement_places(text), NONE);
    }

    #[test]
    fn a_sql_standard_body_is_one_statement() {
        let text = "CREATE FUNCTION f(x int) RETURNS int LANGUAGE sql\nBEGIN ATOMIC\n  \
                    SELECT CASE WHEN x > 0 THEN 1 END;\n  SELECT 2;\nEND;\n\
                    CREATE PROCEDURE p() BEGIN ATOMIC INSERT INTO t VALUES (1); END;\nCOMMIT;\n\
                    CREATE FUNCTION e() RETURNS void LANGUAGE sql BEGIN ATOMIC END;\nCOMMIT;\n";
        assert_eq!(
            statement_places(text),
            [
                "x.sql:7: `COMMIT;` cannot run in the one transaction of a migration",
                "x.sql:9: `COMMIT;` cannot run in the one transaction of a migration",
            ],
            "an empty body closes where it opens"
        );
    }

    #[test]
    fn a_dollar_inside_an_identifier_opens_no_quote() {
        assert_eq!(
            statement_places(
                "CREATE TABLE probe$a$b (id int);\nCREATE INDEX CONCURRENTLY a ON b (c);\n"
            ),
            [
                "x.sql:2: `CREATE INDEX CONCURRENTLY a ON b (c);` cannot run in the one transaction of a migration"
            ]
        );
    }

    #[test]
    fn concurrently_is_refused_only_where_it_leaves_the_transaction() {
        for statement in [
            "CREATE UNIQUE INDEX CONCURRENTLY a ON b (c);",
            "DROP INDEX CONCURRENTLY a;",
            "REINDEX INDEX CONCURRENTLY a;",
            "ALTER TABLE t DETACH PARTITION p CONCURRENTLY;",
        ] {
            assert_eq!(statement_places(statement).len(), 1, "{statement}");
        }
        assert_eq!(
            statement_places(
                "REFRESH MATERIALIZED VIEW CONCURRENTLY v;\nALTER TABLE t DETACH PARTITION p;\n"
            ),
            NONE
        );
    }
}
