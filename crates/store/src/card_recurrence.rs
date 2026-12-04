//! Cards that repeat ([`fvoci_model::Recurrence`]): the write of a card settles the
//! members of its recurrence before the row is stored, and the write that completes a
//! card that repeats either makes the next card in the same transaction
//! ([`RecurrenceMode::SpawnNext`]) or advances the card's own due date and resets its
//! completion state ([`RecurrenceMode::AdvanceDue`]).
//!
//! A card repeats on a board that has a rule of done whose property it has, and names
//! one of its date properties as its due date (`dueDatePropertyId`; the first date
//! property the board falls back to without one is not enough). Setting a recurrence on
//! a card of another board is refused ([`BlockError::RecurrenceNeedsBoardRules`]), but
//! for a write that tells nobody (a copy, an import), which drops it: a copy never fails
//! over it. The identifier of the next card (`recurredTo`) is the server's: what a write
//! sends is replaced by what is stored, a new card has none, and setting the recurrence
//! again takes it away, so that the card repeats anew.
//!
//! When a repeating card transitions from not done to done:
//! - If the next due date would pass `until` (or year 9999), the series ends: the card
//!   stays completed and its `recurrence` is cleared without spawning or advancing.
//! - In `spawn_next` mode, the completed card hands its recurrence to a new card and
//!   keeps the new card's identifier (`recurredTo`, `recurredToNumber`). The next card
//!   has the completed one's title, icon, parent card, values and body, its rule-of-done
//!   value set back ([`fvoci_model::not_done_value`]), its task items unchecked and its
//!   due date moved on in the completer's time zone, counted from the chain origin
//!   (`Recurrence::from`).
//! - In `advance_due` mode, the same card's due date advances to the next cycle, its
//!   rule-of-done value resets to the board's first open state, its task items are
//!   unchecked, and its recurrence stays on the card with the chain origin preserved.
//!
//! A change of how a card repeats or of its due date starts a chain anew; a write that
//! gives a recurrence back to a card that has none (an undone completion) gives back its
//! chain. A template does not repeat; the next occurrence is not scheduled if the board
//! has lost its rules since. The undo of an `advance_due` completion may give the card
//! back the body it had before ([`Store::restore_tasks_before_completion`]).

use fvoci_model::{
    Block, BlockError, BlockPatch, BlockType, Body, BodyChange, Container, JsonMap, PropertyType,
    RECURRED_TO_FIELD, RECURRED_TO_NUMBER_FIELD, RECURRENCE_FIELD, Recurrence, RecurrenceMode,
    TimeZone, is_card_done, new_id, not_done_value, with_tasks_unchecked,
};
use fvoci_model::{CARD_ICON_FIELD, CARD_VALUES_FIELD};
use serde_json::Value;

use crate::Store;
use crate::blocks::{self, Written};
use crate::body_digest::body_digest;
use crate::body_versions::{BodyWrite, held_card};
use crate::db::{Id, Param, Scope};
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;
use crate::notification_noting::Telling;
use crate::{card_room, card_values, containers};

/// The next card a write that completes a card makes (`spawn_next`), as
/// [`settle_change`] plans it.
#[derive(Debug)]
pub(crate) struct NextCard {
    /// Its identifier, which the completed card names already.
    id: String,
    /// How the next card repeats, with its chain origin carried forward.
    handed: Recurrence,
    /// The next cycle's due property value, already computed in the completer's zone.
    next_due: Option<Value>,
    /// The value of the property of the rule of done before the card was done.
    before: Option<Value>,
    /// The board of both, as the write read it.
    board: Container,
}

/// Whether cards of `board` may repeat: it has a rule of done whose property it has,
/// and names a date property of its own as its due date.
pub(crate) fn repeats_on(board: &Container) -> bool {
    let named_due = board.due_date_property_id.as_deref().is_some_and(|due| {
        board.card_properties.iter().any(|definition| {
            definition.id == due && definition.property_type == PropertyType::Date
        })
    });
    named_due
        && board.done_when.as_ref().is_some_and(|rule| {
            board
                .card_properties
                .iter()
                .any(|definition| definition.id == rule.property_id)
        })
}

