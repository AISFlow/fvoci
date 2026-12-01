//! Single-pass, zero-clone node-level allowlist judgment for [`super::Survey`].
//!
//! Instead of cloning every surviving subtree and re-running `Body::parse` (and JSON
//! serialization) at every ancestor level, each non-table node is judged one level at a
//! time by the rules of `fvoci_model`'s allowlist: its own shell (its kind and place by
//! [`node_rule`], its attributes by [`check_node_attributes`], a text by
//! [`check_text_node`]) and then the summaries of its surviving children, in the order
//! [`fvoci_model::Body::parse`] checks them. Tables continue to be surveyed and mended
//! whole via [`fvoci_model::TableGrid`].

use std::collections::HashSet;

use fvoci_model::{
    BODY_MAX_BYTES, BODY_MAX_DEPTH, BODY_MAX_NODES, BodyError, NodeRule, TABLE_MAX_COLUMNS,
    check_node_attributes, check_text_node, node_rule,
};
use serde_json::Value;

use crate::project::json_size_of;
use crate::schema::Place;

/// Compact JSON byte length of `,"content":[]` added when a non-empty `content` array is
/// inserted into an element JSON object that already has `"type"`.
pub(super) const CONTENT_FIELD_OVERHEAD: usize = r#","content":[]"#.len();

/// Compact JSON wrapper byte length for `Place::Block` (`{"content":[],"type":"doc"}`).
pub(super) const BLOCK_WRAPPER_BYTES: usize = r#"{"content":[],"type":"doc"}"#.len();

const LINE_WRAPPER_BYTES: usize =
    r#"{"content":[{"content":[],"type":"paragraph"}],"type":"doc"}"#.len();
const LIST_ENTRY_WRAPPER_BYTES: usize =
    r#"{"content":[{"content":[],"type":"bulletList"}],"type":"doc"}"#.len();
const TASK_ENTRY_WRAPPER_BYTES: usize =
    r#"{"content":[{"content":[],"type":"taskList"}],"type":"doc"}"#.len();
const TABLE_ROW_WRAPPER_BYTES: usize =
    r#"{"content":[{"content":[],"type":"table"}],"type":"doc"}"#.len();
const DETAILS_PART_WRAPPER_BYTES: usize =
    r#"{"content":[{"content":[],"type":"details"}],"type":"doc"}"#.len();
const TABLE_CELL_WRAPPER_BYTES: usize =
    r#"{"content":[{"content":[{"content":[],"type":"tableRow"}],"type":"table"}],"type":"doc"}"#
        .len();
pub(super) const TABLE_CELL_SHELL_BYTES: usize = r#"{"type":"tableCell"}"#.len();
pub(super) const TABLE_HEADER_SHELL_BYTES: usize = r#"{"type":"tableHeader"}"#.len();
const EMPTY_TABLE_CELL_BYTES: usize =
    r#"{"content":[{"type":"paragraph"}],"type":"tableCell"}"#.len();

/// The rule of an allowed kind of node other than a text, with its name as the schema of
/// the editor spells it.
#[derive(Clone, Copy)]
struct KindSpec {
    name: &'static str,
    rule: NodeRule,
}

/// The rule of the kind `kind`: `None` for a text, which is judged by its runs, and for a
/// kind that is not on the allowlist.
fn kind_spec(kind: &str) -> Option<KindSpec> {
    if kind == "text" {
        return None;
    }
    let (name, _) = crate::schema::NODES
        .iter()
        .find(|(name, _)| *name == kind)?;
    Some(KindSpec {
        name,
        rule: node_rule(kind)?,
    })
}

/// Summary of one surviving JSON child inside a parent element.
#[derive(Debug, Clone)]
pub(super) struct ChildSlot {
    pub(super) kind: &'static str,
    pub(super) nodes: usize,
    pub(super) height: usize,
    pub(super) json_bytes: usize,
    pub(super) has_marks: bool,
}

