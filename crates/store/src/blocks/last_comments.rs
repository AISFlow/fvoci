//! When the last comment on each of many blocks was posted, in one read: for a write
//! that answers with many cards at once ([`Store::get_last_comment_at_map`]).

use std::collections::HashMap;

use crate::Store;
use crate::db::Id;
use crate::error::StoreError;

/// How many blocks one statement asks about: within what either database binds in one
/// statement, and more than a batch of cards holds (`fvoci_model::MAX_CARD_BATCH`), so
/// that a batch is read in one.
const LOOKUP_CHUNK: usize = 1000;

impl Store {
    /// When the last comment on each of `block_ids` was posted (its `created_at`), as
    /// [`Store::get_last_comment_at`] reads it of one block: a block with no comment,
    /// or no block of that identifier, is not in the map, and is read as zero. One
    /// statement for up to a thousand blocks, which `blocks_parent_type_created_at_idx`
    /// answers; none for no blocks.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn get_last_comment_at_map(
        &self,
        block_ids: &[String],
    ) -> Result<HashMap<String, i64>, StoreError> {
        if block_ids.is_empty() {
            return Ok(HashMap::new());
        }
        self.with_conn(async |scope| {
            let mut last = HashMap::with_capacity(block_ids.len());
            for chunk in block_ids.chunks(LOOKUP_CHUNK) {
                let mut sql = scope.sql(
                    "SELECT parent_id, MAX(created_at) FROM blocks \
                     WHERE type = 'comment' AND parent_id IN (",
                );
                sql.bind_list(chunk.iter().map(|id| Id(id)))
                    .push(") GROUP BY parent_id");
                for row in scope.fetch_all(sql).await? {
                    last.insert(row.id(0)?, row.time(1)?);
                }
            }
            Ok(last)
        })
        .await
    }
}
