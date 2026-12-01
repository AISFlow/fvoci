//! Per-top-level-block projection and validation cache for [`crate::BodyDoc`].
//!
//! A `ProseMirror`/`TipTap` body lives under the root `XmlFragment("default")` as a flat
//! sequence of independent top-level block elements (`paragraph`, `heading`, lists,
//! `blockquote`, `codeBlock`, `horizontalRule`, `image`, `file`, `blockMath`, `table`,
//! `details`, `callout`).
//! Ordinary edits mutate only a handful of those blocks. Storing a compact summary per
//! live top-level block (keyed by its immutable Yjs [`ID`], with no retained
//! `serde_json::Value` tree) lets [`crate::BodyDoc::take_in_place`] project, validate,
//! and size only the blocks touched by an update while keeping peak heap and per-doc
//! memory small.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use fvoci_model::{BODY_MAX_BOARD_VIEWS, BODY_MAX_BYTES, BODY_MAX_NODES, Body, BodyError};
use serde_json::json;
use yrs::branch::Branch;
use yrs::{
    BranchID, ClientID, Doc, ID, IdSet, ReadTxn, Transact as _, Xml as _, XmlElementRef,
    XmlFragment as _, XmlFragmentRef, XmlOut,
};

use crate::FIELD;
use crate::project::{json_size_of, project_element};
use crate::read::{self, Child};

/// Compact JSON byte length of `{"content":[],"type":"doc"}` around a document's blocks.
const DOC_WRAPPER_BYTES: usize = r#"{"content":[],"type":"doc"}"#.len();

/// Compact JSON byte length of a single empty paragraph `{"type":"paragraph"}`.
const EMPTY_PARAGRAPH_BYTES: usize = r#"{"type":"paragraph"}"#.len();

/// What a single in-place `apply_update` transaction changed in the document, captured
/// right after `TransactionMut::commit` in `O(changed)` time without walking the root.
#[derive(Debug)]
pub(crate) struct ApplyDelta {
    /// Nested branch IDs from `TransactionMut::changed_parent_types` (every existing
    /// modified branch and its ancestors up to the root).
    pub(crate) changed_branches: Vec<ID>,
    /// All ID ranges deleted by the transaction.
    pub(crate) delete_set: IdSet,
    /// Shared-type IDs newly introduced without an explicit wire `member` (from `update::read`).
    pub(crate) new_types: Vec<ID>,
}

/// Compact validated summary of one live top-level block under `FIELD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockSummary {
    /// Total JSON nodes in this block (the block itself plus all descendants).
    pub(crate) nodes: u32,
    /// Exact compact JSON byte length of this block as serialized by `serde_json`.
    pub(crate) json_bytes: u32,
    /// Whether this block is an empty paragraph (`{"type":"paragraph"}`).
    pub(crate) is_empty_paragraph: bool,
    /// Whether any `tableRow` inside this block contains an empty `XmlText` child,
    /// which `repair::Survey::row` deletes during a repair even though `project` skips it.
    pub(crate) has_empty_row_text: bool,
    /// The board views in this block: the block itself, or those of what a toggle hides.
    pub(crate) board_views: u32,
}

/// A validated block's summary together with any file IDs it references.
#[derive(Debug)]
pub(crate) struct BlockEntry {
    pub(crate) summary: BlockSummary,
    pub(crate) file_ids: Box<[String]>,
}

/// Incremental per-block cache for a valid [`crate::BodyDoc`].
///
/// Invariant when synchronized with a `Doc`:
/// - Every key `id` in `blocks` is a live (`!is_deleted()`) direct `XmlElement` child of
///   the root fragment `FIELD` (`parent_sub` is `None`).
/// - `blocks.len() == root.len(&txn)` (so the root holds no `XmlText`, `XmlFragment`, or
///   non-XML countable item).
/// - `total_nodes`, `total_board_views`, `total_json_bytes`, and `file_ids` match the
///   exact sums/entries over `blocks`.
/// - `file_order`, when `Some`, is the `fileId`s of `file_ids` in document order.
#[derive(Debug, Clone, Default)]
pub(crate) struct BlockCache {
    blocks: BTreeMap<ID, BlockSummary>,
    /// Sparse map of deduplicated document-order `fileId`s for blocks that contain at
    /// least one `image` or `file` node. Empty for text-only documents (zero allocation).
    file_ids: HashMap<ID, Box<[String]>>,
    /// The `fileId`s of `file_ids` in document order, deduplicated, when two or more
    /// blocks hold files: read from the root at the end of [`Self::build`] and of
    /// [`Self::apply_delta`] when it is not there, and dropped when a block that holds
    /// files is put in, taken out or changes what it holds. Nothing moves among the
    /// root's children of a Y document, so an edit of other blocks keeps it.
    file_order: Option<Box<[String]>>,
    total_nodes: u64,
    total_board_views: u64,
    total_json_bytes: u64,
}

