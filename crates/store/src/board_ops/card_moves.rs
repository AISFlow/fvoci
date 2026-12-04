//! Cards moved in a view of their board: placed in the board's manual order after a card
//! of the board (`Card.order`), and given a value of the property the view groups them
//! by, all in one transaction.

use std::collections::HashSet;

use fvoci_model::BlockFields;
use fvoci_model::{
    Block, BlockError, BlockPatch, BlockType, CardMovesRequest, JsonMap, PropertyChanges,
    RefusalReason, Refusals, is_id, place_cards_at,
};
use serde_json::Value;

use super::{blocks_in_order, find_board_view, lock_live_board, validate_card_id_batch};
use crate::blocks::{self, OLDEST_FIRST, patch_block};
use crate::body_versions::BodyWrite;
use crate::card_room;
use crate::db::{Id, Scope};
use crate::error::StoreError;
use crate::notification_noting::Telling;
use crate::{Store, containers};

/// What [`Store::move_cards_in_view`] wrote, and the moved cards as they were before.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovedCards {
    /// The moved cards as they were before the move, read under the board's lock once
    /// every one of them was found on the board, where the move may complete them: the
    /// view groups them by the property of the board's rule of done. Empty otherwise,
    /// for a move that cannot complete a card makes no next card.
    pub before: Vec<Block>,
    /// The moved cards as the move left them, in the order of the request; empty where
    /// it changed nothing of them (no `afterCardId` and no `groupPropertyId`).
    pub updated: Vec<Block>,
    /// The other cards of the board whose place the move made anew to leave room.
    pub companions: Vec<Block>,
}

impl Store {
    /// Atomically moves `1..=200` cards in `view_id` of `board_id`: places them, in the
    /// order they are named, right after `afterCardId` in the board's manual order
    /// (`""` at its start; none leaves every card where it is), and optionally updates a
    /// grouping property on every moved card (with full property validation and
    /// assignee notifications). The view itself is not written.
    ///
    /// Every identifier is checked to name a live card of the board, under the board's
    /// lock, before anything of what it names is read: one of another board, of a
    /// board the caller may not read, and one of nothing are refused alike. The board's
    /// other cards are numbered anew only where the cards have no room between their
    /// neighbours ([`fvoci_model::place_cards_at`]).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Refused`] for duplicate/out-of-range `cardIds`, a `cardId`
    /// that names no live non-template card of the board, a `readAt` of a card the move
    /// does not name, an invalid `groupPropertyId`, or a deleted/foreign `afterCardId`,
    /// [`StoreError::NotFound`] if the board or view does not exist,
    /// [`StoreError::InvalidBlock`] if `groupValue` fails card property validation, and
    /// [`StoreError::Stale`] if a card given its group's value changed since its
    /// `readAt`.
    pub async fn move_cards_in_view(
        &self,
        board_id: &str,
        view_id: &str,
        request: &CardMovesRequest,
        user_id: &str,
    ) -> Result<MovedCards, StoreError> {
        validate_card_id_batch(&request.card_ids)?;
        if !request
            .read_at
            .keys()
            .all(|card_id| request.card_ids.contains(card_id))
        {
            let mut refused = Refusals::new();
            refused.refuse(
                "readAt",
                RefusalReason::Invalid,
                "names a card the move does not",
            );
            return Err(refused.into());
        }
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            let board = containers::get_container(scope, board_id).await?;
            find_board_view(scope, board_id, view_id).await?;
            verify_after_card(
                scope,
                board_id,
                &request.card_ids,
                request.after_card_id.as_deref(),
            )
            .await?;
            verify_live_board_cards(scope, board_id, &request.card_ids).await?;
            // The rule of done as the lock holds it: moved to its column, a card that
            // repeats makes its next one.
            let completes = board.done_when.as_ref().is_some_and(|rule| {
                request.group_property_id.as_deref() == Some(rule.property_id.as_str())
            });
            let before = if completes {
                board_cards(scope, board_id, &request.card_ids).await?
            } else {
                Vec::new()
            };

            let mut updated =
                update_moved_cards_group(scope, &board.card_properties, request, user_id).await?;
            let mut companions = Vec::new();
            if let Some(after) = request.after_card_id.as_deref() {
                let renumbered =
                    place_moved_cards(scope, board_id, &request.card_ids, after).await?;
                updated = blocks_in_order(scope, board_id, &request.card_ids).await?;
                companions = blocks_in_order(scope, board_id, &renumbered).await?;
            }
            Ok(MovedCards {
                before,
                updated,
                companions,
            })
        })
        .await
    }
}

/// Places `moved`, in their order, right after `after` (`""` for the start) among the
/// other cards of the board, and returns the other cards numbered anew to leave room.
async fn place_moved_cards(
    scope: &mut Scope<'_>,
    board_id: &str,
    moved: &[String],
    after: &str,
) -> Result<Vec<String>, StoreError> {
    let moving: HashSet<&str> = moved.iter().map(String::as_str).collect();
    let others: Vec<_> = card_room::board_places(scope, board_id)
        .await?
        .into_iter()
        .filter(|card| !moving.contains(card.id.as_str()))
        .collect();
    let at = if after.is_empty() {
        0
    } else {
        others
            .iter()
            .position(|card| card.id == after)
            .map_or(others.len(), |index| index + 1)
    };
    let placing = place_cards_at(&others, at, moved.len());
    let mut orders: Vec<(String, String)> = moved.iter().cloned().zip(placing.orders).collect();
    let renumbered: Vec<String> = placing
        .renumbered
        .iter()
        .map(|(id, _)| id.clone())
        .collect();
    orders.extend(placing.renumbered);
    card_room::write_orders(scope, board_id, &orders).await?;
    Ok(renumbered)
}

