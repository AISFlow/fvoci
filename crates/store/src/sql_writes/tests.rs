use super::*;

fn tables(text: &str) -> Vec<String> {
    match written(text) {
        Written::Tables(tables) => tables,
        Written::Unknown => panic!("the target of {text:?} is placed"),
    }
}

#[test]
fn every_spelling_of_a_write_names_its_table() {
    for (text, table) in [
        ("DELETE FROM sessions WHERE id = $1", "sessions"),
        (
            "UPDATE sessions SET last_used_at = $1 WHERE id = $2",
            "sessions",
        ),
        (
            "UPDATE public.\"sessions\" SET token_hash = $1 WHERE id = $2",
            "sessions",
        ),
        (
            "UPDATE \"public\".\"sessions\" SET token_hash = $1",
            "sessions",
        ),
        ("INSERT INTO api_tokens (id) VALUES ($1)", "api_tokens"),
        ("DELETE FROM ONLY public.users WHERE id = $1", "users"),
        (
            "WITH gone AS (DELETE FROM sessions RETURNING id) SELECT id FROM gone",
            "sessions",
        ),
        ("TRUNCATE TABLE sessions", "sessions"),
        ("TRUNCATE ONLY users *", "users"),
        ("UPDATE OR REPLACE sessions SET user_id = $1", "sessions"),
        ("UPDATE OR IGNORE users SET name = $1", "users"),
        ("UPDATE OR ROLLBACK containers SET title = $1", "containers"),
        (
            "UPDATE /* touch */ sessions SET last_used_at = $1",
            "sessions",
        ),
        ("DELETE FROM -- gone\n sessions WHERE id = $1", "sessions"),
        ("DELETE /* a /* nested */ note */ FROM sessions", "sessions"),
        ("COPY sessions FROM STDIN", "sessions"),
        ("COPY public.sessions (id, user_id) FROM STDIN", "sessions"),
        (
            "INSERT OR REPLACE INTO sessions (id) VALUES ($1)",
            "sessions",
        ),
        ("INSERT OR IGNORE INTO users (id) VALUES ($1)", "users"),
        ("REPLACE INTO sessions (id) VALUES ($1)", "sessions"),
        (
            "MERGE INTO users AS u USING src ON u.id = src.id WHEN MATCHED THEN UPDATE SET name = src.name WHEN NOT MATCHED THEN INSERT (id) VALUES (src.id)",
            "users",
        ),
        (
            "MERGE INTO ONLY sessions AS s USING src ON s.id = src.id WHEN MATCHED THEN DELETE",
            "sessions",
        ),
        (
            "INSERT INTO users (id) VALUES ($1) ON CONFLICT (id) DO UPDATE SET name = excluded.name",
            "users",
        ),
        ("ALTER TABLE sessions RENAME TO sessions_away", "sessions"),
        ("DROP TABLE IF EXISTS sessions", "sessions"),
        (
            "CREATE TEMPORARY TABLE IF NOT EXISTS scratch (id TEXT)",
            "scratch",
        ),
        ("update Sessions set x = 1", "sessions"),
    ] {
        assert_eq!(tables(text), [table], "{text}");
    }
}

/// What is only locked is in `tests/store/revision_sources.rs`: the store's sources
/// write no locking clause outside its database layer, not even in a test.
#[test]
fn what_is_only_read_is_no_write() {
    for text in [
        "SELECT pg_advisory_xact_lock($1)",
        "SAVEPOINT before_it",
        "RELEASE SAVEPOINT before_it",
        "SELECT replace(title, 'a', 'b') FROM containers",
        "COPY (SELECT * FROM sessions) TO STDOUT",
        "COPY sessions TO STDOUT",
        "CREATE INDEX IF NOT EXISTS by_user ON sessions (user_id)",
        "SELECT 'DELETE FROM sessions' AS text",
        "SELECT $$UPDATE users SET x = 1$$",
        "SELECT \"update\" FROM t",
        "PRAGMA foreign_keys = ON",
        "-- DELETE FROM sessions\nSELECT 1",
    ] {
        assert_eq!(written(text), Written::Tables(Vec::new()), "{text}");
    }
}