impl BlockCache {
    /// Creates an empty cache matching an empty document.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Number of cached live top-level blocks.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether there are no cached top-level blocks.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Whether `id` is currently cached as a live top-level block.
    #[must_use]
    fn contains(&self, id: &ID) -> bool {
        self.blocks.contains_key(id)
    }

    /// Returns the cached summary for `id`, if present.
    #[must_use]
    pub(crate) fn get(&self, id: &ID) -> Option<&BlockSummary> {
        self.blocks.get(id)
    }

    /// Inserts or replaces the cached entry for `id`, keeping running sums exact.
    pub(crate) fn upsert(&mut self, id: ID, entry: BlockEntry) {
        if let Some(old) = self.blocks.insert(id, entry.summary) {
            self.total_nodes = self.total_nodes.saturating_sub(u64::from(old.nodes));
            self.total_board_views = self
                .total_board_views
                .saturating_sub(u64::from(old.board_views));
            self.total_json_bytes = self
                .total_json_bytes
                .saturating_sub(u64::from(old.json_bytes));
        }
        self.total_nodes = self
            .total_nodes
            .saturating_add(u64::from(entry.summary.nodes));
        self.total_board_views = self
            .total_board_views
            .saturating_add(u64::from(entry.summary.board_views));
        self.total_json_bytes = self
            .total_json_bytes
            .saturating_add(u64::from(entry.summary.json_bytes));
        let files_changed = if entry.file_ids.is_empty() {
            self.file_ids.remove(&id).is_some()
        } else if self.file_ids.get(&id) == Some(&entry.file_ids) {
            false
        } else {
            self.file_ids.insert(id, entry.file_ids);
            true
        };
        if files_changed {
            self.file_order.take();
        }
    }

    /// Removes `id` from the cache if present, updating running sums.
    pub(crate) fn remove(&mut self, id: &ID) {
        if let Some(old) = self.blocks.remove(id) {
            self.total_nodes = self.total_nodes.saturating_sub(u64::from(old.nodes));
            self.total_board_views = self
                .total_board_views
                .saturating_sub(u64::from(old.board_views));
            self.total_json_bytes = self
                .total_json_bytes
                .saturating_sub(u64::from(old.json_bytes));
        }
        if self.file_ids.remove(id).is_some() {
            self.file_order.take();
        }
    }

    /// Removes every cached top-level block belonging to `client` with `clock` in
    /// `[start, end)`.
    fn remove_range(&mut self, client: ClientID, start: u32, end: u32) {
        if start >= end {
            return;
        }
        let lo = ID::new(client, start);
        let hi = ID::new(client, end);
        let removed: Vec<ID> = self.blocks.range(lo..hi).map(|(id, _)| *id).collect();
        for id in removed {
            self.remove(&id);
        }
    }

    /// Empties all cached blocks and releases backing table allocations.
    pub(crate) fn clear(&mut self) {
        *self = Self::new();
    }

    /// Removes any cached entries that are not currently live `XmlElement` list children
    /// of `root` (`parent_sub` is `None`), keeping running totals and `file_ids` exact.
    pub(crate) fn retain_live_root_elements<T: ReadTxn>(&mut self, txn: &T, root: &XmlFragmentRef) {
        let live: HashSet<ID> = read::Siblings::of(txn, root)
            .filter_map(|child| match child {
                Child::Element(element) => element_id(&element),
                Child::Text(_) | Child::Other => None,
            })
            .collect();
        let stale: Vec<ID> = self
            .blocks
            .keys()
            .copied()
            .filter(|id| !live.contains(id))
            .collect();
        for id in stale {
            self.remove(&id);
        }
    }

