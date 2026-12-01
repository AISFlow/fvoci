//! What the search server is asked, whichever it is: whose documents a request
//! reaches, and what a search matches them by.
//!
//! A [`Scope`] always has an organization: there is no request for the documents of
//! none. Each backend turns a scope into the filter of its own query language, and
//! what a user typed goes into it as words and nowhere else.

use fvoci_model::SearchKind;

/// The mark the search server puts before a stretch that matched, and the one after
/// it: characters of a private use area, which no markup is made of.
pub(crate) const MATCH_START: char = '\u{e000}';
/// See [`MATCH_START`].
pub(crate) const MATCH_END: char = '\u{e001}';

/// About how many characters of a body a snippet shows.
pub(super) const SNIPPET_CHARS: u32 = 160;

/// If `text` is a card-number query (`#12`, or `#00012` normalized to `12`), returns that
/// positive card number. Returns `None` if it does not start with `#`, contains any
/// non-ASCII-digit after `#`, is zero, or exceeds `i32::MAX` (matching OpenAPI `int32`).
pub(crate) fn card_number_query(text: &str) -> Option<u32> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits
        .parse::<i32>()
        .ok()
        .filter(|number| *number > 0)
        .and_then(|number| u32::try_from(number).ok())
}

/// What a search matches documents by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MatchBy<'a> {
    /// Every word of the text in the title and body.
    Text(&'a str),
    /// Exact match on a card's board-local number (`#12`).
    CardNumber(u32),
}

/// Which containers of a workspace a search reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Containers<'a> {
    /// These: the ones the user reads.
    Listed(&'a [String]),
    /// All of the workspace: for a user who reads more containers than a request
    /// lists. What comes back is checked one by one all the same.
    All,
}

/// Whose documents a request reaches. There is none without an organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope<'a> {
    /// The documents of a workspace of an organization, of some of its containers,
    /// and of a kind if one is asked for.
    Workspace {
        org_id: &'a str,
        workspace_id: &'a str,
        containers: Containers<'a>,
        kind: Option<SearchKind>,
    },
    /// Every document of one container of an organization.
    Container {
        org_id: &'a str,
        container_id: &'a str,
    },
}

impl Scope<'_> {
    /// Whether every document of the scope is a card: a search of the workspace for
    /// cards alone.
    pub(crate) fn is_of_cards_only(&self) -> bool {
        matches!(
            self,
            Self::Workspace {
                kind: Some(SearchKind::Card),
                ..
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_number_query_normalizes_hash_digits_and_leaves_other_queries_as_text() {
        assert_eq!(card_number_query("#12"), Some(12));
        assert_eq!(card_number_query("  #0012  "), Some(12));
        assert_eq!(card_number_query("#01"), Some(1));
        assert_eq!(card_number_query("#2147483647"), Some(2_147_483_647));
        for other in [
            "",
            "#",
            "#0",
            "#000",
            "12",
            "#12a",
            "#12 plan",
            "plan #12",
            "#+12",
            "#-12",
            "##12",
            "# 12",
            "#2147483648",
            "#999999999999",
            "#١٢",
        ] {
            assert_eq!(card_number_query(other), None, "{other:?}");
        }
    }
}
