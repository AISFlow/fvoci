//! What is kept beside a block and follows from it: the files it shows, the blocks its
//! body names, the day of a diary it is the entry of, and that the search server is to
//! be told of it. Every write of a block,
//! and every way a block or a board goes and comes back, passes through here in its own
//! transaction, so that nothing that follows from a block is left as it was when the
//! block changes.

use fvoci_model::BlockFields;
use fvoci_model::{
    Block, BlockType, Container, ContainerKind, JsonMap, SearchKind, assigned_users,
    extract_card_due_point, is_card_done, is_id,
};
use serde_json::Value;

use crate::db::{Id, OptTime, Param, Scope};
use crate::error::StoreError;
use crate::file_refs::{self, NewBodyFiles};
use crate::search_outbox;
use crate::{
    body_docs, body_links, body_versions, comment_versions, containers, diaries, unit_progress,
    unit_reviews,
};

/// Whether the search server holds a document of the block: of a card or a page, but
/// not of one whose `isTemplate` is `true` ([`Block::is_template`]: for a card, a
/// template of its board's cards), as `search_docs` reads them. A card that becomes a
/// template, or stops being one, is so told.
fn is_searched(block: &Block) -> bool {
    SearchKind::of_block(&block.block_type).is_some() && !block.is_template()
}

/// What only this module makes: what [`file_refs::refresh`] and [`body_links::refresh`]
/// take, so that no other way of writing a block can put down one of the things that
/// follow from it and leave the others as they were. Its field is this module's alone.
#[derive(Debug)]
pub(crate) struct Refreshing(());

/// What is known of a block as it was stored before a write of it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Before<'a> {
    /// It was not among the blocks: a new block, or one that comes back from the trash.
    Absent,
    /// It was stored so.
    Stored(&'a Block),
    /// It was stored, and what it was is not known here: its body was written past it.
    Unknown,
    /// It is as it was stored: nothing of it that a search reads changed.
    Unchanged,
}

/// Brings what follows from `block` up to it, as it was just written: the files it
/// shows ([`file_refs::refresh`], which asks about the files of its body as
/// `new_files` says), the blocks its body names ([`body_links::refresh`]), the day an
/// entry is of ([`diaries::refresh`], which refuses a second entry of a day), and the
/// search server's document of it.
///
/// The search server is told of a block that is searched now if what it holds of it
/// may have changed (its title, its body, its kind, or that it is searched at all),
/// and of one that was searched and is no more.
pub(crate) async fn refresh(
    scope: &mut Scope<'_>,
    block: &Block,
    before: Before<'_>,
    new_files: NewBodyFiles,
) -> Result<(), StoreError> {
    diaries::refresh(scope, block, Refreshing(())).await?;
    file_refs::refresh(scope, block, new_files, Refreshing(())).await?;
    body_links::refresh(scope, block, Refreshing(())).await?;
    refresh_card_derived(scope, block).await?;
    let told = match before {
        Before::Absent | Before::Unknown => is_searched(block),
        Before::Unchanged => false,
        Before::Stored(before) => match (is_searched(before), is_searched(block)) {
            (true, true) => {
                before.block_type != block.block_type
                    || before.title != block.title
                    || before.body != block.body
                    || before.number != block.number
            }
            (false, false) => false,
            (true, false) | (false, true) => true,
        },
    };
    let mut to_note: Vec<&str> = Vec::new();
    if told {
        to_note.push(&block.id);
    }
    if block.block_type == BlockType::Attachment {
        match before {
            Before::Absent | Before::Unknown => {
                if is_id(&block.parent_id) {
                    to_note.push(&block.parent_id);
                }
            }
            Before::Unchanged => {}
            Before::Stored(prev) => {
                if prev.parent_id != block.parent_id
                    || prev.fields != block.fields
                    || prev.body != block.body
                {
                    if is_id(&block.parent_id) {
                        to_note.push(&block.parent_id);
                    }
                    if is_id(&prev.parent_id) && prev.parent_id != block.parent_id {
                        to_note.push(&prev.parent_id);
                    }
                }
            }
        }
    }
    if !to_note.is_empty() {
        // Boxed: every write of a block carries this future, and most never run it.
        Box::pin(search_outbox::note_blocks(scope, &to_note)).await?;
    }
    Ok(())
}

