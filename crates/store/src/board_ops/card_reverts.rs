//! Cards of a board set back as they were, all at once: what an undo of a change of
//! several cards writes (`revertCards`), in one transaction under the board's lock.

use std::collections::HashMap;

use fvoci_model::{
    Block, BlockPatch, BlockType, CardRevertBatch, CardRevertItem, PropertyChanges,
    RECURRED_TO_FIELD, RECURRENCE_FIELD, RefusalReason, Refusals,
};
use serde_json::Value;

use super::{blocks_in_order, lock_live_board};
use crate::blocks::{self, patch_block, patch_block_naming};
use crate::body_versions::BodyWrite;
use crate::card_room;
use crate::card_values;
use crate::db::{Id, Scope};
use crate::error::StoreError;
use crate::notification_noting::Telling;
use crate::{Store, trash};

/// What [`Store::revert_cards`] wrote.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RevertedCardBlocks {
    /// The cards as they were set back, in the order of the request; a card that was
    /// gone is not among them.
    pub cards: Vec<Block>,
    /// What went to the trash: the next cards taken back, with what was below them.
    pub deleted: Vec<Block>,
    /// The next cards taken back.
    pub deleted_next_ids: Vec<String>,
    /// The other cards of the board the write numbered anew, as they are stored: a card
    /// set back to completed makes its next card again, which goes last
    /// ([`Store::insert_blocks_renumbering`]).
    pub renumbered: Vec<Block>,
}

impl Store {
    /// Sets back the cards of `batch` on `board_id`, all or none, as `user_id`: each
    /// gets its values back and loses those named, takes its place in the board's order
    /// back, and, where a change completed it, takes back the next card it made then.
    ///
    /// A card that is in the board's trash is passed over, as an undo passes over what
    /// was deleted since. The next card goes to the trash only where the card names it
    /// (`recurredTo`): one that made a next card of its own since stays, with the card
    /// that made it, which then does not repeat again; one already gone leaves the card
    /// repeating again. The values are checked as `patchCard` checks them, the Gantt
    /// dependencies too, once every card is set back.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board is none, [`StoreError::Refused`]
    /// for a card that is no live card of the board and not in its trash (of another
    /// board, of nothing, or a block of another type), a template, and a next card the
    /// card does not name, and [`StoreError::InvalidBlock`] for a value that is refused.
    pub async fn revert_cards(
        &self,
        board_id: &str,
        batch: &CardRevertBatch,
        user_id: &str,
    ) -> Result<RevertedCardBlocks, StoreError> {
        batch.check_request()?;
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            let live = live_cards(scope, board_id, &batch.cards).await?;
            let mut reverted = RevertedCardBlocks::default();
            let mut placed: Vec<(String, String)> = Vec::new();
            let mut named = Vec::new();
            let telling = Telling::of(scope);
            for (index, item) in batch.cards.iter().enumerate() {
                let Some(existing) = live.get(&item.card_id) else {
                    continue;
                };
                let repeats = take_back_next(
                    scope,
                    board_id,
                    existing,
                    item,
                    index,
                    user_id,
                    &mut reverted,
                )
                .await?;
                let patch = patch_of(item, repeats);
                if patch != BlockPatch::default() {
                    let (_, cards_named) = patch_block_naming(
                        scope,
                        &item.card_id,
                        &patch,
                        user_id,
                        BodyWrite::Whole,
                        telling,
                    )
                    .await?;
                    named.extend(cards_named);
                }
                if let Some(order) = &item.order {
                    placed.push((item.card_id.clone(), order.clone()));
                }
            }
            card_room::write_orders(scope, board_id, &placed).await?;
            // Against the cards as the whole batch left them: a dependency two of them
            // turn around is no cycle.
            card_values::check_named_cards(scope, &named).await?;
            let ids: Vec<String> = batch
                .cards
                .iter()
                .filter(|item| live.contains_key(&item.card_id))
                .map(|item| item.card_id.clone())
                .collect();
            reverted.cards = blocks_in_order(scope, board_id, &ids).await?;
            reverted.renumbered =
                card_room::take_renumbered(scope, ids.iter().map(String::as_str)).await?;
            Ok(reverted)
        })
        .await
    }
}

