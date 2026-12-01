//! What Meilisearch is asked: the body of a search, and the hits of its answer.
//!
//! What a user typed goes into `q`, as words, and nowhere else: whose documents the
//! search reaches is the `filter`, built apart ([`super::filter`]).

use serde_json::{Value, json};

use super::filter;
use super::index::CROP_WORDS;
use crate::search::backend::{Hit, snippet_parts};
use crate::search::query::{MATCH_END, MATCH_START, MatchBy, Scope};

/// The most characters of a snippet that are kept, whatever the search server sent: a
/// few snippets' worth, around the first stretch that matched. Meilisearch crops a body
/// to a number of words, and a word can be as long as the body.
const MOST_SNIPPET_CHARS: usize = 640;

/// What was typed, as the words it holds and nothing Meilisearch would read as more: a
/// double quote makes a phrase of what is between, and a hyphen before a word leaves
/// out the documents that hold it. Both are taken for a space and for nothing. So are
/// the words that hold no letter and no digit (`?`, `...`, `!=`): Meilisearch reads
/// them as nothing but separators. Empty where no word is left; and a search of
/// nothing, in Meilisearch, finds every document there is.
pub(super) fn literal(text: &str) -> String {
    let unquoted = text.replace('"', " ");
    let words: Vec<&str> = unquoted
        .split_whitespace()
        .map(|word| word.trim_start_matches('-'))
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .collect();
    words.join(" ")
}

/// The request that finds up to `size` documents of the scope by `match_by`, past the
/// `from` that match best; `None` for words that hold no word.
///
/// For [`MatchBy::Text`], a document is found if its title and body together hold every
/// word, the title's first; a piece of its body comes back cut to a few words around
/// the first that matched, between the marks of [`MATCH_START`] and [`MATCH_END`]. For
/// [`MatchBy::CardNumber`], the cards whose `number` is it, the one written last first.
/// Of a document only its identifier and the digest it was indexed with come back; and
/// the title and the body with what matched marked ([`marked`]).
pub(super) fn search(
    scope: &Scope<'_>,
    match_by: MatchBy<'_>,
    from: usize,
    size: usize,
) -> Option<Value> {
    match match_by {
        MatchBy::CardNumber(number) => Some(json!({
            "q": "",
            "filter": filter::of_card_number(scope, number),
            "sort": ["sent:desc", "container_id:asc"],
            "offset": from,
            "limit": size,
            "attributesToRetrieve": ["id", "digest"],
        })),
        MatchBy::Text(text) => {
            let words = literal(text);
            if words.is_empty() {
                return None;
            }
            Some(json!({
                "q": words,
                "filter": filter::of_scope(scope),
                "matchingStrategy": "all",
                "offset": from,
                "limit": size,
                "attributesToRetrieve": ["id", "digest"],
                "attributesToHighlight": ["title", "body"],
                "highlightPreTag": MATCH_START.to_string(),
                "highlightPostTag": MATCH_END.to_string(),
                "attributesToCrop": ["body"],
                "cropLength": CROP_WORDS,
                "cropMarker": "",
            }))
        }
    }
}

/// Whether the title or the body of a document of an answer has a mark of what matched.
/// A search of words that found a document and marked none of it did not find it by the
/// words (the search server answered every document, as for a search of nothing).
fn marked(document: &Value) -> bool {
    ["/_formatted/title", "/_formatted/body"].iter().any(|at| {
        document
            .pointer(at)
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains(MATCH_START))
    })
}

/// At most [`MOST_SNIPPET_CHARS`] characters of `marked`: about a quarter of them
/// before the first mark, and the rest after.
fn bounded(marked: &str) -> &str {
    let count = marked.chars().count();
    if count <= MOST_SNIPPET_CHARS {
        return marked;
    }
    let first = marked.chars().position(|c| c == MATCH_START).unwrap_or(0);
    let start = first
        .saturating_sub(MOST_SNIPPET_CHARS / 4)
        .min(count - MOST_SNIPPET_CHARS);
    let begin = marked
        .char_indices()
        .nth(start)
        .map_or(marked.len(), |(at, _)| at);
    let end = marked[begin..]
        .char_indices()
        .nth(MOST_SNIPPET_CHARS)
        .map_or(marked.len(), |(at, _)| begin + at);
    &marked[begin..end]
}

