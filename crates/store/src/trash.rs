//! The trash: deleting boards and blocks, and bringing them back.
//!
//! The tables of boards and blocks hold what exists. Deleting moves a row out of them
//! into `deleted_containers` or `deleted_blocks`, whole, as JSON; restoring moves it back.
//! So no query of what exists has to leave out what is deleted, and the foreign keys of
//! what exists hold without exceptions.
//!
//! Blocks that go with one deletion share a `deletion_id` and come back together: a
//! card with what is on it, a board with all its blocks. A block takes the subscriptions
//! to it (`watchers.rs`) and the reactions to it (`reactions.rs`) into the trash and
//! brings them back. A board takes its
//! memberships, its file records and the places users filed it under into the trash and
//! brings them back; its sharing ends with the deletion.
//!
//! What has been in the trash for longer than the retention period is removed for good
//! by [`Store::purge_trash`], and what people were told of it with it (`told.rs`).

mod block_moves;
mod container_moves;
mod holds;
mod memberships;
mod purge;
mod reactions;
mod stored;
mod told;
mod watchers;

pub(crate) use block_moves::{
    delete_block, take_blocks_out_of_trash, take_out_keeping_reactions, with_tree_of,
};
pub(crate) use container_moves::{delete_container, undelete_container};
pub(crate) use holds::{hold_blocks_of_containers, hold_trees_of};
pub(crate) use memberships::{
    TrashedRoles, change_member_of_deleted_containers, hold_deleted_containers,
};
pub use purge::Purged;
use purge::remove_blocks;
pub(crate) use purge::{Trashed, remove_containers, remove_what_they_left};
pub(crate) use reactions::{KeptReactions, forget_reactions_of_organization};
pub(crate) use watchers::{
    forget_watcher_of_container, forget_watcher_of_organization, forget_watcher_of_workspace,
};

use fvoci_model::{Block, Body, Container, ContainerKinds, ContainerMember};
use serde::de::DeserializeOwned;
pub(crate) use stored::undelete_block;

use crate::Store;
use crate::blocks::{self, Paging, parents_first};
use crate::card_hierarchy;
use crate::containers;
use crate::db::{Id, Row, Scope, SqlFragment, Time};
use crate::error::StoreError;
use crate::org_admin;

/// A block in the trash.
#[derive(Debug, Clone, PartialEq)]
pub struct DeletedBlock {
    /// The block as it was when it was deleted.
    pub block: Block,
    /// When it was deleted, in milliseconds since the Unix epoch.
    pub deleted_at: i64,
    /// The identifier of the user who deleted it; empty if nobody did.
    pub deleted_by: String,
}

/// A board in the trash.
#[derive(Debug, Clone, PartialEq)]
pub struct DeletedContainer {
    /// The board as it was when it was deleted.
    pub container: Container,
    /// The memberships the board had.
    pub members: Vec<ContainerMember>,
    /// When it was deleted, in milliseconds since the Unix epoch.
    pub deleted_at: i64,
    /// The identifier of the user who deleted it; empty if nobody did.
    pub deleted_by: String,
}

impl Store {
    /// Deletes a block and everything below it: moves them to the trash, as one
    /// deletion, with the subscriptions to them. Deleting a block that does not exist
    /// succeeds.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is deleted then.
    pub async fn delete_block(&self, block_id: &str, user_id: &str) -> Result<(), StoreError> {
        self.delete_block_family(block_id, user_id)
            .await
            .map(|_| ())
    }

    /// Deletes a block and everything below it as [`Store::delete_block`] does, returning
    /// every block that moved to the trash (empty if the block did not exist).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is deleted then.
    pub async fn delete_block_family(
        &self,
        block_id: &str,
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        self.transaction(async |scope| delete_block(scope, block_id, user_id).await)
            .await
    }

    /// Returns a block that is in the trash.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if no block of that identifier is in the trash.
    pub async fn get_deleted_block(&self, block_id: &str) -> Result<DeletedBlock, StoreError> {
        self.with_conn(async |scope| {
            let mut sql =
                scope.sql("SELECT block, deleted_by, deleted_at FROM deleted_blocks WHERE id = ");
            sql.bind(Id(block_id));
            let row = scope
                .fetch_optional(sql)
                .await?
                .ok_or_else(block_not_in_trash)?;
            Ok(DeletedBlock {
                block: block_from_json(&row, 0)?,
                deleted_by: row.id(1)?,
                deleted_at: row.time(2)?,
            })
        })
        .await
    }