/// Validated summary of a surviving element subtree (no retained `serde_json::Value` tree).
#[derive(Debug)]
pub(super) struct NodeSummary {
    pub(super) kind: &'static str,
    pub(super) nodes: usize,
    pub(super) height: usize,
    pub(super) json_bytes: usize,
    pub(super) is_empty_paragraph: bool,
    pub(super) file_ids: Vec<String>,
    /// The board views in the subtree, the element itself counted.
    pub(super) board_views: usize,
}

/// One validated text run from `read::text_nodes`, ready to append into [`ContentAccum`].
#[derive(Debug)]
pub(super) struct TextRun {
    /// Exact compact JSON byte length of the full `{"type":"text",...}` node.
    full_json_bytes: usize,
    /// Exact compact JSON byte length of the escaped `text` content (excluding outer `"`).
    text_content_bytes: usize,
    /// `Some(marks_value)` if marked, `None` if unmarked.
    marks: Option<Value>,
}

/// Whether the immediately preceding child in [`ContentAccum`] was a `text` node, and if
/// so, its optional `marks` value for adjacent-text merge detection.
#[derive(Debug, Default)]
enum TrailingText {
    #[default]
    NotText,
    Text(Option<Value>),
}

/// Surviving children of one parent, mirroring `read::Content` adjacent text merging in
/// `O(1)` memory per text merge without retaining a `serde_json::Value` tree.
#[derive(Debug, Default)]
pub(super) struct ContentAccum {
    pub(super) children: Vec<ChildSlot>,
    trailing_text: TrailingText,
    /// Referenced `fileId`s from `image`/`file` nodes below this parent (document order).
    pub(super) file_ids: Vec<String>,
    /// The board views below this parent.
    pub(super) board_views: usize,
}

impl ContentAccum {
    pub(super) fn push_element(&mut self, summary: NodeSummary) {
        self.trailing_text = TrailingText::NotText;
        self.children.push(ChildSlot {
            kind: summary.kind,
            nodes: summary.nodes,
            height: summary.height,
            json_bytes: summary.json_bytes,
            has_marks: false,
        });
        if !summary.file_ids.is_empty() {
            self.file_ids.extend(summary.file_ids);
        }
        self.board_views = self.board_views.saturating_add(summary.board_views);
    }

    pub(super) fn push_text_runs(&mut self, runs: Vec<TextRun>) {
        for run in runs {
            if let TrailingText::Text(prev_marks) = &self.trailing_text
                && *prev_marks == run.marks
                && let Some(last) = self.children.last_mut()
            {
                last.json_bytes = last.json_bytes.saturating_add(run.text_content_bytes);
                continue;
            }
            let has_marks = run.marks.is_some();
            self.children.push(ChildSlot {
                kind: "text",
                nodes: 1,
                height: 1,
                json_bytes: run.full_json_bytes,
                has_marks,
            });
            self.trailing_text = TrailingText::Text(run.marks);
        }
    }

    /// Deduplicates `file_ids` preserving first-appearance document order.
    pub(super) fn dedup_file_ids(self) -> Vec<String> {
        dedup_strings(self.file_ids)
    }
}

/// Deduplicates `ids` preserving first-appearance document order (zero hash allocation
/// for 0 or 1 items).
pub(super) fn dedup_strings(mut ids: Vec<String>) -> Vec<String> {
    if ids.len() <= 1 {
        return ids;
    }
    let mut seen: HashSet<String> = HashSet::with_capacity(ids.len());
    ids.retain(|id| seen.insert(id.clone()));
    ids
}

