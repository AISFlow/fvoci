//! What a statement says of a JSON column, as each dialect says it: the text at a key,
//! whether a member is `true`, the member set to a bound text, and the elements of an
//! array.

use super::{Dialect, Scope, SqlFragment, is_sql_ident};

/// The two halves of an expression that is the JSON object of a column with one member
/// set to a text: what goes before the value, which the statement binds, and what goes
/// after it ([`Scope::json_text_set`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JsonTextSet {
    /// Up to the value.
    pub(crate) open: SqlFragment,
    /// After the value.
    pub(crate) close: SqlFragment,
}

impl Scope<'_> {
    /// The text at `key` of the JSON in `column`, `NULL` where it has none: `key` names
    /// a member (`type`), or a member of one, joined by dots (`fields.agentTokenName`).
    /// `column` is a column, or one of a table of the statement (`d.block`).
    ///
    /// # Panics
    ///
    /// Panics if `column` or a name in `key` is no plain name.
    pub(crate) fn json_text(&self, column: &'static str, key: &'static str) -> SqlFragment {
        json_text(self.dialect(), column, key)
    }

    /// Whether the member `key` of the JSON object in `column` is anything but the JSON
    /// `true`: absent, `null`, `false`, a string `"true"` or any other value. A row whose
    /// column is `NULL` passes too. For "no template" ([`fvoci_model::Block::is_template`],
    /// of `isTemplate`).
    ///
    /// # Panics
    ///
    /// Panics if `column` is no plain name or `key` is no single plain name.
    pub(crate) fn json_is_not_true(&self, column: &'static str, key: &'static str) -> SqlFragment {
        json_is_not_true(self.dialect(), column, key)
    }

    /// The JSON object in `column`, `{}` where it is `NULL`, with its member `key` set to
    /// the text the statement binds between [`JsonTextSet::open`] and
    /// [`JsonTextSet::close`]: `SET fields = ` the open half, the value, the close half.
    ///
    /// # Panics
    ///
    /// Panics if `column` is no plain name or `key` is no single plain name.
    pub(crate) fn json_text_set(&self, column: &'static str, key: &'static str) -> JsonTextSet {
        json_text_set(self.dialect(), column, key)
    }

    /// The elements of the JSON array in `column` as a table `alias` of a `FROM`, one row
    /// an element, whose element [`Scope::json_element_text`] reads.
    ///
    /// # Panics
    ///
    /// Panics if `column` or `alias` is no plain name.
    pub(crate) fn json_elements(&self, column: &'static str, alias: &'static str) -> SqlFragment {
        json_elements(self.dialect(), column, alias)
    }

    /// The text at the member `key` of the element of the table `alias` of
    /// [`Scope::json_elements`], `NULL` where it has none.
    ///
    /// # Panics
    ///
    /// Panics if `alias` or `key` is no single plain name.
    pub(crate) fn json_element_text(&self, alias: &'static str, key: &'static str) -> SqlFragment {
        json_element_text(self.dialect(), alias, key)
    }
}

/// Asserts that `column` is a column, or one of a table of the statement (`b.fields`).
fn assert_column(column: &'static str) {
    assert!(
        column.split('.').all(is_sql_ident),
        "invalid SQL column for JSON: {column:?}"
    );
}

/// Asserts that `key` names one member, of no member.
fn assert_member(key: &'static str) {
    assert!(is_sql_ident(key), "invalid JSON member: {key:?}");
}

/// See [`Scope::json_text`].
fn json_text(dialect: Dialect, column: &'static str, key: &'static str) -> SqlFragment {
    assert!(
        column.split('.').all(is_sql_ident),
        "invalid SQL column for JSON text: {column:?}"
    );
    assert!(
        key.split('.').all(is_sql_ident),
        "invalid JSON key: {key:?}"
    );
    let mut text = SqlFragment::new();
    match dialect {
        Dialect::Sqlite => {
            text.push("json_extract(")
                .push(column)
                .push(", '$.")
                .push(key)
                .push("')");
        }
        Dialect::Postgres => {
            let (members, last) = key.rsplit_once('.').unwrap_or(("", key));
            text.push(column);
            for member in members.split('.').filter(|member| !member.is_empty()) {
                text.push("->'").push(member).push("'");
            }
            text.push("->>'").push(last).push("'");
        }
    }
    text
}

/// See [`Scope::json_is_not_true`].
fn json_is_not_true(dialect: Dialect, column: &'static str, key: &'static str) -> SqlFragment {
    assert_column(column);
    assert_member(key);
    match dialect {
        // `json_type` says `'true'` of the JSON `true` alone, and `NULL` of an absent
        // member, which `IS NOT` takes for anything but `'true'`.
        Dialect::Sqlite => {
            SqlFragment::of(&["json_type(", column, ", '$.", key, "') IS NOT 'true'"])
        }
        // The member as JSON text is `true` for the JSON `true` alone (a string is
        // `"true"` with its quotes).
        Dialect::Postgres => {
            SqlFragment::of(&["(", column, "->'", key, "')::text IS DISTINCT FROM 'true'"])
        }
    }
}

/// See [`Scope::json_text_set`].
fn json_text_set(dialect: Dialect, column: &'static str, key: &'static str) -> JsonTextSet {
    assert_column(column);
    assert_member(key);
    match dialect {
        Dialect::Sqlite => JsonTextSet {
            open: SqlFragment::of(&["json_set(COALESCE(", column, ", '{}'), '$.", key, "', "]),
            close: SqlFragment::of(&[")"]),
        },
        // The value is made a JSON string of the bound text.
        Dialect::Postgres => JsonTextSet {
            open: SqlFragment::of(&[
                "jsonb_set(COALESCE(",
                column,
                ", '{}'), '{",
                key,
                "}', to_jsonb(",
            ]),
            close: SqlFragment::of(&["::text), true)"]),
        },
    }
}