/// Notes what follows from `blocks` going to the trash, before their rows go: the
/// search server is to hold no document of them, and parents of trashed attachments are
/// reindexed without them. The files they show, the trash keeps for them.
pub(crate) async fn trashed(scope: &mut Scope<'_>, blocks: &[Block]) -> Result<(), StoreError> {
    let mut searched: Vec<&str> = Vec::new();
    for block in blocks {
        if is_searched(block) {
            searched.push(&block.id);
        } else if block.block_type == BlockType::Attachment && is_id(&block.parent_id) {
            searched.push(&block.parent_id);
        }
    }
    if searched.is_empty() {
        return Ok(());
    }
    searched.sort_unstable();
    searched.dedup();
    search_outbox::note_blocks(scope, &searched).await
}

/// Notes what follows from a board going to the trash with everything on it, while
/// its row is among the boards: the search server is to hold nothing of it. A board
/// that comes back needs no note of its own: each of its blocks comes back through
/// [`refresh`].
pub(crate) async fn container_trashed(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<(), StoreError> {
    search_outbox::note_container(scope, container_id).await
}

/// Forgets what a single block `block_id` on `container_id` that was removed for good
/// (without entering the trash) leaves behind, using direct indexed deletes instead of
/// scanning every derived table across the organization.
pub(crate) async fn forget_block(
    scope: &mut Scope<'_>,
    block_id: &str,
    container_id: &str,
) -> Result<(), StoreError> {
    for prefix in [
        "DELETE FROM comment_versions WHERE block_id = ",
        "DELETE FROM body_updates WHERE block_id = ",
        "DELETE FROM body_docs WHERE block_id = ",
        "DELETE FROM body_versions WHERE block_id = ",
        "DELETE FROM body_version_editors WHERE block_id = ",
    ] {
        let mut sql = scope.sql(prefix);
        sql.bind(Id(block_id));
        scope.execute(sql).await?;
    }

    let mut links = scope.sql("DELETE FROM body_links WHERE source_id = ");
    links
        .bind(Id(block_id))
        .push_bind(" OR target_id = ", Id(block_id));
    scope.execute(links).await?;

    let org = scope.has_org().then(|| scope.org()).transpose()?;
    for prefix in [
        "DELETE FROM unit_progress WHERE unit_id = ",
        "DELETE FROM unit_reviews WHERE unit_id = ",
        "DELETE FROM unit_notes WHERE unit_id = ",
    ] {
        let mut sql = scope.sql(prefix);
        sql.changing_no_access().bind(Id(block_id));
        if let Some(org) = org.clone() {
            sql.push_bind(" AND org_id = ", org);
        }
        scope.execute(sql).await?;
    }
    for prefix in [
        "DELETE FROM card_assignees WHERE card_id = ",
        "DELETE FROM due_reminder_sent WHERE block_id = ",
    ] {
        let mut sql = scope.sql(prefix);
        sql.changing_no_access().bind(Id(block_id));
        if let Some(org) = org.clone() {
            sql.push_bind(" AND org_id = ", org);
        }
        scope.execute(sql).await?;
    }
    let mut events = scope.sql("DELETE FROM card_events WHERE card_id = ");
    events.changing_no_access().bind(Id(block_id));
    if let Some(org) = org {
        events.push_bind(" AND org_id = ", org);
    }
    scope.execute(events).await?;

    let mut refs = scope.sql("DELETE FROM file_refs WHERE block_id = ");
    refs.bind(Id(block_id)).push(" RETURNING name");
    let mut names: Vec<String> = scope.all(refs).await?;
    if !names.is_empty() {
        names.sort_unstable();
        names.dedup();
        file_refs::mark(scope, Some((container_id, &names))).await?;
    }
    Ok(())
}

/// Forgets what blocks that are gone for good, neither on a board nor in the trash,
/// leave behind: what they showed is shown no more (a file no block shows is marked, to
/// be collected after the grace period), their bodies, versions and links go, the
/// texts of the comments among them, and what the cards among them were sent agreeing
/// to.
pub(crate) async fn forget_gone_blocks(scope: &mut Scope<'_>) -> Result<(), StoreError> {
    comment_versions::forget_gone_comments(scope).await?;
    body_docs::forget_gone_blocks(scope).await?;
    body_versions::forget_gone_blocks(scope).await?;
    body_links::forget_gone_blocks(scope).await?;
    unit_progress::forget_gone_blocks(scope).await?;
    unit_reviews::forget_gone_blocks(scope).await?;
    crate::favorites::forget_gone_targets(scope).await?;
    crate::card_events::forget_gone_cards(scope).await?;
    crate::board_forms::forget_consents_of_gone_cards(scope).await?;
    file_refs::forget_gone_blocks(scope).await?;
    file_refs::mark(scope, None).await
}

/// Brings what follows from `cards` up to them, as [`refresh`] does for each new block,
/// for new ordinary cards at the top of `board`, which is held, just stored with what
/// their rows hold of their values ([`card_derived`]): what their bodies name, a few
/// statements for them all, and the search server's documents of them. A card whose
/// body shows files, or whose values give it to somebody, is brought up alone, as
/// [`refresh`] does.
pub(crate) async fn refresh_new_cards(
    scope: &mut Scope<'_>,
    board: &Container,
    cards: &[Block],
    new_files: NewBodyFiles,
) -> Result<(), StoreError> {
    body_links::put_down_new(scope, cards, Refreshing(())).await?;
    let mut org_id = None;
    for card in cards {
        if !card.shown_files().is_empty() {
            file_refs::refresh(scope, card, new_files, Refreshing(())).await?;
        }
        if !card_derived(board, &card.fields).assigned.is_empty() {
            let org = match &org_id {
                Some(org) => org,
                None => org_id.insert(resolve_container_org_id(scope, &board.id).await?),
            };
            sync_one_card_derived(scope, board, org, &card.id, &card.fields).await?;
        }
    }
    let searched: Vec<&str> = cards
        .iter()
        .filter(|card| is_searched(card))
        .map(|card| card.id.as_str())
        .collect();
    search_outbox::note_blocks(scope, &searched).await
}

async fn refresh_card_derived(scope: &mut Scope<'_>, block: &Block) -> Result<(), StoreError> {
    if block.block_type != BlockType::Card {
        return Ok(());
    }
    let Some(board) = containers::find_container(scope, &block.container_id).await? else {
        return Ok(());
    };
    if board.kind != ContainerKind::Board {
        return Ok(());
    }
    let org_id = resolve_container_org_id(scope, &board.id).await?;
    sync_one_card_derived(scope, &board, &org_id, &block.id, &block.fields).await
}

pub(crate) async fn refresh_board_cards(
    scope: &mut Scope<'_>,
    board: &Container,
) -> Result<(), StoreError> {
    if board.kind != ContainerKind::Board {
        return Ok(());
    }
    let org_id = resolve_container_org_id(scope, &board.id).await?;
    let mut sql = scope.sql("SELECT id, fields FROM blocks WHERE container_id = ");
    sql.bind(Id(&board.id))
        .push_bind(" AND type = ", BlockType::Card.as_str())
        .push(" ORDER BY id");
    let rows = scope.fetch_all(sql).await?;
    for row in &rows {
        let card_id = row.id(0)?;
        let fields = row.json_map(1, "fields")?;
        sync_one_card_derived(scope, board, &org_id, &card_id, &fields).await?;
    }
    Ok(())
}

async fn resolve_container_org_id(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<String, StoreError> {
    if let Some(org_id) = scope.org_id() {
        return Ok(org_id);
    }
    let mut sql = scope.sql(
        "SELECT w.org_id FROM containers AS c JOIN workspaces AS w ON w.id = c.workspace_id \
         WHERE c.id = ",
    );
    sql.bind(Id(container_id));
    Ok(scope.first(sql).await?.unwrap_or_default())
}

/// What a card's row holds of its values for the lists of what is due and done, and
/// whom it is given to, by the card's fields on `board`: none of it for a template or a
/// card of one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CardDerived<'a> {
    /// The day it is due (`due_date`).
    pub(crate) due_date: Option<String>,
    /// When it is due, where its due value has a time (`due_at`).
    pub(crate) due_millis: Option<i64>,
    /// Whether it is done by its board's rule (`is_done`).
    pub(crate) is_done: bool,
    /// The users its person values name, which `card_assignees` holds where they are
    /// accounts.
    pub(crate) assigned: Vec<&'a str>,
}

/// What `fields`, a card's, on `board` come to, as [`CardDerived`] says.
pub(crate) fn card_derived<'a>(board: &Container, fields: &'a JsonMap) -> CardDerived<'a> {
    if board.is_template || fields.says_template() {
        return CardDerived::default();
    }
    let values = fields.get("properties").and_then(Value::as_object);
    let empty = JsonMap::new();
    let read = values.unwrap_or(&empty);
    let due = extract_card_due_point(read, board.effective_due_date_property_id());
    CardDerived {
        due_date: due.as_ref().map(|d| d.due_date.clone()),
        due_millis: due.and_then(|d| d.due_millis),
        is_done: is_card_done(read, &board.card_properties, board.done_when.as_ref()),
        assigned: values.map_or_default(|values| {
            assigned_users(values, &board.card_properties)
                .into_iter()
                .filter(|uid| is_id(uid))
                .collect()
        }),
    }
}

