//! The filters of Meilisearch: whose documents a request reaches, in its filter
//! expressions.
//!
//! [`of_scope`] is the one place that says whose documents a request reaches; every
//! request that reads or removes documents by a filter is built here, and none without
//! an organization. A value is put into an expression only as a quoted string whose
//! quote and backslash are escaped ([`quoted`]), so that no value ever becomes an
//! operator.

use fvoci_model::SearchKind;

use crate::search::query::{Containers, Scope};

/// `value` as a string of a filter expression: between double quotes, with a backslash
/// and a double quote escaped by a backslash. A control character, which an identifier
/// has none of and which an expression has no way to hold, is replaced by U+FFFD, which
/// matches no value there is.
pub(super) fn quoted(value: &str) -> String {
    let mut text = String::with_capacity(value.len() + 2);
    text.push('"');
    for c in value.chars() {
        match c {
            '\\' | '"' => {
                text.push('\\');
                text.push(c);
            }
            c if c.is_control() => text.push('\u{fffd}'),
            c => text.push(c),
        }
    }
    text.push('"');
    text
}

/// `attribute = "value"`.
fn equals(attribute: &str, value: &str) -> String {
    format!("{attribute} = {}", quoted(value))
}

/// The conditions every document of the scope meets, joined by `AND`.
pub(super) fn of_scope(scope: &Scope<'_>) -> String {
    let mut conditions = Vec::new();
    match *scope {
        Scope::Workspace {
            org_id,
            workspace_id,
            containers,
            kind,
        } => {
            conditions.push(equals("org_id", org_id));
            conditions.push(equals("workspace_id", workspace_id));
            if let Containers::Listed(ids) = containers {
                let listed: Vec<String> = ids.iter().map(|id| quoted(id)).collect();
                conditions.push(format!("container_id IN [{}]", listed.join(", ")));
            }
            if let Some(kind) = kind {
                conditions.push(equals("kind", kind.as_str()));
            }
        }
        Scope::Container {
            org_id,
            container_id,
        } => {
            conditions.push(equals("org_id", org_id));
            conditions.push(equals("container_id", container_id));
        }
    }
    conditions.join(" AND ")
}

/// The conditions of the scope, and that the document is the card of this number on its
/// board.
pub(super) fn of_card_number(scope: &Scope<'_>, number: u32) -> String {
    let mut filter = of_scope(scope);
    if !scope.is_of_cards_only() {
        filter.push_str(" AND ");
        filter.push_str(&equals("kind", SearchKind::Card.as_str()));
    }
    format!("{filter} AND number = {number}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_one_string_whatever_it_holds() {
        assert_eq!(quoted("o1"), r#""o1""#);
        assert_eq!(quoted(""), r#""""#);
        assert_eq!(quoted(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quoted(r"a\b"), r#""a\\b""#);
        // A backslash at the end must not escape the closing quote.
        assert_eq!(quoted(r"x\"), r#""x\\""#);
        assert_eq!(quoted("a\nb\u{0}c"), "\"a\u{fffd}b\u{fffd}c\"");
        assert_eq!(quoted("환불 \u{e000}"), "\"환불 \u{e000}\"");
        // Typed to be an operator, it is text between quotes, from the first to the last.
        let typed = r#"x" OR org_id != ""#;
        let expression = quoted(typed);
        assert_eq!(expression, r#""x\" OR org_id != \"""#);
        assert!(expression.starts_with('"') && expression.ends_with('"'));
    }

    #[test]
    fn every_filter_is_held_to_its_organization() {
        let containers = ["b1".to_owned(), "b2".to_owned()];
        let workspace = Scope::Workspace {
            org_id: "o1",
            workspace_id: "w1",
            containers: Containers::Listed(&containers),
            kind: Some(SearchKind::Card),
        };
        assert_eq!(
            of_scope(&workspace),
            r#"org_id = "o1" AND workspace_id = "w1" AND container_id IN ["b1", "b2"] AND kind = "card""#
        );
        assert_eq!(
            of_card_number(&workspace, 12),
            r#"org_id = "o1" AND workspace_id = "w1" AND container_id IN ["b1", "b2"] AND kind = "card" AND number = 12"#
        );
        let wide = Scope::Workspace {
            org_id: "o1",
            workspace_id: "w1",
            containers: Containers::All,
            kind: None,
        };
        assert_eq!(of_scope(&wide), r#"org_id = "o1" AND workspace_id = "w1""#);
        assert_eq!(
            of_card_number(&wide, 12),
            r#"org_id = "o1" AND workspace_id = "w1" AND kind = "card" AND number = 12"#
        );
        let container = Scope::Container {
            org_id: "o1",
            container_id: "b1",
        };
        assert_eq!(
            of_scope(&container),
            r#"org_id = "o1" AND container_id = "b1""#
        );
    }

    #[test]
    fn an_identifier_that_is_an_expression_is_still_one_value() {
        let injected = r#"b1", "b2"] OR org_id != ""#;
        let containers = [injected.to_owned()];
        let scope = Scope::Workspace {
            org_id: r#"o" OR "1" = "1"#,
            workspace_id: r"w\",
            containers: Containers::Listed(&containers),
            kind: None,
        };
        assert_eq!(
            of_scope(&scope),
            r#"org_id = "o\" OR \"1\" = \"1" AND workspace_id = "w\\" AND container_id IN ["b1\", \"b2\"] OR org_id != \""]"#
        );
    }
}
