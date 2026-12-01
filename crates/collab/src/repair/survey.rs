//! The survey of a repair: a walk over shared content that judges every node and notes
//! what to delete and which tables to mend, without changing anything.

use std::collections::BTreeSet;

use fvoci_model::{BODY_MAX_DEPTH, BodyError};
use serde_json::{Value, json};
use yrs::{ArrayRef, ID, ReadTxn, XmlElementRef, XmlFragment as _, XmlFragmentRef};

use super::Cuts;
use super::judge::{
    self, ContentAccum, NodeSummary, is_valid_root_block, judge_element, judge_text_nodes,
};
use super::table::{
    KeptCellMetrics, RowCellMetrics, TABLE_CELL_SHELL_BYTES, TABLE_HEADER_SHELL_BYTES,
    check_standalone_row_limits, summarize_mended_table,
};
use crate::block_cache::{BlockCache, BlockEntry, BlockSummary, element_id};
use crate::mend::{self, CellAt, Mend, SurveyedRow};
use crate::read::{self, Child};
use crate::schema;

/// A walk over shared content that judges every node and notes which to delete,
/// without changing anything.
pub(super) struct Survey<'txn, T> {
    pub(super) txn: &'txn T,
}

/// What a survey found below one non-table element.
#[derive(Debug, Default)]
struct ElementSurvey {
    content: ContentAccum,
    changes: Changes,
}

/// Outcome of surveying one child under a parent.
#[derive(Debug)]
enum ChildOutcome {
    Element(NodeSummary),
    Text(Vec<judge::TextRun>),
}

/// A kept top-level block surveyed during repair, with its exact post-repair cache entry.
#[derive(Debug)]
pub(super) struct KeptSurveyBlock {
    pub(super) id: ID,
    pub(super) element: XmlElementRef,
    pub(super) entry: BlockEntry,
    /// Whether a mend may have changed it after its survey: a table, or a toggle, which
    /// may hold tables.
    pub(super) may_be_mended: bool,
}

/// What [`Survey::root_cached`] collected without materializing clean or non-table blocks'
/// JSON trees.
#[derive(Debug, Default)]
pub(super) struct CachedRootSurvey {
    pub(super) kept_blocks: usize,
    pub(super) kept_nodes: u64,
    pub(super) kept_board_views: u64,
    pub(super) kept_json_bytes: u64,
    pub(super) only_empty_paragraph: bool,
    pub(super) changes: Changes,
    pub(super) surveyed_kept: Vec<KeptSurveyBlock>,
    pub(super) surveyed_removed: Vec<ID>,
}

/// What a repair changes below a node: the children to delete, parent by parent, and
/// the mends of tables, made after them.
#[derive(Debug, Default)]
pub(super) struct Changes {
    pub(super) cuts: Vec<Cuts>,
    pub(super) mends: Vec<Mend>,
    /// Non-root `XmlElement` parents that had a cut at index 0, checked post-cut for
    /// exposed non-countable `ItemContent::Format`.
    pub(super) cut_elements: Vec<XmlElementRef>,
}

impl Changes {
    /// Notes the children of a parent that are to be deleted, if there are any.
    fn note(&mut self, parent: &ArrayRef, indexes: Vec<u32>) {
        if !indexes.is_empty() {
            self.cuts.push(Cuts {
                parent: parent.clone(),
                indexes,
            });
        }
    }

    /// Notes cuts on a non-root element parent, recording it if index 0 is cut.
    fn note_element(&mut self, element: &XmlElementRef, indexes: Vec<u32>) {
        if indexes.first() == Some(&0) {
            self.cut_elements.push(element.clone());
        }
        self.note(element.as_ref(), indexes);
    }

    /// Takes on the changes below a node that stays.
    fn take(&mut self, below: Self) {
        self.cuts.extend(below.cuts);
        self.mends.extend(below.mends);
        self.cut_elements.extend(below.cut_elements);
    }

    /// How many changes of each kind there are, to go back to.
    fn mark(&self) -> (usize, usize, usize) {
        (self.cuts.len(), self.mends.len(), self.cut_elements.len())
    }

    /// Drops what was noted after a mark: the changes below a node that goes.
    fn rewind(&mut self, (cuts, mends, cut_elements): (usize, usize, usize)) {
        self.cuts.truncate(cuts);
        self.mends.truncate(mends);
        self.cut_elements.truncate(cut_elements);
    }
}

