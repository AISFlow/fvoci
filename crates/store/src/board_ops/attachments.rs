//! An attachment made on a card of a board, of a file the board holds, which is held
//! while the attachment is made.

use fvoci_model::{ATTACHMENT_SIZE_FIELD, BlockFields};
use fvoci_model::{
    Block, BlockType, FileRecord, JsonMap, NewCardAttachment, RefusalReason, Refusals, is_id,
    new_id,
};
use serde_json::Value;

use super::lock_live_board;
use crate::Store;
use crate::blocks;
use crate::db::{FromRow, Id, LockRank, RowLock, Scope};
use crate::error::StoreError;
use crate::files::FILE_COLUMNS;

impl Store {
    /// Creates a verified `BlockType::Attachment` on live card `card_id` of `board_id`
    /// by locking and verifying that `request.file_id` (matched by `files.id` or
    /// `files.name`) belongs to `board_id`, setting the byte size from `files`, and the
    /// title from the request or, failing a name there, from `files`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if `board_id` or `card_id` is not a live card on
    /// `board_id`, and [`StoreError::Refused`] if the file does not belong to `board_id`.
    pub async fn create_card_attachment(
        &self,
        board_id: &str,
        card_id: &str,
        request: &NewCardAttachment,
        user_id: &str,
    ) -> Result<Block, StoreError> {
        let file_id = request.file_id.as_str();
        if file_id.trim().is_empty() {
            let mut refused = Refusals::new();
            refused.refuse("fileId", RefusalReason::Required, "fileId is required");
            return Err(refused.into());
        }
        self.transaction(async |scope| {
            lock_live_board(scope, board_id).await?;
            let card = blocks::find_block(scope, card_id)
                .await?
                .filter(|b| b.container_id == board_id && b.block_type == BlockType::Card)
                .ok_or_else(|| StoreError::not_found(format_args!("card ID={card_id}")))?;
            let file = lock_board_file(scope, board_id, file_id).await?;
            let mut fields = JsonMap::new();
            fields.set_attachment_file(file.stored_name);
            fields.insert(
                ATTACHMENT_SIZE_FIELD.to_owned(),
                Value::Number(file.size.into()),
            );
            let mut attachment = Block {
                id: new_id(),
                parent_id: card.id,
                container_id: board_id.to_owned(),
                block_type: BlockType::Attachment,
                title: request
                    .title
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or(file.name),
                fields,
                ..Block::default()
            };
            blocks::insert_block(scope, &mut attachment, user_id).await?;
            Ok(attachment)
        })
        .await
    }
}

async fn lock_board_file(
    scope: &mut Scope<'_>,
    board_id: &str,
    file_id: &str,
) -> Result<FileRecord, StoreError> {
    let mut sql = scope.sql(["SELECT ", FILE_COLUMNS, " FROM files WHERE container_id = "]);
    sql.bind(Id(board_id));
    if is_id(file_id) {
        sql.push_bind(" AND (id = ", Id(file_id))
            .push_bind(" OR name = ", file_id)
            .push(")");
    } else {
        sql.push_bind(" AND name = ", file_id);
    }
    sql.push_lock(scope.row_lock(LockRank::Container, board_id, RowLock::KeyShare));
    let Some(row) = scope.fetch_optional(sql).await? else {
        let mut refused = Refusals::new();
        refused.refuse(
            "fileId",
            RefusalReason::Invalid,
            "fileId does not belong to this board",
        );
        return Err(refused.into());
    };
    FileRecord::from_row(&row)
}
