//! Cards of a board set back as they were, all at once (`revertCards`): what an undo of
//! a change of several cards sends, as one write in place of one request a card.

use fvoci_model::{Block, BlockType, CardRevertBatch, RevertedCards};

use super::blocks::{ChangeAction, log_notification};
use super::changes::Changes;
use super::{App, ChangeNotification, Reached};
use crate::collab::Deletion;
use crate::error::AppError;
use crate::permissions::ContainerPermission;

/// What who may not edit the board is refused setting cards back with.
pub const REVERT_CARDS_DENIED: &str = "access denied to revert cards";

impl App {
    /// Sets the cards of `batch` on the board `on` reached back, for its editors, all or
    /// none in one transaction under the board's lock (`Store::revert_cards`): the
    /// `Collab` gate is held first, and where the batch takes back next cards, the
    /// documents of those are written and let go before they go to the trash. The cards
    /// set back are told as changed, the next cards taken back as deleted, the other
    /// cards numbered anew to make room as changed too, and the next cards made by cards
    /// set back to done (`spawn_next`) last, as a write that completes them tells them.
    ///
    /// A card set back to done that advances its own due date (`advance_due`) is done
    /// again as it was, not completed anew (`Store::revert_cards`): its due date stays and
    /// its body is not written, so nothing is written past the documents its editors
    /// have open.
    ///
    /// # Errors
    ///
    /// Returns [`REVERT_CARDS_DENIED`] as [`Reached::require`] does, and what the store
    /// refuses: a card that is no live card of the board nor in its trash, a template, a
    /// next card the card does not name, or a value that is refused (400).
    pub async fn revert_cards(
        &self,
        on: &Reached,
        batch: &CardRevertBatch,
        notification: ChangeNotification,
    ) -> Result<RevertedCards, AppError> {
        let container = on.require(ContainerPermission::ManageCards, REVERT_CARDS_DENIED)?;
        let (board_id, user_id) = (on.container_id(), on.user_id());
        let next_ids = next_cards_named(batch);
        let reverted = if next_ids.is_empty() {
            let _structure = self.collab().changing_structure(self, board_id).await;
            self.store_telling(notification)
                .revert_cards(board_id, batch, user_id)
                .await?
        } else {
            let (owned_board, owned_batch, owned_user) =
                (board_id.to_owned(), batch.clone(), user_id.to_owned());
            // Every next card named, whatever it is now: the deletion takes those that
            // are cards of the board when it holds their documents, and the store finds,
            // under the board's lock, which of them still go. One completed since stays,
            // and so does its room; one that is no card of the board is refused there.
            self.collab()
                .remove_some(
                    self,
                    Deletion::Blocks {
                        container_id: board_id.to_owned(),
                        block_ids: next_ids,
                    },
                    async move |app| {
                        Ok(app
                            .store_telling(notification)
                            .revert_cards(&owned_board, &owned_batch, &owned_user)
                            .await?)
                    },
                    |reverted| {
                        reverted
                            .deleted
                            .iter()
                            .map(|block| block.id.as_str())
                            .collect()
                    },
                )
                .await?
        };
        let mut reverted = reverted;
        let tasks_not_restored = self
            .restore_tasks(board_id, batch, user_id, &mut reverted.cards)
            .await?;
        let cards = self
            .cards_of_blocks(&reverted.cards.iter().collect::<Vec<_>>())
            .await?;
        for block in &reverted.cards {
            log_notification(notification, ChangeAction::Update, &block.id);
        }
        for next_id in &reverted.deleted_next_ids {
            log_notification(notification, ChangeAction::Delete, next_id);
        }
        let deleted_cards: Vec<Block> = reverted
            .deleted
            .into_iter()
            .filter(|block| block.block_type == BlockType::Card)
            .collect();
        self.tell(
            Changes::in_workspace(&container.workspace_id)
                .changed(reverted.cards)
                .deleted(deleted_cards)
                .changed(reverted.renumbered)
                .reread(reverted.made_next_ids),
        );
        Ok(RevertedCards {
            cards,
            deleted_next_ids: reverted.deleted_next_ids,
            tasks_not_restored,
        })
    }

