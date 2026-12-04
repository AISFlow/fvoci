//! What a [`Scope`] holds besides its connection and its organization: its clock,
//! whom its writes note and what they tell, how many versions it keeps, the conditions
//! that hold rows to one organization, and the statements it starts.

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(debug_assertions)]
use super::locks;
use super::{IntoSql, LockRank, Noting, RowLock, Scope, Sql, SqlFragment, is_sql_ident};
use crate::Tenant;
use crate::clock::Clock;
use crate::error::StoreError;

impl<'c> Scope<'c> {
    /// Records a lock acquisition at `(rank, key)`, as strong as `lock`, and asserts
    /// global lock ordering in debug and test builds.
    pub(crate) fn record_lock(&mut self, rank: LockRank, key: &str, lock: RowLock) {
        #[cfg(debug_assertions)]
        locks::push_checked_lock(&mut self.locks, rank, key, lock);
        #[cfg(not(debug_assertions))]
        let _ = (rank, key, lock);
    }

    /// Attaches the owning store's monotonic [`Clock`] to this scope.
    pub(crate) fn with_clock(self, clock: &'c Clock) -> Self {
        Self {
            clock: Some(clock),
            ..self
        }
    }

    /// Current monotonic time in milliseconds since the Unix epoch.
    pub(crate) fn now_millis(&self) -> i64 {
        self.clock
            .map_or_else(crate::clock::system_millis, Clock::now_millis)
    }

    /// The same scope, whose writes of blocks note whom to tell as `noting` says.
    pub(crate) fn noting(self, noting: Noting) -> Self {
        Self { noting, ..self }
    }

    /// The same scope, whose writes are those of `agent`, if any.
    pub(crate) fn acting(
        self,
        agent: Option<std::sync::Arc<crate::body_versions::AgentOfHandle>>,
    ) -> Self {
        Self { agent, ..self }
    }

    /// The agent whose writes these are; `None` for a person's.
    pub(crate) fn agent(&self) -> Option<crate::ByAgent<'_>> {
        self.agent
            .as_deref()
            .map(crate::body_versions::AgentOfHandle::by)
    }

    /// Whom the writes of blocks of this scope note to be told.
    pub(crate) fn notes(&self) -> Noting {
        self.noting
    }

    /// Notes that the cards `card_ids` were given places anew.
    pub(crate) fn note_renumbered(&mut self, card_ids: impl IntoIterator<Item = String>) {
        self.renumbered.extend(card_ids);
    }

    /// Whether the card `card_id` was given a place anew in this scope.
    pub(crate) fn was_renumbered(&self, card_id: &str) -> bool {
        self.renumbered.contains(card_id)
    }

    /// The cards given places anew in this scope but those of `written`, in the order of
    /// their identifiers, and none from now on.
    pub(crate) fn take_renumbered<'a>(
        &mut self,
        written: impl IntoIterator<Item = &'a str>,
    ) -> Vec<String> {
        let mut cards = std::mem::take(&mut self.renumbered);
        for card_id in written {
            cards.remove(card_id);
        }
        cards.into_iter().collect()
    }

    /// The same scope, which notes changes for the search server while `kept` says so.
    pub(crate) fn noting_for_search(self, kept: &'c AtomicBool) -> Self {
        Self {
            search_outbox: Some(kept),
            ..self
        }
    }

    /// Whether the changes of this scope are noted for the search server.
    pub(crate) fn keeps_search_outbox(&self) -> bool {
        self.search_outbox
            .is_some_and(|kept| kept.load(Ordering::Relaxed))
    }

    /// The same scope, which also sets `writes` when a statement that may write starts.
    pub(crate) fn reporting_writes_to(self, writes: Option<&'c AtomicBool>) -> Self {
        Self { writes, ..self }
    }

    pub(crate) fn tracking_visibility(
        self,
        visibility: &'c crate::visibility::Writing<'c>,
    ) -> Self {
        Self {
            visibility: Some(visibility),
            ..self
        }
    }

    pub(crate) fn tracking_revisions(self, revisions: &'c crate::revisions::Writing<'c>) -> Self {
        Self {
            revisions: Some(revisions),
            ..self
        }
    }

    /// Notes that a statement that may write starts.
    pub(super) fn starts_writing(&mut self, sql: &Sql) {
        if let Some(visibility) = self.visibility
            && !sql.changes_no_access
        {
            visibility.statement(&sql.text);
        }
        if let Some(revisions) = self.revisions {
            revisions.statement(&sql.text, sql.declared);
        }
        self.wrote = true;
        if let Some(writes) = self.writes {
            writes.store(true, Ordering::Relaxed);
        }
    }

    /// The operation changes what is read of the organization `org_id` without
    /// writing a table of it, whatever organization the scope reaches: that one's
    /// cached reads are thrown away, and no other's.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidId`] if `org_id` is no identifier.
    pub(crate) fn invalidate_visibility_of(&self, org_id: &str) -> Result<(), StoreError> {
        let Tenant::Org(org) = Tenant::org(org_id)? else {
            return Err(StoreError::InvalidId(org_id.to_owned()));
        };
        if let Some(visibility) = self.visibility {
            visibility.invalidate_of(org);
        }
        Ok(())
    }

    /// Whether the operation ran a statement that may have changed something. One that
    /// only read has nothing to commit.
    pub(crate) fn wrote(&self) -> bool {
        self.wrote
    }

    /// How many earlier versions of a comment are kept, at least one.
    pub(crate) fn comment_versions_kept(&self) -> usize {
        usize::try_from(self.versions_kept.of_comments).unwrap_or(usize::MAX)
    }

    /// How many versions of a card's body are kept, at least one.
    pub(crate) fn body_versions_kept(&self) -> i64 {
        i64::from(self.versions_kept.of_bodies)
    }

    /// Maximum total serialized bytes of kept versions of a card's body, at least one.
    pub(crate) fn body_versions_max_bytes(&self) -> u64 {
        self.versions_kept.body_max_bytes
    }
}