/// See [`Scope::json_elements`].
fn json_elements(dialect: Dialect, column: &'static str, alias: &'static str) -> SqlFragment {
    assert_column(column);
    assert!(is_sql_ident(alias), "invalid SQL table alias: {alias:?}");
    match dialect {
        Dialect::Sqlite => SqlFragment::of(&["json_each(", column, ") AS ", alias]),
        // The column of the elements is named `value`, as `json_each` names it.
        Dialect::Postgres => {
            SqlFragment::of(&["jsonb_array_elements(", column, ") AS ", alias, "(value)"])
        }
    }
}

/// See [`Scope::json_element_text`].
fn json_element_text(dialect: Dialect, alias: &'static str, key: &'static str) -> SqlFragment {
    assert!(is_sql_ident(alias), "invalid SQL table alias: {alias:?}");
    assert_member(key);
    match dialect {
        Dialect::Sqlite => SqlFragment::of(&["json_extract(", alias, ".value, '$.", key, "')"]),
        Dialect::Postgres => SqlFragment::of(&[alias, ".value ->> '", key, "'"]),
    }
}

#[cfg(test)]
mod tests {
    use super::super::IntoSql as _;
    use super::{
        Dialect, json_element_text, json_elements, json_is_not_true, json_text, json_text_set,
    };

    #[test]
    fn a_member_is_read_as_text_in_each_dialect() {
        assert_eq!(
            (&json_text(Dialect::Sqlite, "d.block", "type")).into_sql_string(),
            "json_extract(d.block, '$.type')"
        );
        assert_eq!(
            (&json_text(Dialect::Postgres, "d.block", "type")).into_sql_string(),
            "d.block->>'type'"
        );
    }

    #[test]
    fn a_member_of_a_member_is_read_through_it() {
        assert_eq!(
            (&json_text(Dialect::Sqlite, "block", "fields.agentTokenName")).into_sql_string(),
            "json_extract(block, '$.fields.agentTokenName')"
        );
        assert_eq!(
            (&json_text(Dialect::Postgres, "block", "fields.agentTokenName")).into_sql_string(),
            "block->'fields'->>'agentTokenName'"
        );
    }

    #[test]
    #[should_panic(expected = "invalid JSON key")]
    fn a_key_that_would_end_the_quote_is_refused() {
        json_text(Dialect::Postgres, "block", "type' OR '1");
    }

    #[test]
    #[should_panic(expected = "invalid SQL column")]
    fn a_column_that_is_no_name_is_refused() {
        json_text(Dialect::Sqlite, "block)", "type");
    }

    #[test]
    fn a_member_that_is_not_true_is_said_as_each_dialect_said_it() {
        assert_eq!(
            (&json_is_not_true(Dialect::Sqlite, "b.fields", "isTemplate")).into_sql_string(),
            "json_type(b.fields, '$.isTemplate') IS NOT 'true'"
        );
        assert_eq!(
            (&json_is_not_true(Dialect::Postgres, "b.fields", "isTemplate")).into_sql_string(),
            "(b.fields->'isTemplate')::text IS DISTINCT FROM 'true'"
        );
        assert_eq!(
            (&json_is_not_true(Dialect::Sqlite, "fields", "isTemplate")).into_sql_string(),
            "json_type(fields, '$.isTemplate') IS NOT 'true'"
        );
    }

    #[test]
    fn a_member_is_set_around_its_bound_value_as_each_dialect_set_it() {
        let set = json_text_set(Dialect::Sqlite, "fields", "order");
        assert_eq!(
            (&set.open).into_sql_string(),
            "json_set(COALESCE(fields, '{}'), '$.order', "
        );
        assert_eq!((&set.close).into_sql_string(), ")");
        let set = json_text_set(Dialect::Postgres, "fields", "order");
        assert_eq!(
            (&set.open).into_sql_string(),
            "jsonb_set(COALESCE(fields, '{}'), '{order}', to_jsonb("
        );
        assert_eq!((&set.close).into_sql_string(), "::text), true)");
    }

    #[test]
    fn the_elements_of_an_array_and_a_member_of_one_are_read_as_each_dialect_read_them() {
        assert_eq!(
            (&json_elements(Dialect::Sqlite, "d.files", "f")).into_sql_string(),
            "json_each(d.files) AS f"
        );
        assert_eq!(
            (&json_elements(Dialect::Postgres, "d.files", "f")).into_sql_string(),
            "jsonb_array_elements(d.files) AS f(value)"
        );
        assert_eq!(
            (&json_element_text(Dialect::Sqlite, "f", "path")).into_sql_string(),
            "json_extract(f.value, '$.path')"
        );
        assert_eq!(
            (&json_element_text(Dialect::Postgres, "f", "path")).into_sql_string(),
            "f.value ->> 'path'"
        );
    }

    #[test]
    #[should_panic(expected = "invalid JSON member")]
    fn a_member_of_a_member_is_no_member_to_set() {
        json_text_set(Dialect::Sqlite, "fields", "a.b");
    }

    #[test]
    #[should_panic(expected = "invalid JSON member")]
    fn a_member_that_would_end_the_quote_is_no_member_to_test() {
        json_is_not_true(Dialect::Postgres, "fields", "isTemplate') OR ('1");
    }

    #[test]
    #[should_panic(expected = "invalid SQL table alias")]
    fn an_alias_that_is_no_name_is_refused() {
        json_elements(Dialect::Postgres, "d.files", "f(value)");
    }

    #[test]
    #[should_panic(expected = "invalid SQL column for JSON")]
    fn a_column_of_an_expression_is_refused() {
        json_text_set(Dialect::Postgres, "fields || x", "order");
    }
}
