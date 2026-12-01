//! The block cache of a held document against a fresh reading of its state: after
//! every update taken in place, what the cache counts block by block (the size of the
//! body, its nodes, its board views, its files) is what projecting the whole document,
//! opened from its state bytes, counts; and what the take did is what taking the update
//! on a copy does.
//!
//! The edits are made from a seed, the same on every run: blocks of every kind put in
//! and deleted, texts typed into and cut, paragraphs split and merged, attributes
//! written, what a repair deletes or mends, edits of two editors merged, and updates
//! that are refused before or after they change the document.

mod support;

use std::sync::Arc;

use fvoci_collab::testing::{Editor, cached_totals};
use fvoci_collab::{
    BodyDoc, BodyTakeError, FIELD, UpdateLimits, from_state, state_counts, take_update,
};
use fvoci_model::Body;
use serde_json::Value;
use support::random::{self, Random};
use support::{ROOMY, body_of};
use yrs::types::Attrs;
use yrs::types::text::YChange;
use yrs::updates::decoder::Decode as _;
use yrs::{
    Any, ClientID, Doc, OffsetKind, Options, Out, ReadTxn as _, Text as _, Transact as _,
    TransactionMut, Update, Xml as _, XmlElementPrelim, XmlElementRef, XmlFragment as _,
    XmlFragmentRef, XmlOut, XmlTextPrelim, XmlTextRef,
};

/// How many updates each seed sends.
const STEPS: usize = 64;

/// The seeds the edits are made from.
const SEEDS: [u64; 4] = [3, 17, 101, 9_001];

/// Identifiers in the form a body holds them, for mentions, references and views.
const IDS: [&str; 3] = [
    "01930000-0000-7000-8000-00000000c001",
    "01930000-0000-7000-8000-00000000c002",
    "01930000-0000-7000-8000-00000000c003",
];

/// A document held as the worker holds it: with its state and how many changes it has.
struct Held {
    doc: BodyDoc,
    state: Vec<u8>,
    changes: u64,
}

/// The JSON of a body, as it is stored.
fn json_bytes(body: Option<&Body>) -> Option<Vec<u8>> {
    body.map(|body| serde_json::to_vec(body.document()).expect("a body is JSON"))
}

/// The nodes of a JSON node and all it holds.
fn nodes_of(node: &Value) -> u64 {
    1 + node["content"]
        .as_array()
        .map_or(0, |children| children.iter().map(nodes_of).sum())
}

/// Asserts that `doc` is the document of `state` and projects as a fresh, whole
/// reading of `state` does, and that what its cache counts, if it carries one, is what
/// that reading counts. Gives whether it carries one.
#[must_use]
fn assert_as_read_fresh(doc: &BodyDoc, state: &[u8], context: &str) -> bool {
    assert!(
        doc.state() == state,
        "{context}: the held document is its state"
    );
    let fresh = from_state(state, &ROOMY).expect("the state opens");
    assert_eq!(
        (fresh.repair.deleted, fresh.repair.mended),
        (0, 0),
        "{context}: the state opens without a repair"
    );
    let body = fresh.repair.body.as_ref();
    assert_eq!(
        json_bytes(doc.body().expect("the held document projects").as_ref()),
        json_bytes(body),
        "{context}: the body"
    );
    let views = body.map_or(0, |body| {
        u64::try_from(body.board_view_count()).expect("fits")
    });
    assert_eq!(doc.board_views(), views, "{context}: board_views");
    let files: Vec<String> =
        body.map_or_default(|body| body.file_ids().into_iter().map(str::to_owned).collect());
    assert_eq!(doc.file_ids(), files, "{context}: file_ids");
    let Some(totals) = cached_totals(doc) else {
        return false;
    };
    assert_eq!(
        totals.body_bytes,
        json_bytes(body).map(|bytes| bytes.len()),
        "{context}: body_bytes"
    );
    if let Some(body) = body {
        assert_eq!(
            1 + totals.nodes,
            nodes_of(body.document()),
            "{context}: node count"
        );
    }
    assert_eq!(totals.board_views, views, "{context}: cached board views");
    true
}