/// The text of the statements of a scope. Each is written in the scope that runs it, which
/// stands for its transaction and organization, though the text needs nothing of it.
#[expect(
    clippy::unused_self,
    reason = "a statement is written in the scope that runs it"
)]
impl Scope<'_> {
    /// The conditions that hold each row of `pairs` to the organization of the row
    /// paired with it: `" AND a.org_id = b.org_id"` for each pair `(a, b)` of table
    /// names or aliases. For the statements that reach across every organization and
    /// match rows by an identifier that the keys of the schema do not hold to one
    /// organization, or that do not take the keys on trust.
    pub(crate) fn same_organization(&self, pairs: &[(&'static str, &'static str)]) -> SqlFragment {
        let mut out = SqlFragment::new();
        for &(row, parent) in pairs {
            assert!(
                is_sql_ident(row) && is_sql_ident(parent),
                "invalid SQL table alias in same_organization: ({row:?}, {parent:?})"
            );
            out.push(" AND ")
                .push(row)
                .push(".org_id = ")
                .push(parent)
                .push(".org_id");
        }
        out
    }

    /// The opening of the greatest of the arguments that follow it, `GREATEST(`, which
    /// the caller closes with `)`. For arguments that are bound; see
    /// [`Self::greatest_of`] for two columns.
    pub(crate) fn greatest_open(&self) -> SqlFragment {
        greatest_open()
    }

    /// The greatest of the columns `first` and `second` (`unit_progress.updated_at`,
    /// `excluded.updated_at`).
    ///
    /// # Panics
    ///
    /// Panics if either is no column.
    pub(crate) fn greatest_of(&self, first: &'static str, second: &'static str) -> SqlFragment {
        greatest_of(first, second)
    }

    /// The time a millisecond after the time in `column` (`updated_at`): a
    /// `timestamptz` adds an interval, no number.
    ///
    /// # Panics
    ///
    /// Panics if `column` is no column.
    pub(crate) fn a_millisecond_after(&self, column: &'static str) -> SqlFragment {
        a_millisecond_after(column)
    }

    /// The target of an `ON CONFLICT` on a table whose rows carry their organization,
    /// by the columns of its key besides `org_id`: the key holds the organization too,
    /// and `org_id` is put after `columns` (an `ON CONFLICT` target names the columns
    /// of a key in any order). `(unit_id, user_id, org_id)`.
    ///
    /// # Panics
    ///
    /// Panics if `columns` is empty or a column is no plain name.
    pub(crate) fn tenant_conflict(&self, columns: &[&'static str]) -> SqlFragment {
        tenant_conflict(columns)
    }

    /// The identifier in `column`, a `uuid`, as text, to compare with a text of JSON:
    /// `CAST(column AS TEXT)`.
    ///
    /// # Panics
    ///
    /// Panics if `column` is no column.
    pub(crate) fn id_as_text(&self, column: &'static str) -> SqlFragment {
        id_as_text(column)
    }

    /// Starts a statement with static SQL text.
    pub(crate) fn sql(&self, text: impl IntoSql) -> Sql {
        Sql {
            text: text.into_sql_string(),
            params: Vec::new(),
            invalid_id: None,
            invalid_time: None,
            changes_no_access: false,
            declared: crate::revisions::Declared::default(),
            may_lock: false,
        }
    }

    /// Starts a statement from raw SQL text in test code only.
    #[cfg(any(test, feature = "test-util"))]
    pub(crate) fn sql_unchecked(&self, text: &str) -> Sql {
        Sql {
            text: text.to_owned(),
            params: Vec::new(),
            invalid_id: None,
            invalid_time: None,
            changes_no_access: false,
            declared: crate::revisions::Declared::default(),
            may_lock: true,
        }
    }
}