    /// Whether the cached blocks represent a single empty paragraph (`Body::parse` -> `None`).
    #[must_use]
    pub(crate) fn is_empty_document(&self) -> bool {
        self.blocks.len() == 1
            && self
                .blocks
                .values()
                .next()
                .is_some_and(|summary| summary.is_empty_paragraph)
    }

    /// Exact compact JSON byte length of the non-empty body, or `None` when the document
    /// has no body (empty root or one empty paragraph).
    #[must_use]
    pub(crate) fn body_bytes(&self) -> Option<usize> {
        if self.is_empty() || self.is_empty_document() {
            return None;
        }
        Some(
            usize::try_from(document_json_bytes(
                self.total_json_bytes,
                self.blocks.len(),
            ))
            .unwrap_or(usize::MAX),
        )
    }

    /// Enforces whole-document node count and JSON byte limits with the exact precedence
    /// of [`Body::parse`] (`TooManyNodes`, then empty-doc check, then `TooLarge`).
    ///
    /// # Errors
    ///
    /// Returns [`BodyError::TooManyNodes`] or [`BodyError::TooLarge`] when over the limit.
    pub(crate) fn check_whole_limits(&self) -> Result<(), BodyError> {
        check_totals(DocTotals {
            blocks: self.blocks.len(),
            nodes: self.total_nodes,
            board_views: self.total_board_views,
            json_bytes: self.total_json_bytes,
            is_empty_doc: self.is_empty_document(),
        })
    }

    /// Builds a fresh cache by projecting and validating every top-level block in `doc`
    /// one at a time, immediately dropping each block's JSON tree and stopping early as
    /// soon as `BODY_MAX_NODES` or `BODY_MAX_BYTES` is exceeded.
    ///
    /// # Errors
    ///
    /// Returns a [`BodyError`] if `doc` is not a valid body.
    pub(crate) fn build(doc: &Doc) -> Result<Self, BodyError> {
        let txn = doc.transact();
        let Some(root) = txn.get_xml_fragment(FIELD) else {
            return Ok(Self::new());
        };
        let Some(children) = read::children(&txn, &root) else {
            return Err(BodyError::InvalidNode {
                path: String::new(),
                problem: "holds something that is neither a node nor a text",
            });
        };
        let mut cache = Self::new();
        let max_nodes = u64::try_from(BODY_MAX_NODES).unwrap_or(u64::MAX);
        let max_bytes = u64::try_from(BODY_MAX_BYTES).unwrap_or(u64::MAX);
        for (index, child) in children.into_iter().enumerate() {
            match child {
                Child::Element(element) => {
                    let Some(id) = element_id(&element) else {
                        return Err(BodyError::InvalidNode {
                            path: format!("/content/{index}"),
                            problem: "root child is not a nested element",
                        });
                    };
                    let entry = project_and_validate_block(&txn, &element)?;
                    cache.upsert(id, entry);
                    if 1_u64.saturating_add(cache.total_nodes) > max_nodes {
                        return Err(BodyError::TooManyNodes);
                    }
                    if cache.len() >= 2
                        && document_json_bytes(cache.total_json_bytes, cache.len()) > max_bytes
                    {
                        return Err(BodyError::TooLarge);
                    }
                }
                Child::Text(_) => {
                    return Err(BodyError::InvalidNode {
                        path: format!("/content/{index}"),
                        problem: "a text stands at the root",
                    });
                }
                Child::Other => {
                    return Err(BodyError::InvalidNode {
                        path: format!("/content/{index}"),
                        problem: "shared content is neither a node nor a text",
                    });
                }
            }
        }
        cache.check_whole_limits()?;
        cache.order_files(&txn, &root);
        Ok(cache)
    }

