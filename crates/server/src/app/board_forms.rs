//! The intake forms of boards: what a board's admins set ([`App::create_board_form`] and
//! the rest), and what whoever holds a form's address reads of it
//! ([`App::public_board_form`]) and sends ([`App::submit_board_form`]).
//!
//! What the holder of an address reads names nothing of the board but the questions
//! its form asks and the options of their answers: not the board, its workspace or
//! organization, nor who made the form, what it sets unasked, what it draws or how many
//! cards it took. Every form that takes no cards answers as one that is not there.

use std::collections::BTreeMap;

use fvoci_model::{
    BoardForm, BoardFormPatch, BoardFormSettings, FormConsentRecord, FormSubmission, FormSubmitted,
    PublicBoardForm, new_id,
};
use fvoci_store::{FormCard, StoreError};

use super::blocks::{ChangeAction, log_notification};
use super::changes::Changes;
use super::{App, ChangeNotification};
use crate::auth::now_millis;
use crate::auth::secret::new_secret;
use crate::error::{AppError, OrMissing, Reason};

/// What a form a request names, that the board does not have, is told as.
const FORM: &str = "form";

/// The form a token opens, while it takes cards ([`App::enter_board_form`]).
#[derive(Debug, Clone)]
pub struct OpenBoardForm {
    pub(super) form_id: String,
    pub(super) container_id: String,
}

impl App {
    /// The forms of a board, the oldest first, with their tokens: for its admins.
    ///
    /// # Errors
    ///
    /// Returns the store's error if they cannot be read.
    pub async fn board_forms(&self, board_id: &str) -> Result<Vec<BoardForm>, AppError> {
        Ok(self.store().board_forms(board_id).await?)
    }

    /// Makes a form of a board with `settings`, by `user_id`, with a token the server
    /// makes. A form that takes cards is refused while the organization has its public
    /// links off.
    ///
    /// # Errors
    ///
    /// Returns 403 with the reason `public_links_off` for an enabled form while the
    /// organization's public links are off, not found for a board that is not there,
    /// and 400 for settings that do not fit the board.
    pub async fn create_board_form(
        &self,
        board_id: &str,
        settings: BoardFormSettings,
        user_id: &str,
    ) -> Result<BoardForm, AppError> {
        if settings.enabled {
            self.require_public_links().await?;
        }
        let now = now_millis();
        let form = BoardForm {
            id: new_id(),
            board_id: board_id.to_owned(),
            token: new_secret(),
            settings,
            assignment_counts: BTreeMap::new(),
            submission_count: 0,
            created_by: user_id.to_owned(),
            created_at: now,
            updated_at: now,
        };
        self.store()
            .create_board_form(&form)
            .await
            .or_missing("board")
    }

    /// Changes a form of a board as `patch` says. Turning a form on is refused while the
    /// organization has its public links off; turning it off never is.
    ///
    /// # Errors
    ///
    /// As [`App::create_board_form`], and not found for a form the board does not have.
    pub async fn update_board_form(
        &self,
        board_id: &str,
        form_id: &str,
        patch: BoardFormPatch,
    ) -> Result<BoardForm, AppError> {
        if patch.enabled == Some(true) {
            self.require_public_links().await?;
        }
        self.store()
            .update_board_form(board_id, form_id, patch)
            .await
            .or_missing(FORM)
    }

    /// Gives a form of a board a new token: its old address opens nothing from then on.
    ///
    /// # Errors
    ///
    /// Returns not found for a form the board does not have.
    pub async fn rotate_board_form_token(
        &self,
        board_id: &str,
        form_id: &str,
    ) -> Result<BoardForm, AppError> {
        self.store()
            .set_board_form_token(board_id, form_id, &new_secret())
            .await
            .or_missing(FORM)
    }

    /// Deletes a form of a board. The cards it took stay.
    ///
    /// # Errors
    ///
    /// Returns not found for a form the board does not have.
    pub async fn delete_board_form(&self, board_id: &str, form_id: &str) -> Result<(), AppError> {
        self.store()
            .delete_board_form(board_id, form_id)
            .await
            .or_missing(FORM)
    }

