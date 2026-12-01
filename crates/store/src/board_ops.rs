//! Atomic board operations: pre-copied card duplication, multi-card view moves, batch
//! card delete/restore, fractional-indexed board views, and verified card attachments.
//!
//! Each lives in a module of its own; what more than one of them asks of the board (a
//! batch of card identifiers, the board's lock, one of its views) is here.

mod attachments;
mod card_batches;
mod card_moves;
mod card_reverts;
mod duplicate;
mod views;

use std::collections::HashSet;

use fvoci_model::{
    Block, BlockType, ContainerKind, MAX_CARD_BATCH, RefusalReason, Refusals, is_id,
};

use crate::Store;
use crate::blocks::{self, OLDEST_FIRST};
use crate::containers;
use crate::db::{Id, Scope};
use crate::error::StoreError;

pub use card_moves::MovedCards;
pub use card_reverts::RevertedCardBlocks;
pub use duplicate::PreparedCardDuplicate;

fn validate_card_id_batch(card_ids: &[String]) -> Result<(), Refusals> {
    let mut refused = Refusals::new();
    if card_ids.is_empty() {
        refused.refuse(
            "cardIds",
            RefusalReason::Required,
            "at least one card ID is required",
        );
        return Err(refused);
    }
    if card_ids.len() > MAX_CARD_BATCH {
        refused.refuse(
            "cardIds",
            RefusalReason::TooLong,
            format!("at most {MAX_CARD_BATCH} card IDs are allowed"),
        );
        return Err(refused);
    }
    let mut seen = HashSet::with_capacity(card_ids.len());
    for (idx, id) in card_ids.iter().enumerate() {
        if !is_id(id) {
            refused.refuse_at(
                format!("/cardIds/{idx}"),
                RefusalReason::InvalidFormat,
                "must be a valid identifier",
            );
        } else if !seen.insert(id.as_str()) {
            refused.refuse_at(
                format!("/cardIds/{idx}"),
                RefusalReason::Invalid,
                "duplicate card identifier",
            );
        }
    }
    refused.into_result()
}

async fn lock_live_board(scope: &mut Scope<'_>, board_id: &str) -> Result<(), StoreError> {
    match containers::lock_container_of_kind(scope, board_id).await? {
        Some(ContainerKind::Board) => Ok(()),
        _ => Err(StoreError::not_found(format_args!("board ID={board_id}"))),
    }
}

async fn find_board_view(
    scope: &mut Scope<'_>,
    board_id: &str,
    view_id: &str,
) -> Result<Block, StoreError> {
    blocks::find_block(scope, view_id)
        .await?
        .filter(|b| b.container_id == board_id && b.block_type == BlockType::View)
        .ok_or_else(|| StoreError::not_found(format_args!("view ID={view_id}")))
}

impl Store {
    /// Returns the blocks of `block_ids` that are on `board_id` now, in the order they
    /// are named: one that is not there (deleted, never made, or of another board) is
    /// left out, where [`Store::get_blocks_by_ids`] fails.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn get_blocks_on_board(
        &self,
        board_id: &str,
        block_ids: &[String],
    ) -> Result<Vec<Block>, StoreError> {
        self.with_conn(async |scope| blocks_in_order(scope, board_id, block_ids).await)
            .await
    }
}

/// The blocks of `block_ids` on the board as they are now, in the order they are named:
/// one that is not there is left out.
async fn blocks_in_order(
    scope: &mut Scope<'_>,
    board_id: &str,
    block_ids: &[String],
) -> Result<Vec<Block>, StoreError> {
    if block_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut sql = blocks::select_blocks(scope);
    sql.push_bind(" WHERE container_id = ", Id(board_id))
        .push(" AND id IN (")
        .bind_list(block_ids.iter().map(|id| Id(id)))
        .push(")")
        .push(OLDEST_FIRST);
    let mut found = blocks::fetch_blocks(scope, sql).await?;
    let place: std::collections::HashMap<&str, usize> = block_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect();
    found.sort_by_key(|block| place.get(block.id.as_str()).copied().unwrap_or(usize::MAX));
    Ok(found)
}