    /// Updates `self` incrementally from `delta` after an in-place update on `doc`.
    ///
    /// Returns `Ok(())` if the updated document is a valid body within all allowlist,
    /// node, depth, table, and `BODY_MAX_BYTES` limits. Returns `Err(dirty)` with the
    /// set of dirty top-level block IDs if any block failed validation, the root child
    /// count no longer matches the cached elements, or whole-document limits were
    /// exceeded — signaling that incremental repair should run.
    pub(crate) fn apply_delta(
        &mut self,
        doc: &Doc,
        delta: &ApplyDelta,
    ) -> Result<(), BTreeSet<ID>> {
        let txn = doc.transact();
        let Some(root) = txn.get_xml_fragment(FIELD) else {
            self.clear();
            return Ok(());
        };

        self.drop_deleted(delta);
        let dirty = self.dirty_blocks(&txn, &root, delta);
        if self.reproject(&txn, &dirty).is_none()
            || !self.root_holds_only_blocks(&txn, &root)
            || self.check_whole_limits().is_err()
        {
            return Err(dirty);
        }
        self.order_files(&txn, &root);
        Ok(())
    }

    /// Drops the top-level blocks deleted in `delta`: O(log N + deleted).
    fn drop_deleted(&mut self, delta: &ApplyDelta) {
        for (&client, ranges) in delta.delete_set.iter() {
            for range in ranges.iter() {
                self.remove_range(client, range.start, range.end);
            }
        }
    }

    /// The top-level blocks to read again after `delta`: the live elements it put
    /// straight into the root's list (`parent_sub` is `None`), and the cached blocks
    /// whose subtrees or attributes it changed.
    fn dirty_blocks<T: ReadTxn>(
        &self,
        txn: &T,
        root: &XmlFragmentRef,
        delta: &ApplyDelta,
    ) -> BTreeSet<ID> {
        let first_child_id = root.first_child().map(|first| first.id());
        let mut list_check = RootListCheck::default();
        let mut dirty = BTreeSet::new();
        for &id in &delta.new_types {
            let Some(branch) = BranchID::get_nested(txn, &id) else {
                continue;
            };
            if branch.is_deleted() {
                continue;
            }
            if let Ok(XmlOut::Element(element)) = XmlOut::try_from(branch)
                && list_check.is_direct_list_child(
                    txn,
                    self,
                    root,
                    first_child_id.as_ref(),
                    id,
                    &element,
                )
            {
                dirty.insert(id);
            }
        }
        for id in &delta.changed_branches {
            if self.contains(id) {
                dirty.insert(*id);
            }
        }
        dirty
    }

    /// Projects and validates the `dirty` blocks again, and caches what they are now.
    /// `None` at the first that is gone, is no element or fails.
    fn reproject<T: ReadTxn>(&mut self, txn: &T, dirty: &BTreeSet<ID>) -> Option<()> {
        for &id in dirty {
            let branch = BranchID::get_nested(txn, &id)?;
            let Ok(XmlOut::Element(element)) = XmlOut::try_from(branch) else {
                return None;
            };
            let entry = project_and_validate_block(txn, &element).ok()?;
            self.upsert(id, entry);
        }
        Some(())
    }

    /// Whether the root holds the cached blocks and nothing else: as many children as
    /// blocks (no stray text, fragment or item that is no XML), and, when it holds any,
    /// a first child that no formatting item (`ItemContent::Format`, which is not
    /// counted) shadows.
    fn root_holds_only_blocks<T: ReadTxn>(&self, txn: &T, root: &XmlFragmentRef) -> bool {
        let root_len = usize::try_from(root.len(txn)).unwrap_or(usize::MAX);
        self.len() == root_len && (root_len == 0 || root.first_child().is_some())
    }

    /// How many board views the cached blocks have, matching [`Body::board_view_count`].
    #[must_use]
    pub(crate) fn board_views(&self) -> u64 {
        self.total_board_views
    }

    /// How many nodes the cached blocks have, the document itself not counted.
    #[cfg(feature = "test-util")]
    #[must_use]
    pub(crate) fn nodes(&self) -> u64 {
        self.total_nodes
    }

