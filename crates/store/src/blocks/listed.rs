//! One block as a list reads it: without its body, with what was worked out of the body
//! when it was stored ([`Store::get_listed_block`]).

use super::{
    LAST_COMMENT_AT_COLUMN, LISTED_BLOCK_COLUMNS, ListedBlock, PREVIEW_COLUMNS, Previews,
    listed_block_from_row,
};
use crate::Store;
use crate::db::Id;
use crate::error::StoreError;

impl Store {
    /// Returns the block as [`Store::get_listed_blocks`] lists one, asked for previews:
    /// without its body, with what a list says about the body and its preview, read
    /// from what was worked out when the body was stored. For telling of a body that was
    /// just written without reading it again, which may be megabytes. The block's
    /// [`fvoci_model::Block::edited_at`] is zero, as it is of every block but a comment.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if there is no such live block, the database's
    /// error, or [`StoreError::Corrupt`] for a row that cannot be read.
    pub async fn get_listed_block(&self, block_id: &str) -> Result<ListedBlock, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql([
                "SELECT ",
                LISTED_BLOCK_COLUMNS,
                ", ",
                LAST_COMMENT_AT_COLUMN,
                ", ",
                PREVIEW_COLUMNS,
                " FROM blocks WHERE id = ",
            ]);
            sql.bind(Id(block_id));
            let row = scope
                .fetch_optional(sql)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("block ID={block_id}")))?;
            listed_block_from_row(&row, Previews::With)
        })
        .await
    }
}
