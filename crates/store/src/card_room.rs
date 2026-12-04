//! The room a board has for cards ([`CARDS_PER_BOARD`]), and the place a card it takes
//! in gets in the board's manual order.
//!
//! Every write that adds an ordinary card to a board holds the board
//! ([`crate::containers::lock_container`]) from before it reads anything: a new card, a
//! template made a card ([`adds_card`]), a copy, an import, the next card of one that
//! repeats, and cards that come back from the trash. Templates and cards in the trash
//! are not counted. A write of many blocks reads a board's cards once ([`CardRooms`]),
//! and counts the cards it adds itself.
//!
//! A card's place (`order`) is the server's: a new card that comes without one goes
//! last, after the greatest order of the board, or without a place where the board has
//! cards without one, which come after every placed card; a change of a card keeps the
//! place it has ([`keep_stored_order`]), which only the operations that move cards
//! change.

use std::collections::HashMap;

use fvoci_model::{
    Block, BlockError, BlockType, CARD_ORDER_MAX_CHARS, CARD_ORDER_STORED_MAX_CHARS,
    CARDS_PER_BOARD, PAGE_ORDER_FIELD, PlacedCard, TEMPLATE_FIELD, card_order_of, is_card_order,
    order_between, place_cards_at, sort_placed,
};
use serde_json::Value;

use crate::db::{Id, Scope, Sql, SqlFragment, Time};
use crate::error::StoreError;

/// Whether the write of `block`, stored before as `stored` (`None` for a new block),
/// adds an ordinary card to its board: a new card that is no template, or a template
/// made a card.
pub(crate) fn adds_card(block: &Block, stored: Option<&Block>) -> bool {
    block.takes_number() && stored.is_none_or(Block::is_template)
}

/// Gives a card that is changed the place it is stored with, whatever the write sent:
/// the order is the server's, which moves cards by their own operations. A stored value
/// that is no card's place ([`is_card_order`]) is let go: the card has none.
pub(crate) fn keep_stored_order(block: &mut Block, stored: &Block) {
    if block.block_type != BlockType::Card {
        return;
    }
    match card_order_of(&stored.fields) {
        Some(order) => block
            .fields
            .insert(PAGE_ORDER_FIELD.to_owned(), Value::from(order)),
        None => block.fields.remove(PAGE_ORDER_FIELD),
    };
}

/// The error of a board that has no room for more cards.
fn too_many(block_id: &str) -> StoreError {
    StoreError::InvalidBlock {
        id: block_id.to_owned(),
        source: BlockError::TooManyCards {
            limit: CARDS_PER_BOARD,
        },
    }
}

/// The room of one board, as a write found it and has taken of it since.
#[derive(Debug, Clone)]
struct Room {
    /// Its ordinary cards, with those the write added.
    count: u64,
    /// Those of them that have a place.
    placed: u64,
    /// The greatest order among them.
    last: Option<String>,
}

/// The room of the boards one write adds cards to, read once a board.
#[derive(Debug, Default)]
pub(crate) struct CardRooms {
    rooms: HashMap<String, Room>,
}

impl CardRooms {
    /// Takes room on its board for `block`, a card the write adds ([`adds_card`]), and
    /// places it last where it comes without a place: after the greatest order of the
    /// board, or numbering the board anew where that order would grow past
    /// [`CARD_ORDER_MAX_CHARS`]. On a board with cards without a place it stays without
    /// one: those come after every placed card, by when they were made, and it is the
    /// last made. Its board is held, and the cards the write added before it are stored.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::InvalidBlock`] with [`BlockError::TooManyCards`] if the
    /// board has [`CARDS_PER_BOARD`] cards, and the store's error.
    pub(crate) async fn take(
        &mut self,
        scope: &mut Scope<'_>,
        block: &mut Block,
    ) -> Result<(), StoreError> {
        let board_id = block.container_id.clone();
        if !self.rooms.contains_key(&board_id) {
            let room = read_room(scope, &board_id).await?;
            self.rooms.insert(board_id.clone(), room);
        }
        let Some(room) = self.rooms.get_mut(&board_id) else {
            return Ok(());
        };
        if room.count >= u64::from(CARDS_PER_BOARD) {
            return Err(too_many(&block.id));
        }
        let unplaced_before = room.placed < room.count;
        room.count += 1;
        if let Some(order) = card_order_of(&block.fields) {
            room.placed += 1;
            if room.last.as_deref().is_none_or(|last| order > last) {
                room.last = Some(order.to_owned());
            }
            return Ok(());
        }
        block.fields.remove(PAGE_ORDER_FIELD);
        if unplaced_before {
            return Ok(());
        }
        let order = match order_between(room.last.as_deref(), None) {
            Ok(order) if order.len() <= CARD_ORDER_MAX_CHARS => order,
            // Too long, or after an order that takes none after it: the board anew.
            _ => last_numbering_anew(scope, &board_id).await?,
        };
        block
            .fields
            .insert(PAGE_ORDER_FIELD.to_owned(), Value::from(order.as_str()));
        room.placed += 1;
        room.last = Some(order);
        Ok(())
    }