    /// Returns the deduplicated stored file names referenced by `image` and `file` nodes
    /// in exact document order, matching [`Body::file_ids`]: in `O(files)`, or by a walk
    /// of the root where two or more blocks hold files and their order is not kept.
    #[must_use]
    pub(crate) fn file_ids_in_order(&self, doc: &Doc) -> Vec<String> {
        match (self.file_ids.len(), &self.file_order) {
            (0, _) => Vec::new(),
            (1, _) => self
                .file_ids
                .values()
                .next()
                .map_or_else(Vec::new, |ids| ids.to_vec()),
            (_, Some(order)) => order.to_vec(),
            (_, None) => {
                let txn = doc.transact();
                txn.get_xml_fragment(FIELD).map_or_else(Vec::new, |root| {
                    self.walk_file_order(&txn, &root).into_vec()
                })
            }
        }
    }

    /// Keeps the order of the files of the blocks, read from `root`, where two or more
    /// blocks hold files and it is not kept already.
    fn order_files<T: ReadTxn>(&mut self, txn: &T, root: &XmlFragmentRef) {
        if self.file_ids.len() >= 2 && self.file_order.is_none() {
            self.file_order = Some(self.walk_file_order(txn, root));
        }
    }

    /// The `fileId`s of `file_ids`, deduplicated, in the order of the root's children.
    fn walk_file_order<T: ReadTxn>(&self, txn: &T, root: &XmlFragmentRef) -> Box<[String]> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut out: Vec<String> = Vec::new();
        let mut remaining = self.file_ids.len();
        for child in read::Siblings::of(txn, root) {
            if let Child::Element(element) = child
                && let Some(id) = element_id(&element)
                && let Some(ids) = self.file_ids.get(&id)
            {
                for file_id in ids {
                    if seen.insert(file_id.as_str()) {
                        out.push(file_id.clone());
                    }
                }
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
        out.into_boxed_slice()
    }
}

/// Projects and validates a single top-level `XmlElement` at depth 2 using
/// [`fvoci_model::Body::parse`], returning its compact summary and file IDs while
/// immediately dropping the temporary JSON tree.
pub(crate) fn project_and_validate_block<T: ReadTxn>(
    txn: &T,
    element: &XmlElementRef,
) -> Result<BlockEntry, BodyError> {
    let (value, nodes, has_empty_row_text) = project_element(txn, element)?;
    let wrapped = json!({"type": "doc", "content": [value]});
    let parsed = Body::parse(wrapped)?;
    match parsed {
        None => Ok(BlockEntry {
            summary: BlockSummary {
                nodes: 1,
                json_bytes: u32::try_from(EMPTY_PARAGRAPH_BYTES).unwrap_or(u32::MAX),
                is_empty_paragraph: true,
                has_empty_row_text,
                board_views: 0,
            },
            file_ids: Box::new([]),
        }),
        Some(body) => {
            let block_bytes = json_size_of(body.document()).saturating_sub(DOC_WRAPPER_BYTES);
            let file_ids: Box<[String]> = body.file_ids().into_iter().map(str::to_owned).collect();
            Ok(BlockEntry {
                summary: BlockSummary {
                    nodes: u32::try_from(nodes).unwrap_or(u32::MAX),
                    json_bytes: u32::try_from(block_bytes).unwrap_or(u32::MAX),
                    is_empty_paragraph: false,
                    has_empty_row_text,
                    board_views: u32::try_from(body.board_view_count()).unwrap_or(u32::MAX),
                },
                file_ids,
            })
        }
    }
}

/// Exact compact JSON byte length of `{"content":[...],"type":"doc"}` for `block_count`
/// non-empty blocks whose individual compact JSON lengths sum to `sum_block_bytes`.
#[must_use]
fn document_json_bytes(sum_block_bytes: u64, block_count: usize) -> u64 {
    let wrapper = u64::try_from(DOC_WRAPPER_BYTES).unwrap_or(u64::MAX);
    let commas = u64::try_from(block_count.saturating_sub(1)).unwrap_or(u64::MAX);
    wrapper
        .saturating_add(sum_block_bytes)
        .saturating_add(commas)
}

/// Whole-document aggregate counts checked against `BODY_MAX_NODES` and `BODY_MAX_BYTES`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DocTotals {
    pub(crate) blocks: usize,
    pub(crate) nodes: u64,
    pub(crate) board_views: u64,
    pub(crate) json_bytes: u64,
    pub(crate) is_empty_doc: bool,
}

