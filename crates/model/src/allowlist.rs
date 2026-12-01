//! The allowlist of a body: which nodes and marks a document may have, with which
//! attributes, and which node may be inside which, in the version
//! [`BODY_VERSION`](crate::body::BODY_VERSION).
//!
//! The web app's validator (`apps/web/src/lib/editor/schema.ts`) is the same list as
//! TypeScript; the shared vectors of `contracts/body-vectors.json` hold the two
//! together. Every length is counted in UTF-16 code units, as the web app counts it.

use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::body::{BODY_MAX_BOARD_VIEWS, BODY_MAX_DEPTH, BODY_MAX_NODES, BodyError};
use crate::id::is_id;
use crate::table_grid::{TABLE_MAX_COLUMNS, TABLE_MAX_ROWS, TableGrid};

/// The members a node may have. Any other, and any member that is `null`, is refused.
const NODE_MEMBERS: [&str; 5] = ["type", "attrs", "content", "marks", "text"];

/// The members a mark may have.
const MARK_MEMBERS: [&str; 2] = ["type", "attrs"];

/// The nodes that stand as blocks: in the document, a quote, a list entry, a cell of a
/// table, a callout and what a toggle hides.
const BLOCKS: [&str; 11] = [
    "paragraph",
    "heading",
    "bulletList",
    "orderedList",
    "taskList",
    "blockquote",
    "codeBlock",
    "horizontalRule",
    "image",
    "file",
    "blockMath",
];

/// The nodes that stand in the document itself and in the content of a toggle: the
/// blocks, a table, a toggle, a callout and a board view. None of these stands anywhere
/// else, so that no table is in another: a cell holds blocks, and so does a list entry
/// in a cell, a quote and a callout; and a board view, as wide as the page, is in none
/// of them.
const DOCUMENT_BLOCKS: [&str; BLOCKS.len() + DOCUMENT_ONLY.len()] = {
    let mut nodes = [""; BLOCKS.len() + DOCUMENT_ONLY.len()];
    let mut at = 0;
    while at < nodes.len() {
        nodes[at] = if at < BLOCKS.len() {
            BLOCKS[at]
        } else {
            DOCUMENT_ONLY[at - BLOCKS.len()]
        };
        at += 1;
    }
    nodes
};

/// The nodes that stand only where [`DOCUMENT_BLOCKS`] do.
const DOCUMENT_ONLY: [&str; 4] = ["table", "details", "callout", "boardView"];

/// The two parts of a toggle, in their order: the line it shows, and what it hides.
const DETAILS_PARTS: [&str; 2] = ["detailsSummary", "detailsContent"];

/// The tones of a callout, of which it has one. (A toggle has no attribute: whether it
/// is open is how each reader's own page shows it, so that opening one opens it for
/// nobody else and reading writes nothing.)
const CALLOUT_TONES: &[&str] = &["info", "tip", "warn", "danger"];

/// The nodes that stand inside a line.
const INLINE: &[&str] = &["text", "hardBreak", "mention", "reference", "inlineMath"];

/// The parts of a table, below it.
const TABLE_PARTS: &[&str] = &["tableRow", "tableHeader", "tableCell"];

/// The types of node a body may hold besides the document itself and the items of its
/// lists: those that stand in the document, the parts of a table and of a toggle, then
/// those that stand inside a line.
pub fn body_node_types() -> impl Iterator<Item = &'static str> {
    DOCUMENT_BLOCKS
        .iter()
        .chain(TABLE_PARTS)
        .chain(&DETAILS_PARTS)
        .chain(INLINE)
        .copied()
}

/// The longest source of a formula.
const LATEX_MAX: usize = 4000;

/// The longest link.
const HREF_MAX: usize = 2048;

/// The schemes a link may have; a link without one is a path inside the app.
const LINK_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// What an attribute's value must be.
#[derive(Debug, Clone, Copy)]
enum Rule {
    /// A string of at most this many UTF-16 code units.
    Text(usize),
    /// A string of one to this many UTF-16 code units.
    NonEmptyText(usize),
    /// A whole number in this range.
    Integer(i32, i32),
    /// `true` or `false`.
    Boolean,
    /// The language of a code block: `^[A-Za-z0-9+#._-]{1,40}$`.
    Language,
    /// A link that the rules of 5.7 allow.
    Href,
    /// A stored file name of an image or file block: `[A-Za-z0-9_-]+(\.[A-Za-z0-9]+)?`,
    /// at most 100 ASCII characters.
    FileId,
    /// An identifier, of a user or of a block: one in form, whether or not it names
    /// anything.
    Id,
    /// One of these strings.
    OneOf(&'static [&'static str]),
}

