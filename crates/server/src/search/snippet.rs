//! The piece of a body a search in the database shows: about [`SNIPPET_CHARS`]
//! characters around the first place a word asked for is, in stretches, every place
//! of every word in it marked as matched. Words are found as the database finds them:
//! by their letters, ASCII letters in either case.

use std::ops::Range;

use fvoci_model::SnippetPart;
use fvoci_store::{SearchAttachmentRange, SearchDocument};

/// About how many characters a snippet shows, as many as a search server shows.
const SNIPPET_CHARS: usize = 160;
/// How many characters of the text before the first match a snippet shows, at most.
const BEFORE_CHARS: usize = 40;
/// Minimum body characters kept after a `[filename] …` prefix on deep attachment matches.
const MIN_ATTACHMENT_EXCERPT_CHARS: usize = 40;

/// Builds a database-search snippet for `document`, preferring matches in its own body and
/// otherwise showing `[filename] …matched excerpt…` for the first matching attachment.
pub(super) fn snippet_for_document(
    document: &SearchDocument,
    words: &[String],
) -> Vec<SnippetPart> {
    if document.attachments.is_empty() {
        return snippet(&document.text, words);
    }
    let folded_words = fold_words(words);
    let body = document.body_text();
    if !body.is_empty()
        && !folded_words.is_empty()
        && first_match(&body.to_ascii_lowercase(), &folded_words).is_some()
    {
        return snippet(body, words);
    }
    if !folded_words.is_empty() {
        for att in &document.attachments {
            if let Some(segment) = document.text.get(att.start..att.end)
                && let Some(first) = first_match(&segment.to_ascii_lowercase(), &folded_words)
            {
                return attachment_snippet(segment, att, &folded_words, first);
            }
        }
    }
    if body.is_empty() {
        snippet(&document.text, words)
    } else {
        snippet(body, words)
    }
}

/// Ensures an `OpenSearch` or Meilisearch snippet that matched inside an attachment always
/// carries the `[filename]` prefix (`[filename] …excerpt…` when cropped deep inside the
/// file), while leaving body snippets untouched.
pub(super) fn decorate_engine_snippet(
    document: &SearchDocument,
    parts: Vec<SnippetPart>,
    query_text: &str,
) -> Vec<SnippetPart> {
    if document.attachments.is_empty() || parts.is_empty() {
        return parts;
    }
    let (plain, first_match_offset) = flatten_parts(&parts);
    let (lead_ellipsis, without_lead) = plain
        .strip_prefix('…')
        .map_or((0, plain.as_str()), |rest| ('…'.len_utf8(), rest));
    let core = without_lead.strip_suffix('…').unwrap_or(without_lead);

    if !core.is_empty()
        && let Some(found_at) = document.text.find(core)
    {
        let match_pos = match first_match_offset {
            Some(off) => found_at.saturating_add(off.saturating_sub(lead_ellipsis)),
            None => found_at,
        };
        if match_pos < document.body_end {
            return parts;
        }
        if let Some(att) = document
            .attachments
            .iter()
            .find(|att| att.start <= match_pos && match_pos < att.end)
        {
            return decorate_located_attachment(
                document,
                parts,
                att,
                found_at,
                core.len(),
                query_text,
            );
        }
        return parts;
    }

    decorate_fallback_attachment(document, parts, &plain, query_text)
}

fn decorate_located_attachment(
    document: &SearchDocument,
    parts: Vec<SnippetPart>,
    att: &SearchAttachmentRange,
    found_at: usize,
    core_len: usize,
    query_text: &str,
) -> Vec<SnippetPart> {
    let starts_before = found_at < att.start;
    let starts_in_header = found_at > att.start && found_at < att.content_start;
    let crosses_end = found_at.saturating_add(core_len) > att.end;
    if starts_before || starts_in_header || crosses_end {
        let terms = matched_or_query_terms(&parts, query_text);
        if let Some(segment) = document.text.get(att.start..att.end) {
            let first = first_match(&segment.to_ascii_lowercase(), &terms).unwrap_or(0..0);
            return attachment_snippet(segment, att, &terms, first);
        }
    }
    if found_at == att.start || att.name.is_empty() {
        return parts;
    }
    let needs_ellipsis = found_at > att.content_start;
    let already_has_ellipsis = parts
        .first()
        .is_some_and(|first| !first.matched && first.text.starts_with('…'));
    let prefix = if needs_ellipsis && !already_has_ellipsis {
        format!("[{}] …", att.name)
    } else {
        format!("[{}] ", att.name)
    };
    prepend_plain(parts, &prefix)
}