/// Asserts that `column` is a column, or one of a table of the statement.
fn assert_column(column: &'static str) {
    assert!(
        column.split('.').all(is_sql_ident),
        "invalid SQL column: {column:?}"
    );
}

/// See [`Scope::greatest_open`].
fn greatest_open() -> SqlFragment {
    SqlFragment::of(&["GREATEST("])
}

/// See [`Scope::greatest_of`].
fn greatest_of(first: &'static str, second: &'static str) -> SqlFragment {
    assert_column(first);
    assert_column(second);
    let mut greatest = greatest_open();
    greatest.push(first).push(", ").push(second).push(")");
    greatest
}

/// See [`Scope::a_millisecond_after`].
fn a_millisecond_after(column: &'static str) -> SqlFragment {
    assert_column(column);
    SqlFragment::of(&[column, " + interval '1 millisecond'"])
}

/// See [`Scope::tenant_conflict`].
fn tenant_conflict(columns: &[&'static str]) -> SqlFragment {
    assert!(!columns.is_empty(), "a key has a column");
    let mut target = SqlFragment::of(&["("]);
    for column in columns {
        assert!(is_sql_ident(column), "invalid SQL column: {column:?}");
        target.push(column).push(", ");
    }
    target.push("org_id)");
    target
}

/// See [`Scope::id_as_text`].
fn id_as_text(column: &'static str) -> SqlFragment {
    assert_column(column);
    SqlFragment::of(&["CAST(", column, " AS TEXT)"])
}

#[cfg(test)]
mod tests {
    use super::super::IntoSql as _;
    use super::{a_millisecond_after, greatest_of, greatest_open, id_as_text, tenant_conflict};

    fn text(fragment: &super::SqlFragment) -> String {
        fragment.into_sql_string()
    }

    #[test]
    fn the_greatest_is_greatest() {
        assert_eq!(text(&greatest_open()), "GREATEST(");
        assert_eq!(
            text(&greatest_of(
                "subscriptions.notified_at",
                "EXCLUDED.notified_at"
            )),
            "GREATEST(subscriptions.notified_at, EXCLUDED.notified_at)"
        );
    }

    #[test]
    fn a_millisecond_later_is_an_interval_later() {
        assert_eq!(
            text(&a_millisecond_after("blocks.updated_at")),
            "blocks.updated_at + interval '1 millisecond'"
        );
    }

    #[test]
    fn a_key_of_an_organization_holds_it() {
        assert_eq!(
            text(&tenant_conflict(&["user_id", "container_id"])),
            "(user_id, container_id, org_id)"
        );
        assert_eq!(
            text(&tenant_conflict(&["unit_id", "user_id"])),
            "(unit_id, user_id, org_id)"
        );
    }

    #[test]
    fn an_identifier_is_cast_to_text() {
        assert_eq!(
            text(&id_as_text("favorites.user_id")),
            "CAST(favorites.user_id AS TEXT)"
        );
    }

    #[test]
    #[should_panic(expected = "invalid SQL column")]
    fn an_expression_is_no_column_of_the_greatest() {
        greatest_of("updated_at + 1", "excluded.updated_at");
    }

    #[test]
    #[should_panic(expected = "invalid SQL column")]
    fn a_column_of_a_key_is_a_plain_name() {
        tenant_conflict(&["unit_id) DO NOTHING; --"]);
    }

    #[test]
    #[should_panic(expected = "a key has a column")]
    fn a_key_without_columns_is_refused() {
        tenant_conflict(&[]);
    }
}
