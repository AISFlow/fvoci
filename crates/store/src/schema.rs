//! Bringing a database to this server's schema, and refusing one it cannot use.
//!
//! The schema is a list of migrations, compiled into the binary and applied in order by
//! sqlx's migrator, which records them in `_sqlx_migrations`. It checks the checksum of
//! every applied migration, so an edited history is noticed; it refuses a database that
//! holds a migration this binary does not know; and it takes an advisory lock, so two
//! servers starting on one empty database do not both create it. Migrations only go
//! forward. Row-level security keeps the rows of the organizations apart: every table of
//! an organization gets its policy (`org_wall`).
//!
//! The first migration is the baseline, the whole schema of a new database. A database
//! whose record holds another first migration, as one made before the baseline was
//! written again does, is refused for what it is ([`SchemaState::Foreign`]): it is
//! made again, empty.

mod inspect;
mod steps;

use sqlx::SqlSafeStr as _;
use sqlx::migrate::{MigrateError, Migration, MigrationType, Migrator};

pub(crate) use self::inspect::{
    SchemaState, may_change, refuse_unrecorded_schemas, state, ungranted_tables, whereabouts,
};
#[cfg(feature = "test-util")]
pub(crate) use self::steps::digest;
pub(crate) use self::steps::{STEPS, Step};
use crate::Store;
use crate::error::StoreError;

/// What [`Store::migrate`] would do to a database's schema, as [`Store::check_schema`]
/// finds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaCheck {
    /// Nothing: the schema is this server's.
    Current,
    /// Apply the migrations of this server that the database does not have yet: all of
    /// them, on an empty database.
    Behind,
}

/// The tables that are no organization's: the accounts and what is true of the
/// installation. Every other table of the schema is one of [`ORG_TABLES`].
#[cfg(any(test, feature = "test-util"))]
pub(crate) const GLOBAL_TABLES: &[&str] = &[
    "_sqlx_migrations",
    "admin_privilege_log",
    "api_tokens",
    "calendar_feed_tokens",
    "email_changes",
    "email_reverts",
    "instance",
    "mail_events",
    "mail_soft_bounces",
    "mail_suppressions",
    "operator_audit_log",
    "password_resets",
    "privacy_destruction_log",
    "search_index_state",
    "sessions",
    "signups",
    "user_client_state",
    "user_consent_log",
    "user_identities",
    "user_privacy_notice_log",
    "user_settings",
    "users",
];

/// The tables that hold rows of organizations, and the organizations themselves. Each
/// is behind the wall: row-level security enabled and forced, with the policy
/// `org_wall`. A test of the store reads the catalog to see that every table of
/// the schema is in this list or in [`GLOBAL_TABLES`], and that it is so.
#[cfg(any(test, feature = "test-util"))]
pub(crate) const ORG_TABLES: &[&str] = &[
    "api_token_workspaces",
    "audit_log",
    "blocks",
    "board_form_consents",
    "board_forms",
    "body_docs",
    "body_links",
    "body_updates",
    "body_version_editors",
    "body_versions",
    "card_assignees",
    "card_events",
    "categories",
    "category_containers",
    "comment_versions",
    "container_members",
    "container_teams",
    "containers",
    "course_exams",
    "course_meetings",
    "course_schedules",
    "deleted_blocks",
    "deleted_containers",
    "diary_days",
    "due_reminder_sent",
    "exam_scores",
    "favorites",
    "file_refs",
    "file_versions",
    "files",
    "invitations",
    "loose_objects",
    "meeting_attendance",
    "notification_outbox",
    "notifications",
    "oidc_former_providers",
    "oidc_held_sign_ins",
    "oidc_login_flows",
    "oidc_pending_providers",
    "oidc_providers",
    "org_ai_settings",
    "org_geo_settings",
    "organization_members",
    "organizations",
    "public_links",
    "reactions",
    "search_outbox",
    "subscriptions",
    "team_members",
    "teams",
    "time_entries",
    "trip_bookings",
    "trip_contacts",
    "trip_expense_splits",
    "trip_expenses",
    "trip_packing_items",
    "trip_settings",
    "trip_stops",
    "trip_tasks",
    "trip_travelers",
    "trip_wishlist",
    "unit_notes",
    "unit_progress",
    "unit_reviews",
    "upload_parts",
    "uploads",
    "workspace_members",
    "workspaces",
];

