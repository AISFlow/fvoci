//! Cards of a board deleted and brought back from its trash in a batch, all or none.

use std::collections::HashSet;

use fvoci_model::{Block, BlockType, RefusalReason, Refusals};

use super::{lock_live_board, validate_card_id_batch};
use crate::Store;
use crate::blocks;
use crate::db::{Id, Scope};
use crate::error::StoreError;
use crate::trash;

impl Store {
    /// Deletes `1..=200` cards on `board_id` in a single transaction, recording each card
    /// (with its descendants) as an individually restorable deletion family. Returns all
    /// blocks moved to the trash.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Refused`] for invalid/duplicate `card_ids` or a block that
    /// is not a card on `board_id`, and [`StoreError::NotFound`] if `board_id` does not
    /// exist.
    pub async fn batch_delete_cards(
        &self,
        board_id: &str,
        card_ids: &[String],
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        validate_card_id_batch(card_ids)?;
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            verify_live_board_cards_or_templates(scope, board_id, card_ids).await?;
            // Every card's tree before the first goes: each then holds what it holds.
            trash::hold_trees_of(scope, card_ids).await?;
            let mut deleted = Vec::new();
            for card_id in card_ids {
                deleted.extend(trash::delete_block(scope, card_id, user_id).await?);
            }
            Ok(deleted)
        })
        .await
    }

    /// Restores `1..=200` deleted cards on `board_id` in a single transaction, returning
    /// all restored blocks (cards and their restored attachments/comments/sub-cards).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Refused`] for invalid/duplicate `card_ids` or a block in the
    /// board's trash that is no card, [`StoreError::NotFound`] if the board or any
    /// requested card is not in the board's trash (one in another board's is none, as
    /// one of no identifier is), and [`StoreError::NotRestorable`] if a card cannot be
    /// restored or the cards that come back would close a cycle of an active Gantt
    /// dependency relation, together or with the live ones; then none comes back.
    pub async fn batch_restore_cards(
        &self,
        board_id: &str,
        card_ids: &[String],
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        validate_card_id_batch(card_ids)?;
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            verify_trashed_board_cards(scope, board_id, card_ids).await?;
            let mut restored = Vec::new();
            let mut restored_ids = HashSet::new();
            // Made again once all are back: each account is held once, in order.
            let mut reactions = trash::KeptReactions::default();
            for card_id in card_ids {
                if restored_ids.contains(card_id.as_str()) {
                    continue;
                }
                let family = trash::undelete_block(scope, card_id, user_id, &mut reactions).await?;
                for block in family {
                    if restored_ids.insert(block.id.clone()) {
                        restored.push(block);
                    }
                }
            }
            // Once all are back: two cards of the batch may close a cycle together.
            crate::card_values::check_restored_dependencies(scope, &restored).await?;
            reactions.make_again(scope).await?;
            Ok(restored)
        })
        .await
    }
}

async fn verify_live_board_cards_or_templates(
    scope: &mut Scope<'_>,
    board_id: &str,
    card_ids: &[String],
) -> Result<(), StoreError> {
    let mut sql = scope.sql("SELECT id, type FROM blocks WHERE container_id = ");
    sql.bind(Id(board_id))
        .push(" AND id IN (")
        .bind_list(card_ids.iter().map(|id| Id(id)))
        .push(")");
    let rows = scope.fetch_all(sql).await?;
    let mut found_cards = HashSet::with_capacity(rows.len());
    for row in &rows {
        let id = row.id(0)?;
        let kind = blocks::block_type_column(row, 1, "type")?;
        if kind != BlockType::Card {
            let mut refused = Refusals::new();
            refused.refuse(
                "cardIds",
                RefusalReason::Invalid,
                "every cardId must name a card on this board",
            );
            return Err(refused.into());
        }
        found_cards.insert(id);
    }
    if found_cards.len() != card_ids.len() {
        return Err(StoreError::NotAllFound {
            entity: "card",
            ids: card_ids.to_vec(),
        });
    }
    Ok(())
}

/// Checks that each of `card_ids` names a card in the trash of `board_id`. A block in
/// another board's trash is not found, as one of no identifier is: what is in a trash
/// the caller may not see is not told apart from what is not there.
async fn verify_trashed_board_cards(
    scope: &mut Scope<'_>,
    board_id: &str,
    card_ids: &[String],
) -> Result<(), StoreError> {
    let mut sql = scope.sql("SELECT block_type FROM deleted_blocks WHERE container_id = ");
    sql.bind(Id(board_id))
        .push(" AND id IN (")
        .bind_list(card_ids.iter().map(|id| Id(id)))
        .push(")");
    let types: Vec<String> = scope.all(sql).await?;
    if types.len() != card_ids.len() {
        return Err(StoreError::NotAllFound {
            entity: "deleted card",
            ids: card_ids.to_vec(),
        });
    }
    for block_type in &types {
        if !block_type.is_empty() && block_type != "card" {
            let mut refused = Refusals::new();
            refused.refuse(
                "cardIds",
                RefusalReason::Invalid,
                "every cardId must name a deleted card of this board",
            );
            return Err(refused.into());
        }
    }
    Ok(())
}
