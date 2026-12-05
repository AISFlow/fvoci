//! The intake forms of boards (`board_forms`): what a board's admins set, and the
//! cards whoever holds a form's address sends.
//!
//! Every write of a form holds its board first ([`crate::containers::lock_container_of_kind`]),
//! as every write of a card does, and so does every change of the board's properties,
//! which updates the board's row: what a form asks is checked against the board's
//! properties as they are while it is stored, and a card a form sends is checked
//! against the form, the board's properties and the organization's policy as they are
//! while it is stored, with the form's count of cards, in one transaction. Which form an
//! address opens, before its organization is known, is asked in [`crate::directory`].

use fvoci_model::{BoardForm, BoardFormPatch, FORMS_PER_BOARD, RefusalReason, Refusals};

use crate::Store;
use crate::db::{Id, Time};
use crate::error::StoreError;

mod consents;
mod intake;
mod rows;

pub(crate) use consents::forget_gone_cards as forget_consents_of_gone_cards;
pub(crate) use rows::find_form;

pub use intake::{FormCard, FormTaken};
use rows::{FORM_COLUMNS, form_of_row, hold_board, insert_form, write_settings};

impl Store {
    /// The forms of a board, the oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn board_forms(&self, container_id: &str) -> Result<Vec<BoardForm>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql([
                "SELECT ",
                FORM_COLUMNS,
                " FROM board_forms WHERE container_id = ",
            ]);
            sql.bind(Id(container_id)).push(" ORDER BY created_at, id");
            let rows = scope.fetch_all(sql).await?;
            rows.iter().map(form_of_row).collect()
        })
        .await
    }

    /// A form of a board; `None` if the board has no such form.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn board_form(
        &self,
        container_id: &str,
        form_id: &str,
    ) -> Result<Option<BoardForm>, StoreError> {
        self.with_conn(async |scope| find_form(scope, container_id, form_id).await)
            .await
    }

    /// Stores a new form of a board, `form.board_id`, whose settings are checked against
    /// the board's properties as it is held.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if there is no such board, or it is a template;
    /// [`StoreError::Refused`] for settings that do not fit the board
    /// ([`fvoci_model::BoardFormSettings::check`]) or a board that has [`FORMS_PER_BOARD`] forms.
    pub async fn create_board_form(&self, form: &BoardForm) -> Result<BoardForm, StoreError> {
        self.transaction(async |scope| {
            let definitions = hold_board(scope, &form.board_id).await?.card_properties;
            form.settings.check(&definitions)?;
            let mut sql = scope.sql("SELECT count(*) FROM board_forms WHERE container_id = ");
            sql.bind(Id(&form.board_id));
            let held: i64 = scope.first(sql).await?.unwrap_or_default();
            if usize::try_from(held).unwrap_or(usize::MAX) >= FORMS_PER_BOARD {
                let mut refused = Refusals::new();
                refused.refuse_at(
                    "",
                    RefusalReason::TooLong,
                    format!("a board has at most {FORMS_PER_BOARD} forms"),
                );
                return Err(refused.into());
            }
            insert_form(scope, form).await?;
            find_form(scope, &form.board_id, &form.id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={}", form.id)))
        })
        .await
    }

    /// Changes the settings of a form of a board as `patch` says, checked against the
    /// board's properties as it is held. A patch that only turns the form on or off is
    /// not checked: what the form had stays as it was, even where a property it named
    /// went since. Any other is laid over what the form had less what no longer fits the
    /// board ([`fvoci_model::BoardFormSettings::pruned`]), so that only what it sends is refused. A
    /// form whose assignment is of another property than before, or is taken away,
    /// starts counting its draws anew.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no such form, and
    /// [`StoreError::Refused`] for settings that do not fit the board.
    pub async fn update_board_form(
        &self,
        container_id: &str,
        form_id: &str,
        patch: BoardFormPatch,
    ) -> Result<BoardForm, StoreError> {
        self.transaction(async |scope| {
            let definitions = hold_board(scope, container_id).await?.card_properties;
            let form = find_form(scope, container_id, form_id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))?;
            let turns_only = BoardFormPatch {
                enabled: patch.enabled,
                ..BoardFormPatch::default()
            } == patch;
            let settings = if turns_only {
                form.settings.clone().patched(patch)
            } else {
                let settings = form.settings.clone().pruned(&definitions).patched(patch);
                settings.check(&definitions)?;
                settings
            };
            write_settings(scope, form_id, &settings, &form.settings).await?;
            find_form(scope, container_id, form_id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))
        })
        .await
    }

    /// Gives a form of a board `token` as its new token: the address the form had opens
    /// nothing from then on.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no such form.
    pub async fn set_board_form_token(
        &self,
        container_id: &str,
        form_id: &str,
        token: &str,
    ) -> Result<BoardForm, StoreError> {
        self.transaction(async |scope| {
            hold_board(scope, container_id).await?;
            let mut sql = scope.sql("UPDATE board_forms SET token = ");
            sql.bind(token)
                .push_bind(", updated_at = ", Time(scope.now_millis()))
                .push_bind(" WHERE id = ", Id(form_id))
                .push_bind(" AND container_id = ", Id(container_id));
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found(format_args!("form ID={form_id}")));
            }
            find_form(scope, container_id, form_id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))
        })
        .await
    }

    /// Deletes a form of a board: its address opens nothing from then on. The cards it
    /// made stay on the board.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no such form.
    pub async fn delete_board_form(
        &self,
        container_id: &str,
        form_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            hold_board(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM board_forms WHERE id = ");
            sql.bind(Id(form_id))
                .push_bind(" AND container_id = ", Id(container_id));
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found(format_args!("form ID={form_id}")));
            }
            Ok(())
        })
        .await
    }
}
