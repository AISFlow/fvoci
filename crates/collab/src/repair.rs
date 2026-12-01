//! Repairing a Y document that the allowlist refuses.

mod judge;
mod survey;
mod table;

use std::collections::BTreeSet;

use fvoci_model::{Body, BodyError};
use yrs::{
    Array, ArrayRef, Doc, ID, IdSet, ReadTxn, Transact, TransactionMut, XmlElementRef,
    XmlFragment as _, XmlFragmentRef,
};

use self::survey::{Changes, KeptSurveyBlock, Survey};
use crate::FIELD;
use crate::block_cache::{
    ApplyDelta, BlockCache, DocTotals, check_totals, project_and_validate_block,
};
use crate::mend::{self, Mend};
use crate::project::{project, to_body};
use crate::read;

/// What an in-place repair did on a [`crate::BodyDoc`], without materializing the full
/// [`Body`] JSON tree on the hot path.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InPlaceRepair {
    /// How many nodes and texts were deleted, each with all it held.
    pub deleted: usize,
    /// How many cells of tables were put in, or had their spans written again, to mend
    /// the tables' grids.
    pub mended: usize,
    /// The deletions and what mended the tables, as a version 1 update for the editors
    /// that hold the document; `None` if nothing was changed.
    pub update: Option<Vec<u8>>,
}

impl InPlaceRepair {
    /// No repair was needed.
    #[must_use]
    pub(crate) const fn none() -> Self {
        Self {
            deleted: 0,
            mended: 0,
            update: None,
        }
    }
}

/// What a repair did.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Repair {
    /// How many nodes and texts were deleted, each with all it held.
    pub deleted: usize,
    /// How many cells of tables were put in, or had their spans written again, to mend
    /// the tables' grids (`mend.rs`): by the server alone, as no editor does. With
    /// [`Self::deleted`] 0, the document was a body already and is as it was.
    pub mended: usize,
    /// The deletions and what mended the tables, as a version 1 update for the editors
    /// that hold the document; `None` if nothing was changed.
    pub update: Option<Vec<u8>>,
    /// The body of the document as it now is; `None` for no body.
    pub body: Option<Body>,
}

/// Repairs a Y document in place: deletes from it what keeps it from being a body,
/// mends any broken table grid, and gives the body that is left.
///
/// Two edits that are each valid can merge into a document that is not: two people each
/// delete one of the last two entries of a list, and a list without entries is left.
/// Every editor deletes shared content its schema refuses (as long as it is made
/// without its content check, with which it keeps the content and stops editing),
/// and so does this, with the
/// allowlist as the judge: a node that fails by itself is deleted with all it holds (a
/// kind nobody knows, an attribute that is not allowed, too few children, a child of a
/// kind it may not hold, a list entry that does not start with a paragraph), from the
/// bottom up, so that a parent is judged with the children it has left. A text is
/// deleted whole if a run of it fails. Deleting is the same whoever does it and however
/// often, so the editors and the server end with the same document.
///
/// A table is mended, not only deleted from: what the merge of two edits leaves in a
/// table that does not fill its grid (a row a cell short, a span past the last row) is
/// written here, as `mend.rs` says, and the editors are sent it. A cell that fails is
/// deleted as every editor deletes it, and an empty one is put in its place; a row that
/// holds anything but cells goes whole, as in an editor.
///
/// The allowlist refuses more than the editor's schema, which checks no value: a
/// heading of level 9 or a link to `javascript:` stays in an editor and is deleted here.
/// At the root an editor wraps a node the document may not hold (a list entry, a
/// mention) instead of deleting it; this deletes it, and a text at the root, on which
/// an editor's binding throws. And a node that holds letters or values where its
/// children belong, which an editor passes over, is deleted whole.
///
/// The deletions and table mends are applied directly to `doc` without copying it;
/// nothing is changed if `doc` is a body already or if surveying and validating what
/// would be left returns an error. What the repair writes is written as a client named
/// by the document ([`writer_for`]): the same document is repaired into the same
/// changes. A server that opens a document takes its logged updates again, each
/// followed by the repair logged after it; the update is repaired as it was, and the
/// logged repair then adds nothing, where one written as a new client would have added
/// its cells to the first's.
///
/// # Errors
///
/// Nothing is deleted when an error is returned before mutations begin.
///
/// Returns [`BodyError::TooLarge`], [`BodyError::TooDeep`], [`BodyError::TooManyNodes`] or
/// [`BodyError::TableTooLarge`] if what would be left is past a limit, or a node that is
/// judged is past one by itself: deleting what fails is not meant to bring a document
/// under a limit. Returns [`BodyError::InvalidNode`] with an empty path if the root
/// itself holds letters or values (there is no node to delete in their place) or if
/// more than a thousand separate stretches of children would have to be deleted (a
/// repair is for what a merge of edits leaves, and each stretch costs a walk through
/// its parent). Any other error means the document would still be refused with the
/// deletions.
pub(crate) fn repaired(doc: &Doc) -> Result<Repair, BodyError> {
    repaired_by(doc, None)
}