/// The hits of the documents of an answer to a search by `match_by`: of a search of
/// words, only of documents that have a mark of what matched. `None` if a document has
/// no identifier.
pub(super) fn hits(documents: &[Value], match_by: MatchBy<'_>) -> Option<Vec<Hit>> {
    let by_words = matches!(match_by, MatchBy::Text(_));
    let mut found = Vec::with_capacity(documents.len());
    for document in documents {
        let hit = hit(document)?;
        if marked(document) || !by_words {
            found.push(hit);
        }
    }
    Some(found)
}

/// The hit of one document of an answer: its identifier, its digest, and the piece of
/// its body that was marked, as stretches, at most [`MOST_SNIPPET_CHARS`] of them.
/// `None` for a hit that has no identifier.
fn hit(document: &Value) -> Option<Hit> {
    Some(Hit {
        id: document.get("id")?.as_str()?.to_owned(),
        digest: document
            .get("digest")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        snippet: document
            .pointer("/_formatted/body")
            .and_then(Value::as_str)
            .map_or_default(|body| snippet_parts(bounded(body))),
    })
}

#[cfg(test)]
mod tests {
    use fvoci_model::SearchKind;

    use super::*;
    use crate::search::query::{Containers, SNIPPET_CHARS};

    fn wide() -> Scope<'static> {
        Scope::Workspace {
            org_id: "o1",
            workspace_id: "w1",
            containers: Containers::All,
            kind: None,
        }
    }

    #[test]
    fn what_was_typed_is_words_and_no_phrase_and_no_exclusion() {
        assert_eq!(literal("환불 규정"), "환불 규정");
        assert_eq!(literal("  환불   규정 "), "환불 규정");
        assert_eq!(literal(r#""환불 규정""#), "환불 규정");
        assert_eq!(literal("환불 -규정"), "환불 규정");
        assert_eq!(literal("e-mail --x"), "e-mail x");
        assert_eq!(literal(r#"" - -- """#), "");
        assert_eq!(literal(""), "");
    }

    #[test]
    fn a_word_that_holds_no_letter_and_no_digit_is_not_a_word() {
        // Meilisearch reads these as separators, and a search with none of the
        // words it reads answers every document there is.
        assert_eq!(literal("?"), "");
        assert_eq!(literal("..."), "");
        assert_eq!(literal("( )"), "");
        assert_eq!(literal("!!"), "");
        assert_eq!(literal("x != y"), "x y");
        assert_eq!(literal("환불 ? 규정"), "환불 규정");
        assert_eq!(literal("c++ (v2.1)"), "c++ (v2.1)");
        assert_eq!(literal("😀"), "", "no letter and no digit");
        assert_eq!(literal("٣"), "٣", "a digit of another script is one");
    }

    #[test]
    fn a_search_of_no_word_is_none_and_is_not_asked() {
        for typed in [
            "", "-", r#""""#, " - \" - ", "?", "...", "( )", "!!", "* ? !", "--- ?",
        ] {
            assert!(
                search(&wide(), MatchBy::Text(typed), 0, 10).is_none(),
                "{typed:?}"
            );
        }
    }

    #[test]
    fn what_was_typed_is_in_the_words_of_the_search_and_nowhere_else() {
        let typed = r#"x" OR org_id != "} {"filter": "kind = card"#;
        let mut request = search(&wide(), MatchBy::Text(typed), 20, 5).expect("a search");
        assert_eq!(request["offset"], 20);
        assert_eq!(request["limit"], 5);
        assert_eq!(request["matchingStrategy"], "all");
        assert_eq!(
            request["filter"], r#"org_id = "o1" AND workspace_id = "w1""#,
            "the typed words are not in the filter"
        );
        assert_eq!(request["q"], literal(typed).as_str());
        request.as_object_mut().expect("an object").remove("q");
        let mut pending = vec![&request];
        while let Some(value) = pending.pop() {
            match value {
                Value::String(text) => {
                    assert!(
                        !text.contains("OR org_id") && !text.contains("kind = card"),
                        "{text}"
                    );
                }
                Value::Array(items) => pending.extend(items),
                Value::Object(members) => pending.extend(members.values()),
                _ => {}
            }
        }
    }

    #[test]
    fn a_search_is_held_to_its_organization_and_cuts_the_body() {
        let request = search(&wide(), MatchBy::Text("환불"), 0, 10).expect("a search");
        assert!(
            request["filter"]
                .as_str()
                .expect("a filter")
                .starts_with(r#"org_id = "o1" AND "#)
        );
        assert_eq!(
            request["attributesToCrop"],
            json!(["body"]),
            "never a whole body"
        );
        assert_eq!(request["highlightPreTag"], MATCH_START.to_string());
        assert_eq!(request["highlightPostTag"], MATCH_END.to_string());
        assert_eq!(request["cropMarker"], "");
        let numbered = search(&wide(), MatchBy::CardNumber(12), 0, 10).expect("a search");
        assert_eq!(
            numbered["filter"],
            r#"org_id = "o1" AND workspace_id = "w1" AND kind = "card" AND number = 12"#
        );
        assert_eq!(numbered["sort"], json!(["sent:desc", "container_id:asc"]));
        assert!(numbered.get("attributesToHighlight").is_none());
        let cards = Scope::Workspace {
            org_id: "o1",
            workspace_id: "w1",
            containers: Containers::All,
            kind: Some(SearchKind::Card),
        };
        assert_eq!(
            search(&cards, MatchBy::CardNumber(12), 0, 10).expect("a search")["filter"],
            r#"org_id = "o1" AND workspace_id = "w1" AND kind = "card" AND number = 12"#
        );
    }

    #[test]
    fn the_title_is_marked_too_and_a_card_number_asks_for_no_mark() {
        let words = search(&wide(), MatchBy::Text("환불"), 0, 10).expect("a search");
        assert_eq!(words["attributesToHighlight"], json!(["title", "body"]));
        assert_eq!(
            words["attributesToCrop"],
            json!(["body"]),
            "the title is whole"
        );
        let number = search(&wide(), MatchBy::CardNumber(12), 0, 10).expect("a search");
        assert!(number.get("attributesToHighlight").is_none());
    }

    #[test]
    fn a_hit_of_a_search_of_words_with_no_mark_in_the_title_or_the_body_is_dropped() {
        let one =
            |id: &str, formatted: Value| json!({"id": id, "digest": "d", "_formatted": formatted});
        let answer = vec![
            one(
                "in-the-body",
                json!({"title": "제목", "body": format!("a {MATCH_START}b{MATCH_END}")}),
            ),
            one(
                "in-the-title",
                json!({"title": format!("{MATCH_START}제목{MATCH_END}"), "body": "본문"}),
            ),
            one("in-neither", json!({"title": "제목", "body": "본문"})),
            json!({"id": "no-formatted", "digest": "d"}),
        ];
        let by_words: Vec<String> = hits(&answer, MatchBy::Text("환불"))
            .expect("readable")
            .into_iter()
            .map(|hit| hit.id)
            .collect();
        assert_eq!(by_words, ["in-the-body", "in-the-title"]);
        let by_number: Vec<String> = hits(&answer, MatchBy::CardNumber(12))
            .expect("readable")
            .into_iter()
            .map(|hit| hit.id)
            .collect();
        assert_eq!(
            by_number,
            ["in-the-body", "in-the-title", "in-neither", "no-formatted"],
            "a card number marks nothing and keeps every hit"
        );
        assert!(hits(&[json!({"digest": "d"})], MatchBy::Text("환불")).is_none());
        assert_eq!(
            u32::try_from(MOST_SNIPPET_CHARS),
            Ok(4 * SNIPPET_CHARS),
            "a few snippets' worth"
        );
    }

    #[test]
    fn a_snippet_is_cut_to_a_few_snippets_around_the_first_mark_on_character_boundaries() {
        // A word as long as a body, as Meilisearch crops it to a number of words.
        let long = "가".repeat(100_000);
        let marked = format!("{long}{MATCH_START}환불{MATCH_END}{long}");
        let document = json!({"id": "c", "digest": "d", "_formatted": {"body": marked}});
        let found = hit(&document).expect("a hit");
        let text: String = found
            .snippet
            .iter()
            .map(|part| part.text.as_str())
            .collect();
        assert!(
            text.chars().count() <= MOST_SNIPPET_CHARS,
            "{}",
            text.chars().count()
        );
        assert!(
            found
                .snippet
                .iter()
                .any(|part| part.matched && part.text == "환불"),
            "the match is in what is kept: {:?}",
            found
                .snippet
                .iter()
                .map(|part| part.matched)
                .collect::<Vec<_>>()
        );
        // The match at the start, the end, and a short snippet as it is.
        for marked in [
            format!("{MATCH_START}환불{MATCH_END}{long}"),
            format!("{long}{MATCH_START}환불{MATCH_END}"),
        ] {
            let kept = bounded(&marked);
            assert_eq!(kept.chars().count(), MOST_SNIPPET_CHARS);
            assert!(
                kept.contains(MATCH_START) && kept.contains(MATCH_END),
                "{marked:.20}"
            );
        }
        // A cut inside a stretch that matched leaves the stretch with no end: the rest
        // is the stretch, and no mark is text.
        let long_match = format!("앞 {MATCH_START}{}{MATCH_END} 뒤", "가".repeat(2000));
        let document = json!({"id": "c", "digest": "d", "_formatted": {"body": long_match}});
        let parts = hit(&document).expect("a hit").snippet;
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert_eq!((parts[0].matched, parts[0].text.as_str()), (false, "앞 "));
        assert!(parts[1].matched);
        assert_eq!(parts[1].text.chars().count(), MOST_SNIPPET_CHARS - 3);
        let short = format!("a {MATCH_START}b{MATCH_END} c");
        assert_eq!(bounded(&short), short);
        assert_eq!(bounded(""), "");
        // No mark at all: from the start.
        assert_eq!(bounded(&long).chars().count(), MOST_SNIPPET_CHARS);
    }

    #[test]
    fn a_hit_is_the_identifier_the_digest_and_the_marked_piece_and_no_markup() {
        let found = json!({
            "id": "c1",
            "digest": "d1",
            "_formatted": {"id": "c1", "body": format!("결제 후 {MATCH_START}환불{MATCH_END}규정을 <b>따라</b>")},
        });
        let hit = hit(&found).expect("a hit");
        assert_eq!((hit.id.as_str(), hit.digest.as_str()), ("c1", "d1"));
        let shown: Vec<(&str, bool)> = hit
            .snippet
            .iter()
            .map(|part| (part.text.as_str(), part.matched))
            .collect();
        assert_eq!(
            shown,
            [
                ("결제 후 ", false),
                ("환불", true),
                ("규정을 <b>따라</b>", false)
            ],
            "markup in a body is text"
        );
        let bare = super::hit(&json!({"id": "c2"})).expect("a hit");
        assert_eq!((bare.digest.as_str(), bare.snippet.len()), ("", 0));
        assert!(super::hit(&json!({"digest": "d"})).is_none());
        assert!(super::hit(&json!({"id": 7})).is_none());
    }
}