/// An attribute of a node or a mark.
#[derive(Debug, Clone, Copy)]
struct Attribute {
    name: &'static str,
    rule: Rule,
    required: bool,
}

const fn required(name: &'static str, rule: Rule) -> Attribute {
    Attribute {
        name,
        rule,
        required: true,
    }
}

const fn optional(name: &'static str, rule: Rule) -> Attribute {
    Attribute {
        name,
        rule,
        required: false,
    }
}

/// A kind of node.
#[derive(Debug, Clone, Copy)]
struct NodeSpec {
    attrs: &'static [Attribute],
    /// The kinds of node allowed directly inside; empty for a leaf.
    children: &'static [&'static str],
    /// The fewest children the node has.
    min_children: usize,
}

const fn node(
    attrs: &'static [Attribute],
    children: &'static [&'static str],
    min_children: usize,
) -> NodeSpec {
    NodeSpec {
        attrs,
        children,
        min_children,
    }
}

const HEADING: &[Attribute] = &[required("level", Rule::Integer(1, 3))];
const ORDERED_LIST: &[Attribute] = &[optional("start", Rule::Integer(0, 1_000_000_000))];
const TASK_ITEM: &[Attribute] = &[required("checked", Rule::Boolean)];
const CODE_BLOCK: &[Attribute] = &[optional("language", Rule::Language)];
const IMAGE: &[Attribute] = &[
    required("fileId", Rule::FileId),
    optional("alt", Rule::Text(1000)),
];
/// A file block names its file and nothing else: its name, size and kind are read from
/// the file's record where it is shown.
const FILE: &[Attribute] = &[required("fileId", Rule::FileId)];
/// A cell spans one column and one row unless it says more, at most a whole table: the
/// limits of `table_grid.rs`, as the rule of an integer takes them (no `From` is const).
const CELL: &[Attribute] = &[
    optional("colspan", Rule::Integer(1, 20)),
    optional("rowspan", Rule::Integer(1, 200)),
];
const _: () = assert!(
    TABLE_MAX_COLUMNS == 20 && TABLE_MAX_ROWS == 200,
    "a cell spans at most the columns and the rows of a table"
);
const MENTION: &[Attribute] = &[required("userId", Rule::Id)];
const REFERENCE: &[Attribute] = &[required("id", Rule::Id)];
const MATH: &[Attribute] = &[required("latex", Rule::NonEmptyText(LATEX_MAX))];
const LINK: &[Attribute] = &[required("href", Rule::Href)];
const CALLOUT: &[Attribute] = &[required("tone", Rule::OneOf(CALLOUT_TONES))];
/// A board view names the view of a board it shows, and nothing else: what the view
/// shows, and how, is the view's, read where the body is shown.
const BOARD_VIEW: &[Attribute] = &[required("viewId", Rule::Id)];

/// The kind of node of this name, if it is on the list.
fn node_spec(name: &str) -> Option<NodeSpec> {
    const LEAF: &[&str] = &[];
    Some(match name {
        "paragraph" | "detailsSummary" => node(&[], INLINE, 0),
        "heading" => node(HEADING, INLINE, 0),
        "bulletList" => node(&[], &["listItem"], 1),
        "orderedList" => node(ORDERED_LIST, &["listItem"], 1),
        "doc" | "detailsContent" => node(&[], &DOCUMENT_BLOCKS, 1),
        "listItem" | "blockquote" => node(&[], &BLOCKS, 1),
        "details" => node(&[], &DETAILS_PARTS, DETAILS_PARTS.len()),
        "callout" => node(CALLOUT, &BLOCKS, 1),
        "table" => node(&[], &["tableRow"], 1),
        // A row may have no cell of its own where the cells above cover it.
        "tableRow" => node(&[], &["tableHeader", "tableCell"], 0),
        "tableHeader" | "tableCell" => node(CELL, &BLOCKS, 1),
        "taskList" => node(&[], &["taskItem"], 1),
        "taskItem" => node(TASK_ITEM, &BLOCKS, 1),
        "codeBlock" => node(CODE_BLOCK, &["text"], 0),
        "horizontalRule" | "hardBreak" | "text" => node(&[], LEAF, 0),
        "image" => node(IMAGE, LEAF, 0),
        "file" => node(FILE, LEAF, 0),
        "mention" => node(MENTION, LEAF, 0),
        "reference" => node(REFERENCE, LEAF, 0),
        "inlineMath" | "blockMath" => node(MATH, LEAF, 0),
        "boardView" => node(BOARD_VIEW, LEAF, 0),
        _ => return None,
    })
}

