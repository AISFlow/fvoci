//! Writes of blocks that answer with the other cards of their boards they numbered anew:
//! a card that goes last where the place after the board's last would be too long gives
//! every card of the board a place anew first ([`crate::card_room`]), and whoever holds
//! those cards is told of them.

use fvoci_model::{Block, BlockPatch, BlockPatchBatch, ContainersAndBlocksError};

use super::{
    BodyWrite, NewBodyFiles, StoreError, Telling, card_room, card_values, containers,
    find_container_ids, insert_block, insert_blocks, patch_block, patch_block_naming,
};
use crate::Store;
use crate::body_versions::ByAgent;

impl Store {
    /// Inserts or updates `block` as [`Store::insert_block`] does, and returns the other
    /// cards of its board the write numbered anew, as
    /// [`Store::insert_blocks_renumbering`] does.
    ///
    /// # Errors
    ///
    /// As [`Store::insert_block`].
    pub async fn insert_block_renumbering(
        &self,
        block: &mut Block,
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        self.transaction(async |scope| {
            insert_block(scope, block, user_id).await?;
            card_room::take_renumbered(scope, [block.id.as_str()]).await
        })
        .await
    }

    /// Inserts or updates every block as [`Store::insert_blocks`] does, and returns the
    /// other cards of their boards the write numbered anew, as they are stored.
    ///
    /// A card that comes without a place goes after the last of its board's; where that
    /// place would be longer than [`fvoci_model::CARD_ORDER_MAX_CHARS`], every card of
    /// the board is given a place anew first. The blocks of the write come back with the
    /// places they are stored with; whoever holds the other cards is told of them.
    ///
    /// # Errors
    ///
    /// As [`Store::insert_blocks`].
    pub async fn insert_blocks_renumbering(
        &self,
        blocks: &mut [Block],
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        self.transaction(async |scope| {
            let telling = Telling::of(scope);
            insert_blocks(scope, blocks, user_id, NewBodyFiles::Recorded, telling).await?;
            card_room::take_renumbered(scope, blocks.iter().map(|block| block.id.as_str())).await
        })
        .await
    }

    /// Applies `patch` as [`Store::patch_block`] does, or as
    /// [`Store::patch_block_by_agent`] does for `agent`, and returns with the block the
    /// other cards of its board the write numbered anew, as
    /// [`Store::insert_blocks_renumbering`] does: a template made a card goes last, and
    /// so does the next card of one that repeats.
    ///
    /// # Errors
    ///
    /// As [`Store::patch_block`].
    pub async fn patch_block_renumbering(
        &self,
        block_id: &str,
        patch: &BlockPatch,
        user_id: &str,
        agent: Option<ByAgent<'_>>,
    ) -> Result<(Block, Vec<Block>), StoreError> {
        let body_write = agent.map_or(BodyWrite::Whole, BodyWrite::ByAgent);
        self.transaction(async |scope| {
            let telling = Telling::of(scope);
            let block = patch_block(scope, block_id, patch, user_id, body_write, telling).await?;
            let renumbered = card_room::take_renumbered(scope, [block.id.as_str()]).await?;
            Ok((block, renumbered))
        })
        .await
    }

    /// Applies the patches of `batch` as [`Store::patch_blocks`] does, and returns the
    /// other cards of their boards the write numbered anew, as
    /// [`Store::patch_block_renumbering`] does.
    ///
    /// # Errors
    ///
    /// As [`Store::patch_blocks`].
    pub async fn patch_blocks_renumbering(
        &self,
        batch: &BlockPatchBatch,
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        self.transaction(async |scope| {
            // Which boards the blocks are on is read first, so that the boards are
            // locked in one order whatever the order of the blocks.
            // A block that does not exist is reported where it is patched, below.
            let container_ids = find_container_ids(scope, &batch.block_ids).await?;
            containers::lock_containers(scope, container_ids.iter().map(String::as_str)).await?;
            let mut named = Vec::new();
            for (index, block_id) in batch.block_ids.iter().enumerate() {
                let patch = batch
                    .block_patches
                    .get(index)
                    .ok_or(ContainersAndBlocksError::BlockIdsAndPatchesMismatch)?;
                let telling = Telling::of(scope);
                let (_, cards_named) =
                    patch_block_naming(scope, block_id, patch, user_id, BodyWrite::Whole, telling)
                        .await?;
                named.extend(cards_named);
            }
            card_values::check_named_cards(scope, &named).await?;
            card_room::take_renumbered(scope, batch.block_ids.iter().map(String::as_str)).await
        })
        .await
    }
}
