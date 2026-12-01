//! The index the server keeps on Meilisearch: the settings it is made with, and the
//! document that says the index is this server's.
//!
//! Meilisearch has no mapping to hold a mark, so the mark is a document of its own: the
//! document [`MARKER_ID`], written in the one request that makes the index (so that an
//! index is never there without it, whatever stops the server in between), holding the
//! version of the definition and an identifier of this index made now, which the
//! search server does not give. No search matches it: it has no organization.
//!
//! Korean and English are read by Meilisearch's own tokenizers, chosen for every
//! attribute by `localizedAttributes`. Words are matched as they are written: no typo
//! is forgiven and no word is a prefix of another, as the database and the other
//! search server match them.

use serde_json::{Value, json};

use crate::search::find::DEEPEST;

/// The version of what the index holds: its settings and the attributes of its
/// documents. An index made from another is made again, and every document sent again:
/// raise it with every change of [`settings`] and of [`super::document::source`].
pub(super) const VERSION: i64 = 1;

/// The identifier of the document that marks the index: no card or page has it, as
/// those are UUIDs.
pub(super) const MARKER_ID: &str = "fvoci-index";

/// How long a search may run on Meilisearch before it returns what it has found so far,
/// and says nothing of it. More than the time a search is given (three seconds), so that
/// the search is stopped here, and answered with a 503, and never answered in part.
const SEARCH_CUTOFF_MILLIS: u64 = 30_000;

/// The document that marks the index as this server's, made now: its `version` and an
/// identifier of its own.
pub(super) fn marker(uuid: &str) -> Value {
    json!({"id": MARKER_ID, "fvoci_version": VERSION, "fvoci_uuid": uuid})
}

/// The version and the identifier the marker `document` holds; `None` for one that
/// holds neither as it should.
pub(super) fn read_marker(document: &Value) -> Option<(i64, String)> {
    let version = document.get("fvoci_version")?.as_i64()?;
    let uuid = document.get("fvoci_uuid")?.as_str()?;
    Some((version, uuid.to_owned()))
}

/// The attributes that searches filter by: the organization first, as no request is
/// without one.
const FILTERABLE: [&str; 5] = ["org_id", "workspace_id", "container_id", "kind", "number"];

/// The settings of the index. Setting them again as they are changes nothing.
pub(super) fn settings() -> Value {
    json!({
        // What a search matches, the title before the body.
        "searchableAttributes": ["title", "body"],
        "filterableAttributes": FILTERABLE,
        // What `#12` is answered in order of: the document written last, then the board.
        "sortableAttributes": ["sent", "container_id"],
        "localizedAttributes": [{"locales": ["kor", "eng"], "attributePatterns": ["*"]}],
        "typoTolerance": {"enabled": false},
        "prefixSearch": "disabled",
        // As deep as a search reads (`DEEPEST`): Meilisearch pages to a thousand.
        "pagination": {"maxTotalHits": DEEPEST},
        "searchCutoffMs": SEARCH_CUTOFF_MILLIS,
    })
}

/// How many words of a body a snippet shows: Meilisearch cuts a text by words, and
/// 24 are about as many characters as the other search server's snippet (160) of Korean
/// or English text.
pub(super) const CROP_WORDS: u32 = 24;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_marker_says_its_version_and_its_identifier_where_they_are_read_back() {
        let marker = marker("u-1");
        assert_eq!(marker["id"], MARKER_ID);
        assert_eq!(read_marker(&marker), Some((VERSION, "u-1".to_owned())));
        assert_eq!(read_marker(&json!({"id": MARKER_ID})), None);
        assert_eq!(
            read_marker(&json!({"fvoci_version": "1", "fvoci_uuid": "u"})),
            None
        );
    }

    #[test]
    fn what_every_search_filters_by_can_be_filtered_by() {
        let settings = settings();
        let filterable: Vec<&str> = settings["filterableAttributes"]
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for attribute in ["org_id", "workspace_id", "container_id", "kind", "number"] {
            assert!(filterable.contains(&attribute), "{attribute}");
        }
        assert_eq!(settings["searchableAttributes"], json!(["title", "body"]));
        assert_eq!(
            settings["localizedAttributes"],
            json!([{"locales": ["kor", "eng"], "attributePatterns": ["*"]}])
        );
    }

    #[test]
    fn words_are_matched_as_written_and_a_slow_search_is_ours_to_stop() {
        let settings = settings();
        assert_eq!(settings["typoTolerance"], json!({"enabled": false}));
        assert_eq!(settings["prefixSearch"], "disabled");
        assert_eq!(settings["pagination"]["maxTotalHits"], DEEPEST);
        let cutoff = Duration::from_millis(SEARCH_CUTOFF_MILLIS);
        assert!(
            cutoff > crate::config::search::SearchSettings::default().timeout,
            "a search that is cut off is answered in part, and nobody is told"
        );
    }
}