/// The table in which sqlx's migrator records what it applied.
const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

/// A table of this server's schema, by which a database that has tables but no
/// migration record is told from an empty one.
const A_SCHEMA_TABLE: &str = "blocks";

/// Applies the migrations the database does not have yet, under the migrator's
/// advisory lock: of two openings at once, the second waits for the first.
///
/// # Errors
///
/// Returns [`StoreError::Schema`] with the reason if the database holds this server's
/// tables without their migration record, was migrated by a newer server, or has a
/// history that differs from this binary's; and
/// [`StoreError::Database`] if a statement fails.
pub(crate) async fn migrate(store: &Store, steps: &[Step]) -> Result<(), StoreError> {
    store.with_conn(inspect::refuse_unrecorded_schemas).await?;

    migrator(steps)
        .run(&store.inner.pool)
        .await
        .map_err(migrate_error)
}

/// What a failure of the migrator is to the store.
fn migrate_error(error: MigrateError) -> StoreError {
    match error {
        MigrateError::Execute(error) | MigrateError::ExecuteMigration(error, _) => {
            StoreError::Database(error)
        }
        MigrateError::VersionMissing(version) => StoreError::Schema(format!(
            "the database holds schema migration {version}, which this server does not \
             know: it was last opened by a newer server"
        )),
        MigrateError::VersionMismatch(version) => StoreError::Schema(format!(
            "schema migration {version} of the database differs from this server's: the \
             database was created by a different build"
        )),
        other => StoreError::Schema(other.to_string()),
    }
}