fn decorate_fallback_attachment(
    document: &SearchDocument,
    parts: Vec<SnippetPart>,
    plain: &str,
    query_text: &str,
) -> Vec<SnippetPart> {
    let terms = matched_or_query_terms(&parts, query_text);
    if terms.is_empty() || first_match(&document.body_text().to_ascii_lowercase(), &terms).is_some()
    {
        return parts;
    }
    for att in &document.attachments {
        if att.name.is_empty() {
            continue;
        }
        let Some(segment) = document.text.get(att.start..att.end) else {
            continue;
        };
        if first_match(&segment.to_ascii_lowercase(), &terms).is_some() {
            let label = format!("[{}]", att.name);
            if plain.starts_with(&label) {
                return parts;
            }
            let already_has_ellipsis = parts
                .first()
                .is_some_and(|first| !first.matched && first.text.starts_with('…'));
            let prefix = if already_has_ellipsis {
                format!("[{}] ", att.name)
            } else {
                format!("[{}] …", att.name)
            };
            return prepend_plain(parts, &prefix);
        }
    }
    parts
}

fn attachment_snippet(
    segment: &str,
    att: &SearchAttachmentRange,
    folded_words: &[String],
    first: Range<usize>,
) -> Vec<SnippetPart> {
    let folded = segment.to_ascii_lowercase();
    let content_rel = att
        .content_start
        .saturating_sub(att.start)
        .min(segment.len());
    let raw_start = back_by_chars(segment, first.start, BEFORE_CHARS);
    let mut parts = Vec::new();
    let (win_start, win_end) = if raw_start <= content_rel || att.name.is_empty() {
        let end = forward_by_chars(segment, 0, SNIPPET_CHARS)
            .max(first.end)
            .min(segment.len());
        (0, end)
    } else {
        let prefix = format!("[{}] …", att.name);
        let budget = SNIPPET_CHARS
            .saturating_sub(prefix.chars().count())
            .max(MIN_ATTACHMENT_EXCERPT_CHARS);
        let start = raw_start.max(content_rel);
        let end = forward_by_chars(segment, start, budget)
            .max(first.end)
            .min(segment.len());
        push(&mut parts, &prefix, Stretch::Plain);
        (start, end)
    };
    let mut at = win_start;
    for found in places(&folded, folded_words, win_start..win_end) {
        let shown = found.start.max(at)..found.end.min(win_end);
        if shown.is_empty() {
            continue;
        }
        push(&mut parts, &segment[at..shown.start], Stretch::Plain);
        push(&mut parts, &segment[shown.clone()], Stretch::Matched);
        at = shown.end;
    }
    push(&mut parts, &segment[at..win_end], Stretch::Plain);
    if win_end < segment.len() {
        push(&mut parts, "…", Stretch::Plain);
    }
    parts
}

fn fold_words(words: &[String]) -> Vec<String> {
    words
        .iter()
        .filter(|word| !word.is_empty())
        .map(|word| word.to_ascii_lowercase())
        .collect()
}

fn first_match(folded: &str, folded_words: &[String]) -> Option<Range<usize>> {
    folded_words
        .iter()
        .filter_map(|word| folded.find(word.as_str()).map(|at| at..at + word.len()))
        .min_by_key(|place| place.start)
}

fn flatten_parts(parts: &[SnippetPart]) -> (String, Option<usize>) {
    let mut plain = String::new();
    let mut first_match_offset = None;
    for part in parts {
        if part.matched && first_match_offset.is_none() {
            first_match_offset = Some(plain.len());
        }
        plain.push_str(&part.text);
    }
    (plain, first_match_offset)
}