/// Judges the runs of one `XmlText` in order, each by the allowlist's rule for a text
/// ([`check_text_node`]): the `XmlText` goes at the first run that fails, and a run that
/// passes but could not stand in a paragraph of a document by itself refuses the update,
/// as `Body::parse` of the runs one by one would.
pub(super) fn judge_text_nodes(nodes: Vec<Value>) -> Result<Option<Vec<TextRun>>, BodyError> {
    let mut runs = Vec::with_capacity(nodes.len());
    for mut node in nodes {
        if check_text_node(&node).is_err() {
            return Ok(None);
        }
        let full_json_bytes = json_size_of(&node);
        if LINE_WRAPPER_BYTES.saturating_add(full_json_bytes) > BODY_MAX_BYTES {
            return Err(BodyError::TooLarge);
        }
        let text_content_bytes = node
            .get("text")
            .map_or(0, |text| json_size_of(text).saturating_sub(2));
        let marks = node
            .as_object_mut()
            .and_then(|members| members.remove("marks"));
        runs.push(TextRun {
            full_json_bytes,
            text_content_bytes,
            marks,
        });
    }
    Ok(Some(runs))
}

/// Validates a single non-table element's shell (type, place, and attributes) and its
/// direct surviving children without cloning any child JSON subtree.
///
/// Returns `Ok(None)` if the element fails allowlist validation (and should be deleted),
/// or `Err(limit)` if the element alone exceeds a depth, node, or byte limit.
pub(super) fn judge_element(
    tag: &str,
    place: Place,
    shell: &Value,
    below: ContentAccum,
) -> Result<Option<NodeSummary>, BodyError> {
    let Some(spec) = kind_spec(tag) else {
        return Ok(None);
    };
    if !allowed_in_place(spec.name, place) {
        return Ok(None);
    }
    let shell_bytes = if place == Place::TableCell {
        if spec.name == "tableHeader" {
            TABLE_HEADER_SHELL_BYTES
        } else {
            TABLE_CELL_SHELL_BYTES
        }
    } else {
        json_size_of(shell)
    };
    let own_file_id = extract_file_id(spec.name, shell);

    if spec.rule.has_attributes && !shell_attributes_pass(spec.name, place, shell) {
        return Ok(None);
    }
    if !check_structural_rules(spec, &below.children) {
        return Ok(None);
    }
    let Some((subtree_nodes, max_child_height, children_json_bytes)) =
        check_children_and_limits(spec, place, &below.children)?
    else {
        return Ok(None);
    };

    let node_json_bytes = if below.children.is_empty() {
        shell_bytes
    } else {
        shell_bytes
            .saturating_add(CONTENT_FIELD_OVERHEAD)
            .saturating_add(children_json_bytes)
            .saturating_add(below.children.len() - 1)
    };
    let is_empty_paragraph = spec.name == "paragraph" && below.children.is_empty();
    let (_, _, wrapper_bytes) = wrapper_metrics(place);
    if !(place == Place::Block && is_empty_paragraph) {
        let checked_bytes = if place == Place::TableRow && below.children.is_empty() {
            wrapper_bytes
                .saturating_add(node_json_bytes)
                .saturating_add(CONTENT_FIELD_OVERHEAD)
                .saturating_add(EMPTY_TABLE_CELL_BYTES)
        } else {
            wrapper_bytes.saturating_add(node_json_bytes)
        };
        if checked_bytes > BODY_MAX_BYTES {
            return Err(BodyError::TooLarge);
        }
    }

    let board_views = below
        .board_views
        .saturating_add(usize::from(spec.name == "boardView"));
    let mut file_ids = below.dedup_file_ids();
    if let Some(id) = own_file_id {
        file_ids.insert(0, id);
    }
    Ok(Some(NodeSummary {
        kind: spec.name,
        nodes: subtree_nodes,
        height: 1 + max_child_height,
        json_bytes: node_json_bytes,
        is_empty_paragraph,
        file_ids,
        board_views,
    }))
}

fn check_structural_rules(spec: KindSpec, children: &[ChildSlot]) -> bool {
    if children.len() < spec.rule.min_children {
        return false;
    }
    if !children.is_empty() && spec.rule.children.is_empty() {
        return false;
    }
    if matches!(spec.name, "listItem" | "taskItem")
        && children.first().map(|child| child.kind) != Some("paragraph")
    {
        return false;
    }
    // A toggle holds its two parts, in the order its rule names them, and nothing else.
    if spec.name == "details"
        && !children
            .iter()
            .map(|child| child.kind)
            .eq(spec.rule.children.iter().copied())
    {
        return false;
    }
    if spec.name == "codeBlock" && children.iter().any(|child| child.has_marks) {
        return false;
    }
    true
}