/// The migrator of the migrations `steps`.
fn migrator(steps: &[Step]) -> Migrator {
    let migrations = steps
        .iter()
        .map(|step| {
            Migration::new(
                step.version,
                step.description.into(),
                MigrationType::Simple,
                step.sql.into_sql_str(),
                false,
            )
        })
        .collect();
    Migrator::with_migrations(migrations)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a migration after the wall begins with if it reads or changes
    /// rows of an organization's table: the migrator's transaction names no
    /// organization, so without it the statements find no row, and say nothing.
    const SYSTEM_SCOPE: &str = "SELECT set_config('fvoci.system', 'on', true);";

    /// The lines of a migration without their comments, the blank ones left out. (No
    /// string in the schema holds `--`.)
    fn statement_lines(sql: &str) -> impl Iterator<Item = &str> {
        sql.lines()
            .map(|line| line.split("--").next().unwrap_or_default().trim())
            .filter(|line| !line.is_empty())
    }

    /// The words of a migration: its runs of letters, digits and underscores, in lower
    /// case, comments left out.
    fn words(sql: &str) -> Vec<String> {
        statement_lines(sql)
            .flat_map(|line| line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_'))
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect()
    }

    /// The tables of organizations whose rows a migration may read or change: every
    /// one it names anywhere, if it has a statement that reads or changes rows at all.
    /// More than it must be: a migration that changes the rows of one table and the
    /// shape of another names both. A line too many at its head costs nothing; a
    /// statement that finds no row costs the data.
    fn walled_tables(sql: &str) -> Vec<String> {
        let words = words(sql);
        let touches_rows = words
            .iter()
            .any(|word| ["select", "insert", "update", "delete"].contains(&word.as_str()));
        if !touches_rows {
            return Vec::new();
        }
        let mut walled: Vec<String> = words
            .into_iter()
            .filter(|word| ORG_TABLES.contains(&word.as_str()))
            .collect();
        walled.sort_unstable();
        walled.dedup();
        walled
    }

    fn begins_in_the_system_scope(sql: &str) -> bool {
        statement_lines(sql).next() == Some(SYSTEM_SCOPE)
    }

    /// A migration that reads or changes rows of an organization's table
    /// begins by reaching the rows of all: forced on the owner,
    /// the policies would otherwise leave its `UPDATE` and `DELETE` without a row and
    /// its `INSERT ... SELECT` without a source, with no error.
    #[test]
    fn a_migration_that_touches_an_organizations_rows_begins_in_the_system_scope() {
        for step in &STEPS {
            let walled = walled_tables(step.sql);
            assert!(
                walled.is_empty() || begins_in_the_system_scope(step.sql),
                "migration {} ({}) reads or changes rows of {walled:?}; its file must begin \
                 with the line: {SYSTEM_SCOPE}",
                step.version,
                step.description
            );
        }
    }

    /// The check sees what it is there to see: statements of every kind that touch a
    /// table of an organization, also in a subquery, and not those that touch none or
    /// only change the shape of a table.
    #[test]
    fn the_check_of_later_migrations_sees_what_it_is_there_to_see() {
        for touching in [
            "UPDATE organizations SET name = 'ours'",
            "INSERT INTO email_changes (user_id) SELECT b.created_by FROM users AS u, containers AS b;",
            "DELETE FROM sessions USING containers WHERE sessions.user_id = containers.created_by",
            "ALTER TABLE containers ADD COLUMN color TEXT; UPDATE users SET email = ''",
            // More than it must be, and meant: `DELETE` is a word here, not a statement.
            "CREATE TABLE notes (org_id UUID REFERENCES organizations (id) ON DELETE CASCADE)",
            "UPDATE containers SET title = ''",
            "DELETE FROM deleted_blocks WHERE deleted_at < 5;",
            "INSERT INTO file_refs (block_id) VALUES ('x')",
            "INSERT INTO email_changes (user_id) SELECT created_by FROM containers;",
            "update users set display_name = (select title from containers limit 1)",
            "CREATE TABLE copies AS SELECT b.id FROM blocks AS b JOIN workspaces t ON true",
            "-- a comment\nUPDATE users SET email = '' WHERE id IN (SELECT user_id FROM container_members)",
        ] {
            assert!(!walled_tables(touching).is_empty(), "{touching}");
            assert!(!begins_in_the_system_scope(touching), "{touching}");
        }
        for not_touching in [
            "ALTER TABLE containers ADD COLUMN color TEXT NOT NULL DEFAULT '';",
            "CREATE INDEX blocks_title_idx ON blocks (title);",
            "CREATE TABLE notes (id UUID PRIMARY KEY, container_id UUID REFERENCES containers (id));",
            "INSERT INTO instance (id) VALUES (2);",
            "UPDATE users SET display_name = '' -- not from containers",
            "UPDATE users SET updated_at = (EXTRACT(EPOCH FROM now()) * 1000)::BIGINT;",
            "UPDATE users SET updated_at = now(), delete_after = NULL;",
            "DELETE FROM sessions WHERE user_id IN (SELECT id FROM (SELECT id FROM users) AS u)",
        ] {
            assert_eq!(
                walled_tables(not_touching),
                Vec::<String>::new(),
                "{not_touching}"
            );
        }
        let scoped = format!("-- why\n{SYSTEM_SCOPE}\nUPDATE containers SET title = '';");
        assert!(begins_in_the_system_scope(&scoped), "comments come first");
        assert!(
            !begins_in_the_system_scope(&format!(
                "UPDATE containers SET title = '';\n{SYSTEM_SCOPE}"
            )),
            "the first statement, not a later one"
        );
    }

    /// No table is both an organization's and nobody's.
    #[test]
    fn the_two_lists_of_tables_share_no_table() {
        for table in ORG_TABLES {
            assert!(!GLOBAL_TABLES.contains(table), "{table} is in both lists");
        }
    }
}