fn matched_or_query_terms(parts: &[SnippetPart], query_text: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for part in parts {
        if part.matched {
            let folded = part.text.to_ascii_lowercase();
            if !folded.is_empty() && !terms.contains(&folded) {
                terms.push(folded);
            }
        }
    }
    if terms.is_empty() {
        for word in query_text.split_whitespace() {
            let folded = word.to_ascii_lowercase();
            if !folded.is_empty() && !terms.contains(&folded) {
                terms.push(folded);
            }
        }
    }
    terms
}

fn prepend_plain(mut parts: Vec<SnippetPart>, prefix: &str) -> Vec<SnippetPart> {
    if prefix.is_empty() {
        return parts;
    }
    if let Some(first) = parts.first_mut()
        && !first.matched
    {
        first.text.insert_str(0, prefix);
    } else {
        parts.insert(
            0,
            SnippetPart {
                text: prefix.to_owned(),
                matched: false,
            },
        );
    }
    parts
}

/// The snippet of `text` for `words`: the stretches of about [`SNIPPET_CHARS`]
/// characters from a little before the first word found, or from the start where none
/// is (the words were in the title). Empty for an empty text.
pub(super) fn snippet(text: &str, words: &[String]) -> Vec<SnippetPart> {
    // ASCII letters in lower case keep every byte where it is, and only those letters
    // change: a place found in the folded text is the same place in the text, on the
    // boundaries of its characters.
    let folded = text.to_ascii_lowercase();
    let words = fold_words(words);
    let first = first_match(&folded, &words);
    let start = back_by_chars(
        text,
        first.as_ref().map_or(0, |found| found.start),
        BEFORE_CHARS,
    );
    let end = forward_by_chars(text, start, SNIPPET_CHARS).max(
        // A word longer than the snippet is shown whole.
        first.map_or(0, |found| found.end),
    );
    let mut parts: Vec<SnippetPart> = Vec::new();
    let mut at = start;
    for found in places(&folded, &words, start..end) {
        let shown = found.start.max(at)..found.end.min(end);
        if shown.is_empty() {
            continue;
        }
        push(&mut parts, &text[at..shown.start], Stretch::Plain);
        push(&mut parts, &text[shown.clone()], Stretch::Matched);
        at = shown.end;
    }
    push(&mut parts, &text[at..end], Stretch::Plain);
    parts
}

/// Whether a stretch matched a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stretch {
    Plain,
    Matched,
}

/// Adds a stretch, unless it is empty, coalescing adjacent stretches of the same kind.
fn push(parts: &mut Vec<SnippetPart>, text: &str, stretch: Stretch) {
    if text.is_empty() {
        return;
    }
    let matched = stretch == Stretch::Matched;
    if let Some(last) = parts.last_mut()
        && last.matched == matched
    {
        last.text.push_str(text);
        return;
    }
    parts.push(SnippetPart {
        text: text.to_owned(),
        matched,
    });
}