#[test]
fn a_write_whose_target_cannot_be_placed_is_unknown() {
    for text in [
        "DELETE sessions",
        "UPDATE SET x = 1",
        "INSERT VALUES (1)",
        "DO $$ BEGIN DELETE FROM sessions; END $$",
        "CALL forget_everyone()",
        "SELECT 'open",
        "UPDATE \"sessions SET x = 1",
        "DELETE FROM sessions /* never closed",
        "SELECT 1; EXECUTE prepared",
        "ALTER ROLE fvoci SET search_path = x",
        "CREATE TRIGGER t AFTER INSERT ON users EXECUTE FUNCTION f()",
        "COPY sessions",
        "SELECT $tag$ never closed",
        "MERGE INTO ONLY",
    ] {
        assert_eq!(written(text), Written::Unknown, "{text}");
    }
}

#[test]
fn reads_in_a_write_are_not_its_targets() {
    assert_eq!(
        tables(
            "INSERT INTO notification_outbox (org_id) SELECT u.id FROM users AS u \
             JOIN sessions AS s ON s.user_id = u.id"
        ),
        ["notification_outbox"]
    );
    assert_eq!(
        tables(
            "UPDATE body_docs SET agent_token_name = NULL WHERE agent_token_id IN \
             (SELECT id FROM api_tokens WHERE user_id = $1)"
        ),
        ["body_docs"]
    );
    assert_eq!(
        tables("DELETE FROM a WHERE id = $1; UPDATE b SET x = 1; DELETE FROM a"),
        ["a", "b"]
    );
    assert!(Written::Unknown.touches(&["anything"]));
    assert!(!Written::Tables(vec!["a".to_owned()]).touches(&["b"]));
}

#[test]
fn the_names_of_a_text_leave_its_literals_and_comments() {
    assert_eq!(
        names(
            "SELECT b.\"Title\" FROM public.containers AS b -- users\n WHERE x = 'teams' /* x */"
        )
        .expect("readable"),
        [
            "select",
            "b",
            "title",
            "from",
            "public",
            "containers",
            "as",
            "b",
            "where",
            "x"
        ]
    );
    assert_eq!(names("SELECT 'open"), None);
}

#[test]
fn only_sets_holds_a_statement_to_the_columns_it_names() {
    let touch = ["last_used_at"];
    assert!(only_sets(
        "UPDATE sessions SET last_used_at = $1 WHERE id = $2 AND last_used_at < $3",
        "sessions",
        &touch
    ));
    assert!(only_sets(
        "UPDATE api_tokens SET last_used_at = $1, last_used_address = $2 WHERE id = $3",
        "api_tokens",
        &["last_used_at", "last_used_address"]
    ));
    assert!(only_sets(
        "UPDATE containers SET next_card_number = next_card_number + 1 WHERE id = $1 \
         RETURNING next_card_number - 1",
        "containers",
        &["next_card_number"]
    ));
    for text in [
        "UPDATE sessions SET last_used_at = $1, token_hash = $2 WHERE id = $3",
        "UPDATE sessions SET token_hash = $1",
        "UPDATE users SET last_used_at = $1",
        "UPDATE sessions SET last_used_at = $1 WHERE id = $2; DELETE FROM sessions",
        "UPDATE sessions SET (last_used_at, token_hash) = ($1, $2)",
        "UPDATE sessions SET last_used_at = coalesce($1, last_used_at), user_id = $2",
        "DELETE FROM sessions WHERE last_used_at < $1",
        "UPDATE sessions SET",
        "UPDATE sessions SET last_used_at = 'open",
    ] {
        assert!(!only_sets(text, "sessions", &touch), "{text}");
    }
}