async fn sync_one_card_derived(
    scope: &mut Scope<'_>,
    board: &Container,
    org_id: &str,
    card_id: &str,
    fields: &JsonMap,
) -> Result<(), StoreError> {
    let CardDerived {
        due_date,
        due_millis,
        is_done,
        assigned,
    } = card_derived(board, fields);
    let assignees = existing_user_ids(scope, &assigned).await?;

    let mut upd = scope.sql("UPDATE blocks SET due_date = ");
    upd.changing_no_access()
        .bind(Param::OptText(due_date))
        .push_bind(", due_at = ", OptTime(due_millis))
        .push_bind(", is_done = ", is_done)
        .push_bind(" WHERE id = ", Id(card_id));
    scope.execute(upd).await?;

    let mut del = scope.sql("DELETE FROM card_assignees WHERE card_id = ");
    del.changing_no_access().bind(Id(card_id));
    if !org_id.is_empty() {
        del.push_bind(" AND org_id = ", Id(org_id));
    }
    scope.execute(del).await?;

    if !assignees.is_empty() && !org_id.is_empty() {
        let mut ins = scope
            .sql("INSERT INTO card_assignees (org_id, container_id, card_id, user_id) VALUES ");
        ins.changing_no_access();
        for (idx, uid) in assignees.iter().enumerate() {
            if idx > 0 {
                ins.push(", ");
            }
            ins.push("(")
                .bind(Id(org_id))
                .push_bind(", ", Id(&board.id))
                .push_bind(", ", Id(card_id))
                .push_bind(", ", Id(uid))
                .push(")");
        }
        ins.push(" ON CONFLICT DO NOTHING");
        scope.execute(ins).await?;
    }
    Ok(())
}

async fn existing_user_ids(
    scope: &mut Scope<'_>,
    user_ids: &[&str],
) -> Result<Vec<String>, StoreError> {
    if user_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut sql = scope.sql("SELECT id FROM users WHERE id IN (");
    sql.bind_list(user_ids.iter().copied().map(Id))
        .push(") ORDER BY id");
    scope.all(sql).await
}