/// Every place of every word of `words` in `folded` that begins within `within`, in
/// byte offsets, in order, the places that overlap or touch one another made one. The
/// text past `within` is not looked through.
fn places(folded: &str, words: &[String], within: Range<usize>) -> Vec<Range<usize>> {
    let mut places: Vec<Range<usize>> = Vec::new();
    for word in words {
        places.extend(
            folded[within.start..]
                .match_indices(word.as_str())
                .map(|(at, found)| within.start + at..within.start + at + found.len())
                .take_while(|place| place.start < within.end),
        );
    }
    places.sort_unstable_by_key(|place| (place.start, place.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(places.len());
    for place in places {
        match merged.last_mut() {
            Some(last) if place.start <= last.end => last.end = last.end.max(place.end),
            _ => merged.push(place),
        }
    }
    merged
}

/// The byte offset `chars` characters before `at` in `text`, or its start.
fn back_by_chars(text: &str, at: usize, chars: usize) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .nth(chars.saturating_sub(1))
        .map_or(0, |(offset, _)| offset)
}

/// The byte offset `chars` characters after `at` in `text`, or its end.
fn forward_by_chars(text: &str, at: usize, chars: usize) -> usize {
    text[at..]
        .char_indices()
        .nth(chars)
        .map_or(text.len(), |(offset, _)| at + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    fn shown(parts: &[SnippetPart]) -> Vec<(&str, bool)> {
        parts
            .iter()
            .map(|part| (part.text.as_str(), part.matched))
            .collect()
    }

    #[test]
    fn every_place_of_every_word_is_marked() {
        let parts = snippet(
            "결제 후 환불규정을 따라 환불한다",
            &words(&["환불", "따라"]),
        );
        assert_eq!(
            shown(&parts),
            [
                ("결제 후 ", false),
                ("환불", true),
                ("규정을 ", false),
                ("따라", true),
                (" ", false),
                ("환불", true),
                ("한다", false),
            ]
        );
    }

    #[test]
    fn ascii_letters_match_in_either_case_and_no_other_letter_does() {
        let parts = snippet("The API and the api. Été", &words(&["api", "été"]));
        assert_eq!(
            shown(&parts),
            [
                ("The ", false),
                ("API", true),
                (" and the ", false),
                ("api", true),
                (". Été", false),
            ]
        );
    }

    #[test]
    fn words_that_overlap_are_one_stretch() {
        let parts = snippet("환불규정", &words(&["환불규", "불규정"]));
        assert_eq!(shown(&parts), [("환불규정", true)]);
    }

    #[test]
    fn a_long_body_is_shown_around_its_first_match_on_character_boundaries() {
        let text = format!("{}환불{}", "가".repeat(500), "😀".repeat(500));
        let parts = snippet(&text, &words(&["환불"]));
        let all: String = parts.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(all.chars().count(), SNIPPET_CHARS);
        assert_eq!(parts[0].text, "가".repeat(BEFORE_CHARS));
        assert_eq!(shown(&parts)[1], ("환불", true));
        assert_eq!(parts[2].text, "😀".repeat(SNIPPET_CHARS - BEFORE_CHARS - 2));
    }

    #[test]
    fn a_match_at_either_end_and_none_at_all() {
        assert_eq!(shown(&snippet("환불", &words(&["환불"]))), [("환불", true)]);
        assert_eq!(
            shown(&snippet("규정 환불", &words(&["환불"]))),
            [("규정 ", false), ("환불", true)]
        );
        let text = "😀".repeat(200);
        let parts = snippet(&text, &words(&["제목에만"]));
        assert_eq!(parts.len(), 1);
        assert!(!parts[0].matched);
        assert_eq!(parts[0].text.chars().count(), SNIPPET_CHARS);
        assert_eq!(snippet("", &words(&["환불"])), []);
    }

    #[test]
    fn a_word_longer_than_the_snippet_is_shown_whole() {
        let long = "나".repeat(SNIPPET_CHARS + 10);
        let text = format!("{}{long}", "가".repeat(100));
        let parts = snippet(&text, &words(&[&long]));
        assert_eq!(shown(&parts)[1], (long.as_str(), true));
        assert_eq!(parts.len(), 2);
    }

    fn doc_with_attachment(body: &str, name: &str, extracted: &str) -> SearchDocument {
        let mut text = body.to_owned();
        let body_end = text.len();
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        let start = text.len();
        text.push('[');
        text.push_str(name);
        text.push(']');
        let content_start = if extracted.is_empty() {
            text.len()
        } else {
            text.push(' ');
            let at = text.len();
            text.push_str(extracted);
            at
        };
        let end = text.len();
        SearchDocument {
            id: "c1".to_owned(),
            org_id: "o1".to_owned(),
            workspace_id: "w1".to_owned(),
            container_id: "b1".to_owned(),
            container_kind: fvoci_model::ContainerKind::Board,
            container_title: "Board".to_owned(),
            kind: fvoci_model::SearchKind::Card,
            title: "카드".to_owned(),
            text,
            body_end,
            attachments: vec![SearchAttachmentRange {
                name: name.to_owned(),
                start,
                content_start,
                end,
            }],
            number: Some(1),
        }
    }

    #[test]
    fn deep_attachment_match_in_db_search_shows_filename_and_ellipsis() {
        let deep_body = format!(
            "{}비밀조항 설명 {}",
            "서문 ".repeat(400),
            "후문 ".repeat(400)
        );
        let doc = doc_with_attachment("카드 본문", "계약서.hwpx", &deep_body);
        let parts = snippet_for_document(&doc, &words(&["비밀조항"]));
        let joined: String = parts.iter().map(|p| p.text.as_str()).collect();
        assert!(
            joined.starts_with("[계약서.hwpx] …"),
            "deep match must carry filename prefix: {joined:?}"
        );
        assert!(
            parts.iter().any(|p| p.matched && p.text == "비밀조항"),
            "matched word must be highlighted: {parts:?}"
        );
    }

    #[test]
    fn filename_match_in_db_search_highlights_within_filename() {
        let doc = doc_with_attachment("본문", "연간예산안.pdf", "");
        let parts = snippet_for_document(&doc, &words(&["예산안"]));
        assert_eq!(
            shown(&parts),
            [("[연간", false), ("예산안", true), (".pdf]", false)]
        );
    }

    #[test]
    fn engine_snippets_cropped_deep_inside_attachment_get_filename_prefix() {
        let deep_body = format!(
            "{}제10조 핵심조항 안내 {}",
            "가".repeat(500),
            "나".repeat(500)
        );
        let doc = doc_with_attachment("카드 본문", "규정집.hwp", &deep_body);

        // OpenSearch cropped fragment without leading ellipsis.
        let os_parts = vec![
            SnippetPart {
                text: "가가제10조 ".to_owned(),
                matched: false,
            },
            SnippetPart {
                text: "핵심조항".to_owned(),
                matched: true,
            },
            SnippetPart {
                text: " 안내 나나".to_owned(),
                matched: false,
            },
        ];
        let opensearch_parts = decorate_engine_snippet(&doc, os_parts, "핵심조항");
        let opensearch_text: String = opensearch_parts.iter().map(|p| p.text.as_str()).collect();
        assert!(
            opensearch_text.starts_with("[규정집.hwp] …가가제10조 "),
            "OpenSearch deep snippet gets prefix: {opensearch_text:?}"
        );

        // Meilisearch cropped fragment already starting with `…`.
        let ms_parts = vec![
            SnippetPart {
                text: "…가가제10조 ".to_owned(),
                matched: false,
            },
            SnippetPart {
                text: "핵심조항".to_owned(),
                matched: true,
            },
            SnippetPart {
                text: " 안내 나나…".to_owned(),
                matched: false,
            },
        ];
        let meili_parts = decorate_engine_snippet(&doc, ms_parts, "핵심조항");
        let meili_text: String = meili_parts.iter().map(|p| p.text.as_str()).collect();
        assert!(
            meili_text.starts_with("[규정집.hwp] …가가제10조 "),
            "Meilisearch deep snippet avoids double ellipsis: {meili_text:?}"
        );
    }

    #[test]
    fn engine_snippet_matching_body_does_not_add_attachment_prefix() {
        let doc = doc_with_attachment("카드 본문의 환불 안내", "규정집.hwp", "다른 내용");
        let body_parts = vec![
            SnippetPart {
                text: "카드 본문의 ".to_owned(),
                matched: false,
            },
            SnippetPart {
                text: "환불".to_owned(),
                matched: true,
            },
            SnippetPart {
                text: " 안내".to_owned(),
                matched: false,
            },
        ];
        let decorated = decorate_engine_snippet(&doc, body_parts.clone(), "환불");
        assert_eq!(decorated, body_parts);
    }

    fn doc_with_attachments(body: &str, items: &[(&str, &str)]) -> SearchDocument {
        let mut text = body.to_owned();
        let body_end = text.len();
        let mut attachments = Vec::with_capacity(items.len());
        for &(name, extracted) in items {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            let start = text.len();
            text.push('[');
            text.push_str(name);
            text.push(']');
            let content_start = if extracted.is_empty() {
                text.len()
            } else {
                text.push(' ');
                let at = text.len();
                text.push_str(extracted);
                at
            };
            let end = text.len();
            attachments.push(SearchAttachmentRange {
                name: name.to_owned(),
                start,
                content_start,
                end,
            });
        }
        SearchDocument {
            id: "c1".to_owned(),
            org_id: "o1".to_owned(),
            workspace_id: "w1".to_owned(),
            container_id: "b1".to_owned(),
            container_kind: fvoci_model::ContainerKind::Board,
            container_title: "Board".to_owned(),
            kind: fvoci_model::SearchKind::Card,
            title: "카드".to_owned(),
            text,
            body_end,
            attachments,
            number: Some(1),
        }
    }

    #[test]
    fn engine_snippet_crossing_into_next_attachment_is_clamped_to_matched_attachment() {
        let doc = doc_with_attachments(
            "카드 본문",
            &[
                ("첫째.hwpx", "앞부분 내용 특약조항 끝"),
                ("둘째.hwp", "다른파일비밀내용"),
            ],
        );
        // Engine excerpt starts inside attachment A's content and spills past att.end into B.
        let spilled = vec![
            SnippetPart {
                text: "내용 ".to_owned(),
                matched: false,
            },
            SnippetPart {
                text: "특약조항".to_owned(),
                matched: true,
            },
            SnippetPart {
                text: " 끝\n\n[둘째.hwp] 다른파일비밀내용".to_owned(),
                matched: false,
            },
        ];
        let decorated = decorate_engine_snippet(&doc, spilled, "특약조항");
        let joined: String = decorated.iter().map(|p| p.text.as_str()).collect();
        assert!(
            joined.starts_with("[첫째.hwpx] "),
            "must display under matched attachment A: {joined:?}"
        );
        assert!(
            joined.contains("특약조항"),
            "must preserve matched text: {joined:?}"
        );
        assert!(
            !joined.contains("둘째.hwp") && !joined.contains("다른파일비밀내용"),
            "must never leak attachment B text under attachment A: {joined:?}"
        );
    }

    #[test]
    fn engine_snippet_starting_mid_filename_rebuilds_without_duplicating_filename() {
        let doc = doc_with_attachment("본문", "연간예산안_2026.hwpx", "핵심조항 상세 설명");
        // Engine excerpt starts mid-filename (`2026.hwpx] 핵심조항`).
        let mid_name_body_match = vec![
            SnippetPart {
                text: "2026.hwpx] ".to_owned(),
                matched: false,
            },
            SnippetPart {
                text: "핵심조항".to_owned(),
                matched: true,
            },
            SnippetPart {
                text: " 상세".to_owned(),
                matched: false,
            },
        ];
        let rebuilt = decorate_engine_snippet(&doc, mid_name_body_match, "핵심조항");
        let joined: String = rebuilt.iter().map(|p| p.text.as_str()).collect();
        assert!(
            joined.starts_with("[연간예산안_2026.hwpx] 핵심조항"),
            "must rebuild cleanly from attachment boundary: {joined:?}"
        );
        assert_eq!(
            joined.matches("2026.hwpx]").count(),
            1,
            "must never partially duplicate filename: {joined:?}"
        );

        // Filename-only attachment where engine excerpt starts inside the filename itself.
        let pdf_doc = doc_with_attachment("본문", "연간예산안.pdf", "");
        let mid_filename_only = vec![
            SnippetPart {
                text: "예산안".to_owned(),
                matched: true,
            },
            SnippetPart {
                text: ".pdf]".to_owned(),
                matched: false,
            },
        ];
        let rebuilt_pdf = decorate_engine_snippet(&pdf_doc, mid_filename_only, "예산안");
        assert_eq!(
            shown(&rebuilt_pdf),
            [("[연간", false), ("예산안", true), (".pdf]", false)]
        );
    }
}