/// The attributes of the mark of this name, if it is on the list.
fn mark_spec(name: &str) -> Option<&'static [Attribute]> {
    match name {
        "bold" | "italic" | "strike" | "code" => Some(&[]),
        "link" => Some(LINK),
        _ => None,
    }
}

/// The length of a text as the web app counts it: in UTF-16 code units.
pub(crate) fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Whether a link may be stored: `http`, `https`, `mailto`, or a path inside the app.
/// Whitespace and control characters do not hide a scheme: browsers drop them before
/// they read one, so they are left out before deciding (but kept in what is stored).
#[must_use]
pub fn is_allowed_href(href: &str) -> bool {
    let length = utf16_len(href);
    if length == 0 || length > HREF_MAX {
        return false;
    }
    let compact: String = href
        .chars()
        .filter(|c| !matches!(c, '\u{0}'..=' ' | '\u{7f}'))
        .collect();
    if compact.is_empty() {
        return false;
    }
    match scheme(&compact) {
        Some(scheme) => LINK_SCHEMES
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed)),
        None => !compact.starts_with("//") && !compact.contains('\\'),
    }
}

/// The scheme of a link: `^[A-Za-z][A-Za-z0-9+.-]*` before a `:`.
fn scheme(link: &str) -> Option<&str> {
    let (scheme, _) = link.split_once(':')?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')))
    .then_some(scheme)
}

/// Whether a code block's language is `^[A-Za-z0-9+#._-]{1,40}$`.
fn is_language(text: &str) -> bool {
    (1..=40).contains(&text.len())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '.' | '_' | '-'))
}

/// Whether a JSON number is a whole number in the range, however it is written (`1`,
/// `1.0`, `1e0`), as the web app's `Number.isInteger` takes it.
fn is_whole_number_in(value: &Value, low: i32, high: i32) -> bool {
    value.as_f64().is_some_and(|number| {
        number.fract() == 0.0 && (f64::from(low)..=f64::from(high)).contains(&number)
    })
}

/// Whether a stored file name (`fileId`) of an image or file block is well-formed:
/// 1 to 100 ASCII characters of dot-separated `[A-Za-z0-9_-]+` segments whose final
/// extension (when a dot is present) is `[A-Za-z0-9]+`. Rejects path separators, `..`,
/// leading or trailing `.`, control characters, whitespace, and non-ASCII text.
#[must_use]
pub fn is_file_id(name: &str) -> bool {
    if !(1..=100).contains(&name.len()) {
        return false;
    }
    let is_part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    match name.rsplit_once('.') {
        None => is_part(name),
        Some((stem, ext)) => {
            stem.split('.').all(is_part)
                && !ext.is_empty()
                && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        }
    }
}

impl Rule {
    fn allows(self, value: &Value) -> bool {
        match self {
            Self::Text(max) => value.as_str().is_some_and(|text| utf16_len(text) <= max),
            Self::NonEmptyText(max) => value
                .as_str()
                .is_some_and(|text| (1..=max).contains(&utf16_len(text))),
            Self::Integer(low, high) => is_whole_number_in(value, low, high),
            Self::Boolean => value.is_boolean(),
            Self::Language => value.as_str().is_some_and(is_language),
            Self::Href => value.as_str().is_some_and(is_allowed_href),
            Self::FileId => value.as_str().is_some_and(is_file_id),
            Self::Id => value.as_str().is_some_and(is_id),
            Self::OneOf(allowed) => value.as_str().is_some_and(|text| allowed.contains(&text)),
        }
    }
}