/// Enforces `BODY_MAX_NODES`, `BODY_MAX_BOARD_VIEWS` and `BODY_MAX_BYTES` in the exact
/// order of [`Body::parse`].
pub(crate) fn check_totals(totals: DocTotals) -> Result<(), BodyError> {
    if totals.blocks == 0 {
        return Ok(());
    }
    let max_nodes = u64::try_from(BODY_MAX_NODES).unwrap_or(u64::MAX);
    if 1_u64.saturating_add(totals.nodes) > max_nodes {
        return Err(BodyError::TooManyNodes);
    }
    if totals.board_views > u64::try_from(BODY_MAX_BOARD_VIEWS).unwrap_or(u64::MAX) {
        return Err(BodyError::TooManyBoardViews);
    }
    if totals.is_empty_doc {
        return Ok(());
    }
    let max_bytes = u64::try_from(BODY_MAX_BYTES).unwrap_or(u64::MAX);
    if document_json_bytes(totals.json_bytes, totals.blocks) > max_bytes {
        return Err(BodyError::TooLarge);
    }
    Ok(())
}

/// Memoized classifier verifying that newly inserted `XmlElement`s belong to `root`'s
/// sequence list (`parent_sub` is `None`) rather than a map entry (`parent_sub` is
/// `Some(_)`), visiting each root-list item at most once across `apply_delta`.
///
/// In `yrs 0.28`, `Xml::parent()` returns `Some(XmlOut::Fragment(root))` for map entries
/// attached to `root` as well as list children, whereas each `Branch` links sequence
/// items (`parent_sub == None`) into `branch.start` and map entries into disjoint chains
/// in `branch.map`. Walking `Siblings::next_back` until hitting either an already-cached
/// (or already-confirmed) root-list element or the list's leftmost `XmlOut` and matching
/// that head against `root.first_child()` distinguishes `branch.start` from every map
/// chain (including multi-client concurrent map chains on the same key).
#[derive(Default)]
struct RootListCheck {
    in_list: HashSet<ID>,
    not_in_list: HashSet<ID>,
}

impl RootListCheck {
    fn is_direct_list_child<T: ReadTxn>(
        &mut self,
        txn: &T,
        cache: &BlockCache,
        root: &XmlFragmentRef,
        first_child_id: Option<&BranchID>,
        id: ID,
        element: &XmlElementRef,
    ) -> bool {
        if !matches!(element.parent(), Some(XmlOut::Fragment(parent)) if parent == *root) {
            return false;
        }
        if cache.contains(&id) || self.in_list.contains(&id) {
            return true;
        }
        if self.not_in_list.contains(&id) {
            return false;
        }
        let mut visited = vec![id];
        let mut leftmost = BranchID::Nested(id);
        let mut siblings = element.siblings(txn);
        while let Some(prev) = siblings.next_back() {
            let prev_branch_id = prev.id();
            if let BranchID::Nested(prev_id) = &prev_branch_id {
                if matches!(prev, XmlOut::Element(_))
                    && (cache.contains(prev_id) || self.in_list.contains(prev_id))
                {
                    self.in_list.extend(visited);
                    return true;
                }
                if self.not_in_list.contains(prev_id) {
                    self.not_in_list.extend(visited);
                    return false;
                }
                if matches!(prev, XmlOut::Element(_)) {
                    visited.push(*prev_id);
                }
            }
            leftmost = prev_branch_id;
        }
        if first_child_id == Some(&leftmost) {
            self.in_list.extend(visited);
            true
        } else {
            self.not_in_list.extend(visited);
            false
        }
    }
}

/// Returns the immutable nested [`ID`] of an XML element, or `None` for a root branch.
#[must_use]
pub(crate) fn element_id(element: &XmlElementRef) -> Option<ID> {
    let branch: &Branch = element.as_ref();
    match branch.id() {
        BranchID::Nested(id) => Some(id),
        BranchID::Root(_) => None,
    }
}

#[cfg(test)]
mod tests;