/// The first client a repair writes as: past every client an editor picks, which are
/// below 2³².
const FIRST_WRITER: u64 = 1 << 32;

/// How many clients a repair may write as: those from [`FIRST_WRITER`] up to 2⁵³, past
/// which no client is (an editor in a browser reads one as a number).
const WRITERS: u64 = (1 << 53) - FIRST_WRITER;

/// The client a repair of `doc` writes as, named by what the document holds: where the
/// changes of each of its clients end. Two documents with the same changes are repaired
/// as one client into the same changes; once it has written, the document holds more,
/// and its next repair is another client's.
fn writer_for(doc: &Doc) -> u64 {
    let mut ends: Vec<(u64, u32)> = doc
        .transact()
        .state_vector()
        .iter()
        .map(|(client, end)| (client.get(), *end))
        .collect();
    ends.sort_unstable();
    // FNV-1a over 64 bits: the same in every build and on every machine, which the
    // standard library's hashers are not promised to be.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (client, end) in ends {
        for byte in client.to_le_bytes().into_iter().chain(end.to_le_bytes()) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    FIRST_WRITER + hash % WRITERS
}

/// [`repaired`], what it writes written as `writer`, or as the client the document names
/// ([`writer_for`]) if `None`: a test names one to have the same changes from any
/// document.
///
/// # Errors
///
/// As [`repaired`].
pub(crate) fn repaired_by(doc: &Doc, writer: Option<u64>) -> Result<Repair, BodyError> {
    if let Ok(body) = to_body(doc) {
        return Ok(Repair {
            deleted: 0,
            mended: 0,
            update: None,
            body,
        });
    }
    deleting(doc, writer)
}

/// Repairs `doc` in place when it is no body, after surveying and validating what would
/// be left before mutating anything.
///
/// # Errors
///
/// As [`repaired`].
fn deleting(doc: &Doc, writer: Option<u64>) -> Result<Repair, BodyError> {
    let writer = writer.unwrap_or_else(|| writer_for(doc));
    let root = doc.get_or_insert_xml_fragment(FIELD);
    let survey = {
        let txn = doc.transact();
        Survey { txn: &txn }.root_cached(&root, None)?
    };
    check_totals(DocTotals {
        blocks: survey.kept_blocks,
        nodes: survey.kept_nodes,
        board_views: survey.kept_board_views,
        json_bytes: survey.kept_json_bytes,
        is_empty_doc: survey.only_empty_paragraph,
    })?;
    let Changes {
        cuts,
        mends,
        cut_elements: _,
    } = survey.changes;
    if cuts.iter().map(Cuts::stretches).sum::<usize>() > MAX_STRETCHES {
        return Err(BodyError::InvalidNode {
            path: String::new(),
            problem: "more separate parts of the document fail than a repair deletes",
        });
    }
    let checked = if mends.is_empty() {
        None
    } else {
        Some(mend::check_mends(doc, writer, &mends)?)
    };
    let deleted = cuts.iter().map(|cuts| cuts.indexes.len()).sum();
    let mended = mends.iter().map(Mend::cells).sum();
    let Some(checked) = checked else {
        let mut txn = doc.transact_mut();
        for cuts in &cuts {
            cuts.make(&mut txn);
        }
        let body = project(&txn, &root)?;
        let update = (deleted > 0).then(|| txn.encode_update_v1());
        drop(txn);
        return Ok(Repair {
            deleted,
            mended: 0,
            update,
            body,
        });
    };
    let update = checked.apply_after(&cuts)?;
    let body = {
        let txn = doc.transact();
        project(&txn, &root)?
    };
    Ok(Repair {
        deleted,
        mended,
        update: Some(update),
        body,
    })
}

