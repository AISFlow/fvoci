//! A card or a page as Meilisearch holds it.

use std::borrow::Cow;

use fvoci_model::SearchKind;
use fvoci_store::SearchDocument;
use serde_json::{Value, json};
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

use crate::search::document::digest;
use crate::search::version::DocumentVersion;

/// The most letters and digits in a row that are sent. Meilisearch crops a snippet to a
/// number of words, and a word as long as the body would be a snippet as long as it:
/// what is past this in a row is not sent, and so not found. (No sentence has one.)
const MOST_WORD_CHARS: usize = 1000;

/// The most characters that are neither a letter nor a digit in a row that are sent.
/// Probed on Meilisearch v1.14.0: a crop to 24 words keeps the whole of a run of dots,
/// emoji, symbols or line breaks that lies between two of them, as it keeps a word.
const MOST_GAP_CHARS: usize = 100;

/// Whether `c` is of a word as a run of them is counted: a letter or a digit, a mark that
/// combines with the one before it, or a joiner between two. A word of letters each with
/// an accent of its own, or of emoji joined into one, is one word to Meilisearch, and is
/// held to [`MOST_WORD_CHARS`] as one.
fn in_word(c: char) -> bool {
    c.is_alphanumeric()
        || c.general_category_group() == GeneralCategoryGroup::Mark
        || matches!(c, '\u{200C}' | '\u{200D}')
}

/// The run of letters and digits, or of what is none, that a character is a part of.
struct Run {
    word: bool,
    len: usize,
}

impl Run {
    /// Takes `c` as the next character: whether it is kept.
    fn keeps(&mut self, c: char) -> bool {
        let word = in_word(c);
        if word == self.word {
            self.len += 1;
        } else {
            (self.word, self.len) = (word, 1);
        }
        self.len
            <= if word {
                MOST_WORD_CHARS
            } else {
                MOST_GAP_CHARS
            }
    }

    const fn new() -> Self {
        Self { word: true, len: 0 }
    }
}

/// `text`, without what is past [`MOST_WORD_CHARS`] letters and digits in a row, or
/// past [`MOST_GAP_CHARS`] of what is none.
fn shortened(text: &str) -> Cow<'_, str> {
    let mut run = Run::new();
    if text.chars().all(|c| run.keeps(c)) {
        return Cow::Borrowed(text);
    }
    let mut run = Run::new();
    Cow::Owned(text.chars().filter(|&c| run.keeps(c)).collect())
}

/// The document of a card or a page, written with `version`: its identifier is the
/// primary key of the index, and the text of its body is the attribute `body`. The
/// digest is of the title and the text as they are, not as they are sent.
pub(super) fn source(document: &SearchDocument, version: DocumentVersion) -> Value {
    let mut doc = json!({
        "id": document.id,
        "sent": version.get(),
        "org_id": document.org_id,
        "workspace_id": document.workspace_id,
        "container_id": document.container_id,
        "kind": document.kind.as_str(),
        "digest": digest(&document.title, &document.text),
        "title": shortened(&document.title),
        "body": shortened(&document.text),
    });
    if document.kind == SearchKind::Card
        && let Some(number) = document.number
    {
        doc["number"] = json!(number);
    }
    doc
}

#[cfg(test)]
mod tests {
    use fvoci_model::ContainerKind;

    use super::super::index::settings;
    use super::*;

    fn card() -> SearchDocument {
        SearchDocument {
            id: "c".to_owned(),
            org_id: "o".to_owned(),
            workspace_id: "w".to_owned(),
            container_id: "b".to_owned(),
            container_kind: ContainerKind::Board,
            container_title: "Board".to_owned(),
            kind: SearchKind::Card,
            title: "제목".to_owned(),
            text: "본문".to_owned(),
            body_end: "본문".len(),
            attachments: Vec::new(),
            number: Some(12),
        }
    }

    #[test]
    fn a_document_has_what_the_index_filters_and_searches_by() {
        let version = crate::search::version::Versions::default().next();
        let doc = source(&card(), version);
        assert_eq!(doc["id"], "c", "the primary key");
        assert_eq!(doc["body"], "본문");
        assert_eq!(doc["digest"], digest("제목", "본문"));
        assert_eq!(doc["sent"], version.get());
        let settings = settings();
        for attribute in settings["filterableAttributes"].as_array().expect("a list") {
            let attribute = attribute.as_str().expect("a name");
            assert!(doc.get(attribute).is_some(), "{attribute} is a member");
        }
        for attribute in settings["searchableAttributes"].as_array().expect("a list") {
            let attribute = attribute.as_str().expect("a name");
            assert!(doc.get(attribute).is_some(), "{attribute} is a member");
        }
    }

