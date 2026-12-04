//! The search of the cards and pages of a workspace by the letters of their title and
//! body (`blocks.body_text`), for a server without a search server: every word asked
//! for is in the title or in the body, as it is written there, ASCII letters in either
//! case. A word is looked for as text, by position, never as a pattern of `LIKE`: `LIKE`
//! of a long word that almost matches everywhere in a large body takes many times
//! longer than `strpos`.
//! It reads the blocks that have a document ([`crate::search_docs`]), the same
//! ones a search server holds, and answers their identifiers alone, the best first:
//! the caller checks each against what the user reads, as it checks what a search
//! server answers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use fvoci_model::{BlockType, SearchKind};
use unicode_normalization::UnicodeNormalization as _;

use crate::Store;
use crate::db::{Id, Scope, Sql};
use crate::error::StoreError;
use crate::search_docs::select_documents;

/// What a search by the letters asks for.
#[derive(Debug, Clone, Copy)]
pub struct TextSearch<'a> {
    /// The workspace searched.
    pub workspace_id: &'a str,
    /// The boards and wikis of the workspace searched; `None` for all of them.
    pub containers: Option<&'a [String]>,
    /// The one kind asked for, if one is.
    pub kind: Option<SearchKind>,
    /// The words, none empty: each is in the title or the body of what is found.
    pub words: &'a [String],
    /// Set once the statement is sent with time left: a search late after that was
    /// late in the database, and one late before it, for a connection.
    pub begun: &'a AtomicBool,
}

/// What a search for cards by their board-local number (`#12`) asks for.
#[derive(Debug, Clone, Copy)]
pub struct NumberSearch<'a> {
    /// The workspace searched.
    pub workspace_id: &'a str,
    /// The containers of the workspace searched; `None` for all of them.
    pub containers: Option<&'a [String]>,
    /// The card number to match exactly (1 or more).
    pub number: u32,
    /// Set once the statement is sent with time left.
    pub begun: &'a AtomicBool,
}

/// What came of a search by the letters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextFound {
    /// The identifiers of the cards and the pages found, the best first.
    Ids(Vec<String>),
    /// The database did not finish in the time the search had, and was stopped.
    OutOfTime,
}

/// A word as it is looked for: its ASCII letters in lower case, and nothing else
/// changed. It is looked for as text, by position (`strpos`), never as a pattern: no
/// character of it means anything but itself.
fn needle(word: &str) -> String {
    word.to_ascii_lowercase()
}

/// The forms a word is looked for in: composed (NFC), as the server stores text now,
/// and decomposed (NFD), as a title or a body pasted from macOS before that may hold it,
/// where the two differ. A word asked for in either form finds text stored in either.
fn needles(word: &str) -> (String, Option<String>) {
    let composed: String = needle(word).nfc().collect();
    let decomposed: String = composed.nfd().collect();
    let decomposed = (decomposed != composed).then_some(decomposed);
    (composed, decomposed)
}

/// Adds the condition, in parentheses, that the column `column` of `b`, with its ASCII
/// letters in lower case and no other letter changed, holds `word` in one of its
/// [`needles`]. `lower` changes ASCII letters alone under the collation `C`.
fn push_holds(sql: &mut Sql, column: &'static str, word: &str) {
    let (composed, decomposed) = needles(word);
    sql.push("(");
    push_holds_needle(sql, column, composed);
    if let Some(decomposed) = decomposed {
        sql.push(" OR ");
        push_holds_needle(sql, column, decomposed);
    }
    sql.push(")");
}

/// Adds the condition that `column` holds `needle` as it is.
fn push_holds_needle(sql: &mut Sql, column: &'static str, needle: String) {
    sql.push_bind(["strpos(lower(", column, " COLLATE \"C\"), "], needle)
        .push(") > 0");
}

/// The body of `b`, empty where it has none.
const BODY: &str = "COALESCE(b.body_text, '')";
/// The bracketed original filename of an attached file `f`.
const ATTACHMENT_NAME: &str = "('[' || f.original_name || ']')";
/// The extracted searchable text of an attached file `f`.
const ATTACHMENT_TEXT: &str = "f.search_text";