/// What [`Survey::row`] produced for one surviving table row.
#[derive(Debug)]
struct RowSurvey {
    light_row: Value,
    surveyed_row: SurveyedRow,
    cell_metrics: Vec<RowCellMetrics>,
}

impl<T: ReadTxn> Survey<'_, T> {
    /// Surveys the document while skipping clean top-level blocks from `cached` (blocks
    /// not in `dirty` and without empty text inside a `tableRow`), walking `root`'s
    /// linked list directly without allocating a `Vec` of all root children.
    pub(super) fn root_cached(
        &self,
        root: &XmlFragmentRef,
        cached: Option<(&BlockCache, &BTreeSet<ID>)>,
    ) -> Result<CachedRootSurvey, BodyError> {
        let mut out = CachedRootSurvey::default();
        let mut own = Vec::new();
        let mut count = 0_u32;
        let mut children = read::Siblings::of(self.txn, root);
        while let Some(child) = children.next() {
            let index = count;
            count = count.saturating_add(1);
            if let Some((cache, dirty)) = cached
                && let Child::Element(element) = &child
                && let Some(id) = element_id(element)
                && !dirty.contains(&id)
                && let Some(summary) = cache.get(&id)
                && !summary.has_empty_row_text
            {
                out.kept_blocks += 1;
                out.kept_nodes = out.kept_nodes.saturating_add(u64::from(summary.nodes));
                out.kept_board_views = out
                    .kept_board_views
                    .saturating_add(u64::from(summary.board_views));
                out.kept_json_bytes = out
                    .kept_json_bytes
                    .saturating_add(u64::from(summary.json_bytes));
                out.only_empty_paragraph = out.kept_blocks == 1 && summary.is_empty_paragraph;
                continue;
            }
            if let Err(err) = self.survey_root_child(index, child, &mut out, &mut own) {
                // Whatever a child fails, a root that holds what is no XML fails as that.
                let rest = u32::try_from(children.count()).unwrap_or(u32::MAX);
                if count.saturating_add(rest) != root.len(self.txn) {
                    return Err(BodyError::InvalidNode {
                        path: String::new(),
                        problem: "the root holds something that is neither a node nor a text",
                    });
                }
                return Err(err);
            }
        }
        if count != root.len(self.txn) {
            return Err(BodyError::InvalidNode {
                path: String::new(),
                problem: "the root holds something that is neither a node nor a text",
            });
        }
        out.changes.note(root.as_ref(), own);
        Ok(out)
    }

    fn survey_root_child(
        &self,
        index: u32,
        child: Child,
        out: &mut CachedRootSurvey,
        own: &mut Vec<u32>,
    ) -> Result<(), BodyError> {
        let noted = out.changes.mark();
        let elem = match &child {
            Child::Element(element) => element_id(element).map(|id| (id, element.clone())),
            Child::Text(_) | Child::Other => None,
        };
        match self.child(child, 2, &mut out.changes)? {
            Some(ChildOutcome::Element(summary)) if is_valid_root_block(&summary) => {
                let nodes = u64::try_from(summary.nodes).unwrap_or(u64::MAX);
                let bytes = u64::try_from(summary.json_bytes).unwrap_or(u64::MAX);
                out.kept_blocks += 1;
                out.kept_nodes = out.kept_nodes.saturating_add(nodes);
                out.kept_board_views = out
                    .kept_board_views
                    .saturating_add(u64::try_from(summary.board_views).unwrap_or(u64::MAX));
                out.kept_json_bytes = out.kept_json_bytes.saturating_add(bytes);
                out.only_empty_paragraph = out.kept_blocks == 1 && summary.is_empty_paragraph;
                if let Some((id, element)) = elem {
                    let may_be_mended = matches!(summary.kind, "table" | "details");
                    out.surveyed_kept.push(KeptSurveyBlock {
                        id,
                        element,
                        entry: BlockEntry {
                            summary: BlockSummary {
                                nodes: u32::try_from(summary.nodes).unwrap_or(u32::MAX),
                                json_bytes: u32::try_from(summary.json_bytes).unwrap_or(u32::MAX),
                                is_empty_paragraph: summary.is_empty_paragraph,
                                has_empty_row_text: false,
                                board_views: u32::try_from(summary.board_views).unwrap_or(u32::MAX),
                            },
                            file_ids: summary.file_ids.into_boxed_slice(),
                        },
                        may_be_mended,
                    });
                }
            }
            _ => {
                out.changes.rewind(noted);
                own.push(index);
                if let Some((id, _)) = elem {
                    out.surveyed_removed.push(id);
                }
            }
        }
        Ok(())
    }

    /// Surveys the children of an element, which are at `depth`. `None` if the element
    /// holds something that is neither a node nor a text, and so goes whole.
    fn element(
        &self,
        element: &XmlElementRef,
        depth: usize,
    ) -> Result<Option<ElementSurvey>, BodyError> {
        let Some(children) = read::children(self.txn, element) else {
            return Ok(None);
        };
        let mut found = ElementSurvey::default();
        let mut own = Vec::new();
        for (index, child) in children.into_iter().enumerate() {
            match self.child(child, depth, &mut found.changes)? {
                Some(ChildOutcome::Element(summary)) => found.content.push_element(summary),
                Some(ChildOutcome::Text(runs)) => found.content.push_text_runs(runs),
                None => own.push(index_of(index)),
            }
        }
        found.changes.note_element(element, own);
        Ok(Some(found))
    }

    /// Judges a table at `depth` whole: its rows (with zero-clone cell-content surveys),
    /// then its grid via [`mend::mend_grid`] and [`fvoci_model::TableGrid`]. `None` if it
    /// is to be deleted.
    fn table(
        &self,
        table: &XmlElementRef,
        depth: usize,
        changes: &mut Changes,
    ) -> Result<Option<NodeSummary>, BodyError> {
        let Some(children) = read::children(self.txn, table) else {
            return Ok(None);
        };
        let mut below = Changes::default();
        let mut light_rows = Vec::new();
        let mut rows = Vec::new();
        let mut row_metrics = Vec::new();
        let mut own = Vec::new();
        let mut has_non_row = false;
        for (index, child) in children.into_iter().enumerate() {
            let stays = match child {
                Child::Element(row) if row.tag().as_ref() == "tableRow" => {
                    self.row(row, depth + 1, &mut below)?.map(|surveyed| {
                        light_rows.push(surveyed.light_row);
                        rows.push(surveyed.surveyed_row);
                        row_metrics.push(surveyed.cell_metrics);
                    })
                }
                other => match self.child(other, depth + 1, &mut below)? {
                    Some(ChildOutcome::Text(runs)) if runs.is_empty() => Some(()),
                    Some(_) => {
                        has_non_row = true;
                        Some(())
                    }
                    None => None,
                },
            };
            if stays.is_none() {
                own.push(index_of(index));
            }
        }
        // Anything but rows that stays makes the table go, as in an editor.
        if has_non_row || light_rows.is_empty() {
            return Ok(None);
        }
        below.note_element(table, own);
        let light_table = read::element_node(self.txn, table, light_rows);
        let (mended_table, mends) = mend::mend_grid(light_table, &rows)?;
        let Some(summary) = summarize_mended_table(&mended_table, &row_metrics)? else {
            return Ok(None);
        };
        changes.take(below);
        changes.mends.extend(mends);
        Ok(Some(summary))
    }

    /// Judges a row of a table at `depth`: its stub JSON row for `TableGrid` (with an
    /// empty cell where a cell that fails was), its `SurveyedRow`, and real cell metrics.
    /// `None` if the row is to be deleted.
    fn row(
        &self,
        row: XmlElementRef,
        depth: usize,
        changes: &mut Changes,
    ) -> Result<Option<RowSurvey>, BodyError> {
        if depth > BODY_MAX_DEPTH {
            return Err(BodyError::TooDeep);
        }
        let Some(children) = read::children(self.txn, &row) else {
            return Ok(None);
        };
        let mut below = Changes::default();
        let mut light_cells = Vec::new();
        let mut cells = Vec::new();
        let mut cell_metrics = Vec::new();
        let mut own = Vec::new();
        let mut has_non_cell = false;
        for (index, child) in children.into_iter().enumerate() {
            let cell = match &child {
                Child::Element(element) if is_cell(element.tag()) => Some(element.clone()),
                _ => None,
            };
            match (self.child(child, depth + 1, &mut below)?, cell) {
                (Some(ChildOutcome::Element(summary)), Some(element)) => {
                    let unspanned = if summary.kind == "tableHeader" {
                        TABLE_HEADER_SHELL_BYTES
                    } else {
                        TABLE_CELL_SHELL_BYTES
                    };
                    light_cells.push(read::element_node(
                        self.txn,
                        &element,
                        vec![json!({"type": "paragraph"})],
                    ));
                    cells.push(CellAt::Kept(element));
                    cell_metrics.push(RowCellMetrics::Kept(KeptCellMetrics {
                        nodes: summary.nodes,
                        height: summary.height,
                        unspanned_shell_bytes: unspanned,
                        content_suffix_bytes: summary.json_bytes.saturating_sub(unspanned),
                        file_ids: summary.file_ids,
                    }));
                }
                // A text with nothing in it, which an editor passes over, goes: then
                // the row's children are its cells, and a cell put in counts among them.
                (Some(ChildOutcome::Text(runs)), None) if runs.is_empty() => {
                    own.push(index_of(index));
                }
                (Some(_), None) => has_non_cell = true,
                (None, Some(element)) => {
                    own.push(index_of(index));
                    let unspanned = if element.tag().as_ref() == "tableHeader" {
                        TABLE_HEADER_SHELL_BYTES
                    } else {
                        TABLE_CELL_SHELL_BYTES
                    };
                    light_cells.push(read::element_node(
                        self.txn,
                        &element,
                        vec![json!({"type": "paragraph"})],
                    ));
                    cells.push(CellAt::Put(element));
                    cell_metrics.push(RowCellMetrics::Put {
                        unspanned_shell_bytes: unspanned,
                    });
                }
                (None, None) => own.push(index_of(index)),
                (Some(ChildOutcome::Text(_)), Some(_)) => {
                    return Err(BodyError::InvalidNode {
                        path: String::new(),
                        problem: "a table cell yielded text instead of an element",
                    });
                }
            }
        }
        // Anything but cells that stays makes the row go, as in an editor.
        if has_non_cell {
            return Ok(None);
        }
        // Check standalone row limits in exact `Body::parse` precedence order.
        check_standalone_row_limits(&cell_metrics)?;
        below.note_element(&row, own);
        let light_row = read::element_node(self.txn, &row, light_cells);
        changes.take(below);
        Ok(Some(RowSurvey {
            light_row,
            surveyed_row: SurveyedRow {
                element: row,
                cells,
            },
            cell_metrics,
        }))
    }

    /// Judges one child at `depth`: its summary if it stays, `None` if it is to be
    /// deleted. The deletions below a child that stays are added to `changes`; those
    /// below one that goes are dropped, as they go with it.
    fn child(
        &self,
        child: Child,
        depth: usize,
        changes: &mut Changes,
    ) -> Result<Option<ChildOutcome>, BodyError> {
        match child {
            Child::Element(element) => {
                if depth > BODY_MAX_DEPTH {
                    return Err(BodyError::TooDeep);
                }
                if element.tag().as_ref() == "table" {
                    return self
                        .table(&element, depth, changes)
                        .map(|opt| opt.map(ChildOutcome::Element));
                }
                let Some(below) = self.element(&element, depth + 1)? else {
                    return Ok(None);
                };
                let shell = read::element_node(self.txn, &element, Vec::new());
                let tag = element.tag();
                if let Some(summary) = judge_element(
                    tag.as_ref(),
                    schema::place(tag.as_ref()),
                    &shell,
                    below.content,
                )? {
                    changes.take(below.changes);
                    Ok(Some(ChildOutcome::Element(summary)))
                } else {
                    Ok(None)
                }
            }
            Child::Text(text) => {
                let Some(nodes) = read::text_nodes(self.txn, &text) else {
                    return Ok(None);
                };
                if !nodes.is_empty() && depth > BODY_MAX_DEPTH {
                    return Err(BodyError::TooDeep);
                }
                Ok(judge_text_nodes(nodes)?.map(ChildOutcome::Text))
            }
            Child::Other => Ok(None),
        }
    }
}

/// The index of a child. A Y document has no more children under one parent than fit.
fn index_of(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

/// Whether an element of this name is a cell of a table.
fn is_cell(tag: &str) -> bool {
    matches!(tag, "tableCell" | "tableHeader")
}
