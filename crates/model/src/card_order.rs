//! The manual order of a board's cards: each card that is no template has its own place
//! (`order`, [`crate::order_between`]), and a view without sort options lists the cards
//! by it. Cards are listed by `(order, id)`, and those without a place after all of them
//! by `(created_at, id)` ([`sort_placed`]).
//!
//! Placing cards ([`place_cards_at`]) gives them orders between their new neighbours, and
//! numbers the whole board anew, evenly ([`crate::spread_view_orders`]), only where
//! that has no room: a card before the place has none, two neighbours have the same
//! order, or the orders would grow longer than [`CARD_ORDER_MAX_CHARS`].

use std::cmp::Ordering;

use serde_json::Value;

use crate::JsonMap;
use crate::page::{OrderError, PAGE_ORDER_FIELD, is_order, order_between};
use crate::view_fields::spread_view_orders;

/// The longest `order` the server gives a card where it places one between two others,
/// or after the last: longer, the cards of the board are numbered anew, evenly.
pub const CARD_ORDER_MAX_CHARS: usize = 32;

/// The longest `order` a card may be stored with, whoever sends it (an import, an undo):
/// longer is refused. Past [`CARD_ORDER_MAX_CHARS`] the server places no card, but an
/// order it made may grow a little past it before the board is numbered anew, and an
/// archive may hold one another server made.
pub const CARD_ORDER_STORED_MAX_CHARS: usize = 255;

/// Whether `order` may be a card's place: an order [`order_between`] takes, of at most
/// [`CARD_ORDER_STORED_MAX_CHARS`] characters.
#[must_use]
pub fn is_card_order(order: &str) -> bool {
    order.len() <= CARD_ORDER_STORED_MAX_CHARS && is_order(order)
}

/// Whether a value may be the `order` of a card ([`is_card_order`]).
pub(crate) fn is_card_order_value(value: &Value) -> bool {
    value.as_str().is_some_and(is_card_order)
}

/// The place of a card among the cards of its board (`order`), where its fields hold
/// one ([`is_card_order`]); `None` for a card the order does not place.
#[must_use]
pub fn card_order_of(fields: &JsonMap) -> Option<&str> {
    fields
        .get(PAGE_ORDER_FIELD)
        .and_then(Value::as_str)
        .filter(|order| is_card_order(order))
}

/// A card of a board as its manual order knows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacedCard {
    /// The card's identifier.
    pub id: String,
    /// Its place, where it has one that [`order_between`] takes.
    pub order: Option<String>,
    /// When it was made, which orders the cards without a place.
    pub created_at: i64,
}

impl PlacedCard {
    fn compare(&self, other: &Self) -> Ordering {
        match (&self.order, &other.order) {
            (Some(mine), Some(theirs)) => (mine, &self.id).cmp(&(theirs, &other.id)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => (self.created_at, &self.id).cmp(&(other.created_at, &other.id)),
        }
    }
}

/// Sorts cards in their board's manual order: by `(order, id)`, and those without an
/// order after them by `(created_at, id)`. Strings compare by byte, as a client compares
/// them by code unit.
pub fn sort_placed(cards: &mut [PlacedCard]) {
    cards.sort_by(PlacedCard::compare);
}

/// Where [`place_cards_at`] puts cards.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardPlacing {
    /// The orders of the placed cards, in the order they were given in.
    pub orders: Vec<String>,
    /// The other cards whose order changes to leave room, by identifier, with their new
    /// order: none unless the board is numbered anew.
    pub renumbered: Vec<(String, String)>,
}

/// Places `count` cards, one after another, at `at` among `others`: the board's other
/// cards in their manual order ([`sort_placed`]). `at` is clamped to `others.len()`.
///
/// The cards take orders between their neighbours where there is room; otherwise every
/// card of the board is numbered anew and `renumbered` holds the others that change.
#[must_use]
pub fn place_cards_at(others: &[PlacedCard], at: usize, count: usize) -> CardPlacing {
    let at = at.min(others.len());
    if count == 0 {
        return CardPlacing::default();
    }
    let all_before_placed = others[..at].iter().all(|card| card.order.is_some());
    if all_before_placed {
        let low = at
            .checked_sub(1)
            .and_then(|index| others[index].order.as_deref());
        // Cards without a place come after every placed one: one there is no bound.
        let high = others.get(at).and_then(|card| card.order.as_deref());
        let mut orders = Vec::with_capacity(count);
        if orders_between(low, high, count, &mut orders).is_ok()
            && orders
                .iter()
                .all(|order| order.len() <= CARD_ORDER_MAX_CHARS)
        {
            return CardPlacing {
                orders,
                renumbered: Vec::new(),
            };
        }
    }
    let spread = spread_view_orders(others.len() + count);
    let renumbered = others
        .iter()
        .enumerate()
        .filter_map(|(index, card)| {
            let given = &spread[if index < at { index } else { index + count }];
            (card.order.as_deref() != Some(given.as_str()))
                .then(|| (card.id.clone(), given.clone()))
        })
        .collect();
    CardPlacing {
        orders: spread[at..at + count].to_vec(),
        renumbered,
    }
}