/// Checks a document against the allowlist and the limits of depth and nodes.
///
/// # Errors
///
/// Returns [`BodyError::NotADocument`] if the value is not a node of type `doc` with
/// content, and otherwise the first thing that is wrong.
pub(crate) fn check(document: &Value) -> Result<(), BodyError> {
    let has_content = document
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|content| !content.is_empty());
    if document.get("type").and_then(Value::as_str) != Some("doc") || !has_content {
        return Err(BodyError::NotADocument);
    }
    let mut walk = Walk::default();
    walk.node(document, 1, &["doc"])?;
    // Counted over the whole document, after all else: a document refused for its nodes,
    // its depth or a node is refused for that first, as the rooms of the server count.
    if walk.board_views > BODY_MAX_BOARD_VIEWS {
        return Err(BodyError::TooManyBoardViews);
    }
    Ok(())
}

/// A walk over a document: how many nodes and board views it has seen, and where it is.
#[derive(Debug, Default)]
struct Walk {
    nodes: usize,
    board_views: usize,
    /// The index of each node on the way down from the document.
    path: Vec<usize>,
}

impl Walk {
    /// Where the walk is, as a JSON pointer.
    fn pointer(&self) -> String {
        let mut path = String::new();
        for index in &self.path {
            // Writing to a string cannot fail.
            let _ = write!(path, "/content/{index}");
        }
        path
    }

    /// A refusal of the node the walk is at.
    fn invalid(&self, problem: &'static str) -> BodyError {
        BodyError::InvalidNode {
            path: self.pointer(),
            problem,
        }
    }

    fn node(&mut self, value: &Value, depth: usize, allowed: &[&str]) -> Result<(), BodyError> {
        self.nodes += 1;
        if self.nodes > BODY_MAX_NODES {
            return Err(BodyError::TooManyNodes);
        }
        if depth > BODY_MAX_DEPTH {
            return Err(BodyError::TooDeep);
        }
        let (name, spec, children) =
            check_alone(value, allowed).map_err(|problem| self.invalid(problem))?;
        if name == "boardView" {
            self.board_views += 1;
        }
        check_children(name, spec, children).map_err(|problem| self.invalid(problem))?;
        for (index, child) in children.iter().enumerate() {
            self.path.push(index);
            self.node(child, depth + 1, spec.children)?;
            self.path.pop();
        }
        if name == "table" {
            self.check_grid(value)?;
        }
        Ok(())
    }

    /// Checks that a table, whose parts are each allowed, fills its grid.
    fn check_grid(&self, table: &Value) -> Result<(), BodyError> {
        let grid = TableGrid::of(table).map_err(|_| BodyError::TableTooLarge {
            path: self.pointer(),
        })?;
        if grid.width() == 0 {
            return Err(self.invalid("table has no cell"));
        }
        if !grid.is_filled() {
            return Err(self.invalid(
                "table has a cell that spans past the table or over another, or a row narrower than the table",
            ));
        }
        Ok(())
    }
}

/// Checks one node by itself, what is inside it aside: its members, its kind and where
/// it stands (`allowed`), its attributes, and the text and the marks of a text. Gives
/// its kind, the rule of its kind and its children, for [`check_children`].
fn check_alone<'v>(
    value: &'v Value,
    allowed: &[&str],
) -> Result<(&'v str, NodeSpec, &'v [Value]), &'static str> {
    let Some(members) = value.as_object() else {
        return Err("node is not an object");
    };
    for (name, member) in members {
        if !NODE_MEMBERS.contains(&name.as_str()) {
            return Err("node has a member other than type, attrs, content, marks and text");
        }
        if member.is_null() {
            return Err("node has a member that is null");
        }
        if name != "content" && holds_nul(member) {
            return Err("node holds the character U+0000");
        }
    }
    let name = members.get("type").and_then(Value::as_str).unwrap_or("");
    let Some(spec) = node_spec(name) else {
        return Err("node type is not on the allowlist");
    };
    if !allowed.contains(&name) {
        return Err("node may not stand here");
    }
    check_attributes(members.get("attrs"), spec.attrs)?;
    if name == "text" {
        check_text(members)?;
    } else if members.contains_key("text") || members.contains_key("marks") {
        return Err("node other than text has text or marks");
    }
    let children = match members.get("content") {
        None => &[][..],
        Some(Value::Array(children)) => children.as_slice(),
        Some(_) => return Err("content is not a list"),
    };
    Ok((name, spec, children))
}