fn check_children_and_limits(
    spec: KindSpec,
    place: Place,
    children: &[ChildSlot],
) -> Result<Option<(usize, usize, usize)>, BodyError> {
    let (wrapper_nodes, wrapper_depth, _) = wrapper_metrics(place);
    let mut nodes = wrapper_nodes + 1;
    let node_depth = wrapper_depth + 1;
    if nodes > BODY_MAX_NODES {
        return Err(BodyError::TooManyNodes);
    }
    if node_depth > BODY_MAX_DEPTH {
        return Err(BodyError::TooDeep);
    }
    let mut max_child_height = 0_usize;
    let mut children_json_bytes = 0_usize;
    for child in children {
        nodes = nodes.saturating_add(1);
        if nodes > BODY_MAX_NODES {
            return Err(BodyError::TooManyNodes);
        }
        if node_depth + 1 > BODY_MAX_DEPTH {
            return Err(BodyError::TooDeep);
        }
        if !spec.rule.children.contains(&child.kind) {
            return Ok(None);
        }
        // Subtree-summary check: checks total nodes of this child before its max height.
        // If one child simultaneously exceeds both `BODY_MAX_NODES` and `BODY_MAX_DEPTH`
        // under its wrapper, this reports `TooManyNodes` (both map to `Refusal::BodyTooLarge`).
        nodes = nodes.saturating_add(child.nodes - 1);
        if nodes > BODY_MAX_NODES {
            return Err(BodyError::TooManyNodes);
        }
        if node_depth + child.height > BODY_MAX_DEPTH {
            return Err(BodyError::TooDeep);
        }
        max_child_height = max_child_height.max(child.height);
        children_json_bytes = children_json_bytes.saturating_add(child.json_bytes);
    }
    // `passes` validates a standalone `tableRow` inside a 1-row table (`TableGrid::of`),
    // which rejects rows wider than `TABLE_MAX_COLUMNS` with `TableTooLarge`.
    if spec.name == "tableRow" && children.len() > usize::from(TABLE_MAX_COLUMNS) {
        return Err(BodyError::TableTooLarge {
            path: String::new(),
        });
    }
    Ok(Some((
        nodes - wrapper_nodes,
        max_child_height,
        children_json_bytes,
    )))
}

/// Checks whether a validated [`NodeSummary`] is allowed as a top-level document block
/// (`Place::Block`), without cloning or re-walking its subtree.
pub(super) fn is_valid_root_block(summary: &NodeSummary) -> bool {
    allowed_in_place(summary.kind, Place::Block)
}

/// Whether the attributes of a shell of the kind `name` pass the allowlist where it
/// stands. The parts of a toggle have no attributes, and a cell's span is judged with its
/// table ([`fvoci_model::TableGrid`]).
fn shell_attributes_pass(name: &str, place: Place, shell: &Value) -> bool {
    matches!(place, Place::DetailsPart | Place::TableCell)
        || check_node_attributes(name, shell.get("attrs")).is_ok()
}

/// Whether a node of the kind `kind` may stand in `place`: among the children the rule of
/// the node that holds that place allows (the document's for a block, which the rule of
/// the block that holds it narrows).
fn allowed_in_place(kind: &str, place: Place) -> bool {
    let holder = match place {
        Place::Document => return kind == "doc",
        Place::Block => "doc",
        Place::Line => "paragraph",
        Place::ListEntry => "bulletList",
        Place::TaskEntry => "taskList",
        Place::TableRow => "table",
        Place::TableCell => "tableRow",
        Place::DetailsPart => "details",
    };
    node_rule(holder).is_some_and(|rule| rule.children.contains(&kind))
}