    #[test]
    fn a_word_as_long_as_a_body_is_sent_short_and_the_digest_is_of_what_it_was() {
        let version = crate::search::version::Versions::default().next();
        let long = "x".repeat(2_000_000);
        let document = SearchDocument {
            title: format!("{} 제목", "t".repeat(5000)),
            text: format!("앞 {long} 뒤 {long}"),
            ..card()
        };
        let doc = source(&document, version);
        let body = doc["body"].as_str().expect("a body");
        assert_eq!(
            body,
            format!(
                "앞 {} 뒤 {}",
                "x".repeat(MOST_WORD_CHARS),
                "x".repeat(MOST_WORD_CHARS)
            )
        );
        assert_eq!(
            doc["title"].as_str().expect("a title"),
            format!("{} 제목", "t".repeat(MOST_WORD_CHARS))
        );
        assert_eq!(
            doc["digest"],
            digest(&document.title, &document.text),
            "of the title and the text as they are"
        );
    }

    #[test]
    fn text_with_no_run_that_long_is_sent_as_it_is() {
        let text = format!(
            "{} 끝!? {}{}",
            "한".repeat(MOST_WORD_CHARS),
            "a-b ".repeat(5000),
            "-".repeat(MOST_GAP_CHARS - 1)
        );
        assert!(matches!(shortened(&text), Cow::Borrowed(_)));
        assert_eq!(shortened(&text), text);
        assert_eq!(shortened(""), "");
        // A row of letters and digits ends at what is not one, and a row of what is
        // not at a letter.
        let two = format!(
            "{}-{}",
            "y".repeat(MOST_WORD_CHARS + 1),
            "z".repeat(MOST_WORD_CHARS)
        );
        assert_eq!(
            shortened(&two),
            format!(
                "{}-{}",
                "y".repeat(MOST_WORD_CHARS),
                "z".repeat(MOST_WORD_CHARS)
            )
        );
    }

    #[test]
    fn a_run_of_what_is_no_letter_and_no_digit_is_sent_short_as_a_word_is() {
        // What a crop to a number of words keeps whole, as probed on Meilisearch.
        for gap in ["😀", ".", "★", "\n", " ", "_"] {
            let text = format!("alpha {} omega", gap.repeat(300_000));
            let sent = shortened(&text).into_owned();
            assert!(sent.starts_with("alpha "), "{gap:?}");
            assert!(sent.chars().count() <= "alpha ".len() + MOST_GAP_CHARS + "omega".len());
            assert!(
                sent.ends_with("omega"),
                "{gap:?}: the word after it is kept"
            );
        }
        // Prose of a script that has no spaces is a row of letters, and is spared.
        let korean = "가".repeat(MOST_WORD_CHARS);
        assert_eq!(shortened(&korean), korean);
        let table = format!("| {} |\n|{}|", "항목", "-".repeat(MOST_GAP_CHARS - 5));
        assert_eq!(shortened(&table), table);
    }

    #[test]
    fn letters_with_marks_or_joiners_between_them_are_one_word() {
        for unit in ["e\u{0301}", "a\u{20DD}", "x\u{200D}", "x\u{200C}"] {
            let text = format!("alpha {} omega", unit.repeat(MOST_WORD_CHARS));
            let sent = shortened(&text).into_owned();
            assert!(sent.starts_with("alpha "), "{unit:?}");
            assert!(
                sent.chars().count() <= "alpha ".len() + MOST_WORD_CHARS + " omega".len(),
                "{unit:?}: the word is cut"
            );
            assert!(
                sent.ends_with(" omega"),
                "{unit:?}: the word after it is kept"
            );
        }
        // A word of fewer is sent whole.
        let short = "e\u{0301}".repeat(MOST_WORD_CHARS / 2);
        assert_eq!(shortened(&short), short);
    }

    #[test]
    fn only_a_card_carries_a_number() {
        let version = crate::search::version::Versions::default().next();
        let page = SearchDocument {
            kind: SearchKind::Page,
            container_kind: ContainerKind::Wiki,
            ..card()
        };
        assert!(source(&page, version).get("number").is_none());
    }
}
