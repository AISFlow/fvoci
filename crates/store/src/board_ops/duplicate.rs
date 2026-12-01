//! The copy of a card on its board: its subtree and the files it shows are read in one
//! snapshot, so that the server copies the files in storage before the copy is
//! committed in one transaction.

use std::collections::{BTreeSet, HashSet};

use fvoci_model::{
    Block, BlockType, ContainerKind, DuplicateAs, FileRecord, RelationProperties,
    UnmatchedRelation, place_cards_at, renew_block_ids,
};
use serde_json::Value;

use crate::blocks::{BLOCK_COLUMNS, OLDEST_FIRST, fetch_blocks, insert_blocks};
use crate::body_versions;
use crate::card_room;
use crate::comment_versions::EDITED_AT_COLUMN;
use crate::db::{Id, Scope};
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;
use crate::files::{self, FILE_COLUMNS};
use crate::loose_objects;
use crate::notification_noting::Telling;
use crate::trash::with_tree_of;
use crate::{Store, card_values, containers};

/// Consistent snapshot read before duplicating a card so object-storage files can be
/// copied before opening the write transaction.
#[derive(Debug, Clone)]
pub struct PreparedCardDuplicate {
    /// Owning organization of the board (used for `FileKey` generation).
    pub org_id: String,
    /// Cloned blocks with renewed IDs, ready to have file IDs remapped and be committed.
    pub blocks: Vec<Block>,
    /// Recorded `files` rows on `board_id` referenced by `blocks`.
    pub source_files: Vec<FileRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subcards {
    Include,
    Omit,
}

impl Store {
    /// Reads the subtree and referenced `files` rows of `card_id` on `board_id` in one
    /// read snapshot so the server can pre-copy storage objects before committing.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `board_id` or `card_id` does not name a live
    /// card on a live board, and [`StoreError::Database`] if a query fails.
    pub async fn prepare_card_duplicate(
        &self,
        board_id: &str,
        card_id: &str,
        duplicate_as: DuplicateAs,
    ) -> Result<PreparedCardDuplicate, StoreError> {
        self.read_snapshot(async |snapshot| {
            let scope = snapshot.scope();
            let not_found = || {
                StoreError::not_found(format_args!(
                    "card subtree BoardID={board_id} CardID={card_id}"
                ))
            };
            let board = containers::find_container(scope, board_id)
                .await?
                .filter(|c| c.kind == ContainerKind::Board)
                .ok_or_else(not_found)?;
            let org_id = board_org_id(scope, board_id).await?;
            let mut sql = with_tree_of(scope, card_id);
            sql.push([
                "SELECT ",
                BLOCK_COLUMNS,
                ", ",
                EDITED_AT_COLUMN,
                " FROM blocks WHERE id IN (SELECT id FROM tree) AND container_id = ",
            ])
            .bind(Id(board_id))
            .push(OLDEST_FIRST);
            let family = fetch_blocks(scope, sql).await?;
            let (roots, others): (Vec<Block>, Vec<Block>) = family
                .into_iter()
                .filter(|b| b.block_type != BlockType::Comment)
                .partition(|b| b.id == card_id);
            let mut root = roots
                .into_iter()
                .next()
                .filter(|b| b.block_type == BlockType::Card)
                .ok_or_else(not_found)?;
            let as_template = duplicate_as == DuplicateAs::Template;
            root.fields.insert(
                fvoci_model::TEMPLATE_FIELD.to_owned(),
                Value::Bool(as_template),
            );
            let subcards = if as_template {
                root.parent_id.clear();
                Subcards::Omit
            } else {
                Subcards::Include
            };
            let children = reachable_card_descendants(card_id, others, subcards);
            let mut blocks = Vec::with_capacity(children.len() + 1);
            blocks.push(root);
            blocks.extend(children);
            card_values::clear_copied_values(&mut blocks, &board.card_properties);
            card_values::keep_cards_of_board(scope, &mut blocks, board_id, &board.card_properties)
                .await?;
            renew_block_ids(
                &mut blocks,
                &RelationProperties::of_board(board_id, &board.card_properties),
                UnmatchedRelation::Kept,
            );
            let source_files = referenced_board_files(scope, board_id, &blocks).await?;
            Ok(PreparedCardDuplicate {
                org_id,
                blocks,
                source_files,
            })
        })
        .await
    }