    /// Forgets the room read of `board_id`: a card was added to it by another way than
    /// [`Self::take`] (the next card of one that repeats), and it is read again.
    pub(crate) fn forget(&mut self, board_id: &str) {
        self.rooms.remove(board_id);
    }
}

/// Takes room on `board_id` for `cards`, new ordinary cards that one write adds and none
/// of which is stored yet, and places them last in their order, as [`CardRooms::take`]
/// places each, reading the board once: on a board with cards without a place they get
/// none; where one order after another would grow past [`CARD_ORDER_MAX_CHARS`], the
/// board is numbered anew once, with them last ([`place_cards_at`]), and the cards
/// numbered so are noted in `scope` as [`last_numbering_anew`] notes them. A place a
/// card came with is not kept. Its board is held.
///
/// # Errors
///
/// Returns [`StoreError::InvalidBlock`] with [`BlockError::TooManyCards`] naming the
/// first card where the board has no room for all of them, before anything is written,
/// and the store's error.
pub(crate) async fn place_last(
    scope: &mut Scope<'_>,
    board_id: &str,
    cards: &mut [Block],
) -> Result<(), StoreError> {
    let Some(first) = cards.first() else {
        return Ok(());
    };
    let room = read_room(scope, board_id).await?;
    let adding = u64::try_from(cards.len()).unwrap_or(u64::MAX);
    if room.count.saturating_add(adding) > u64::from(CARDS_PER_BOARD) {
        return Err(too_many(&first.id));
    }
    for card in cards.iter_mut() {
        card.fields.remove(PAGE_ORDER_FIELD);
    }
    if room.placed < room.count {
        return Ok(());
    }
    let orders = if let Some(orders) = orders_after(room.last.as_deref(), cards.len()) {
        orders
    } else {
        let places = board_places(scope, board_id).await?;
        let placing = place_cards_at(&places, places.len(), cards.len());
        write_orders(scope, board_id, &placing.renumbered).await?;
        scope.note_renumbered(placing.renumbered.into_iter().map(|(card_id, _)| card_id));
        placing.orders
    };
    for (card, order) in cards.iter_mut().zip(orders) {
        card.fields
            .insert(PAGE_ORDER_FIELD.to_owned(), Value::from(order));
    }
    Ok(())
}

/// `count` orders one after another after `last`, as [`CardRooms::take`] gives them;
/// `None` where one would be longer than [`CARD_ORDER_MAX_CHARS`] or none comes after.
fn orders_after(last: Option<&str>, count: usize) -> Option<Vec<String>> {
    let mut orders: Vec<String> = Vec::with_capacity(count);
    for _ in 0..count {
        let before = orders.last().map(String::as_str).or(last);
        let order = order_between(before, None)
            .ok()
            .filter(|order| order.len() <= CARD_ORDER_MAX_CHARS)?;
        orders.push(order);
    }
    Some(orders)
}

/// Numbers the cards of `board_id` anew, evenly, and returns the place after the last of
/// them, for a card that goes last. The cards numbered so are noted in `scope`: the
/// write gives them back as they are stored now where it answers with them
/// ([`refresh_renumbered`]), and whoever holds the others is told of them.
async fn last_numbering_anew(scope: &mut Scope<'_>, board_id: &str) -> Result<String, StoreError> {
    let places = board_places(scope, board_id).await?;
    let mut placing = place_cards_at(&places, places.len(), 1);
    write_orders(scope, board_id, &placing.renumbered).await?;
    scope.note_renumbered(placing.renumbered.into_iter().map(|(card_id, _)| card_id));
    placing.orders.pop().ok_or(StoreError::NoRows)
}

/// The cards `scope` numbered anew but those of `written`, as they are stored now, read
/// [`ORDERS_PER_STATEMENT`] a statement; `scope` notes none of them any more. A write
/// that wrote `written` answers with these too.
///
/// # Errors
///
/// Returns the store's error.
pub(crate) async fn take_renumbered<'a>(
    scope: &mut Scope<'_>,
    written: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<Block>, StoreError> {
    let card_ids = scope.take_renumbered(written);
    let mut cards = Vec::with_capacity(card_ids.len());
    for chunk in card_ids.chunks(ORDERS_PER_STATEMENT) {
        let mut sql = crate::blocks::select_blocks(scope);
        sql.push(" WHERE id IN (")
            .bind_list(chunk.iter().map(|card_id| Id(card_id)))
            .push(")");
        cards.extend(crate::blocks::fetch_blocks(scope, sql).await?);
    }
    Ok(cards)
}