/// Validates `doc` incrementally using `cache` and `delta`, repairing only dirty top-level
/// blocks (plus any tables with empty text inside rows) when validation fails.
///
/// Returns the repair summary and the `IdSet` of items deleted by a deletion-only repair
/// (empty when no repair ran or when table mends also added items).
pub(crate) fn validate_or_repair_in_place(
    doc: &Doc,
    cache: &mut BlockCache,
    delta: &ApplyDelta,
) -> Result<(InPlaceRepair, IdSet), BodyError> {
    match cache.apply_delta(doc, delta) {
        Ok(()) => Ok((InPlaceRepair::none(), IdSet::new())),
        Err(dirty) => deleting_with_cache(doc, cache, Some(&dirty)),
    }
}

/// Validates `doc` block-by-block into a fresh [`BlockCache`], repairing `doc` in place
/// and populating the cache if `doc` is not yet a valid body.
pub(crate) fn build_or_repair_cache(
    doc: &Doc,
) -> Result<(BlockCache, InPlaceRepair, IdSet), BodyError> {
    if let Ok(cache) = BlockCache::build(doc) {
        return Ok((cache, InPlaceRepair::none(), IdSet::new()));
    }
    let mut cache = BlockCache::new();
    let (repair, repair_ds) = deleting_with_cache(doc, &mut cache, None)?;
    Ok((cache, repair, repair_ds))
}

/// Repairs `doc` in place while reusing clean entries from `cache` (when `dirty` is
/// `Some`) and refreshing `cache` for all surveyed blocks after applying cuts and mends.
fn deleting_with_cache(
    doc: &Doc,
    cache: &mut BlockCache,
    dirty: Option<&BTreeSet<ID>>,
) -> Result<(InPlaceRepair, IdSet), BodyError> {
    let writer = writer_for(doc);
    let root = doc.get_or_insert_xml_fragment(FIELD);
    let survey = {
        let txn = doc.transact();
        Survey { txn: &txn }.root_cached(&root, dirty.map(|ids| (&*cache, ids)))?
    };
    check_totals(DocTotals {
        blocks: survey.kept_blocks,
        nodes: survey.kept_nodes,
        board_views: survey.kept_board_views,
        json_bytes: survey.kept_json_bytes,
        is_empty_doc: survey.only_empty_paragraph,
    })?;
    let Changes {
        cuts,
        mends,
        cut_elements,
    } = survey.changes;
    if cuts.iter().map(Cuts::stretches).sum::<usize>() > MAX_STRETCHES {
        return Err(BodyError::InvalidNode {
            path: String::new(),
            problem: "more separate parts of the document fail than a repair deletes",
        });
    }
    let checked = if mends.is_empty() {
        None
    } else {
        Some(mend::check_mends(doc, writer, &mends)?)
    };
    let deleted = cuts.iter().map(|cuts| cuts.indexes.len()).sum();
    let mended = mends.iter().map(Mend::cells).sum();
    let Some(checked) = checked else {
        let mut txn = doc.transact_mut();
        for cuts in &cuts {
            cuts.make(&mut txn);
        }
        refresh_cache_after_repair(
            &txn,
            &root,
            cache,
            survey.surveyed_kept,
            &survey.surveyed_removed,
            &cut_elements,
            RepairKind::CutsOnly,
        )?;
        let update = (deleted > 0).then(|| txn.encode_update_v1());
        txn.commit();
        let repair_ds = txn.delete_set().clone();
        drop(txn);
        return Ok((
            InPlaceRepair {
                deleted,
                mended: 0,
                update,
            },
            repair_ds,
        ));
    };
    let update = checked.apply_after(&cuts)?;
    {
        let txn = doc.transact();
        refresh_cache_after_repair(
            &txn,
            &root,
            cache,
            survey.surveyed_kept,
            &survey.surveyed_removed,
            &cut_elements,
            RepairKind::WithMends,
        )?;
    }
    Ok((
        InPlaceRepair {
            deleted,
            mended,
            update: Some(update),
        },
        IdSet::new(),
    ))
}