/// Adds the condition that an attached file `f` holds `word` in its filename or extracted text.
fn push_attachment_holds(sql: &mut Sql, word: &str) {
    sql.push("(");
    push_holds(sql, ATTACHMENT_NAME, word);
    sql.push(" OR ");
    push_holds(sql, ATTACHMENT_TEXT, word);
    sql.push(")");
}

/// Adds the condition that every word is in the title, body, or an active (`in_block = true`)
/// attachment of `b` (either directly referenced in `b` or via a live child `attachment` block).
fn push_every_word(sql: &mut Sql, scope: &Scope<'_>, words: &[String]) {
    let same_f_r = scope.same_organization(&[("f", "r")]);
    let same_r_b = scope.same_organization(&[("r", "b")]);
    let same_r_att = scope.same_organization(&[("r", "att")]);
    let same_att_b = scope.same_organization(&[("att", "b")]);
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            sql.push(" AND ");
        }
        sql.push("(");
        push_holds(sql, "b.title", word);
        sql.push(" OR ");
        push_holds(sql, BODY, word);
        sql.push(
            " OR EXISTS (SELECT 1 FROM file_refs AS r \
             JOIN files AS f ON f.container_id = r.container_id AND f.name = r.name",
        );
        sql.push(&same_f_r)
            .push(" WHERE r.block_id = b.id AND r.container_id = b.container_id")
            .push_bind(" AND r.in_block = ", true)
            .push(&same_r_b)
            .push(" AND ");
        push_attachment_holds(sql, word);
        sql.push(
            ") OR EXISTS (SELECT 1 FROM blocks AS att \
             JOIN file_refs AS r ON r.block_id = att.id AND r.container_id = att.container_id",
        );
        sql.push(&same_r_att)
            .push(" JOIN files AS f ON f.container_id = r.container_id AND f.name = r.name")
            .push(&same_f_r)
            .push(" WHERE att.parent_id = b.id AND att.container_id = b.container_id")
            .push_bind(" AND att.type = ", BlockType::Attachment.as_str())
            .push_bind(" AND r.in_block = ", true)
            .push(&same_att_b)
            .push(" AND ");
        push_attachment_holds(sql, word);
        sql.push("))");
    }
}

impl Store {
    /// Up to `limit` cards and pages that `search` finds, past the `offset` best: the
    /// ones whose title holds every word first, then the most recently changed, and
    /// then by identifier, so that a page follows the one before. Stopped at `by`.
    /// Words of which one holds a NUL character find nothing: no text stored holds one.
    /// Words that are empty are none: every text holds one.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails otherwise than by the time.
    pub async fn search_text(
        &self,
        search: &TextSearch<'_>,
        offset: i64,
        limit: i64,
        by: Instant,
    ) -> Result<TextFound, StoreError> {
        let words: Vec<String> = search
            .words
            .iter()
            .filter(|word| !word.is_empty())
            .cloned()
            .collect();
        if words.is_empty() || words.iter().any(|word| word.contains('\0')) {
            return Ok(TextFound::Ids(Vec::new()));
        }
        if search.kind.is_some_and(|kind| kind.block_type().is_none()) {
            return Ok(TextFound::Ids(Vec::new()));
        }
        let search = TextSearch {
            words: &words,
            ..*search
        };
        self.with_conn(async |scope| {
            let sql = statement(scope, &search, offset, limit);
            fetch_ids_by(scope, sql, search.begun, by).await
        })
        .await
    }

    /// Up to `limit` non-template cards of `search.workspace_id` whose `number` equals
    /// `search.number`, past `offset`, most recently changed first then by identifier.
    /// Stopped at `by`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails otherwise than by the time.
    pub async fn search_cards_by_number(
        &self,
        search: &NumberSearch<'_>,
        offset: i64,
        limit: i64,
        by: Instant,
    ) -> Result<TextFound, StoreError> {
        if search.number == 0 {
            return Ok(TextFound::Ids(Vec::new()));
        }
        self.with_conn(async |scope| {
            let sql = number_statement(scope, search, offset, limit);
            fetch_ids_by(scope, sql, search.begun, by).await
        })
        .await
    }
}