/// What became of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Taken as it was.
    Taken,
    /// Taken, and the document repaired.
    Repaired,
    /// Refused before it changed the document.
    Untouched,
    /// Refused after it changed the document, which was opened again from its state.
    Dirty,
}

/// Takes `update` into `held` in place, and on a copy of its state as a reference:
/// asserts both take or refuse it alike, and that the cache counts what a fresh
/// reading does after it.
fn take(held: Held, update: &[u8], limits: &UpdateLimits, context: &str) -> (Held, Outcome) {
    let reference = from_state(&held.state, &ROOMY)
        .expect("the state opens")
        .doc;
    let expected = take_update(&reference, update, limits);
    let before = cached_totals(&held.doc);
    let Held {
        doc,
        state,
        changes,
    } = held;
    match (doc.take_in_place(None, changes, update, limits), expected) {
        (Ok(got), Ok(expected)) => {
            let state = got.state.unwrap_or_else(|| got.doc.state());
            assert!(state == expected.state, "{context}: the state");
            assert_eq!(got.state_bytes, state.len(), "{context}: state_bytes");
            assert_eq!(got.changes, expected.changes, "{context}: changes");
            assert_eq!(
                (got.repair.deleted, got.repair.mended),
                (expected.repair.deleted, expected.repair.mended),
                "{context}: what the repair did"
            );
            assert_eq!(
                got.repair.update, expected.repair.update,
                "{context}: the repair"
            );
            assert!(
                assert_as_read_fresh(&got.doc, &state, context),
                "{context}: a document taken in place carries its cache"
            );
            let outcome = if got.repair.deleted + got.repair.mended > 0 {
                Outcome::Repaired
            } else {
                Outcome::Taken
            };
            let held = Held {
                doc: got.doc,
                state,
                changes: got.changes,
            };
            (held, outcome)
        }
        (Err(BodyTakeError::Untouched { doc, error }), Err(expected)) => {
            assert_eq!(error, expected, "{context}: the refusal");
            assert!(doc.state() == state, "{context}: untouched");
            assert_eq!(
                cached_totals(&doc),
                before,
                "{context}: the cache as it was"
            );
            (
                Held {
                    doc,
                    state,
                    changes,
                },
                Outcome::Untouched,
            )
        }
        (Err(BodyTakeError::Dirty(error)), Err(expected)) => {
            assert_eq!(error, expected, "{context}: the refusal");
            // As the worker restores a document from its checkpoint.
            let opened = BodyDoc::from_state(&state, &ROOMY).expect("the checkpoint opens");
            assert!(
                assert_as_read_fresh(&opened.doc, &state, context),
                "{context}: an opened document carries its cache"
            );
            let held = Held {
                doc: opened.doc,
                state,
                changes,
            };
            (held, Outcome::Dirty)
        }
        (got, expected) => panic!("{context}: taken {got:?}, on a copy {expected:?}"),
    }
}

/// An editor's document of `client` that holds `state`.
fn editor(state: &[u8], client: u64) -> Doc {
    let doc = Doc::with_options(Options {
        offset_kind: OffsetKind::Utf16,
        skip_gc: true,
        ..Options::with_client_id(ClientID::new(client))
    });
    doc.get_or_insert_xml_fragment(FIELD);
    doc.transact_mut()
        .apply_update(Update::decode_v1(state).expect("a state"))
        .expect("the state applies");
    doc
}