/// Gives the blocks of `blocks` that `scope` numbered anew after they were stored the
/// place and the `updatedAt` they are stored with now: the write that answers with them
/// answers with what it left.
///
/// # Errors
///
/// Returns the store's error.
pub(crate) async fn refresh_renumbered(
    scope: &mut Scope<'_>,
    blocks: &mut [Block],
) -> Result<(), StoreError> {
    let stale: Vec<&str> = blocks
        .iter()
        .map(|block| block.id.as_str())
        .filter(|block_id| scope.was_renumbered(block_id))
        .collect();
    if stale.is_empty() {
        return Ok(());
    }
    let order = scope.json_text("fields", PAGE_ORDER_FIELD);
    let mut stored: HashMap<String, (Option<String>, i64)> = HashMap::with_capacity(stale.len());
    for chunk in stale.chunks(ORDERS_PER_STATEMENT) {
        let mut sql = scope.sql("SELECT id, ");
        sql.push(&order)
            .push(", updated_at FROM blocks WHERE id IN (")
            .bind_list(chunk.iter().copied().map(Id))
            .push(")");
        for row in scope.fetch_all(sql).await? {
            stored.insert(row.id(0)?, (row.opt_text(1)?, row.time(2)?));
        }
    }
    for block in blocks {
        let Some((order, updated_at)) = stored.remove(&block.id) else {
            continue;
        };
        match order {
            Some(order) => block
                .fields
                .insert(PAGE_ORDER_FIELD.to_owned(), Value::from(order)),
            None => block.fields.remove(PAGE_ORDER_FIELD),
        };
        block.updated_at = updated_at;
    }
    Ok(())
}

/// Refuses `adding` ordinary cards that come back to `board_id` from the trash where
/// the board has no room for them. Its board is held.
///
/// # Errors
///
/// Returns [`StoreError::InvalidBlock`] with [`BlockError::TooManyCards`] naming
/// `block_id`, and the store's error.
pub(crate) async fn check_room(
    scope: &mut Scope<'_>,
    board_id: &str,
    adding: usize,
    block_id: &str,
) -> Result<(), StoreError> {
    if adding == 0 {
        return Ok(());
    }
    let adding = u64::try_from(adding).unwrap_or(u64::MAX);
    let most = u64::from(CARDS_PER_BOARD);
    // Every card that is no template has a number; a template may keep the one it had.
    // That count is read from the index alone, and is never less than the cards.
    let mut sql = scope.sql("SELECT COUNT(*) FROM blocks WHERE container_id = ");
    sql.bind(Id(board_id)).push(" AND number IS NOT NULL");
    let numbered: i64 = scope.one(sql, "count").await?;
    if u64::try_from(numbered).unwrap_or(0).saturating_add(adding) <= most {
        return Ok(());
    }
    let room = read_room(scope, board_id).await?;
    if room.count.saturating_add(adding) > most {
        return Err(too_many(block_id));
    }
    Ok(())
}

/// The ordinary cards of a board, `count`, those of them with an order, `placed`, and the
/// greatest of their orders, `last`.
async fn read_room(scope: &mut Scope<'_>, board_id: &str) -> Result<Room, StoreError> {
    let order = scope.json_text("fields", PAGE_ORDER_FIELD);
    let mut sql = scope.sql("SELECT COUNT(*), COUNT(");
    push_place(&mut sql, &order);
    sql.push("), MAX(");
    push_place(&mut sql, &order);
    // The greatest by byte, as orders compare.
    sql.push(" COLLATE \"C\") FROM blocks WHERE ");
    push_ordinary_cards_of(scope, &mut sql, board_id);
    let row = scope.fetch_optional(sql).await?.ok_or(StoreError::NoRows)?;
    let count = u64::try_from(row.int(0)?).unwrap_or(0);
    let mut placed = u64::try_from(row.int(1)?).unwrap_or(0);
    let mut last = row.opt_text(2)?;
    if last.as_deref().is_some_and(|last| !is_card_order(last)) {
        // A value that is no card's place is no place: those that are, read one by one.
        let orders: Vec<String> = board_places(scope, board_id)
            .await?
            .into_iter()
            .filter_map(|card| card.order)
            .collect();
        placed = u64::try_from(orders.len()).unwrap_or(0);
        last = orders.into_iter().max();
    }
    Ok(Room {
        count,
        placed,
        last,
    })
}

