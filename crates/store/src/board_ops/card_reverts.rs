//! Cards of a board set back as they were, all at once: what an undo of a change of
//! several cards writes (`revertCards`), in one transaction under the board's lock.

use std::collections::HashMap;

use fvoci_model::{
    Block, BlockPatch, BlockType, CardRevertBatch, CardRevertItem, Container, PropertyChanges,
    RECURRED_TO_FIELD, RECURRENCE_FIELD, Recurrence, RecurrenceMode, RefusalReason, Refusals,
    is_card_done,
};
use serde_json::Value;

use super::{blocks_in_order, lock_live_board};
use crate::blocks::{self, patch_block, patch_block_naming};
use crate::body_versions::BodyWrite;
use crate::card_recurrence::{moves_off_chain, repeats_on};
use crate::card_room;
use crate::card_values::{self, NamedCards};
use crate::containers;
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
    /// The next cards made by the cards set back to done that make their next card
    /// (`spawn_next`), in the order of the request: a card that names another next card
    /// (`recurredTo`) than it did before.
    pub made_next_ids: Vec<String>,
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
    /// A card set back to done is no completion where it advances its own due date
    /// (`advance_due`): it is done again as it was, its due date, body and rule as they
    /// are (`write_back`).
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
            let board = containers::get_container(scope, board_id).await?;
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
                    let back = WriteBack {
                        board: &board,
                        existing,
                        patch: &patch,
                        user_id,
                        telling,
                    };
                    named.extend(write_back(scope, back).await?);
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
            reverted.made_next_ids = next_cards_made(&live, &reverted.cards);
            reverted.renumbered =
                card_room::take_renumbered(scope, ids.iter().map(String::as_str)).await?;
            Ok(reverted)
        })
        .await
    }
}

/// One card's patch set back by [`Store::revert_cards`].
struct WriteBack<'a> {
    /// The board, as the batch read it under its lock.
    board: &'a Container,
    /// The card as it is before the patch.
    existing: &'a Block,
    /// What sets it back.
    patch: &'a BlockPatch,
    /// Who sets it back.
    user_id: &'a str,
    /// Who is told of whom its values newly name.
    telling: Telling,
}

/// Writes `back.patch` on its card, and gives the cards its values newly name.
///
/// A patch that makes done a card that advances its own due date (`advance_due`) sets
/// back a state the card was in, not a completion of it: written as such, the store
/// would advance its due date and uncheck the task items of its body, outside the
/// documents its editors have open. So it is written without the card's rule, which no
/// write completes, and the rule goes back in a second write of the same transaction,
/// to a card done already: the rule as the patch gives it back, or as the card has it,
/// its chain settled as one write of both would settle it: anew where the patch moves
/// the due date off the chain the card repeats on ([`moves_off_chain`]).
async fn write_back(
    scope: &mut Scope<'_>,
    back: WriteBack<'_>,
) -> Result<Vec<NamedCards>, StoreError> {
    let WriteBack {
        board,
        existing,
        patch,
        user_id,
        telling,
    } = back;
    let card_id = existing.id.as_str();
    let mut after = existing.clone();
    after.drop_malformed_fields();
    patch.apply(&mut after);
    if !completes_in_place(board, existing, &after) {
        let (_, named) =
            patch_block_naming(scope, card_id, patch, user_id, BodyWrite::Whole, telling).await?;
        return Ok(named);
    }
    let mut rule = patch
        .updated_fields
        .get(RECURRENCE_FIELD)
        .or_else(|| existing.fields.get(RECURRENCE_FIELD))
        .cloned();
    let due = board.effective_due_date_property_id();
    if moves_off_chain(scope, existing, &after, due, user_id).await? {
        rule = Recurrence::of_fields(&after.fields).map(|given| given.anew().to_value());
    }
    let mut without_rule = patch.clone();
    without_rule.updated_fields.remove(RECURRENCE_FIELD);
    without_rule
        .deleted_fields
        .push(RECURRENCE_FIELD.to_owned());
    let (_, named) = patch_block_naming(
        scope,
        card_id,
        &without_rule,
        user_id,
        BodyWrite::Whole,
        telling,
    )
    .await?;
    if let Some(rule) = rule {
        let mut rule_back = BlockPatch::default();
        rule_back
            .updated_fields
            .insert(RECURRENCE_FIELD.to_owned(), rule);
        patch_block(
            scope,
            card_id,
            &rule_back,
            user_id,
            BodyWrite::Whole,
            Telling::Nobody,
        )
        .await?;
    }
    Ok(named)
}

/// Whether a patch that leaves `existing` as `after` completes it, a card that advances
/// its own due date (`advance_due`, as it has it or as the patch gives it back) on a board
/// whose cards repeat: it is not done, and the patch makes it done.
fn completes_in_place(board: &Container, existing: &Block, after: &Block) -> bool {
    if !repeats_on(board) {
        return false;
    }
    let done = |card: &Block| {
        card.card_values().is_some_and(|values| {
            is_card_done(values, &board.card_properties, board.done_when.as_ref())
        })
    };
    Recurrence::of_fields(&after.fields).is_some_and(|rule| rule.mode == RecurrenceMode::AdvanceDue)
        && !done(existing)
        && done(after)
}

/// The next cards `cards` made as they were set back: those each names (`recurredTo`)
/// where it named another or none before (`live`).
fn next_cards_made(live: &HashMap<String, Block>, cards: &[Block]) -> Vec<String> {
    fn next_of(card: &Block) -> Option<&str> {
        card.fields.get(RECURRED_TO_FIELD).and_then(Value::as_str)
    }
    cards
        .iter()
        .filter_map(|card| {
            let next = next_of(card)?;
            let was = live.get(&card.id)?;
            (next_of(was) != Some(next)).then(|| next.to_owned())
        })
        .collect()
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
/// again, as its next card taken back says or as the rule given back
/// (`CardRevertItem::recurrence`) does.
fn patch_of(item: &CardRevertItem, repeats: Option<Value>) -> BlockPatch {
    let repeats = repeats.or_else(|| item.recurrence.as_ref().map(Recurrence::to_value));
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