/// The live cards of the board the items name, by identifier. An item that names a
/// card in the board's trash is left out; one that names nothing of the board, or a
/// template, is refused.
async fn live_cards(
    scope: &mut Scope<'_>,
    board_id: &str,
    items: &[CardRevertItem],
) -> Result<HashMap<String, Block>, StoreError> {
    let ids: Vec<&str> = items.iter().map(|item| item.card_id.as_str()).collect();
    let mut sql = blocks::select_blocks(scope);
    sql.push_bind(" WHERE container_id = ", Id(board_id))
        .push(" AND id IN (")
        .bind_list(ids.iter().copied().map(Id))
        .push(")");
    let found: HashMap<String, Block> = blocks::fetch_blocks(scope, sql)
        .await?
        .into_iter()
        .map(|block| (block.id.clone(), block))
        .collect();
    let mut sql = scope.sql("SELECT id FROM deleted_blocks WHERE container_id = ");
    sql.bind(Id(board_id))
        .push_bind(" AND block_type = ", BlockType::Card.as_str())
        .push(" AND id IN (")
        .bind_list(ids.iter().copied().map(Id))
        .push(")");
    let trashed: Vec<String> = scope.all(sql).await?;
    let mut refused = Refusals::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/cards/{index}/cardId");
        match found.get(&item.card_id) {
            Some(block) if block.block_type == BlockType::Card && !block.is_template() => {}
            Some(block) if block.block_type == BlockType::Card => {
                refused.refuse_at(pointer, RefusalReason::Invalid, "names a template");
            }
            None if trashed.contains(&item.card_id) => {}
            _ => refused.refuse_at(
                pointer,
                RefusalReason::Invalid,
                "names no card of this board",
            ),
        }
    }
    refused.into_result()?;
    Ok(found
        .into_iter()
        .filter(|(_, block)| block.block_type == BlockType::Card)
        .collect())
}

/// Takes back the next card `item` names, where it does: `existing` must name it as the
/// card it made (`recurredTo`). Returns how the card repeats again, where it does: its
/// next card went to the trash now, or was gone already; not where that card made a
/// next card of its own since, which keeps the chain.
async fn take_back_next(
    scope: &mut Scope<'_>,
    board_id: &str,
    existing: &Block,
    item: &CardRevertItem,
    index: usize,
    user_id: &str,
    reverted: &mut RevertedCardBlocks,
) -> Result<Option<Value>, StoreError> {
    let Some(take) = &item.take_back_next else {
        return Ok(None);
    };
    let named = existing
        .fields
        .get(RECURRED_TO_FIELD)
        .and_then(Value::as_str);
    if named != Some(take.next_id.as_str()) {
        let mut refused = Refusals::new();
        refused.refuse_at(
            format!("/cards/{index}/takeBackNext/nextId"),
            RefusalReason::Invalid,
            "names no card the card made when it was completed",
        );
        return Err(refused.into());
    }
    let next = blocks::find_block(scope, &take.next_id)
        .await?
        .filter(|next| {
            next.container_id == board_id
                && next.block_type == BlockType::Card
                && !next.is_template()
        });
    let Some(next) = next else {
        return Ok(Some(take.recurrence.to_value()));
    };
    if next.fields.contains_key(RECURRED_TO_FIELD) {
        return Ok(None);
    }
    let unrepeated = BlockPatch {
        deleted_fields: vec![RECURRENCE_FIELD.to_owned()],
        ..BlockPatch::default()
    };
    patch_block(
        scope,
        &next.id,
        &unrepeated,
        user_id,
        BodyWrite::Whole,
        Telling::Nobody,
    )
    .await?;
    trash::hold_trees_of(scope, std::slice::from_ref(&next.id)).await?;
    reverted
        .deleted
        .extend(trash::delete_block(scope, &next.id, user_id).await?);
    reverted.deleted_next_ids.push(next.id);
    Ok(Some(take.recurrence.to_value()))
}

/// The patch that sets `item` back: its values, and how it `repeats` where it repeats
/// again.
fn patch_of(item: &CardRevertItem, repeats: Option<Value>) -> BlockPatch {
    let mut patch = BlockPatch {
        property_changes: PropertyChanges {
            updated: item.updated_properties.clone(),
            deleted: item.deleted_properties.clone(),
        },
        ..BlockPatch::default()
    };
    if let Some(recurrence) = repeats {
        patch
            .updated_fields
            .insert(RECURRENCE_FIELD.to_owned(), recurrence);
    }
    patch
}