    /// Gives the cards of `batch` that ask for it (`restoreTasks`), and that were set
    /// back (`cards`), the body they had before a completion advanced them in place
    /// ([`fvoci_store::Store::restore_tasks_before_completion`]), around their
    /// documents ([`crate::collab::Collab::write_whole`]): what their editors typed is
    /// written first, so that a body typed in since stays, and an open document is made
    /// again from the body given back. Those given back are read again into `cards`;
    /// gives those whose body stays. The values are set back already: where the bodies
    /// cannot be written around their documents now, every body stays.
    ///
    /// # Errors
    ///
    /// Returns the store's error when a card given back cannot be read again.
    async fn restore_tasks(
        &self,
        board_id: &str,
        batch: &CardRevertBatch,
        user_id: &str,
        cards: &mut [Block],
    ) -> Result<Vec<String>, AppError> {
        let asked: Vec<String> = batch
            .cards
            .iter()
            .filter(|item| item.restore_tasks && cards.iter().any(|card| card.id == item.card_id))
            .map(|item| item.card_id.clone())
            .collect();
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let held = asked
            .iter()
            .map(|card_id| (card_id.clone(), board_id.to_owned()))
            .collect();
        let (board, by, ids) = (board_id.to_owned(), user_id.to_owned(), asked.clone());
        let restored = self
            .collab()
            .write_whole(self, held, async move |app| {
                let mut restored = Vec::new();
                for card_id in ids {
                    let store = app.store();
                    if store
                        .restore_tasks_before_completion(&board, &card_id, &by)
                        .await?
                    {
                        restored.push(card_id);
                    }
                }
                Ok(restored)
            })
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "the task items of undone completions stay unchecked");
                Vec::new()
            });
        for card in cards.iter_mut().filter(|card| restored.contains(&card.id)) {
            *card = self.store().get_block(&card.id).await?;
        }
        Ok(asked
            .into_iter()
            .filter(|card_id| !restored.contains(card_id))
            .collect())
    }
}

/// The next cards `batch` names (`takeBackNext.nextId`), once each. They are not looked
/// up here: a card that came back to the board after a look, and before the store's
/// transaction, would be deleted there without its documents written and its room
/// closed. [`crate::collab::Collab::remove_some`] looks under its own locks.
fn next_cards_named(batch: &CardRevertBatch) -> Vec<String> {
    let mut next_ids: Vec<String> = batch
        .cards
        .iter()
        .filter_map(|item| Some(item.take_back_next.as_ref()?.next_id.clone()))
        .collect();
    next_ids.sort_unstable();
    next_ids.dedup();
    next_ids
}

#[cfg(test)]
mod tests {
    use fvoci_model::CardRevertBatch;
    use serde_json::json;

    use super::next_cards_named;

    /// Every next card a batch names goes to the deletion, once, whatever it is when the
    /// request comes: the deletion and the store look at it under their locks.
    #[test]
    fn every_next_card_named_goes_to_the_deletion_once() {
        let take_back = |card: &str, next: &str| {
            json!({"cardId": card, "takeBackNext": {"nextId": next,
                "recurrence": {"every": 1, "unit": "week", "anchor": "due"}}})
        };
        let batch: CardRevertBatch = serde_json::from_value(json!({"cards": [
            take_back("c1", "n2"),
            {"cardId": "c2"},
            take_back("c3", "not-on-the-board"),
            take_back("c4", "n2"),
            take_back("c5", "n1"),
        ]}))
        .expect("a batch");
        assert_eq!(
            next_cards_named(&batch),
            ["n1", "n2", "not-on-the-board"],
            "each named once, none looked up"
        );
    }
}