/// The values of the card's properties; none if its `properties` is no object.
fn values_of(block: &Block) -> JsonMap {
    block.card_values().cloned().unwrap_or_default()
}

/// Refuses a recurrence set on a card of a board where cards do not repeat, or drops it
/// for a write that tells nobody.
fn refuse_or_drop(block: &mut Block, telling: Telling) -> Result<(), StoreError> {
    if matches!(telling, Telling::Nobody) {
        block.fields.remove(RECURRENCE_FIELD);
        return Ok(());
    }
    Err(StoreError::InvalidBlock {
        id: block.id.clone(),
        source: BlockError::RecurrenceNeedsBoardRules,
    })
}

/// Settles the members of the recurrence of a new block before it is stored: a card has
/// no next card yet, and repeats only on a board where cards may.
///
/// # Errors
///
/// Returns [`StoreError::InvalidBlock`] for a recurrence on a card of a board where
/// cards do not repeat, but for a write that tells nobody, and the store's error.
pub(crate) async fn settle_new(
    scope: &mut Scope<'_>,
    block: &mut Block,
    telling: Telling,
) -> Result<(), StoreError> {
    if !settle_new_alone(block) {
        return Ok(());
    }
    let board = containers::get_container(scope, &block.container_id).await?;
    settle_new_on(&board, block, telling)
}

/// Settles the members of the recurrence of a new block of `board`, as it is held, as
/// [`settle_new`] does without reading the board.
///
/// # Errors
///
/// As [`settle_new`].
pub(crate) fn settle_new_on(
    board: &Container,
    block: &mut Block,
    telling: Telling,
) -> Result<(), StoreError> {
    if settle_new_alone(block) && !repeats_on(board) {
        refuse_or_drop(block, telling)?;
    }
    Ok(())
}

/// Settles what a new block's recurrence is without its board: a card has no next card
/// yet, and one that does not repeat has no recurrence. Whether the card repeats, so
/// that its board says whether its cards may.
fn settle_new_alone(block: &mut Block) -> bool {
    if block.block_type != BlockType::Card {
        return false;
    }
    forget_next(block);
    if Recurrence::of_fields(&block.fields).is_none() {
        block.fields.remove(RECURRENCE_FIELD);
        return false;
    }
    true
}

/// Settles the members of the recurrence of a card that is changed from `existing`
/// before it is stored, and handles completion of a repeating card: either mutating
/// `block` in place (`advance_due`) or planning the next card (`spawn_next`).
///
/// # Errors
///
/// As [`settle_new`].
pub(crate) async fn settle_change(
    scope: &mut Scope<'_>,
    existing: &Block,
    block: &mut Block,
    telling: Telling,
    user_id: &str,
) -> Result<Option<NextCard>, StoreError> {
    if block.block_type != BlockType::Card {
        return Ok(None);
    }
    for field in [RECURRED_TO_FIELD, RECURRED_TO_NUMBER_FIELD] {
        match existing.fields.get(field) {
            Some(next) => block.fields.insert(field.to_owned(), next.clone()),
            None => block.fields.remove(field),
        };
    }
    let Some(recurrence) = Recurrence::of_fields(&block.fields) else {
        block.fields.remove(RECURRENCE_FIELD);
        return Ok(None);
    };
    let board = containers::get_container(scope, &block.container_id).await?;
    let had = Recurrence::of_fields(&existing.fields);
    if had.as_ref().is_none_or(|had| !had.same_rule(&recurrence)) {
        if !repeats_on(&board) {
            refuse_or_drop(block, telling)?;
            return Ok(None);
        }
        // Set again, it repeats anew: whatever card it made before is another's.
        forget_next(block);
    }
    let due_prop = board.effective_due_date_property_id();
    let recurrence = if moves_off_chain(scope, existing, block, due_prop, user_id).await? {
        recurrence.anew()
    } else {
        chained(had.as_ref(), recurrence)
    };
    block
        .fields
        .insert(RECURRENCE_FIELD.to_owned(), recurrence.to_value());
    if block.is_template() || !repeats_on(&board) {
        return Ok(None);
    }
    let done = |card: &Block| {
        is_card_done(
            &values_of(card),
            &board.card_properties,
            board.done_when.as_ref(),
        )
    };
    if done(existing) || !done(block) {
        return Ok(None);
    }
    complete_repeating_card(scope, existing, block, recurrence, board, user_id).await
}