/// What `client` sends after `edit` changed the root of its copy of `state`.
fn edited(
    state: &[u8],
    client: u64,
    edit: impl FnOnce(&mut TransactionMut<'_>, &XmlFragmentRef),
) -> Vec<u8> {
    let doc = editor(state, client);
    let before = doc.transact().state_vector();
    {
        let root = doc.get_or_insert_xml_fragment(FIELD);
        let mut txn = doc.transact_mut();
        edit(&mut txn, &root);
    }
    doc.transact().encode_diff_v1(&before)
}

/// A mark with no attributes, as an editor writes one.
fn mark(name: &str) -> Attrs {
    Attrs::from([(Arc::from(name), Any::Map(Arc::default()))])
}

/// A paragraph of `text` at `at`, with what may stand in a line after it.
fn paragraph(txn: &mut TransactionMut<'_>, parent: &impl yrs::XmlFragment, at: u32, text: &str) {
    let paragraph = parent.insert(txn, at, XmlElementPrelim::empty("paragraph"));
    paragraph.push_back(txn, XmlTextPrelim::new(text));
}

/// Puts a block of kind `kind` at `at` in the root: one of every kind a body has.
fn put_block(
    txn: &mut TransactionMut<'_>,
    root: &XmlFragmentRef,
    at: u32,
    kind: usize,
    seq: usize,
) {
    let id = IDS[seq % IDS.len()];
    match kind % 14 {
        0 => {
            let line = root.insert(txn, at, XmlElementPrelim::empty("paragraph"));
            let text = line.push_back(txn, XmlTextPrelim::new(format!("line {seq} ")));
            text.format(txn, 0, 4, mark("bold"));
            let mention = line.push_back(txn, XmlElementPrelim::empty("mention"));
            mention.insert_attribute(txn, "userId", id);
            let reference = line.push_back(txn, XmlElementPrelim::empty("reference"));
            reference.insert_attribute(txn, "id", id);
            let math = line.push_back(txn, XmlElementPrelim::empty("inlineMath"));
            math.insert_attribute(txn, "latex", "x^2");
        }
        1 => {
            let heading = root.insert(txn, at, XmlElementPrelim::empty("heading"));
            heading.insert_attribute(txn, "level", i64::try_from(seq % 3 + 1).expect("1 to 3"));
            heading.push_back(txn, XmlTextPrelim::new(format!("heading {seq}")));
        }
        2 => {
            let list = root.insert(txn, at, XmlElementPrelim::empty("bulletList"));
            let item = list.push_back(txn, XmlElementPrelim::empty("listItem"));
            paragraph(txn, &item, 0, &format!("entry {seq}"));
            let inner = item.push_back(txn, XmlElementPrelim::empty("orderedList"));
            inner.insert_attribute(txn, "start", 3_i64);
            let entry = inner.push_back(txn, XmlElementPrelim::empty("listItem"));
            paragraph(txn, &entry, 0, "inner");
        }
        3 => {
            let list = root.insert(txn, at, XmlElementPrelim::empty("taskList"));
            let item = list.push_back(txn, XmlElementPrelim::empty("taskItem"));
            item.insert_attribute(txn, "checked", seq.is_multiple_of(2));
            paragraph(txn, &item, 0, &format!("task {seq}"));
        }
        4 => {
            let quote = root.insert(txn, at, XmlElementPrelim::empty("blockquote"));
            paragraph(txn, &quote, 0, "quoted");
            let image = quote.push_back(txn, XmlElementPrelim::empty("image"));
            image.insert_attribute(txn, "fileId", format!("quoted-{}.png", seq % 3));
        }
        5 => {
            let code = root.insert(txn, at, XmlElementPrelim::empty("codeBlock"));
            code.insert_attribute(txn, "language", "rust");
            code.push_back(txn, XmlTextPrelim::new("fn main() {}"));
        }
        6 => {
            root.insert(txn, at, XmlElementPrelim::empty("horizontalRule"));
        }
        7 => {
            let image = root.insert(txn, at, XmlElementPrelim::empty("image"));
            image.insert_attribute(txn, "fileId", format!("picture-{}.png", seq % 4));
            image.insert_attribute(txn, "alt", "a picture");
        }
        8 => {
            let file = root.insert(txn, at, XmlElementPrelim::empty("file"));
            file.insert_attribute(txn, "fileId", format!("paper-{}.pdf", seq % 4));
        }
        9 => {
            let math = root.insert(txn, at, XmlElementPrelim::empty("blockMath"));
            math.insert_attribute(txn, "latex", format!("\\sum_{{i=1}}^{{{seq}}} i"));
        }
        10 => put_table(txn, root, at, seq),
        11 => {
            let toggle = root.insert(txn, at, XmlElementPrelim::empty("details"));
            let summary = toggle.push_back(txn, XmlElementPrelim::empty("detailsSummary"));
            summary.push_back(txn, XmlTextPrelim::new(format!("toggle {seq}")));
            let hidden = toggle.push_back(txn, XmlElementPrelim::empty("detailsContent"));
            paragraph(txn, &hidden, 0, "hidden");
            let file = hidden.push_back(txn, XmlElementPrelim::empty("file"));
            file.insert_attribute(txn, "fileId", format!("hidden-{}.pdf", seq % 2));
            let view = hidden.push_back(txn, XmlElementPrelim::empty("boardView"));
            view.insert_attribute(txn, "viewId", id);
        }
        12 => {
            let callout = root.insert(txn, at, XmlElementPrelim::empty("callout"));
            callout.insert_attribute(
                txn,
                "tone",
                *["info", "tip", "warn", "danger"]
                    .get(seq % 4)
                    .expect("a tone"),
            );
            paragraph(txn, &callout, 0, &format!("callout {seq}"));
        }
        _ => {
            let view = root.insert(txn, at, XmlElementPrelim::empty("boardView"));
            view.insert_attribute(txn, "viewId", id);
        }
    }
}

/// A table of two rows of two cells at `at`, the first of headers.
fn put_table(txn: &mut TransactionMut<'_>, root: &XmlFragmentRef, at: u32, seq: usize) {
    let table = root.insert(txn, at, XmlElementPrelim::empty("table"));
    for row_at in 0..2 {
        let row = table.push_back(txn, XmlElementPrelim::empty("tableRow"));
        for column in 0..2 {
            let kind = if row_at == 0 {
                "tableHeader"
            } else {
                "tableCell"
            };
            let cell = row.push_back(txn, XmlElementPrelim::empty(kind));
            paragraph(txn, &cell, 0, &format!("{row_at}.{column} of {seq}"));
        }
    }
}

/// The block at `at` of the root, if it is an element.
fn block(txn: &TransactionMut<'_>, root: &XmlFragmentRef, at: u32) -> Option<XmlElementRef> {
    match root.get(txn, at) {
        Some(XmlOut::Element(element)) => Some(element),
        _ => None,
    }
}

/// The first text in `element` or below it, depth first.
fn first_text(txn: &TransactionMut<'_>, element: &XmlElementRef) -> Option<XmlTextRef> {
    element.children(txn).find_map(|child| match child {
        XmlOut::Text(text) => Some(text),
        XmlOut::Element(inner) => first_text(txn, &inner),
        XmlOut::Fragment(_) => None,
    })
}

/// The letters of a text, without its marks.
fn letters(txn: &TransactionMut<'_>, text: &XmlTextRef) -> String {
    text.diff(txn, YChange::identity)
        .into_iter()
        .filter_map(|diff| match diff.insert {
            Out::Any(Any::String(letters)) => Some(letters.to_string()),
            _ => None,
        })
        .collect()
}

/// A random place in the root: an index of a block.
fn some_block(random: &mut Random, txn: &TransactionMut<'_>, root: &XmlFragmentRef) -> Option<u32> {
    let blocks = usize::try_from(root.len(txn)).expect("fits");
    (blocks > 0).then(|| u32::try_from(random.below(blocks)).expect("fits"))
}

/// Types into or cuts from the first text of a random block.
fn type_or_cut(
    random: &mut Random,
    txn: &mut TransactionMut<'_>,
    root: &XmlFragmentRef,
    seq: usize,
) {
    let Some(at) = some_block(random, txn, root) else {
        return put_block(txn, root, 0, seq, seq);
    };
    let Some(text) = block(txn, root, at).and_then(|element| first_text(txn, &element)) else {
        return put_block(txn, root, at, seq, seq);
    };
    let length = text.len(txn);
    if length > 2 && random.chance(3) {
        let from =
            u32::try_from(random.below(usize::try_from(length - 1).expect("fits"))).expect("fits");
        text.remove_range(txn, from, 1);
    } else if letters(txn, &text).is_ascii() {
        let place =
            u32::try_from(random.below(usize::try_from(length + 1).expect("fits"))).expect("fits");
        text.insert(txn, place, &format!("t{seq}"));
    } else {
        text.insert(txn, length, "!");
    }
}

/// Splits a paragraph of plain letters in two where a caret is, as Enter does.
fn split(random: &mut Random, txn: &mut TransactionMut<'_>, root: &XmlFragmentRef, seq: usize) {
    let candidates: Vec<(u32, XmlTextRef, String)> = (0..root.len(txn))
        .filter_map(|at| {
            let element = block(txn, root, at)?;
            (element.tag().as_ref() == "paragraph").then_some(())?;
            let Some(XmlOut::Text(text)) = element.first_child() else {
                return None;
            };
            let words = letters(txn, &text);
            (words.len() >= 2 && words.is_ascii()).then_some((at, text, words))
        })
        .collect();
    if candidates.is_empty() {
        return put_block(txn, root, 0, 0, seq);
    }
    let (at, text, words) = random.pick(&candidates).clone();
    let caret = 1 + random.below(words.len() - 1);
    let tail = &words[caret..];
    let caret = u32::try_from(caret).expect("fits");
    text.remove_range(txn, caret, u32::try_from(tail.len()).expect("fits"));
    paragraph(txn, root, at + 1, tail);
}

/// Merges a paragraph into the one before it, as Backspace at its start does.
fn merge(txn: &mut TransactionMut<'_>, root: &XmlFragmentRef, seq: usize) {
    let pair = (1..root.len(txn)).find(|&at| {
        let is_paragraph =
            |at| block(txn, root, at).is_some_and(|element| element.tag().as_ref() == "paragraph");
        is_paragraph(at - 1) && is_paragraph(at)
    });
    let Some(at) = pair else {
        return put_block(txn, root, 0, 0, seq);
    };
    let second = block(txn, root, at).expect("a paragraph");
    let moved = match second.first_child() {
        Some(XmlOut::Text(text)) => letters(txn, &text),
        _ => String::new(),
    };
    let first = block(txn, root, at - 1).expect("a paragraph");
    match first.first_child() {
        Some(XmlOut::Text(text)) => {
            let end = text.len(txn);
            text.insert(txn, end, &moved);
        }
        _ if !moved.is_empty() => {
            first.insert(txn, 0, XmlTextPrelim::new(moved));
        }
        _ => {}
    }
    root.remove_range(txn, at, 1);
}

/// Writes an attribute of a random block again, to a value a body may have.
fn write_attribute(
    random: &mut Random,
    txn: &mut TransactionMut<'_>,
    root: &XmlFragmentRef,
    seq: usize,
) {
    let Some(element) = some_block(random, txn, root).and_then(|at| block(txn, root, at)) else {
        return put_block(txn, root, 0, 1, seq);
    };
    let (name, value): (&str, Any) = match element.tag().as_ref() {
        "heading" => (
            "level",
            Any::from(i64::try_from(seq % 3 + 1).expect("1 to 3")),
        ),
        "image" => ("fileId", Any::from(format!("again-{}.png", seq % 3))),
        "file" => ("fileId", Any::from(format!("again-{}.pdf", seq % 3))),
        "callout" => ("tone", Any::from("warn")),
        "boardView" => ("viewId", Any::from(IDS[(seq + 1) % IDS.len()])),
        "codeBlock" => ("language", Any::from("python")),
        "blockMath" => ("latex", Any::from("e^{i\\pi}")),
        _ => {
            let at = random.below(usize::try_from(root.len(txn) + 1).expect("fits"));
            return put_block(
                txn,
                root,
                u32::try_from(at).expect("fits"),
                random.below(14),
                seq,
            );
        }
    };
    element.insert_attribute(txn, name, value);
}

/// What is edited inside a nested block.
enum Inside {
    /// The blocks of what a toggle hides, a callout or a quote.
    Blocks(XmlElementRef),
    /// The first text of a table or a list.
    Text(XmlTextRef),
}

/// Edits inside a nested block: what a toggle hides, a callout, a quote, a cell or a
/// list entry.
fn edit_inside(
    random: &mut Random,
    txn: &mut TransactionMut<'_>,
    root: &XmlFragmentRef,
    seq: usize,
) {
    let inside = (0..root.len(txn)).find_map(|at| {
        let element = block(txn, root, at)?;
        match element.tag().as_ref() {
            "details" => match element.get(txn, 1) {
                Some(XmlOut::Element(hidden)) => Some(Inside::Blocks(hidden)),
                _ => None,
            },
            "callout" | "blockquote" => Some(Inside::Blocks(element)),
            "table" | "bulletList" | "taskList" => first_text(txn, &element).map(Inside::Text),
            _ => None,
        }
    });
    match inside {
        Some(Inside::Blocks(blocks)) => {
            let at = random.below(usize::try_from(blocks.len(txn) + 1).expect("fits"));
            paragraph(
                txn,
                &blocks,
                u32::try_from(at).expect("fits"),
                &format!("inside {seq}"),
            );
        }
        Some(Inside::Text(text)) => text.insert(txn, 0, "c"),
        None => put_block(txn, root, 0, 11 + seq % 2, seq),
    }
}

/// An edit that leaves what no body has, so that taking it repairs the document: a
/// node no body has, at the root or in a line, a value a body may not hold, a text at
/// the root, an entry that does not start with a paragraph, a toggle of three parts,
/// or a row of a table a cell short, which is mended.
fn to_repair(random: &mut Random, txn: &mut TransactionMut<'_>, root: &XmlFragmentRef, seq: usize) {
    let at = some_block(random, txn, root).unwrap_or(0);
    match random.below(8) {
        0 => {
            root.insert(txn, at, XmlElementPrelim::empty("widget"));
        }
        1 => {
            let line = root.insert(txn, at, XmlElementPrelim::empty("paragraph"));
            line.push_back(txn, XmlTextPrelim::new("before"));
            line.push_back(txn, XmlElementPrelim::empty("sticker"));
        }
        2 => {
            let heading = root.insert(txn, at, XmlElementPrelim::empty("heading"));
            heading.insert_attribute(txn, "level", 9_i64);
            heading.push_back(txn, XmlTextPrelim::new("too deep a heading"));
        }
        3 => {
            let line = root.insert(txn, at, XmlElementPrelim::empty("paragraph"));
            let text = line.push_back(txn, XmlTextPrelim::new("click"));
            let href = Any::Map(Arc::new(
                [("href".to_owned(), Any::from("javascript:x"))].into(),
            ));
            text.format(txn, 0, 5, Attrs::from([(Arc::from("link"), href)]));
        }
        4 => {
            root.insert(txn, at, XmlTextPrelim::new("stray"));
        }
        5 => {
            let list = root.insert(txn, at, XmlElementPrelim::empty("bulletList"));
            let item = list.push_back(txn, XmlElementPrelim::empty("listItem"));
            item.push_back(txn, XmlElementPrelim::empty("horizontalRule"));
            paragraph(txn, &item, 1, "after a rule");
        }
        6 => {
            let toggle = root.insert(txn, at, XmlElementPrelim::empty("details"));
            let summary = toggle.push_back(txn, XmlElementPrelim::empty("detailsSummary"));
            summary.push_back(txn, XmlTextPrelim::new("three parts"));
            let hidden = toggle.push_back(txn, XmlElementPrelim::empty("detailsContent"));
            paragraph(txn, &hidden, 0, "hidden");
            paragraph(txn, &toggle, 2, "a third part");
        }
        _ => {
            put_table(txn, root, at, seq);
            let table = block(txn, root, at).expect("the table");
            let row = table.push_back(txn, XmlElementPrelim::empty("tableRow"));
            let cell = row.push_back(txn, XmlElementPrelim::empty("tableCell"));
            paragraph(txn, &cell, 0, "short row");
        }
    }
}

/// One random edit of the root of `state` as `client` sends it.
fn some_edit(random: &mut Random, state: &[u8], client: u64, seq: usize) -> Vec<u8> {
    let choice = random.below(16);
    edited(state, client, |txn, root| match choice {
        0..=2 => {
            let at = random.below(usize::try_from(root.len(txn) + 1).expect("fits"));
            put_block(
                txn,
                root,
                u32::try_from(at).expect("fits"),
                random.below(14),
                seq,
            );
        }
        3..=5 => type_or_cut(random, txn, root, seq),
        6 | 7 => {
            if let Some(at) = some_block(random, txn, root) {
                let length = (root.len(txn) - at).min(1 + u32::from(random.chance(3)));
                root.remove_range(txn, at, length);
            }
        }
        8 | 9 => split(random, txn, root, seq),
        10 => merge(txn, root, seq),
        11 => write_attribute(random, txn, root, seq),
        12 | 13 => edit_inside(random, txn, root, seq),
        _ => to_repair(random, txn, root, seq),
    })
}

/// An update that depends on a change the document has not had: refused.
fn missing_a_change(state: &[u8], client: u64) -> Vec<u8> {
    let doc = editor(state, client);
    let root = doc.get_or_insert_xml_fragment(FIELD);
    root.push_back(
        &mut doc.transact_mut(),
        XmlElementPrelim::empty("paragraph"),
    );
    let after_first = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let end = root.len(&txn);
        let last = block(&txn, &root, end - 1).expect("the paragraph");
        last.push_back(&mut txn, XmlTextPrelim::new("on top of what was not sent"));
    }
    doc.transact().encode_diff_v1(&after_first)
}