    /// Returns the blocks of the deletion that a block of the trash went with: the one
    /// that was deleted, and took the others along, first, then the others by
    /// identifier. Restoring any of them restores them all ([`Store::undelete_block`]).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if no block of that identifier is in the trash.
    pub async fn get_deletion(&self, block_id: &str) -> Result<Vec<Block>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT went.block FROM deleted_blocks named \
                 JOIN deleted_blocks went ON went.deletion_id = named.deletion_id \
                 WHERE named.id = ",
            );
            sql.bind(Id(block_id)).push(
                " ORDER BY CASE WHEN EXISTS (SELECT 1 FROM deleted_blocks above \
                 WHERE above.deletion_id = went.deletion_id AND above.id = went.parent_id) \
                 THEN 1 ELSE 0 END, went.id",
            );
            let rows = scope.fetch_all(sql).await?;
            if rows.is_empty() {
                return Err(block_not_in_trash());
            }
            rows.iter().map(|row| block_from_json(row, 0)).collect()
        })
        .await
    }

    /// Returns the blocks below a block, at any depth, by identifier: what deleting it
    /// takes along ([`Store::delete_block`]). Empty for a block that has nothing below it
    /// or does not exist.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn get_blocks_below(&self, block_id: &str) -> Result<Vec<Block>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = with_tree_of(scope, block_id);
            sql.push([
                "SELECT ",
                blocks::BLOCK_COLUMNS,
                ", ",
                crate::comment_versions::EDITED_AT_COLUMN,
                " FROM blocks WHERE id IN (SELECT id FROM tree) AND id <> ",
            ]);
            sql.bind(Id(block_id)).push(" ORDER BY id");
            blocks::fetch_blocks(scope, sql).await
        })
        .await
    }

    /// Returns the cards of a board that are in the trash at the top of what was deleted
    /// with them, the last deleted first and then by identifier: the page `paging` names,
    /// or every one without it. A card that went with the block it was on (a card, a
    /// view) comes back with that block and is not listed.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn get_deleted_cards(
        &self,
        container_id: &str,
        paging: Option<Paging>,
    ) -> Result<Vec<DeletedBlock>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT block, deleted_by, deleted_at FROM deleted_blocks WHERE container_id = ",
            );
            sql.bind(Id(container_id)).push(
                " AND block_type = 'card' AND NOT EXISTS (SELECT 1 FROM deleted_blocks below \
                 WHERE below.deletion_id = deleted_blocks.deletion_id \
                 AND below.id = deleted_blocks.parent_id) ORDER BY deleted_at DESC, id",
            );
            sql.push_page(paging);
            let mut cards = Vec::new();
            for row in &scope.fetch_all(sql).await? {
                let block = match block_from_json(row, 0) {
                    Ok(block) => block,
                    Err(StoreError::Corrupt { column, reason }) => {
                        tracing::error!(
                            container_id,
                            column,
                            %reason,
                            "skipping corrupt deleted card in trash listing"
                        );
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                cards.push(DeletedBlock {
                    block,
                    deleted_by: row.id(1)?,
                    deleted_at: row.time(2)?,
                });
            }
            Ok(cards)
        })
        .await
    }

    /// Restores a block from the trash, with every block that was deleted along with
    /// it and the subscriptions to them, and returns the block. The restored blocks are
    /// marked as modified by `user_id` now. A top-level card in the deletion whose parent
    /// card is no longer live is re-rooted to the top level (`parent_id == ""`).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if no block of that identifier is in the trash,
    /// or there is nothing to restore it to: its board does not exist (any more, or is
    /// in the trash itself), or (for non-card blocks) the block it was on does not.
    /// Returns [`StoreError::NotRestorable`] if a block at the top would come back where
    /// it may not be: a comment off a card, any block below a comment, or a card whose
    /// live parent is on another board, is not a non-template card, or would push the
    /// restored card subtree past [`fvoci_model::MAX_CARD_DEPTH`]; or if what comes back
    /// would close a cycle of an active Gantt dependency relation of the board (a card in
    /// it, or a Gantt view that makes a relation with one active), and then nothing
    /// comes back.
    pub async fn undelete_block(&self, block_id: &str, user_id: &str) -> Result<Block, StoreError> {
        let restored = self.undelete_block_family(block_id, user_id).await?;
        restored
            .into_iter()
            .find(|block| block.id == block_id)
            .ok_or_else(block_not_in_trash)
    }

    /// Restores a block from the trash with every block deleted along with it, returning
    /// all restored blocks in parents-first order.
    ///
    /// # Errors
    ///
    /// As [`Store::undelete_block`].
    pub async fn undelete_block_family(
        &self,
        block_id: &str,
        user_id: &str,
    ) -> Result<Vec<Block>, StoreError> {
        self.transaction(async |scope| {
            let mut reactions = KeptReactions::default();
            let restored = undelete_block(scope, block_id, user_id, &mut reactions).await?;
            crate::card_values::check_restored_dependencies(scope, &restored).await?;
            reactions.make_again(scope).await?;
            Ok(restored)
        })
        .await
    }

    /// Deletes a board with all its blocks: moves them to the trash, together with the
    /// subscriptions to them and the board's memberships, file records and the places
    /// users filed it under. The board's sharing ends.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if there is no such board.
    pub async fn delete_container(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            // Before the board's: with a joining that ends (`joinings::give_back_roles`).
            org_admin::lock_organization(scope).await?;
            delete_container(scope, container_id, user_id).await
        })
        .await
    }

    /// Returns a board that is in the trash, with the memberships it had.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if no board of that identifier is in the trash.
    pub async fn get_deleted_container(
        &self,
        container_id: &str,
    ) -> Result<DeletedContainer, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(
                "SELECT container, members, deleted_by, deleted_at FROM deleted_containers WHERE id = ",
            );
            sql.bind(Id(container_id));
            let row = scope
                .fetch_optional(sql)
                .await?
                .ok_or_else(container_not_in_trash)?;
            Ok(DeletedContainer {
                container: from_json(&row, 0, "container")?,
                members: from_json(&row, 1, "members")?,
                deleted_by: row.id(2)?,
                deleted_at: row.time(3)?,
            })
        })
        .await
    }

    /// Returns the boards of `kinds` of a workspace that are in the trash and, with an
    /// `admin_id`, that the user was an admin of when they were deleted (`role` `admin` of
    /// the membership they had); without one, every such board of the workspace in the
    /// trash. With their memberships, the last deleted first and then by identifier: the
    /// page `paging` names, or every one without it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn get_deleted_containers(
        &self,
        workspace_id: &str,
        admin_id: Option<&str>,
        paging: Option<Paging>,
        kinds: ContainerKinds,
    ) -> Result<Vec<DeletedContainer>, StoreError> {
        self.with_conn(async |scope| {
            let kind = scope.json_text("container", "kind");
            // The memberships are the JSON array of the board's members when it went.
            let mut was_admin = SqlFragment::of(&[" AND EXISTS (SELECT 1 FROM "]);
            was_admin
                .push_fragment(&scope.json_elements("deleted_containers.members", "member"))
                .push(" WHERE ")
                .push_fragment(&scope.json_element_text("member", "role"))
                .push(" = 'admin' AND ")
                .push_fragment(&scope.json_element_text("member", "userId"))
                .push(" = ");
            let mut sql = scope.sql(
                "SELECT container, members, deleted_by, deleted_at FROM deleted_containers WHERE workspace_id = ",
            );
            sql.bind(Id(workspace_id));
            if let Some(admin_id) = admin_id {
                sql.push_bind(&was_admin, admin_id).push(")");
            }
            crate::container_kinds::push_kinds(&mut sql, &kind, kinds);
            sql.push(" ORDER BY deleted_at DESC, id");
            sql.push_page(paging);
            let mut deleted = Vec::new();
            for row in &scope.fetch_all(sql).await? {
                let container = match from_json(row, 0, "container") {
                    Ok(container) => container,
                    Err(StoreError::Corrupt { column, reason }) => {
                        tracing::error!(
                            workspace_id,
                            column,
                            %reason,
                            "skipping corrupt deleted container in trash listing"
                        );
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                let members = match from_json(row, 1, "members") {
                    Ok(members) => members,
                    Err(StoreError::Corrupt { column, reason }) => {
                        tracing::error!(
                            workspace_id,
                            column,
                            %reason,
                            "skipping deleted container with corrupt members in trash listing"
                        );
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                deleted.push(DeletedContainer {
                    container,
                    members,
                    deleted_by: row.id(2)?,
                    deleted_at: row.time(3)?,
                });
            }
            Ok(deleted)
        })
        .await
    }

    /// Restores a board from the trash and returns it: the board, the blocks that were
    /// deleted with it and the subscriptions to them, its file records, and the
    /// memberships and places in the sidebar of the users who still exist: under the
    /// category the user had filed it under, or the user's default category if that
    /// category is gone since. The board is marked as modified by `user_id` now. Its
    /// sharing does not come back: a restored board is not shared until someone shares
    /// it again.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if no board of that identifier is in the trash.
    pub async fn undelete_container(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<Container, StoreError> {
        self.transaction(async |scope| {
            // Before the board's: with a joining that ends (`joinings::give_back_roles`).
            org_admin::lock_organization(scope).await?;
            crate::diaries::hold_place_of_deleted(scope, container_id).await?;
            undelete_container(scope, container_id, user_id).await
        })
        .await
    }

    /// Removes for good what was deleted before `deleted_before` (milliseconds since
    /// the Unix epoch), and the deleted blocks of boards that are gone for good, with
    /// what people were told of them. Returns how many boards and blocks went, and the
    /// file records of the boards that went, whose objects are doomed in the same
    /// transaction ([`Store::due_doomed_objects`]).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if a statement fails; nothing is removed then.
    pub async fn purge_trash(&self, deleted_before: i64) -> Result<Purged, StoreError> {
        self.transaction(async |scope| {
            let mut purged = remove_containers(scope, Trashed::Before(deleted_before)).await?;
            let mut sql = scope.sql("DELETE FROM deleted_blocks WHERE deleted_at < ");
            sql.bind(Time(deleted_before)).push(" RETURNING id");
            purged.records += remove_blocks(scope, sql).await?;
            purged.records += remove_what_they_left(scope).await?;
            Ok(purged)
        })
        .await
    }
}

pub(crate) fn block_not_in_trash() -> StoreError {
    StoreError::not_found("deleted block")
}

fn container_not_in_trash() -> StoreError {
    StoreError::not_found("deleted board")
}

/// Reads a block of the trash. Its body is taken as it was stored: it was checked when
/// it was written, against the allowlist of that time, which a later one may not
/// accept.
pub(crate) fn block_from_json(row: &Row, index: usize) -> Result<Block, StoreError> {
    block_from_value(row.json(index, "block")?)
}

/// What a block of the trash keeps beside itself, to make again when it comes back.
struct KeptWith {
    watchers: Vec<watchers::StoredWatcher>,
    reactions: Vec<reactions::StoredReaction>,
}

/// Reads a block and what it kept in the trash beside it from one JSON parse.
fn block_and_kept_from_json(row: &Row, index: usize) -> Result<(Block, KeptWith), StoreError> {
    let mut value = row.json(index, "block")?;
    let kept = KeptWith {
        watchers: watchers::take_kept(&mut value)?,
        reactions: reactions::take_kept(&mut value)?,
    };
    Ok((block_from_value(value)?, kept))
}

/// Decodes a stored trash block JSON value, keeping its body as stored.
fn block_from_value(mut value: serde_json::Value) -> Result<Block, StoreError> {
    let corrupt = |error: serde_json::Error| StoreError::Corrupt {
        column: "block",
        reason: error.to_string(),
    };
    let body = value
        .as_object_mut()
        .and_then(|members| members.remove("body"))
        .filter(|body| !body.is_null());
    let mut block: Block = serde_json::from_value(value).map_err(corrupt)?;
    block.body = body.map(Body::from_stored);
    Ok(block)
}

/// Reads a JSON column of the trash into the type it was written from.
pub(crate) fn from_json<T: DeserializeOwned>(
    row: &Row,
    index: usize,
    column: &'static str,
) -> Result<T, StoreError> {
    serde_json::from_value(row.json(index, column)?).map_err(|error| StoreError::Corrupt {
        column,
        reason: error.to_string(),
    })
}