/// Whether a write by `user_id` that leaves `existing` as `block` moves its due date
/// (`due_prop`) off the chain `existing` repeats on, which starts the chain anew: a new
/// due date does, unless it is a date of that chain (the undo of a completion that
/// advanced the card gives its due date before back).
///
/// # Errors
///
/// Returns the store's error.
pub(crate) async fn moves_off_chain(
    scope: &mut Scope<'_>,
    existing: &Block,
    block: &Block,
    due_prop: Option<&str>,
    user_id: &str,
) -> Result<bool, StoreError> {
    let due_changed =
        due_prop.is_some_and(|due| values_of(existing).get(due) != values_of(block).get(due));
    if !due_changed {
        return Ok(false);
    }
    let had = Recurrence::of_fields(&existing.fields);
    Ok(!stays_on_chain(scope, had.as_ref(), block, due_prop, user_id).await?)
}

/// Whether `block`, whose due date (`due_prop`) a write changed, is now due on a date of
/// the chain it had (`had`): its first date or a step of it, in the days of `user_id`'s
/// time zone for a due time.
async fn stays_on_chain(
    scope: &mut Scope<'_>,
    had: Option<&Recurrence>,
    block: &Block,
    due_prop: Option<&str>,
    user_id: &str,
) -> Result<bool, StoreError> {
    let Some(had) = had.filter(|had| had.from.is_some()) else {
        return Ok(false);
    };
    let values = values_of(block);
    let due = due_prop.and_then(|due| values.get(due));
    let time_zone = time_zone_of(scope, user_id).await?;
    Ok(had.is_on_chain(due, &time_zone))
}

/// Applies completion to a repeating card: stops the series if `until` (or year 9999) is
/// exceeded, advances the card in place for `advance_due`, or plans the next card for
/// `spawn_next`.
async fn complete_repeating_card(
    scope: &mut Scope<'_>,
    existing: &Block,
    block: &mut Block,
    recurrence: Recurrence,
    board: Container,
    user_id: &str,
) -> Result<Option<NextCard>, StoreError> {
    let time_zone = time_zone_of(scope, user_id).await?;
    let mut values = values_of(block);
    let due_prop = board.effective_due_date_property_id();
    let current_due = due_prop.and_then(|due| values.get(due));
    let Some(next_due) = recurrence.next_due(current_due, scope.now_millis(), &time_zone) else {
        // Past `until` or calendar limit: finish the series cleanly without spawning.
        block.fields.remove(RECURRENCE_FIELD);
        return Ok(None);
    };
    let handed = recurrence.handed_on(current_due, &time_zone);
    match recurrence.mode {
        RecurrenceMode::AdvanceDue => {
            reset_done_property(&board, &mut values, None);
            if let Some(due) = due_prop {
                values.insert(due.to_owned(), next_due);
            }
            block
                .fields
                .insert(CARD_VALUES_FIELD.to_owned(), Value::Object(values));
            block.body = block.body.as_ref().map(with_tasks_unchecked);
            block
                .fields
                .insert(RECURRENCE_FIELD.to_owned(), handed.to_value());
            forget_next(block);
            Ok(None)
        }
        RecurrenceMode::SpawnNext => {
            let before = board
                .done_when
                .as_ref()
                .and_then(|rule| values_of(existing).get(&rule.property_id).cloned());
            let id = new_id();
            block.fields.remove(RECURRENCE_FIELD);
            block.fields.remove(RECURRED_TO_NUMBER_FIELD);
            block
                .fields
                .insert(RECURRED_TO_FIELD.to_owned(), Value::from(id.as_str()));
            Ok(Some(NextCard {
                id,
                handed,
                next_due: Some(next_due),
                before,
                board,
            }))
        }
    }
}