/// What a seed's step sends: an editor's edit, two editors' edits merged, or one of
/// the updates that are refused.
fn update_of(
    random: &mut Random,
    held: &Held,
    seed: u64,
    step: usize,
) -> (Vec<u8>, UpdateLimits, &'static str) {
    let client = 1_000 * seed + u64::try_from(step % 7).expect("fits");
    match step % 16 {
        5 => (vec![0xff, 0x01, 0x02], ROOMY, "bytes that are no update"),
        9 => (
            missing_a_change(&held.state, client),
            ROOMY,
            "missing a change",
        ),
        11 => {
            let tight = UpdateLimits {
                update_bytes: 4,
                ..ROOMY
            };
            (
                some_edit(random, &held.state, client, step),
                tight,
                "past update_bytes",
            )
        }
        13 => {
            let tight = UpdateLimits {
                body_bytes: 16,
                ..ROOMY
            };
            let grown = Editor::join(client, &held.state).append_paragraph("past body_bytes");
            (grown, tight, "past body_bytes")
        }
        3 | 7 | 15 => {
            let one = some_edit(random, &held.state, client, step);
            let other = some_edit(random, &held.state, client + 500, step + 1);
            let merged = yrs::merge_updates_v1([&one, &other]).expect("updates merge");
            (merged, ROOMY, "two editors")
        }
        _ => (
            some_edit(random, &held.state, client, step),
            ROOMY,
            "an edit",
        ),
    }
}