/// Checks the children of a node of the kind `name` against its rule, each by its kind
/// alone: how many it has, and which comes first or may stand in it.
fn check_children(name: &str, spec: NodeSpec, children: &[Value]) -> Result<(), &'static str> {
    if children.len() < spec.min_children {
        return Err("node has too few children");
    }
    if !children.is_empty() && spec.children.is_empty() {
        return Err("node may have no content");
    }
    if matches!(name, "listItem" | "taskItem")
        && children.first().and_then(|child| child.get("type")) != Some(&Value::from("paragraph"))
    {
        return Err("list item does not start with a paragraph");
    }
    if name == "codeBlock" && children.iter().any(|child| child.get("marks").is_some()) {
        return Err("text of a code block has marks");
    }
    if name == "details" && !is_details_pair(children) {
        return Err("toggle does not hold a summary and then a content");
    }
    Ok(())
}

/// The rule of a kind of node, for what judges a node once what is inside it is judged
/// (the repair of a Y document): which kinds may stand directly in it, and how few.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct NodeRule {
    /// The kinds of node allowed directly inside; empty for a leaf.
    pub children: &'static [&'static str],
    /// The fewest children the node has.
    pub min_children: usize,
    /// Whether the kind has attributes on the allowlist.
    pub has_attributes: bool,
}

/// The rule of the kind of node `name`, `None` for a kind that is not on the allowlist.
#[must_use]
pub fn node_rule(name: &str) -> Option<NodeRule> {
    node_spec(name).map(|spec| NodeRule {
        children: spec.children,
        min_children: spec.min_children,
        has_attributes: !spec.attrs.is_empty(),
    })
}

/// Checks the attributes of a node of the kind `name` by themselves, as the check of a
/// document checks them: each on the list for the kind and allowed there, every one it
/// requires given, and no U+0000 in a name or a value.
///
/// # Errors
///
/// Returns what is wrong, as a refused document says it
/// ([`BodyError::InvalidNode`]'s problem).
pub fn check_node_attributes(name: &str, attrs: Option<&Value>) -> Result<(), &'static str> {
    let Some(spec) = node_spec(name) else {
        return Err("node type is not on the allowlist");
    };
    if attrs.is_some_and(holds_nul) {
        return Err("node holds the character U+0000");
    }
    check_attributes(attrs, spec.attrs)
}

/// Checks a text node by itself, as the check of a document checks one in a line: its
/// members, its text and its marks.
///
/// # Errors
///
/// Returns what is wrong, as a refused document says it
/// ([`BodyError::InvalidNode`]'s problem).
pub fn check_text_node(node: &Value) -> Result<(), &'static str> {
    let (name, spec, children) = check_alone(node, &["text"])?;
    check_children(name, spec, children)
}

/// Whether the children of a toggle are its two parts, in their order, and nothing else.
fn is_details_pair(children: &[Value]) -> bool {
    children.len() == DETAILS_PARTS.len()
        && children
            .iter()
            .zip(DETAILS_PARTS)
            .all(|(child, part)| child.get("type").and_then(Value::as_str) == Some(part))
}

/// Whether a string or a member name in the value holds U+0000, which PostgreSQL cannot
/// store in `jsonb`.
pub(crate) fn holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(holds_nul),
        Value::Object(members) => members
            .iter()
            .any(|(name, member)| name.contains('\0') || holds_nul(member)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Checks the attributes of a node or a mark against what its kind has.
fn check_attributes(attrs: Option<&Value>, specs: &[Attribute]) -> Result<(), &'static str> {
    let empty = Map::new();
    let given = match attrs {
        None => &empty,
        Some(Value::Object(given)) => given,
        Some(_) => return Err("attrs is not an object"),
    };
    for (name, value) in given {
        let Some(spec) = specs.iter().find(|spec| spec.name == name) else {
            return Err("attribute is not on the allowlist");
        };
        if !spec.rule.allows(value) {
            return Err("attribute has a value that is not allowed");
        }
    }
    if specs
        .iter()
        .any(|spec| spec.required && !given.contains_key(spec.name))
    {
        return Err("required attribute is missing");
    }
    Ok(())
}

