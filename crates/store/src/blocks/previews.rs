//! What a gallery shows of the bodies of a board's cards, read from what was worked out
//! of each body when it was stored ([`Store::card_previews`]).

use fvoci_model::{BlockType, CARDS_PER_BOARD, TEMPLATE_FIELD};

use super::{BodyPreview, PREVIEW_COLUMNS};
use crate::Store;
use crate::db::Id;
use crate::error::StoreError;

impl Store {
    /// What previews show of the bodies of the board's cards that are no templates,
    /// by card identifier, oldest first: only of a card whose body has an image or
    /// text. Read from the columns worked out of each body when it was stored (its first
    /// 201 characters of text and its first image), without reading a body or anything
    /// else of the cards. A board holds at most [`CARDS_PER_BOARD`] of them, and the
    /// read stops there.
    ///
    /// # Errors
    ///
    /// Returns the database's error, or [`StoreError::Corrupt`] for a row that cannot be
    /// read.
    pub async fn card_previews(
        &self,
        board_id: &str,
    ) -> Result<Vec<(String, BodyPreview)>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql(["SELECT id, ", PREVIEW_COLUMNS, " FROM blocks WHERE "]);
            sql.push_bind("container_id = ", Id(board_id))
                .push_bind(" AND type = ", BlockType::Card.as_str())
                .push(" AND ")
                .push(&scope.json_is_not_true("fields", TEMPLATE_FIELD))
                .push(" AND (body_first_image IS NOT NULL OR body_text <> '')")
                .push(super::OLDEST_FIRST)
                .push_bind(" LIMIT ", i64::from(CARDS_PER_BOARD));
            let mut previews = Vec::new();
            for row in scope.fetch_all(sql).await? {
                previews.push((
                    row.id(0)?,
                    BodyPreview {
                        text: row.opt_text(1)?.unwrap_or_default(),
                        first_image: row.opt_text(2)?,
                    },
                ));
            }
            Ok(previews)
        })
        .await
    }
}