    /// Commits pre-copied `staged_files`, duplicated card `blocks` (with remapped file
    /// IDs), and initial `body_versions` for copied cards in a single database
    /// transaction. The copy of a card, and the copies of the cards below it, come
    /// right after `source_card_id` in the board's manual order; a template copy has
    /// no place. Returns the copies, the copy of the card first, and after them the
    /// other cards of the board whose place was made anew to leave room.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidPath`] for an invalid storage path,
    /// [`StoreError::NotFound`] if the board or a staged file's writing mark is gone, or
    /// [`StoreError::InvalidBlock`] if a copied block fails validation or the board has
    /// no room for the copies ([`fvoci_model::BlockError::TooManyCards`]).
    pub async fn commit_card_duplicate(
        &self,
        board_id: &str,
        source_card_id: &str,
        mut blocks: Vec<Block>,
        staged_files: &[FileRecord],
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        for file in staged_files {
            files::check_new_path(&file.path)?;
        }
        self.transaction(async |scope| {
            let Some(kind) = containers::lock_container_of_kind(scope, board_id).await? else {
                return Err(StoreError::not_found(format_args!("board ID={board_id}")));
            };
            if kind != ContainerKind::Board {
                return Err(StoreError::not_found(format_args!("board ID={board_id}")));
            }
            let definitions = containers::find_container(scope, board_id)
                .await?
                .map_or_default(|b| b.card_properties);
            card_values::keep_cards_of_board(scope, &mut blocks, board_id, &definitions).await?;
            for file in staged_files {
                if !loose_objects::record_written(scope, file).await? {
                    return Err(StoreError::NotFound(format!(
                        "mark of the duplicated card file {}",
                        file.path
                    )));
                }
            }
            let renumbered =
                place_after_source(scope, board_id, source_card_id, &mut blocks).await?;
            insert_blocks(
                scope,
                &mut blocks,
                user_id,
                NewBodyFiles::Recorded,
                Telling::Nobody,
            )
            .await?;
            for block in &blocks {
                body_versions::keep_copied_body(scope, block, user_id).await?;
            }
            if !renumbered.is_empty() {
                let ids: Vec<String> = renumbered.into_iter().map(|(id, _)| id).collect();
                let mut sql = crate::blocks::select_blocks(scope);
                sql.push_bind(" WHERE container_id = ", Id(board_id))
                    .push(" AND id IN (")
                    .bind_list(ids.iter().map(|id| Id(id)))
                    .push(")")
                    .push(OLDEST_FIRST);
                blocks.extend(fetch_blocks(scope, sql).await?);
            }
            Ok(blocks)
        })
        .await
    }
}

/// Gives the copies of ordinary cards among `blocks` places right after
/// `source_card_id`, in the order of `blocks` (the copy of the card first), and stores
/// the places of the other cards numbered anew to leave room, which it returns. Where
/// the source has no place, every card of the board is numbered anew, those without one
/// in the order they come in after the others ([`place_cards_at`]), so that the copies
/// still come right after it. A source that is no ordinary card of the board leaves the
/// copies to go last ([`crate::card_room`]).
async fn place_after_source(
    scope: &mut Scope<'_>,
    board_id: &str,
    source_card_id: &str,
    blocks: &mut [Block],
) -> Result<Vec<(String, String)>, StoreError> {
    for block in blocks.iter_mut() {
        block.fields.remove(fvoci_model::PAGE_ORDER_FIELD);
    }
    let copies: Vec<usize> = (0..blocks.len())
        .filter(|index| blocks[*index].takes_number())
        .collect();
    if copies.is_empty() {
        return Ok(Vec::new());
    }
    let places = card_room::board_places(scope, board_id).await?;
    let Some(source) = places.iter().position(|card| card.id == source_card_id) else {
        return Ok(Vec::new());
    };
    let placing = place_cards_at(&places, source + 1, copies.len());
    for (index, order) in copies.into_iter().zip(placing.orders) {
        blocks[index]
            .fields
            .insert(fvoci_model::PAGE_ORDER_FIELD.to_owned(), Value::from(order));
    }
    card_room::write_orders(scope, board_id, &placing.renumbered).await?;
    Ok(placing.renumbered)
}

fn reachable_card_descendants(
    root_id: &str,
    candidates: Vec<Block>,
    subcards: Subcards,
) -> Vec<Block> {
    let include = subcards == Subcards::Include;
    let mut allowed: HashSet<String> = HashSet::from([root_id.to_owned()]);
    let mut remaining: Vec<Block> = candidates
        .into_iter()
        .filter(|b| include || b.block_type != BlockType::Card)
        .collect();
    let mut kept = Vec::with_capacity(remaining.len());
    loop {
        let mut next = Vec::new();
        let before = kept.len();
        for block in remaining {
            if allowed.contains(&block.parent_id) {
                if include && block.block_type == BlockType::Card {
                    allowed.insert(block.id.clone());
                }
                kept.push(block);
            } else {
                next.push(block);
            }
        }
        if kept.len() == before {
            return kept;
        }
        remaining = next;
    }
}

async fn board_org_id(scope: &mut Scope<'_>, board_id: &str) -> Result<String, StoreError> {
    if let Some(org_id) = scope.org_id() {
        return Ok(org_id);
    }
    let mut sql = scope.sql(
        "SELECT w.org_id FROM containers AS c JOIN workspaces AS w ON w.id = c.workspace_id \
         WHERE c.id = ",
    );
    sql.bind(Id(board_id));
    scope.one::<String>(sql, "board").await
}

async fn referenced_board_files(
    scope: &mut Scope<'_>,
    board_id: &str,
    blocks: &[Block],
) -> Result<Vec<FileRecord>, StoreError> {
    let names: BTreeSet<String> = blocks.iter().flat_map(Block::shown_files).collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut sql = scope.sql(["SELECT ", FILE_COLUMNS, " FROM files WHERE container_id = "]);
    sql.bind(Id(board_id))
        .push(" AND name IN (")
        .bind_list(names.iter().map(String::as_str))
        .push(") ORDER BY created_at, id");
    scope.all(sql).await
}