/// Checks the text and the marks of a text node.
fn check_text(members: &Map<String, Value>) -> Result<(), &'static str> {
    if members
        .get("text")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        return Err("text is empty or not a string");
    }
    let marks = match members.get("marks") {
        None => &[][..],
        Some(Value::Array(marks)) => marks.as_slice(),
        Some(_) => return Err("marks is not a list"),
    };
    let mut seen: Vec<&str> = Vec::with_capacity(marks.len());
    for mark in marks {
        let Some(mark) = mark.as_object() else {
            return Err("mark is not an object");
        };
        if mark
            .iter()
            .any(|(name, value)| !MARK_MEMBERS.contains(&name.as_str()) || value.is_null())
        {
            return Err("mark has a member other than type and attrs, or one that is null");
        }
        let name = mark.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(specs) = mark_spec(name) else {
            return Err("mark type is not on the allowlist");
        };
        check_attributes(mark.get("attrs"), specs)?;
        if seen.contains(&name) {
            return Err("mark is given twice");
        }
        seen.push(name);
    }
    Ok(())
}

/// The words of a document without its structure, for searching: a line per
/// paragraph, heading, code block and formula block, the lines of blocks with no words
/// left out. A hard break is a line break inside its block's line and is kept. A
/// formula in a line gives its source there. A mention gives nothing: the name is not
/// stored. Nor does a reference: the title of what it names is not the body's, and not
/// every reader's to see. Nor does a file block: the name is its file's, not the body's.
/// A table gives the lines of its cells, row after row. A toggle gives its summary as a
/// line, then the lines of what it hides, whether a reader has it open or not.
pub(crate) fn plain_text(document: &Value) -> String {
    let mut lines = Vec::new();
    collect_lines(document, &mut lines);
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

/// The text a node gives to the line it is in, pushing the lines of the blocks below.
fn collect_lines(node: &Value, lines: &mut Vec<String>) -> String {
    let latex = || {
        node.get("attrs")
            .and_then(|attrs| attrs.get("latex"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    match node.get("type").and_then(Value::as_str).unwrap_or("") {
        "text" => node
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        "hardBreak" => "\n".to_owned(),
        "inlineMath" => latex(),
        "blockMath" => {
            lines.push(latex());
            String::new()
        }
        kind => {
            let inner: String = node
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|child| collect_lines(child, lines))
                .collect();
            if matches!(
                kind,
                "paragraph" | "heading" | "codeBlock" | "detailsSummary"
            ) {
                lines.push(inner);
            }
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_judged_as_the_web_app_judges_them() {
        for allowed in [
            "https://example.com",
            "HTTP://example.com",
            "mailto:a@example.com",
            "/boards/1",
            "relative/path",
            "#anchor",
        ] {
            assert!(is_allowed_href(allowed), "{allowed}");
        }
        for refused in [
            "",
            " ",
            "javascript:alert(1)",
            "java\tscript:alert(1)",
            " javascript:x",
            "//host/path",
            "/\\host",
            "data:text/html,x",
            "ftp://example.com",
        ] {
            assert!(!is_allowed_href(refused), "{refused:?}");
        }
        assert!(is_allowed_href(&format!("/{}", "a".repeat(HREF_MAX - 1))));
        assert!(!is_allowed_href(&format!("/{}", "a".repeat(HREF_MAX))));
    }

    #[test]
    fn lengths_are_utf16_code_units() {
        assert_eq!(utf16_len("abc"), 3);
        assert_eq!(utf16_len("한글"), 2);
        assert_eq!(utf16_len("😀"), 2);
    }

    #[test]
    fn languages() {
        for language in ["rust", "c++", "objective-c", "c#", "mermaid", "a.b_c"] {
            assert!(is_language(language), "{language}");
        }
        for language in ["", "two words", "é", &"a".repeat(41)] {
            assert!(!is_language(language), "{language:?}");
        }
    }

    #[test]
    fn file_ids_allow_stored_names_and_refuse_paths_or_dots() {
        for allowed in [
            "7abc.png",
            "x.png",
            "Ab-_9.jpg",
            "agenda.en.docx",
            "viewer-sample.ko.docx",
            "noext",
            "f0",
            &"f".repeat(100),
        ] {
            assert!(is_file_id(allowed), "{allowed}");
        }
        for refused in [
            "",
            ".",
            "..",
            "../x.png",
            "a/b.png",
            "a\\b.png",
            "a..b",
            ".hidden",
            "trailing.",
            "a b.png",
            "x\0.png",
            "한글.png",
            &"f".repeat(101),
        ] {
            assert!(!is_file_id(refused), "{refused:?}");
        }
    }

    /// What `Body::parse` says of a document holding `node` alone where a node of its
    /// kind stands.
    fn parses(node: &Value) -> bool {
        let line = node["type"] == "text" || INLINE.contains(&node["type"].as_str().unwrap_or(""));
        let block = if line {
            serde_json::json!({"type": "paragraph", "content": [node]})
        } else {
            node.clone()
        };
        crate::Body::parse(serde_json::json!({"type": "doc", "content": [block]})).is_ok()
    }

    #[test]
    fn a_node_alone_passes_as_it_passes_in_a_document() {
        let nodes = [
            serde_json::json!({"type": "text", "text": "a"}),
            serde_json::json!({"type": "text", "text": ""}),
            serde_json::json!({"type": "text", "text": "a\u{0}"}),
            serde_json::json!({"type": "text", "text": "a", "marks": [{"type": "bold"}, {"type": "bold"}]}),
            serde_json::json!({"type": "text", "text": "a", "marks": [{"type": "link", "attrs": {"href": "/x"}}]}),
            serde_json::json!({"type": "text", "text": "a", "marks": [{"type": "link", "attrs": {"href": "javascript:x"}}]}),
            serde_json::json!({"type": "text", "text": "a", "attrs": {}}),
            serde_json::json!({"type": "text", "text": "a", "content": []}),
            serde_json::json!({"type": "text", "text": "a", "extra": 1}),
            serde_json::json!({"type": "image", "attrs": {"fileId": "a.png", "alt": "fine"}}),
            serde_json::json!({"type": "image", "attrs": {"fileId": "a.png", "alt": "a".repeat(1001)}}),
            serde_json::json!({"type": "image", "attrs": {"fileId": "a\u{0}.png"}}),
            serde_json::json!({"type": "image", "attrs": {"fileId": "a.png", "width": 3}}),
            serde_json::json!({"type": "image", "attrs": []}),
            serde_json::json!({"type": "image"}),
            serde_json::json!({"type": "mention", "attrs": {"userId": "01930000-0000-7000-8000-00000000c001"}}),
            serde_json::json!({"type": "inlineMath", "attrs": {"latex": ""}}),
            serde_json::json!({"type": "blockMath", "attrs": {"latex": "x"}}),
            serde_json::json!({"type": "callout", "attrs": {"tone": "loud"}, "content": [{"type": "paragraph"}]}),
            serde_json::json!({"type": "heading", "attrs": {"level": 2}}),
            serde_json::json!({"type": "heading", "attrs": {"level": 2.5}}),
        ];
        for node in nodes {
            let name = node["type"].as_str().expect("a type");
            let alone = if name == "text" {
                check_text_node(&node).is_ok()
            } else {
                check_node_attributes(name, node.get("attrs")).is_ok()
            };
            assert_eq!(alone, parses(&node), "{node}");
        }
        assert!(check_text_node(&serde_json::json!({"type": "hardBreak"})).is_err());
        assert!(check_node_attributes("sparkle", None).is_err());
    }

    #[test]
    fn the_rule_of_a_kind_is_what_the_check_of_a_document_holds_it_to() {
        for name in body_node_types().chain(["doc", "listItem", "taskItem"]) {
            let spec = node_spec(name).unwrap_or_else(|| panic!("{name} has a rule"));
            let rule = node_rule(name).unwrap_or_else(|| panic!("{name} has a rule"));
            assert_eq!(rule.children, spec.children, "{name}");
            assert_eq!(rule.min_children, spec.min_children, "{name}");
            assert_eq!(rule.has_attributes, !spec.attrs.is_empty(), "{name}");
        }
        assert_eq!(node_rule("sparkle"), None);
    }
}
