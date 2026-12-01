//! Cards set back as they were, all at once: what an undo of a change of several cards
//! sends (`POST /w/{ws}/boards/{boardId}/cards/batch-revert`, `revertCards`).
//!
//! Each card gets values back, loses values, takes a place in its board's order back,
//! and, where the change completed a card that repeats, takes back the next card the
//! server made then ([`TakeBackNext`]): all of it in one write, or none of it.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::JsonMap;
use crate::board_ops::MAX_CARD_BATCH;
use crate::card::Card;
use crate::card_order::{CARD_ORDER_STORED_MAX_CHARS, is_card_order};
use crate::card_property::check_card_property_values;
use crate::recurrence::Recurrence;
use crate::refusal::{RefusalReason, Refusals};

/// The next card a completion made, to take back: it goes to the trash and the card it
/// follows repeats again as `recurrence` says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TakeBackNext {
    /// The next card: the one the card names as `recurredTo`, and no other.
    pub next_id: String,
    /// How the card repeats again once the next card is gone.
    pub recurrence: Recurrence,
}

/// One card of a [`CardRevertBatch`], and what it gets back.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CardRevertItem {
    /// The card: a card of the board that is no template. One that is gone is passed
    /// over, as an undo passes over what was deleted since.
    pub card_id: String,
    /// Property values to set back, by property identifier, as `patchCard` sets them.
    #[schema(value_type = Object)]
    pub updated_properties: JsonMap,
    /// Identifiers of properties whose value the card is to lose.
    pub deleted_properties: Vec<String>,
    /// The place to give the card back in its board's order (`Card.order`), as the
    /// server made it; `""` for none, which puts the card among those without one.
    /// Left out, the card stays where it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    /// The next card to take back, where the change completed the card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_back_next: Option<TakeBackNext>,
}

/// `1..=200` cards of a board set back at once, all or none (`revertCards`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CardRevertBatch {
    /// The cards, each named once.
    pub cards: Vec<CardRevertItem>,
}

impl CardRevertBatch {
    /// Checks the shape of the batch as a request sends it: `1..=200` cards, each named
    /// once, places that are orders the server made, and values of the shape of one.
    ///
    /// # Errors
    ///
    /// Returns every member that is refused.
    pub fn check_request(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if self.cards.is_empty() {
            refused.refuse(
                "cards",
                RefusalReason::Required,
                "at least one card is set back",
            );
        }
        if self.cards.len() > MAX_CARD_BATCH {
            refused.refuse(
                "cards",
                RefusalReason::Invalid,
                format!("at most {MAX_CARD_BATCH} cards are set back at once"),
            );
        }
        let mut seen = HashSet::with_capacity(self.cards.len());
        for (index, item) in self.cards.iter().enumerate() {
            if !seen.insert(item.card_id.as_str()) {
                refused.refuse_at(
                    format!("/cards/{index}/cardId"),
                    RefusalReason::Invalid,
                    "names a card named before",
                );
            }
            if item
                .order
                .as_deref()
                .is_some_and(|order| !order.is_empty() && !is_card_order(order))
            {
                refused.refuse_at(
                    format!("/cards/{index}/order"),
                    RefusalReason::Invalid,
                    format!(
                        "an order the server made, of at most {CARD_ORDER_STORED_MAX_CHARS} \
                         characters, or empty for none"
                    ),
                );
            }
            let member = format!("cards/{index}/updatedProperties");
            if let Err(values) = check_card_property_values(&item.updated_properties, &member) {
                for refusal in values {
                    refused.push(refusal);
                }
            }
        }
        refused.into_result()
    }
}

/// What `revertCards` wrote.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct RevertedCards {
    /// The cards as they were set back, in the order of the request; a card that was
    /// gone is not among them.
    pub cards: Vec<Card>,
    /// The next cards taken back, now in the trash.
    pub deleted_next_ids: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(card_id: &str) -> CardRevertItem {
        CardRevertItem {
            card_id: card_id.to_owned(),
            ..CardRevertItem::default()
        }
    }

    #[test]
    fn a_batch_names_each_card_once_and_places_them_by_orders() {
        let empty = CardRevertBatch::default();
        assert!(empty.check_request().is_err(), "no card at all");

        let twice = CardRevertBatch {
            cards: vec![item("c1"), item("c1")],
        };
        assert!(twice.check_request().is_err(), "a card named twice");

        let placed = CardRevertBatch {
            cards: vec![
                CardRevertItem {
                    order: Some("V".to_owned()),
                    ..item("c1")
                },
                CardRevertItem {
                    order: Some(String::new()),
                    ..item("c2")
                },
            ],
        };
        assert_eq!(placed.check_request(), Ok(()));

        let malformed = CardRevertBatch {
            cards: vec![CardRevertItem {
                order: Some("V0".to_owned()),
                ..item("c1")
            }],
        };
        assert!(malformed.check_request().is_err(), "an order ends in no 0");

        let too_many = CardRevertBatch {
            cards: (0..=MAX_CARD_BATCH)
                .map(|n| item(&format!("c{n}")))
                .collect(),
        };
        assert!(too_many.check_request().is_err());
    }

    #[test]
    fn a_value_of_no_shape_is_refused() {
        let batch = CardRevertBatch {
            cards: vec![CardRevertItem {
                updated_properties: json!({"p": {"no": "shape"}})
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                ..item("c1")
            }],
        };
        assert!(batch.check_request().is_err());
    }
}