/// Resets the board's `done_when` property on `values` to an open state.
fn reset_done_property(board: &Container, values: &mut JsonMap, before: Option<&Value>) {
    if let Some(rule) = &board.done_when
        && let Some(definition) = board
            .card_properties
            .iter()
            .find(|definition| definition.id == rule.property_id)
    {
        let current = values.get(&rule.property_id);
        match not_done_value(definition, rule, current, before) {
            Some(value) => values.insert(rule.property_id.clone(), value),
            None => values.remove(&rule.property_id),
        };
    }
}

/// Takes away the next card a card names: its identifier and its number.
pub(crate) fn forget_next(block: &mut Block) {
    block.fields.remove(RECURRED_TO_FIELD);
    block.fields.remove(RECURRED_TO_NUMBER_FIELD);
}

/// How a card whose due date stays repeats (`sent`), as for the first date of its
/// chain: the one it had while its calendar rhythm stays (`had`, provided it does not
/// exceed a new `until`), the one a write gives back to a card that did not repeat (an
/// undone completion), and none once its rhythm is changed.
fn chained(had: Option<&Recurrence>, sent: Recurrence) -> Recurrence {
    match had {
        Some(had) if had.same_rhythm(&sent) => {
            let from = had
                .from
                .filter(|from| sent.until.is_none_or(|until| *from <= until));
            Recurrence { from, ..sent }
        }
        Some(_) => sent.anew(),
        None => sent,
    }
}

/// Makes the card that follows `completed`, as [`settle_change`] planned it, by
/// `user_id`, once `completed` is stored, and stores the number the next card got on
/// `completed` (`recurredToNumber`), in the row and in `completed`.
///
/// # Errors
///
/// Returns the store's error; the write of the completed card fails with it, as it does
/// where the board has no room for the next card.
pub(crate) async fn make_next(
    scope: &mut Scope<'_>,
    completed: &mut Block,
    next: NextCard,
    user_id: &str,
) -> Result<(), StoreError> {
    let NextCard {
        id,
        handed,
        next_due,
        before,
        board,
    } = next;
    let mut values = values_of(completed);
    reset_done_property(&board, &mut values, before.as_ref());
    if let Some(due) = board.effective_due_date_property_id() {
        match next_due {
            Some(value) => values.insert(due.to_owned(), value),
            None => values.remove(due),
        };
    }
    let mut fields = JsonMap::new();
    if let Some(icon) = completed.fields.get(CARD_ICON_FIELD) {
        fields.insert(CARD_ICON_FIELD.to_owned(), icon.clone());
    }
    fields.insert(CARD_VALUES_FIELD.to_owned(), Value::Object(values));
    fields.insert(RECURRENCE_FIELD.to_owned(), handed.to_value());
    let mut cards = [Block {
        id,
        container_id: completed.container_id.clone(),
        parent_id: completed.parent_id.clone(),
        block_type: BlockType::Card,
        title: completed.title.clone(),
        fields,
        body: completed.body.as_ref().map(with_tasks_unchecked),
        ..Block::default()
    }];
    card_values::clear_copied_values(&mut cards, &board.card_properties);
    card_values::keep_cards_of_board(scope, &mut cards, &board.id, &board.card_properties).await?;
    let [mut card] = cards;
    // The files of its body are the completed card's, of the same board.
    let how = Written {
        new_files: NewBodyFiles::Unchecked,
        body_write: BodyWrite::Whole,
        telling: Telling::Nobody,
    };
    blocks::insert_block_at(scope, &mut card, user_id, None, how).await?;
    // Going last, the next card may have numbered the board anew, `completed` with it:
    // its fields are written below as they are stored now.
    card_room::refresh_renumbered(scope, std::slice::from_mut(completed)).await?;
    if let Some(number) = card.number {
        completed
            .fields
            .insert(RECURRED_TO_NUMBER_FIELD.to_owned(), Value::from(number));
        // The row was written by this write: its time stays what the change, or the
        // board numbered anew, made it.
        let mut sql = scope.sql("UPDATE blocks SET fields = ");
        sql.bind(Param::jsonb(&completed.fields)?)
            .push_bind(" WHERE id = ", Id(&completed.id))
            .push_bind(" AND container_id = ", Id(&completed.container_id));
        scope.execute(sql).await?;
    }
    Ok(())
}