/// Whether an in-place repair performed only cuts or also inserted table-mend cells.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RepairKind {
    CutsOnly,
    WithMends,
}

/// Updates `cache` for all blocks surveyed during repair and re-verifies root and cut
/// parent integrity and whole-document limits against `doc`, mirroring
/// `project(&txn, &root)?` without re-projecting clean or non-mended large blocks.
fn refresh_cache_after_repair<T: ReadTxn>(
    txn: &T,
    root: &XmlFragmentRef,
    cache: &mut BlockCache,
    kept: Vec<KeptSurveyBlock>,
    removed: &[ID],
    cut_elements: &[XmlElementRef],
    kind: RepairKind,
) -> Result<(), BodyError> {
    for id in removed {
        cache.remove(id);
    }
    for element in cut_elements {
        // A cut can leave a parent that holds what is no XML (a formatting item first,
        // which is not counted). Reading the whole document says where.
        if !read::holds_only_xml(txn, element) {
            let _ = project(txn, root)?;
            return Err(BodyError::InvalidNode {
                path: String::new(),
                problem: "holds something that is neither a node nor a text",
            });
        }
    }
    for block in kept {
        let entry = if kind == RepairKind::WithMends && block.may_be_mended {
            project_and_validate_block(txn, &block.element)?
        } else {
            block.entry
        };
        cache.upsert(block.id, entry);
    }
    let root_len = usize::try_from(root.len(txn)).unwrap_or(usize::MAX);
    if cache.len() > root_len {
        cache.retain_live_root_elements(txn, root);
    }
    if cache.len() != root_len || (root_len > 0 && root.first_child().is_none()) {
        return Err(BodyError::InvalidNode {
            path: String::new(),
            problem: "holds something that is neither a node nor a text",
        });
    }
    cache.check_whole_limits()?;
    Ok(())
}

/// How many stretches of neighbouring children a repair deletes at most. The library
/// deletes by index and walks to it from the front of the parent, over what was deleted
/// before as well, so a repair costs about this many walks through a parent. What two
/// edits leave when they merge is a stretch or two; a document that fails in a thousand
/// separate places was made to.
const MAX_STRETCHES: usize = 1000;

/// The children of one parent to delete: their indexes, in order.
#[derive(Debug)]
pub(crate) struct Cuts {
    parent: ArrayRef,
    indexes: Vec<u32>,
}

impl Cuts {
    /// The stretches of neighbouring children among them: where each begins and how
    /// many it is long.
    fn each_stretch(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.indexes
            .chunk_by(|one, next| one.checked_add(1) == Some(*next))
            .filter_map(|stretch| Some((*stretch.first()?, u32::try_from(stretch.len()).ok()?)))
    }

    fn stretches(&self) -> usize {
        self.each_stretch().count()
    }

    /// Deletes the children, each stretch of neighbours at once, from the last to the
    /// first, so that no deletion moves the place of another.
    pub(crate) fn make(&self, txn: &mut TransactionMut<'_>) {
        let stretches: Vec<(u32, u32)> = self.each_stretch().collect();
        for (start, length) in stretches.into_iter().rev() {
            // The indexes were read from this parent, so the stretch is there;
            // deleting past the end of a parent would panic in the library.
            if start.saturating_add(length) <= self.parent.len(txn) {
                self.parent.remove_range(txn, start, length);
            }
        }
    }
}