/// The cards of `card_ids` on the board as they are now: asked once
/// [`verify_live_board_cards`] found each of them there, and of the board alone.
async fn board_cards(
    scope: &mut Scope<'_>,
    board_id: &str,
    card_ids: &[String],
) -> Result<Vec<Block>, StoreError> {
    let mut sql = blocks::select_blocks(scope);
    sql.push_bind(" WHERE container_id = ", Id(board_id))
        .push(" AND id IN (")
        .bind_list(card_ids.iter().map(|id| Id(id)))
        .push(")")
        .push(OLDEST_FIRST);
    blocks::fetch_blocks(scope, sql).await
}

async fn verify_after_card(
    scope: &mut Scope<'_>,
    board_id: &str,
    moved_ids: &[String],
    after_card_id: Option<&str>,
) -> Result<(), StoreError> {
    let Some(after_id) = after_card_id.filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    if !is_id(after_id) || moved_ids.iter().any(|id| id == after_id) {
        let mut refused = Refusals::new();
        refused.refuse(
            "afterCardId",
            RefusalReason::Invalid,
            "afterCardId must name a live card on the board outside cardIds",
        );
        return Err(refused.into());
    }
    let valid = blocks::find_block(scope, after_id).await?.is_some_and(|b| {
        b.container_id == board_id && b.block_type == BlockType::Card && !b.is_template()
    });
    if !valid {
        let mut refused = Refusals::new();
        refused.refuse(
            "afterCardId",
            RefusalReason::Invalid,
            "afterCardId must name a live non-template card on this board",
        );
        return Err(refused.into());
    }
    Ok(())
}

async fn verify_live_board_cards(
    scope: &mut Scope<'_>,
    board_id: &str,
    card_ids: &[String],
) -> Result<(), StoreError> {
    let mut sql = scope.sql("SELECT id, type, fields FROM blocks WHERE container_id = ");
    sql.bind(Id(board_id))
        .push(" AND id IN (")
        .bind_list(card_ids.iter().map(|id| Id(id)))
        .push(")");
    let rows = scope.fetch_all(sql).await?;
    let mut valid_ids = HashSet::with_capacity(rows.len());
    for row in &rows {
        let id = row.id(0)?;
        let kind = blocks::block_type_column(row, 1, "type")?;
        let fields = row.json_map(2, "fields")?;
        if kind == BlockType::Card && !fields.says_template() {
            valid_ids.insert(id);
        }
    }
    if valid_ids.len() != card_ids.len() {
        let mut refused = Refusals::new();
        refused.refuse(
            "cardIds",
            RefusalReason::Invalid,
            "every cardId must name a live non-template card on this board",
        );
        return Err(refused.into());
    }
    Ok(())
}

/// Gives the moved cards of `request` the value of its `groupPropertyId`, each as it was
/// read where the request names its `readAt`.
async fn update_moved_cards_group(
    scope: &mut Scope<'_>,
    definitions: &[fvoci_model::CardPropertyDefinition],
    request: &CardMovesRequest,
    user_id: &str,
) -> Result<Vec<Block>, StoreError> {
    let card_ids = &request.card_ids;
    let group_value = request.group_value.as_ref();
    let Some(prop_id) = request
        .group_property_id
        .as_deref()
        .filter(|s| !s.is_empty())
    else {
        return Ok(Vec::new());
    };
    let Some(def) = definitions.iter().find(|d| d.id == prop_id) else {
        let mut refused = Refusals::new();
        refused.refuse(
            "groupPropertyId",
            RefusalReason::Invalid,
            "unknown card property on this board",
        );
        return Err(refused.into());
    };
    if matches!(
        def.property_type,
        fvoci_model::PropertyType::CreatedTime
            | fvoci_model::PropertyType::CreatedBy
            | fvoci_model::PropertyType::UpdatedTime
            | fvoci_model::PropertyType::UpdatedBy
    ) {
        let mut refused = Refusals::new();
        refused.refuse(
            "groupPropertyId",
            RefusalReason::Invalid,
            "automatic metadata properties cannot be modified",
        );
        return Err(refused.into());
    }
    let mut prop_changes = PropertyChanges::default();
    match group_value {
        None | Some(Value::Null) => {
            prop_changes.deleted.push(prop_id.to_owned());
        }
        Some(Value::String(s)) if s.is_empty() => {
            prop_changes.deleted.push(prop_id.to_owned());
        }
        Some(Value::Array(arr)) if arr.is_empty() => {
            prop_changes.deleted.push(prop_id.to_owned());
        }
        Some(val) => {
            let mut check_map = JsonMap::new();
            check_map.insert(prop_id.to_owned(), val.clone());
            fvoci_model::validate_card_property_values(&check_map).map_err(|err| {
                StoreError::InvalidBlock {
                    id: card_ids[0].clone(),
                    source: BlockError::from(err),
                }
            })?;
            prop_changes.updated.insert(prop_id.to_owned(), val.clone());
        }
    }
    let mut patch = BlockPatch {
        property_changes: prop_changes,
        ..BlockPatch::default()
    };
    let telling = Telling::of(scope);
    let mut updated = Vec::with_capacity(card_ids.len());
    for card_id in card_ids {
        patch.read_at = request.read_at.get(card_id).copied();
        updated
            .push(patch_block(scope, card_id, &patch, user_id, BodyWrite::Whole, telling).await?);
    }
    Ok(updated)
}
