//! Moving blocks into the trash, as one deletion with the subscriptions and the
//! reactions they keep there, and taking a deletion out of it again.

use fvoci_model::{Block, new_id};

use super::reactions::{self, KeptReactions};
use super::stored::KnownUsers;
use super::{block_and_kept_from_json, holds, watchers};
use crate::block_derived;
use crate::blocks::{self, parents_first};
use crate::containers;
use crate::db::{Id, OptId, Param, Scope, Time};
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;

/// Starts a statement over a block and everything below it: a `WITH` clause that
/// defines `tree`, the identifiers of those blocks.
///
/// `UNION` and not `UNION ALL`: it also ends the recursion if parents ever form a cycle.
pub(crate) fn with_tree_of(scope: &Scope<'_>, block_id: &str) -> crate::db::Sql {
    let mut sql = scope.sql("WITH RECURSIVE tree(id) AS (SELECT id FROM blocks WHERE id = ");
    sql.bind(Id(block_id))
        .push(" UNION SELECT b.id FROM blocks AS b JOIN tree ON b.parent_id = tree.id) ");
    sql
}

pub(crate) async fn delete_block(
    scope: &mut Scope<'_>,
    block_id: &str,
    user_id: &str,
) -> Result<Vec<Block>, StoreError> {
    // The block says which board it is on, and the board is then held: what is below
    // the block is read, written to the trash and deleted without anything being added
    // or taken away in between. Read again under the lock, the block may be gone.
    let Some(container_id) = blocks::find_container_id(scope, block_id).await? else {
        tracing::debug!(block_id, "delete_block: block not found");
        return Ok(Vec::new());
    };
    containers::lock_container(scope, &container_id).await?;
    let mut sql = with_tree_of(scope, block_id);
    sql.push([
        "SELECT ",
        blocks::BLOCK_COLUMNS,
        ", ",
        crate::comment_versions::EDITED_AT_COLUMN,
        " FROM blocks WHERE id IN (SELECT id FROM tree)",
    ]);
    let doomed = blocks::fetch_blocks(scope, sql).await?;
    if doomed.is_empty() {
        tracing::debug!(block_id, "delete_block: block deleted meanwhile");
        return Ok(Vec::new());
    }

    let now = scope.now_millis();
    put_blocks_in_trash(scope, &doomed, &new_id(), now, user_id).await?;
    block_derived::trashed(scope, &doomed).await?;

    // One statement for parents and children: the reference from a block to its parent
    // is checked when the statement is done.
    let mut sql = with_tree_of(scope, block_id);
    sql.push("DELETE FROM blocks WHERE id IN (SELECT id FROM tree)");
    scope.execute(sql).await?;
    Ok(doomed)
}

/// Writes the blocks into the trash as one deletion, batching multi-row inserts so
/// deleting a container or large card tree avoids per-block statement roundtrips.
pub(super) async fn put_blocks_in_trash(
    scope: &mut Scope<'_>,
    blocks: &[Block],
    deletion_id: &str,
    deleted_at: i64,
    deleted_by: &str,
) -> Result<(), StoreError> {
    const TRASH_INSERT_BATCH: usize = 100;
    if blocks.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = blocks.iter().map(|block| block.id.as_str()).collect();
    holds::hold_blocks(scope, &ids).await?;
    let mut watchers = watchers::watchers_of(scope, &ids).await?;
    let mut reactions = reactions::reactions_of(scope, &ids).await?;
    for chunk in blocks.chunks(TRASH_INSERT_BATCH) {
        let mut sql = scope.sql(
            "INSERT INTO deleted_blocks \
             (id, container_id, parent_id, block_type, deleted_at, deleted_by, deletion_id, block) \
             VALUES ",
        );
        for (index, block) in chunk.iter().enumerate() {
            let in_trash = Block {
                deleted_at: Some(deleted_at),
                ..block.clone()
            };
            let mut stored = watchers::with_watchers(&in_trash, watchers.remove(&block.id))?;
            reactions::keep(&mut stored, reactions.remove(&block.id))?;
            sql.push(if index == 0 { "(" } else { ", (" })
                .bind(Id(&block.id))
                .push_bind(", ", Id(&block.container_id))
                .push_bind(", ", OptId(&block.parent_id))
                .push_bind(", ", block.block_type.as_str())
                .push_bind(", ", Time(deleted_at))
                .push_bind(", ", OptId(deleted_by))
                .push_bind(", ", Id(deletion_id))
                .push_bind(", ", Param::jsonb(&stored)?)
                .push(")");
        }
        scope.execute(sql).await?;
    }
    Ok(())
}

/// Takes the blocks of one deletion out of the trash and puts them back among the
/// blocks, marked as modified by `user_id` at `now`, each as `adjust` leaves it, with
/// the subscriptions and the reactions they kept. Returns them.
///
/// The reactions are made again last ([`KeptReactions::make_again`]): the transaction
/// is to take no lock after it but of accounts further on.
pub(crate) async fn take_blocks_out_of_trash(
    scope: &mut Scope<'_>,
    deletion_id: &str,
    user_id: &str,
    now: i64,
    adjust: impl FnMut(&mut Block),
) -> Result<Vec<Block>, StoreError> {
    let mut reactions = KeptReactions::default();
    let restored =
        take_out_keeping_reactions(scope, deletion_id, user_id, now, adjust, &mut reactions)
            .await?;
    reactions.make_again(scope).await?;
    Ok(restored)
}

/// Takes the blocks of one deletion out of the trash as [`take_blocks_out_of_trash`]
/// does, but for the reactions they kept, which go to `reactions`: for a transaction
/// that takes several deletions out, and makes the reactions of all again at its end.
pub(crate) async fn take_out_keeping_reactions(
    scope: &mut Scope<'_>,
    deletion_id: &str,
    user_id: &str,
    now: i64,
    mut adjust: impl FnMut(&mut Block),
    reactions: &mut KeptReactions,
) -> Result<Vec<Block>, StoreError> {
    let mut sql = scope.sql("SELECT block FROM deleted_blocks WHERE deletion_id = ");
    sql.bind(Id(deletion_id));
    let rows = scope.fetch_all(sql).await?;
    let mut restored: Vec<Block> = Vec::with_capacity(rows.len());
    let mut kept = Vec::with_capacity(rows.len());
    for row in &rows {
        let (block, kept_with) = block_and_kept_from_json(row, 0)?;
        kept.push((block.id.clone(), kept_with));
        restored.push(block);
    }
    let mut known_users = KnownUsers::default();
    for block in &mut restored {
        adjust(block);
        block.deleted_at = None;
        block.updated_at = now;
        user_id.clone_into(&mut block.modified_by);
        known_users
            .forget_if_gone(scope, &mut block.created_by)
            .await?;
    }
    crate::card_numbers::number_restored(scope, &mut restored).await?;
    // A statement per block: each is checked on its own, so a parent goes first. What
    // they show, the trash kept for them.
    for index in parents_first(&restored) {
        blocks::insert_block_row(scope, &restored[index], NewBodyFiles::Unchecked).await?;
    }
    for (block_id, kept_with) in kept {
        watchers::watch_again(scope, &block_id, &kept_with.watchers).await?;
        reactions.keep(block_id, kept_with.reactions);
    }
    let mut sql = scope.sql("DELETE FROM deleted_blocks WHERE deletion_id = ");
    sql.bind(Id(deletion_id));
    scope.execute(sql).await?;
    Ok(restored)
}
