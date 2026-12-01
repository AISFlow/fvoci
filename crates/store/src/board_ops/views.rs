//! The views of a board made, moved and copied in their fractional order, which the
//! server works out: a view's siblings are numbered anew only where there is no room.

use fvoci_model::{
    Block, BlockPatch, BlockType, BoardViewDuplicate, BoardViewMove, BoardViewWrite, NewBoardView,
    PAGE_ORDER_FIELD, RefusalReason, Refusals, drop_malformed_view_fields, new_id, place_view_at,
    sort_board_views,
};
use serde_json::Value;

use super::{find_board_view, lock_live_board};
use crate::Store;
use crate::blocks::{self, BLOCK_COLUMNS, fetch_blocks, patch_block};
use crate::body_versions::BodyWrite;
use crate::comment_versions::EDITED_AT_COLUMN;
use crate::db::{Id, Scope};
use crate::error::StoreError;
use crate::notification_noting::Telling;

impl Store {
    /// Creates a board view on `board_id` with fractional `order` computed on the server,
    /// returning the new view and any companion sibling views renumbered in the same
    /// transaction.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `board_id` does not exist,
    /// [`StoreError::Refused`] if `new.after` is not a live view on `board_id`, and
    /// [`StoreError::InvalidBlock`] if the view fields fail validation.
    pub async fn create_board_view(
        &self,
        board_id: &str,
        new: &NewBoardView,
        user_id: &str,
    ) -> Result<BoardViewWrite, StoreError> {
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            let mut views = load_sorted_board_views(scope, board_id).await?;
            let target_idx =
                resolve_view_insert_index(&views, new.after.as_deref(), MissingAfter::End)?;
            let (order, companions) = place_view_at(&views, target_idx);
            let companion_views = write_companion_view_orders(scope, companions).await?;
            let mut fields = new.fields.clone().unwrap_or_default();
            fields.insert(
                "viewType".to_owned(),
                Value::String(new.view_type.as_str().to_owned()),
            );
            fields.insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
            let mut view = Block {
                id: new_id(),
                container_id: board_id.to_owned(),
                block_type: BlockType::View,
                title: new.title.clone(),
                fields,
                ..Block::default()
            };
            blocks::insert_block(scope, &mut view, user_id).await?;
            views.clear();
            Ok(BoardViewWrite {
                view,
                companion_views,
            })
        })
        .await
    }

    /// Moves `view_id` on `board_id` immediately after `mv.after` (`None` or `Some("")`
    /// places it first), renumbering siblings only if needed.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `board_id` or `view_id` does not exist, and
    /// [`StoreError::Refused`] if `mv.after` is `view_id` itself or not a live view on
    /// `board_id`.
    pub async fn move_board_view(
        &self,
        board_id: &str,
        view_id: &str,
        mv: &BoardViewMove,
        user_id: &str,
    ) -> Result<BoardViewWrite, StoreError> {
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            let mut view = find_board_view(scope, board_id, view_id).await?;
            if mv.after.as_deref() == Some(view_id) {
                let mut refused = Refusals::new();
                refused.refuse(
                    "after",
                    RefusalReason::Invalid,
                    "cannot place a view after itself",
                );
                return Err(refused.into());
            }
            let mut others = load_sorted_board_views(scope, board_id).await?;
            others.retain(|v| v.id != view_id);
            let target_idx =
                resolve_view_insert_index(&others, mv.after.as_deref(), MissingAfter::Start)?;
            let (order, companions) = place_view_at(&others, target_idx);
            let companion_views = write_companion_view_orders(scope, companions).await?;
            let mut patch = BlockPatch::default();
            patch
                .updated_fields
                .insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
            view = patch_block(
                scope,
                &view.id,
                &patch,
                user_id,
                BodyWrite::Whole,
                Telling::Nobody,
            )
            .await?;
            Ok(BoardViewWrite {
                view,
                companion_views,
            })
        })
        .await
    }

    /// Duplicates `view_id` on `board_id`, placing the duplicate right after `dup.after`
    /// (defaulting to immediately after `view_id` itself).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `board_id` or `view_id` does not exist,
    /// [`StoreError::Refused`] if `dup.after` is not a live view on `board_id`, and
    /// [`StoreError::InvalidBlock`] if the duplicated view fails validation.
    pub async fn duplicate_board_view(
        &self,
        board_id: &str,
        view_id: &str,
        dup: &BoardViewDuplicate,
        default_copy_title: impl FnOnce(&str) -> String,
        user_id: &str,
    ) -> Result<BoardViewWrite, StoreError> {
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            let source = find_board_view(scope, board_id, view_id).await?;
            let views = load_sorted_board_views(scope, board_id).await?;
            let effective_after = dup.after.as_deref().or(Some(view_id));
            let target_idx = resolve_view_insert_index(&views, effective_after, MissingAfter::End)?;
            let (order, companions) = place_view_at(&views, target_idx);
            let companion_views = write_companion_view_orders(scope, companions).await?;
            let mut fields = source.fields.clone();
            drop_malformed_view_fields(&mut fields);
            fields.insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
            let title = dup
                .title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| default_copy_title(&source.title));
            let mut copy = Block {
                id: new_id(),
                container_id: board_id.to_owned(),
                block_type: BlockType::View,
                title,
                fields,
                ..Block::default()
            };
            blocks::insert_block(scope, &mut copy, user_id).await?;
            Ok(BoardViewWrite {
                view: copy,
                companion_views,
            })
        })
        .await
    }
}

async fn load_sorted_board_views(
    scope: &mut Scope<'_>,
    board_id: &str,
) -> Result<Vec<Block>, StoreError> {
    let mut views = blocks::get_blocks(
        scope,
        &blocks::BlockFilter::container(board_id).with_type(BlockType::View),
    )
    .await?;
    sort_board_views(&mut views);
    Ok(views)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MissingAfter {
    Start,
    End,
}

fn resolve_view_insert_index(
    views: &[Block],
    after: Option<&str>,
    missing: MissingAfter,
) -> Result<usize, Refusals> {
    match after {
        None => Ok(if missing == MissingAfter::End {
            views.len()
        } else {
            0
        }),
        Some("") => Ok(0),
        Some(after_id) => {
            if let Some(pos) = views.iter().position(|v| v.id == after_id) {
                Ok(pos + 1)
            } else {
                let mut refused = Refusals::new();
                refused.refuse(
                    "after",
                    RefusalReason::Invalid,
                    "after must name a live view on this board",
                );
                Err(refused)
            }
        }
    }
}

async fn write_companion_view_orders(
    scope: &mut Scope<'_>,
    companions: std::collections::BTreeMap<String, String>,
) -> Result<Vec<Block>, StoreError> {
    let mut updated = Vec::with_capacity(companions.len());
    for (sibling_id, order) in companions {
        let mut sql = crate::pages::set_order(scope, order);
        sql.push_bind(" WHERE id = ", Id(&sibling_id)).push([
            " RETURNING ",
            BLOCK_COLUMNS,
            ", ",
            EDITED_AT_COLUMN,
        ]);
        let view = fetch_blocks(scope, sql)
            .await?
            .pop()
            .ok_or_else(|| StoreError::not_found(format_args!("view ID={sibling_id}")))?;
        updated.push(view);
    }
    Ok(updated)
}