    /// What whoever holds the address `token` reads of its form: its questions, as the
    /// board's properties are now, and the digest of its consent text. The token, the
    /// form, its board and the policy of its organization are read in one snapshot
    /// ([`fvoci_store::Store::public_board_form`]): a new token or a change committed
    /// meanwhile is all of what is read, or none of it. The organization read with it
    /// goes on the request's span, as the form's other routes put it, and nowhere else.
    /// `None` while the server is configured without public links, and for a token that
    /// opens no form that takes cards.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the form cannot be read.
    pub async fn public_board_form(
        &self,
        token: &str,
    ) -> Result<Option<PublicBoardForm>, AppError> {
        if !self.config().allow_public_links {
            return Ok(None);
        }
        let Some((org_id, form)) = self.store().public_board_form(token).await? else {
            return Ok(None);
        };
        super::reach::note_org_id(&org_id);
        Ok(Some(form))
    }

    /// What the card `card_id` of the board `board_id` was sent agreeing to through an
    /// intake form: the words, their digest, the form and when; for the board's admins.
    ///
    /// # Errors
    ///
    /// Returns not found for a card the board does not have, and for one that was not
    /// sent through a form that asked for consent.
    pub async fn board_form_consent(
        &self,
        board_id: &str,
        card_id: &str,
    ) -> Result<FormConsentRecord, AppError> {
        self.store()
            .board_form_consent(board_id, card_id)
            .await?
            .ok_or_else(|| AppError::not_found("consent"))
    }

    /// Stores the card that the holder of the address of `form`, under `token`, sends:
    /// made by nobody, titled as they say, with their answers to the questions the form
    /// shows them, the values it sets unasked, the option its assignment draws, and
    /// their note as its body. The answers are checked against the form, the board's
    /// properties and the organization's policy as they are while the card is stored,
    /// with the policy held against a change ([`fvoci_store::Store::submit_board_form`]);
    /// consent is taken only to the words the form has then, and kept with the card.
    /// Whoever follows the board is told before the answer.
    ///
    /// # Errors
    ///
    /// Returns 400 with every member the submission is refused at, 409 with the reason
    /// `consent_changed` for consent to other words than the form's (or to none where the
    /// form asks for it), and not found for a form that took no cards by then.
    pub async fn submit_board_form(
        &self,
        form: &OpenBoardForm,
        token: &str,
        submission: &FormSubmission,
    ) -> Result<FormSubmitted, AppError> {
        let card_id = new_id();
        let cards = vec![(card_id.clone(), form.container_id.clone())];
        let (form_id, board_id) = (form.form_id.clone(), form.container_id.clone());
        let token = token.to_owned();
        let submission = submission.clone();
        let accepted = self
            .write_blocks(vec![board_id.clone()], cards, async move |app| {
                let submitted = FormCard {
                    form_id: &form_id,
                    container_id: &board_id,
                    token: &token,
                    submission: &submission,
                    card_id: &card_id,
                    at: now_millis(),
                    rolls: random_rolls(),
                };
                app.store_telling(ChangeNotification::Send)
                    .submit_board_form(submitted)
                    .await
                    .map_err(not_taken)
            })
            .await?;
        log_notification(
            ChangeNotification::Send,
            ChangeAction::Add,
            &accepted.card.id,
        );
        self.tell_now(
            Changes::in_workspace(&accepted.workspace_id)
                .changed([accepted.card])
                .changed(accepted.renumbered),
        )
        .await;
        Ok(FormSubmitted {
            submitted: true,
            thank_you_message: accepted.thank_you_message,
        })
    }

    /// Refuses with 403 (reason `public_links_off`) while the organization has its
    /// public links off: a form that takes cards is a public link of its board.
    async fn require_public_links(&self) -> Result<(), AppError> {
        if self.public_links_on().await? {
            Ok(())
        } else {
            Err(
                AppError::forbidden("the organization has turned its public links off")
                    .with_reason(Reason::PublicLinksOff),
            )
        }
    }
}

/// Numbers from the operating system's source of randomness, for the draw of a form's
/// assignment; it ends where the source fails, and the card is then drawn nothing.
fn random_rolls() -> impl Iterator<Item = u64> + Send {
    std::iter::from_fn(|| {
        let mut bytes = [0_u8; 8];
        getrandom::fill(&mut bytes).ok()?;
        Some(u64::from_le_bytes(bytes))
    })
}

/// What the store's refusal of a submitted card is told as: a form that took no card
/// under the token is not there, whatever was wrong.
fn not_taken(error: StoreError) -> AppError {
    if error.is_not_found() {
        AppError::not_found(FORM)
    } else {
        error.into()
    }
}