/// Appends `count` orders between `low` and `high`, ascending: one after another at an
/// open end, which keeps them short, and by halves between two.
fn orders_between(
    low: Option<&str>,
    high: Option<&str>,
    count: usize,
    out: &mut Vec<String>,
) -> Result<(), OrderError> {
    if count == 0 {
        return Ok(());
    }
    if high.is_none() {
        let mut last = low.map(str::to_owned);
        for _ in 0..count {
            let next = order_between(last.as_deref(), None)?;
            out.push(next.clone());
            last = Some(next);
        }
        return Ok(());
    }
    let middle = order_between(low, high)?;
    let left = (count - 1) / 2;
    orders_between(low, Some(&middle), left, out)?;
    out.push(middle.clone());
    orders_between(Some(&middle), high, count - 1 - left, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, order: Option<&str>, created_at: i64) -> PlacedCard {
        PlacedCard {
            id: id.to_owned(),
            order: order.map(str::to_owned),
            created_at,
        }
    }

    fn ascending(orders: &[String]) -> bool {
        orders.windows(2).all(|pair| pair[0] < pair[1])
    }

    #[test]
    fn placed_cards_come_first_by_order_and_the_rest_oldest_first() {
        let mut cards = vec![
            card("d", None, 5),
            card("b", Some("W"), 9),
            card("c", None, 1),
            card("a", Some("W"), 9),
            card("e", Some("1"), 99),
        ];
        sort_placed(&mut cards);
        let ids: Vec<&str> = cards.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(ids, ["e", "a", "b", "c", "d"]);
    }

    #[test]
    fn cards_go_between_their_neighbours_without_renumbering() {
        let others = [card("a", Some("V"), 1), card("b", Some("X"), 2)];
        for (at, count) in [(0, 1), (1, 1), (2, 1), (1, 3), (0, 50), (2, 200), (1, 200)] {
            let placing = place_cards_at(&others, at, count);
            assert!(placing.renumbered.is_empty(), "at {at}, {count} cards");
            assert_eq!(placing.orders.len(), count);
            assert!(ascending(&placing.orders), "at {at}: {:?}", placing.orders);
            if let Some(low) = at.checked_sub(1).and_then(|i| others.get(i)) {
                assert!(low.order.as_deref() < Some(placing.orders[0].as_str()));
            }
            if let Some(high) = others.get(at) {
                assert!(placing.orders.last().map(String::as_str) < high.order.as_deref());
            }
        }
    }

    #[test]
    fn neighbours_with_one_order_or_without_one_number_the_board_anew() {
        let tied = [card("a", Some("V"), 1), card("b", Some("V"), 2)];
        let placing = place_cards_at(&tied, 1, 1);
        assert_eq!(placing.renumbered.len(), 2);

        let unplaced = [card("a", None, 1), card("b", Some("V"), 2)];
        let placing = place_cards_at(&unplaced, 1, 1);
        let mut all: Vec<(String, String)> = placing.renumbered.clone();
        all.push(("moved".to_owned(), placing.orders[0].clone()));
        all.sort_by(|x, y| x.1.cmp(&y.1));
        let ids: Vec<&str> = all.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["a", "moved", "b"]);
    }

    #[test]
    fn orders_that_would_grow_too_long_number_the_board_anew() {
        let low = format!("V{}1", "0".repeat(CARD_ORDER_MAX_CHARS));
        let high = format!("V{}2", "0".repeat(CARD_ORDER_MAX_CHARS));
        let others = [card("a", Some(&low), 1), card("b", Some(&high), 2)];
        let placing = place_cards_at(&others, 1, 1);
        assert_ne!(placing.renumbered, Vec::<(String, String)>::new());
        assert!(placing.orders[0].len() <= CARD_ORDER_MAX_CHARS);
    }

    #[test]
    fn cards_without_a_place_after_the_place_are_left_alone() {
        let others = [card("a", Some("V"), 1), card("b", None, 2)];
        let placing = place_cards_at(&others, 1, 2);
        assert_eq!(placing.renumbered, Vec::<(String, String)>::new());
        assert!(ascending(&placing.orders));
        assert!(placing.orders[0].as_str() > "V");
    }
}