/// For every seed, [`STEPS`] updates taken in place, each held to a copy and to a fresh
/// reading of the state it leaves; every eighth step the document is settled, as at a
/// fold, and taken on from there.
#[test]
fn the_cache_counts_what_a_fresh_reading_counts_at_every_step() {
    for seed in SEEDS {
        let mut random = Random::new(seed);
        let initial = body_of(&random::document(&mut random));
        let doc = if seed.is_multiple_of(2) {
            BodyDoc::from_body(Some(&initial))
        } else {
            let state = BodyDoc::from_body(Some(&initial)).state();
            BodyDoc::from_state(&state, &ROOMY)
                .expect("the state opens")
                .doc
        };
        let state = doc.state();
        let changes = state_counts(&state).expect("counts").changes;
        assert!(
            assert_as_read_fresh(&doc, &state, &format!("seed {seed}, opened")),
            "seed {seed}: an opened document carries its cache"
        );
        let mut held = Held {
            doc,
            state,
            changes,
        };
        let mut outcomes = Vec::with_capacity(STEPS);
        for step in 0..STEPS {
            let (update, limits, what) = update_of(&mut random, &held, seed, step);
            let context = format!("seed {seed}, step {step} ({what})");
            let (next, outcome) = take(held, &update, &limits, &context);
            held = next;
            outcomes.push(outcome);
            if step % 8 == 7 {
                let settled = held
                    .doc
                    .settle(held.state.clone(), &ROOMY)
                    .expect("it settles");
                // A settle that read a document again from its state leaves no cache:
                // the next take builds it.
                let _ = assert_as_read_fresh(
                    &settled.doc,
                    &settled.state,
                    &format!("{context}, settled"),
                );
                held = Held {
                    doc: settled.doc,
                    state: settled.state,
                    changes: settled.changes,
                };
            }
        }
        for each in [
            Outcome::Taken,
            Outcome::Repaired,
            Outcome::Untouched,
            Outcome::Dirty,
        ] {
            assert!(
                outcomes.contains(&each),
                "seed {seed}: some update was {each:?}: {outcomes:?}"
            );
        }
    }
}
