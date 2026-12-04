//! Building a [`Sql`] statement: appending its text and binding its values.

use std::fmt::Write as _;

use super::{Bound, IntoSql, Param, Sql};

impl Sql {
    /// Marks a statement that writes only what no check of access reads, such as the
    /// number the next card of a board gets: it leaves the revision of what is
    /// visible ([`crate::visibility`]), so the permissions read before it stay cached.
    /// A statement that writes anything else is not marked.
    pub(crate) fn changing_no_access(&mut self) -> &mut Self {
        self.changes_no_access = true;
        self
    }

    /// Says that every row of an account's credentials (`sessions`, `api_tokens`,
    /// `api_token_workspaces`, `users`) the statement writes is of `account`, which its
    /// own text holds it to (`WHERE user_id = …`, the inserted row's `user_id`): only
    /// that account's cached sessions and tokens are read anew after it. A statement
    /// that does not say so moves the reads of every account
    /// ([`crate::revisions`]).
    pub(crate) fn of_account(&mut self, account: &str) -> &mut Self {
        self.declared.account = sqlx::types::Uuid::try_parse(account).ok();
        self
    }

    /// Says that the statement moves only `counter`, which no cached read holds: its
    /// text is held to that ([`crate::revisions::Counter`]), and a statement that sets
    /// anything more is a write as any other.
    pub(crate) fn moving_only(&mut self, counter: crate::revisions::Counter) -> &mut Self {
        self.declared.counter = Some(counter);
        self
    }

    /// The statement that asks the database how it would answer this one, which is a
    /// query: its plan, a line a row. The query runs, to say what it read.
    #[cfg(any(test, feature = "test-util"))]
    pub(crate) fn explained(mut self) -> Self {
        self.text.insert_str(0, "EXPLAIN (ANALYZE, BUFFERS) ");
        self
    }

    /// Appends static SQL text. The text must not contain values; bind those instead.
    pub(crate) fn push(&mut self, text: impl IntoSql) -> &mut Self {
        text.push_sql_into(&mut self.text);
        self
    }

    /// Appends a placeholder and records its value.
    pub(crate) fn bind(&mut self, bound: impl Into<Bound>) -> &mut Self {
        let Bound {
            param,
            invalid_id,
            invalid_time,
        } = bound.into();
        if self.invalid_id.is_none() {
            self.invalid_id = invalid_id;
        }
        if self.invalid_time.is_none() {
            self.invalid_time = invalid_time;
        }
        let index = self.params.len() + 1;
        // PostgreSQL needs the type of a JSON parameter spelled out.
        let cast = match &param {
            Param::Jsonb(_) | Param::OptJsonb(_) => "::jsonb",
            _ => "",
        };
        // Writing to a String cannot fail.
        let _ = write!(self.text, "${index}{cast}");
        self.params.push(param);
        self
    }

    /// Appends `text` followed by a placeholder: `push("id = ").bind(id)` in one call.
    pub(crate) fn push_bind(&mut self, text: impl IntoSql, param: impl Into<Bound>) -> &mut Self {
        self.push(text).bind(param)
    }

    /// Limits the statement to the records of `paging`; to none for no page, which
    /// reads every record.
    pub(crate) fn push_page(&mut self, paging: impl Into<Option<crate::Paging>>) -> &mut Self {
        if let Some(paging) = paging.into() {
            self.push_bind(" LIMIT ", i64::from(paging.per_page.get()))
                .push_bind(" OFFSET ", paging.offset());
        }
        self
    }

    /// Appends a comma-separated list of placeholders, one per item.
    ///
    /// An empty list produces `NULL`, so that `IN (...)` matches nothing.
    pub(crate) fn bind_list<I>(&mut self, items: I) -> &mut Self
    where
        I: IntoIterator,
        I::Item: Into<Bound>,
    {
        let mut first = true;
        for item in items {
            if !first {
                self.text.push_str(", ");
            }
            first = false;
            self.bind(item);
        }
        if first {
            self.text.push_str("NULL");
        }
        self
    }
}
