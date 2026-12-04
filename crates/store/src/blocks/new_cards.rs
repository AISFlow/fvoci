//! New ordinary cards of one board stored at once: what [`super::insert_blocks`] does for
//! each new card, done for them all against the board as it is held, read once, in a
//! statement for many cards wherever a statement for one would follow from the board.
//!
//! The board's row is held by the write, so a write of thousands of cards holds the
//! board for as long as it takes: their
//! values are checked, their numbers taken, their places given and their rows written
//! in a few statements, not in one or more of each a card.

use fvoci_model::{Block, BlockError, BlockType, Container, TEMPLATE_FIELD};

use super::{BLOCK_COLUMNS, BODY_SUMMARY_COLUMNS, BodyColumns, Id, OptId, Param, Scope, push_body};
use crate::block_derived::{self, CardDerived};
use crate::card_values::{self, NamedCards};
use crate::db::{OptTime, Time};
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;
use crate::notification_noting::{self, Telling};
use crate::{card_events, card_numbers, card_recurrence, card_room, containers};

/// How many cards one statement stores: twenty values a card, within what either
/// database binds in one, and few enough that a statement of cards whose values are as
/// large as a card holds stays a few megabytes.
const CARDS_PER_STATEMENT: usize = 100;

/// Stores `cards`, new ordinary cards (no templates) at the top of `board` (below no
/// block), as [`super::insert_blocks`] stores each with `new_files` and `telling`: their
/// values checked against the board's properties, the board's next numbers, places after
/// the board's last card in their order ([`card_room::place_last`]: a place a card
/// came with is not kept), and everything that follows from a new card. `board` is the
/// board as the write holds it; each card is left as it is stored.
///
/// # Errors
///
/// Returns [`StoreError::InvalidBlock`] for a card that is refused: one that is no
/// ordinary card at the top of `board`, one whose values do not fit, and with
/// [`BlockError::TooManyCards`] where the board has no room for them all, before
/// anything is written; and the store's error.
pub(crate) async fn insert_new_cards(
    scope: &mut Scope<'_>,
    board: &Container,
    cards: &mut [Block],
    user_id: &str,
    new_files: NewBodyFiles,
    telling: Telling,
) -> Result<(), StoreError> {
    if cards.is_empty() {
        return Ok(());
    }
    containers::lock_containers(scope, [board.id.as_str()]).await?;
    let mut named: Vec<NamedCards> = Vec::new();
    for card in cards.iter_mut() {
        check_new_card(board, card)?;
        card_recurrence::settle_new_on(board, card, telling)?;
        named.extend(card_values::check_new_card(card, &board.card_properties)?);
    }
    card_room::place_last(scope, &board.id, cards).await?;
    let count = u32::try_from(cards.len()).unwrap_or(u32::MAX);
    let mut number = card_numbers::take_numbers(scope, &board.id, count).await?;
    let now = scope.now_millis();
    for card in cards.iter_mut() {
        card.number = Some(number);
        number = number.saturating_add(1);
        user_id.clone_into(&mut card.created_by);
        user_id.clone_into(&mut card.modified_by);
        card.created_at = now;
        card.updated_at = now;
        card.edited_at = 0;
        card.deleted_at = None;
    }
    for chunk in cards.chunks(CARDS_PER_STATEMENT) {
        insert_card_rows(scope, board, chunk).await?;
    }
    block_derived::refresh_new_cards(scope, board, cards, new_files).await?;
    card_events::note_created_many(scope, cards, user_id).await?;
    notification_noting::note_new_cards(scope, board, cards, user_id, telling).await?;
    card_values::check_named_cards(scope, &named).await
}

/// Refuses `card` unless it is a sound new ordinary card at the top of `board`, a board
/// of cards: what makes the checks [`super::insert_blocks`] makes of the block's place
/// ([`crate::page_places`], [`crate::comment_places`], [`crate::card_hierarchy`]) pass
/// without asking.
fn check_new_card(board: &Container, card: &Block) -> Result<(), StoreError> {
    let refused = |source| StoreError::InvalidBlock {
        id: card.id.clone(),
        source,
    };
    card.validate().map_err(refused)?;
    if board.kind != fvoci_model::ContainerKind::Board
        || card.block_type != BlockType::Card
        || card.container_id != board.id
    {
        return Err(refused(BlockError::InvalidCardField {
            field: "type",
            expected: "a card of the board the write holds",
        }));
    }
    if !card.parent_id.is_empty() {
        return Err(refused(BlockError::ParentNotOnContainer));
    }
    if card.is_template() {
        return Err(refused(BlockError::InvalidCardField {
            field: TEMPLATE_FIELD,
            expected: "not true for a card added among new cards",
        }));
    }
    Ok(())
}

/// Inserts the rows of `cards` in one statement, every column as each card has it, with
/// what its row holds of its values for the lists of what is due and done.
async fn insert_card_rows(
    scope: &mut Scope<'_>,
    board: &Container,
    cards: &[Block],
) -> Result<(), StoreError> {
    let mut sql = scope.sql([
        "INSERT INTO blocks (",
        BLOCK_COLUMNS,
        ", ",
        BODY_SUMMARY_COLUMNS,
        ", due_date, due_at, is_done) VALUES ",
    ]);
    for (index, card) in cards.iter().enumerate() {
        let CardDerived {
            due_date,
            due_millis,
            is_done,
            ..
        } = block_derived::card_derived(board, &card.fields);
        sql.push(if index == 0 { "(" } else { ", (" })
            .bind(Id(&card.id))
            .push_bind(", ", OptId(&card.parent_id))
            .push_bind(", ", OptId(&card.created_by))
            .push_bind(", ", OptId(&card.modified_by))
            .push_bind(", ", card.block_type.as_str())
            .push_bind(", ", &card.title)
            .push_bind(", ", Param::jsonb(&card.fields)?)
            .push_bind(", ", Time(card.created_at))
            .push_bind(", ", Time(card.updated_at))
            .push_bind(", ", Id(&card.container_id))
            .push_bind(", ", card_numbers::number_param(card.number));
        push_body(&mut sql, card.body.as_ref(), BodyColumns::List)?;
        sql.push_bind(", ", Param::OptText(due_date))
            .push_bind(", ", OptTime(due_millis))
            .push_bind(", ", is_done)
            .push(")");
    }
    scope.execute(sql).await?;
    Ok(())
}