/// Appends `order` where it may be a card's place by its length, and `NULL` where not:
/// one longer than [`CARD_ORDER_STORED_MAX_CHARS`], stored before the bound, is none.
fn push_place(sql: &mut Sql, order: &SqlFragment) {
    sql.push("CASE WHEN LENGTH(")
        .push(order)
        .push_bind(
            ") BETWEEN 1 AND ",
            i64::try_from(CARD_ORDER_STORED_MAX_CHARS).unwrap_or(i64::MAX),
        )
        .push(" THEN ")
        .push(order)
        .push(" END");
}

/// Appends the condition of the ordinary cards of `board_id`: of the board, cards, and
/// no templates.
fn push_ordinary_cards_of(scope: &Scope<'_>, sql: &mut Sql, board_id: &str) {
    sql.push_bind("container_id = ", Id(board_id))
        .push_bind(" AND type = ", BlockType::Card.as_str())
        .push(" AND ")
        .push(&scope.json_is_not_true("fields", TEMPLATE_FIELD));
}

/// The ordinary cards of a board in its manual order ([`sort_placed`]): their places,
/// where they are orders, and when they were made.
pub(crate) async fn board_places(
    scope: &mut Scope<'_>,
    board_id: &str,
) -> Result<Vec<PlacedCard>, StoreError> {
    let order = scope.json_text("fields", PAGE_ORDER_FIELD);
    let mut sql = scope.sql("SELECT id, ");
    sql.push(&order).push(", created_at FROM blocks WHERE ");
    push_ordinary_cards_of(scope, &mut sql, board_id);
    let mut cards = Vec::new();
    for row in scope.fetch_all(sql).await? {
        cards.push(PlacedCard {
            id: row.id(0)?,
            order: row.opt_text(1)?.filter(|order| is_card_order(order)),
            created_at: row.time(2)?,
        });
    }
    sort_placed(&mut cards);
    Ok(cards)
}

/// How many cards [`write_orders`] sets in one statement: three parameters a card (its
/// identifier twice, its order), well within what PostgreSQL binds in one.
const ORDERS_PER_STATEMENT: usize = 500;

/// Stores the places of cards of `board_id` (`fields.order`), by identifier, and nothing
/// else of them: who changed them last stays, and their `updatedAt` moves on so that
/// whoever holds them takes the change. An empty order takes the place away. A board
/// numbered anew sets its cards [`ORDERS_PER_STATEMENT`] in one statement; an identifier
/// of no card of the board sets nothing.
pub(crate) async fn write_orders(
    scope: &mut Scope<'_>,
    board_id: &str,
    orders: &[(String, String)],
) -> Result<(), StoreError> {
    let (placed, unplaced): (Vec<_>, Vec<_>) =
        orders.iter().partition(|(_, order)| !order.is_empty());
    for chunk in placed.chunks(ORDERS_PER_STATEMENT) {
        let set = scope.json_text_set("fields", PAGE_ORDER_FIELD);
        let mut sql = scope.sql("UPDATE blocks SET fields = ");
        sql.push(&set.open).push("CASE id");
        for (card_id, order) in chunk {
            sql.push_bind(" WHEN ", Id(card_id))
                .push_bind(" THEN ", order.as_str());
        }
        sql.push(" END").push(&set.close);
        push_moved_on(scope, &mut sql);
        push_cards_named(&mut sql, board_id, chunk.iter().map(|(card_id, _)| card_id));
        scope.execute(sql).await?;
    }
    for chunk in unplaced.chunks(ORDERS_PER_STATEMENT) {
        let mut sql = scope.sql("UPDATE blocks SET fields = fields - 'order'");
        push_moved_on(scope, &mut sql);
        push_cards_named(&mut sql, board_id, chunk.iter().map(|(card_id, _)| card_id));
        scope.execute(sql).await?;
    }
    Ok(())
}

/// Appends the `updatedAt` of a change of cards' places: now, and past what it was.
fn push_moved_on(scope: &Scope<'_>, sql: &mut Sql) {
    sql.push(", updated_at = ")
        .push(&scope.greatest_open())
        .bind(Time(scope.now_millis()))
        .push(", ")
        .push(&scope.a_millisecond_after("updated_at"))
        .push(")");
}

/// Appends the condition of the cards of `board_id` named by `card_ids`.
fn push_cards_named<'a>(
    sql: &mut Sql,
    board_id: &str,
    card_ids: impl IntoIterator<Item = &'a String>,
) {
    sql.push_bind(" WHERE container_id = ", Id(board_id))
        .push_bind(" AND type = ", BlockType::Card.as_str())
        .push(" AND id IN (")
        .bind_list(card_ids.into_iter().map(|card_id| Id(card_id)))
        .push(")");
}