fn wrapper_metrics(place: Place) -> (usize, usize, usize) {
    match place {
        Place::Document => (0, 0, 0),
        Place::Block => (1, 1, BLOCK_WRAPPER_BYTES),
        Place::Line => (2, 2, LINE_WRAPPER_BYTES),
        Place::ListEntry => (2, 2, LIST_ENTRY_WRAPPER_BYTES),
        Place::TaskEntry => (2, 2, TASK_ENTRY_WRAPPER_BYTES),
        Place::TableRow => (2, 2, TABLE_ROW_WRAPPER_BYTES),
        Place::TableCell => (3, 3, TABLE_CELL_WRAPPER_BYTES),
        Place::DetailsPart => (2, 2, DETAILS_PART_WRAPPER_BYTES),
    }
}

fn extract_file_id(kind: &str, shell: &Value) -> Option<String> {
    if !matches!(kind, "image" | "file") {
        return None;
    }
    shell
        .get("attrs")?
        .get("fileId")?
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn wrapper_byte_constants_match_serde_json() {
        let len = |v: Value| serde_json::to_vec(&v).expect("json").len();
        assert_eq!(
            BLOCK_WRAPPER_BYTES,
            len(json!({"type": "doc", "content": []}))
        );
        assert_eq!(
            LINE_WRAPPER_BYTES,
            len(json!({"type": "doc", "content": [{"type": "paragraph", "content": []}]}))
        );
        assert_eq!(
            LIST_ENTRY_WRAPPER_BYTES,
            len(json!({"type": "doc", "content": [{"type": "bulletList", "content": []}]}))
        );
        assert_eq!(
            TASK_ENTRY_WRAPPER_BYTES,
            len(json!({"type": "doc", "content": [{"type": "taskList", "content": []}]}))
        );
        assert_eq!(
            TABLE_ROW_WRAPPER_BYTES,
            len(json!({"type": "doc", "content": [{"type": "table", "content": []}]}))
        );
        assert_eq!(
            TABLE_CELL_WRAPPER_BYTES,
            len(json!({
                "type": "doc",
                "content": [{"type": "table", "content": [{"type": "tableRow", "content": []}]}]
            }))
        );
        assert_eq!(
            DETAILS_PART_WRAPPER_BYTES,
            len(json!({"type": "doc", "content": [{"type": "details", "content": []}]}))
        );
        assert_eq!(TABLE_CELL_SHELL_BYTES, len(json!({"type": "tableCell"})));
        assert_eq!(
            TABLE_HEADER_SHELL_BYTES,
            len(json!({"type": "tableHeader"}))
        );
        assert_eq!(
            EMPTY_TABLE_CELL_BYTES,
            len(json!({"type": "tableCell", "content": [{"type": "paragraph"}]}))
        );
        let with = len(json!({"type": "heading", "attrs": {"level": 2}, "content": []}));
        let without = len(json!({"type": "heading", "attrs": {"level": 2}}));
        assert_eq!(with - without, CONTENT_FIELD_OVERHEAD);
    }

    #[test]
    fn text_merge_byte_math_matches_serde_json_across_unicode_and_escapes() {
        let samples = ["a", "한글😀", "quote\"slash\\", "ctrl\n\t\x01end"];
        for a in samples {
            for b in samples {
                let first = json!({"type": "text", "text": a});
                let second = json!({"type": "text", "text": b});
                let merged = json!({"type": "text", "text": format!("{a}{b}")});
                let r1_full = json_size_of(&first);
                let r2_content = json_size_of(&second["text"]).saturating_sub(2);
                assert_eq!(r1_full + r2_content, json_size_of(&merged), "{a:?} + {b:?}");
            }
        }
    }

    #[test]
    fn kind_spec_matches_schema_nodes_and_allowlist() {
        for (name, attrs) in crate::schema::NODES {
            if name == "text" {
                continue;
            }
            let spec = kind_spec(name).unwrap_or_else(|| panic!("missing kind_spec for {name}"));
            assert_eq!(spec.name, name);
            assert_eq!(
                spec.rule.has_attributes,
                !attrs.is_empty(),
                "has_attributes drift for schema node {name}"
            );
        }
        assert!(kind_spec("text").is_none());
        assert!(kind_spec("unknown-node").is_none());
    }

    /// What a shell judged by itself with no children below it gives.
    fn judged_alone(shell: &Value) -> Result<Option<NodeSummary>, BodyError> {
        let tag = shell["type"].as_str().expect("a type").to_owned();
        judge_element(
            &tag,
            crate::schema::place(&tag),
            shell,
            ContentAccum::default(),
        )
    }

    #[test]
    fn a_shell_with_a_value_past_its_rule_or_holding_nul_goes_and_refuses_nothing() {
        let long_alt = "a".repeat(BODY_MAX_BYTES / 4);
        for shell in [
            json!({"type": "image", "attrs": {"fileId": "a.png", "alt": long_alt}}),
            json!({"type": "image", "attrs": {"fileId": "a\u{0}.png"}}),
            json!({"type": "mention", "attrs": {"userId": "01930000-0000-7000-8000-00000000c001\u{0}"}}),
            json!({"type": "heading", "attrs": {"level": 9}}),
            json!({"type": "callout", "attrs": {"tone": "loud"}}),
            json!({"type": "boardView", "attrs": {"viewId": "not an id"}}),
            json!({"type": "codeBlock", "attrs": {"language": "two words"}}),
            json!({"type": "blockMath", "attrs": {"latex": ""}}),
            json!({"type": "file", "attrs": {}}),
        ] {
            assert!(
                matches!(judged_alone(&shell), Ok(None)),
                "{shell}: goes, and refuses nothing"
            );
        }
        let kept =
            judged_alone(&json!({"type": "image", "attrs": {"fileId": "a.png", "alt": "fine"}}))
                .expect("judged")
                .expect("kept");
        assert_eq!(kept.file_ids, ["a.png"]);
    }

    #[test]
    fn a_text_goes_where_a_run_fails_and_a_run_past_the_limit_refuses_in_order() {
        let run = |text: &str| json!({"type": "text", "text": text});
        let bad = json!({"type": "text", "text": "x", "marks": [{"type": "sparkle"}]});
        let huge = run(&"a".repeat(BODY_MAX_BYTES));
        assert!(matches!(
            judge_text_nodes(vec![run("a"), bad.clone()]),
            Ok(None)
        ));
        assert!(matches!(judge_text_nodes(vec![run("a\u{0}")]), Ok(None)));
        assert!(matches!(judge_text_nodes(vec![run("")]), Ok(None)));
        assert!(matches!(
            judge_text_nodes(vec![
                json!({"type": "text", "text": "x", "marks": [{"type": "bold"}, {"type": "bold"}]})
            ]),
            Ok(None)
        ));
        assert!(matches!(
            judge_text_nodes(vec![
                json!({"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": "javascript:x"}}]})
            ]),
            Ok(None)
        ));
        assert!(matches!(
            judge_text_nodes(vec![huge.clone()]),
            Err(BodyError::TooLarge)
        ));
        assert!(matches!(
            judge_text_nodes(vec![bad.clone(), huge.clone()]),
            Ok(None)
        ));
        assert!(matches!(
            judge_text_nodes(vec![huge, bad]),
            Err(BodyError::TooLarge)
        ));
        let marked = json!({"type": "text", "text": "b", "marks": [{"type": "link", "attrs": {"href": "/x"}}]});
        let runs = judge_text_nodes(vec![run("a"), marked.clone()])
            .expect("judged")
            .expect("kept");
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].marks, None);
        assert_eq!(runs[1].marks, marked.get("marks").cloned());
        assert_eq!(runs[1].full_json_bytes, json_size_of(&marked));
        assert_eq!(runs[1].text_content_bytes, 1);
    }
}