/// The time zone of `user_id`'s settings; the device's (UTC to the server) for nobody
/// and for an account without settings.
async fn time_zone_of(scope: &mut Scope<'_>, user_id: &str) -> Result<TimeZone, StoreError> {
    if user_id.is_empty() {
        return Ok(TimeZone::default());
    }
    let mut sql = scope.sql("SELECT time_zone FROM user_settings WHERE user_id = ");
    sql.bind(Id(user_id));
    let name: Option<String> = scope.first(sql).await?;
    Ok(name.and_then(|name| name.parse().ok()).unwrap_or_default())
}

impl Store {
    /// Gives the card `card_id` of the board `board_id` back the body it had before a
    /// completion that advanced it in place unchecked its task items, written by
    /// `user_id` as a version restored: the body of the version before the newest,
    /// where the newest is the body the card holds and is that one with its task items
    /// unchecked, as the completion's own write kept the two. Whether it was given back:
    /// not for a body written since (typed, written whole, restored), whose newest
    /// version is another or which is no version yet, nor where the version before is
    /// gone. Read and written with the board held, as every write of the card is.
    ///
    /// # Errors
    ///
    /// Returns the store's error.
    pub async fn restore_tasks_before_completion(
        &self,
        board_id: &str,
        card_id: &str,
        user_id: &str,
    ) -> Result<bool, StoreError> {
        self.transaction(async |scope| {
            let Some(card) = held_card(scope, card_id)
                .await?
                .filter(|card| card.container_id == board_id && card.block_type == BlockType::Card)
            else {
                return Ok(false);
            };
            let Some(before) = body_before_completion(scope, &card).await? else {
                return Ok(false);
            };
            let Ok(body) = BodyChange::parse(before.document().clone()) else {
                return Ok(false);
            };
            let patch = BlockPatch {
                body,
                ..BlockPatch::default()
            };
            let how = BodyWrite::Restored;
            blocks::patch_block(scope, card_id, &patch, user_id, how, Telling::Nobody).await?;
            Ok(true)
        })
        .await
    }
}

/// The body of the version before `card`'s newest, where the newest is the body `card`
/// holds and is that body with its task items unchecked: what a completion that
/// advanced the card in place wrote over.
async fn body_before_completion(
    scope: &mut Scope<'_>,
    card: &Block,
) -> Result<Option<Body>, StoreError> {
    let held = body_digest(card.body.as_ref());
    let mut sql = scope.sql("SELECT version, body_digest FROM body_versions WHERE block_id = ");
    sql.bind(Id(&card.id))
        .push(" ORDER BY version DESC LIMIT 2");
    let rows = scope.fetch_all(sql).await?;
    let [newest, before] = rows.as_slice() else {
        return Ok(None);
    };
    if newest.bytes(1)? != held || before.bytes(1)? == held {
        return Ok(None);
    }
    let mut sql = scope.sql("SELECT body FROM body_versions WHERE block_id = ");
    sql.bind(Id(&card.id))
        .push_bind(" AND version = ", before.int(0)?);
    let Some(row) = scope.fetch_optional(sql).await? else {
        return Ok(None);
    };
    let body = match row.json(0, "body")? {
        Value::Null => return Ok(None),
        document => Body::from_stored(document),
    };
    let unchecked = with_tasks_unchecked(&body);
    Ok((body_digest(Some(&unchecked)) == held).then_some(body))
}