/// Runs an identifier-selecting search statement under the deadline `by`, marking
/// `begun` once sent with time remaining.
async fn fetch_ids_by(
    scope: &mut Scope<'_>,
    sql: Sql,
    begun: &AtomicBool,
    by: Instant,
) -> Result<TextFound, StoreError> {
    if Instant::now() < by {
        begun.store(true, Ordering::Release);
    }
    let Some(rows) = scope.fetch_all_by(sql, by).await? else {
        return Ok(TextFound::OutOfTime);
    };
    rows.iter()
        .map(|row| row.id(0))
        .collect::<Result<Vec<String>, StoreError>>()
        .map(TextFound::Ids)
}

/// The statement of [`Store::search_cards_by_number`].
fn number_statement(scope: &Scope<'_>, search: &NumberSearch<'_>, offset: i64, limit: i64) -> Sql {
    let mut sql = select_documents(scope, "b.id");
    sql.push_bind(" AND bo.workspace_id = ", Id(search.workspace_id));
    if let Some(containers) = search.containers {
        sql.push(" AND b.container_id IN (")
            .bind_list(containers.iter().map(|id| Id(id)))
            .push(")");
    }
    sql.push_bind(" AND b.type = ", BlockType::Card.as_str())
        .push_bind(" AND b.number = ", i64::from(search.number))
        .push(" ORDER BY b.updated_at DESC, b.id")
        .push_bind(" LIMIT ", limit)
        .push_bind(" OFFSET ", offset);
    sql
}

/// The statement of [`Store::search_text`].
fn statement(scope: &Scope<'_>, search: &TextSearch<'_>, offset: i64, limit: i64) -> Sql {
    let mut sql = select_documents(scope, "b.id");
    sql.push_bind(" AND bo.workspace_id = ", Id(search.workspace_id));
    if let Some(containers) = search.containers {
        sql.push(" AND b.container_id IN (")
            .bind_list(containers.iter().map(|id| Id(id)))
            .push(")");
    }
    if let Some(block_type) = search.kind.and_then(SearchKind::block_type) {
        sql.push_bind(" AND b.type = ", block_type.as_str().to_owned());
    }
    sql.push(" AND ");
    push_every_word(&mut sql, scope, search.words);
    sql.push(" ORDER BY CASE WHEN ");
    push_title_holds_every_word(&mut sql, search.words);
    sql.push(" THEN 0 ELSE 1 END, b.updated_at DESC, b.id")
        .push_bind(" LIMIT ", limit)
        .push_bind(" OFFSET ", offset);
    sql
}

/// Adds the condition that the title holds every word.
fn push_title_holds_every_word(sql: &mut Sql, words: &[String]) {
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            sql.push(" AND ");
        }
        push_holds(sql, "b.title", word);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_looked_for_as_it_is_with_its_ascii_letters_in_lower_case() {
        assert_eq!(needle("환불"), "환불");
        assert_eq!(needle("100%"), "100%");
        assert_eq!(needle(r"A_b\C"), r"a_b\c");
        assert_eq!(needle("ÉTÉ API"), "ÉtÉ api");
    }

    #[test]
    fn a_word_is_looked_for_composed_and_decomposed() {
        let composed = "환불";
        let decomposed = "\u{1112}\u{116A}\u{11AB}\u{1107}\u{116E}\u{11AF}";
        let both = (composed.to_owned(), Some(decomposed.to_owned()));
        assert_eq!(needles(composed), both, "asked for in NFC");
        assert_eq!(needles(decomposed), both, "asked for in NFD");
        assert_eq!(needles("API"), ("api".to_owned(), None), "one form only");
    }
}
