//! What is done to a held document as it closes: its body written and kept as a
//! version, the document made again if it is worn, and its log folded into its state.

use fvoci_store::StoreError;

use super::super::open::unexpected;
use super::super::place::{Held, OpenDoc};
use super::super::{Collab, refusals};
use super::OnForget;
use crate::app::App;
use crate::collab_worker::wire::{Answer, Request};
use crate::error::AppError;

impl Collab {
    /// Writes, versions, remakes if worn, folds if settled, and forgets a held slot as
    /// it closes. If the slot was already forgotten (for instance after a transient
    /// `must_remake` failure) while its log still has updates unwritten to the card,
    /// opens it aside first so closing does not strand those updates.
    pub(in crate::collab) async fn close_held(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
    ) -> Result<(), AppError> {
        let opened = if slot.open.is_none()
            && app
                .store()
                .has_unwritten_body(card_id)
                .await
                .unwrap_or(false)
        {
            self.open_aside(app, card_id, slot).await
        } else {
            Ok(())
        };
        let written = match opened {
            Ok(()) => self.write_now(app, card_id, slot).await,
            Err(error) => Err(error),
        };
        if written.is_ok() {
            self.version_as_left(app, card_id, slot).await;
            self.remake_worn(app, card_id, slot).await;
        }
        self.fold_as_it_closes(app, card_id, slot).await;
        self.forget(slot).await;
        written
    }

    /// Makes the open document of a slot again from its body if it is worn
    /// ([`OpenDoc::worn`]), for a document that is closed next with its body on its
    /// card and nobody in its room: nobody holds the document it was, so nothing an
    /// editor wrote is lost and nobody loads it anew, and the next to open it finds
    /// one far from the steps it may take to read, whichever client is read first.
    /// Its versions and what else its card holds are as they were. One that is not
    /// worn is folded by what closes it; one that could not be made again is closed
    /// as it is stored, its log taken again when it is next opened.
    ///
    /// A connection that dropped and comes back with the document it held, and with
    /// changes the server did not take, finds another making of it and loads that:
    /// those changes are lost, as they are after any making again.
    pub(in crate::collab) async fn remake_worn(&self, app: &App, card_id: &str, slot: &mut Held) {
        if slot.open.as_ref().is_some_and(OpenDoc::worn) {
            self.remake_and_tell(app, card_id, slot, OnForget::Quiet)
                .await;
        }
    }

    /// Folds the log of the open document of a slot into its state, if it holds
    /// updates the state does not, for a document that is closed next: what is stored
    /// of it is its state alone. A fold that fails is logged; the log stays, and is
    /// taken again when the document is opened. Not by a process that lost the lock of
    /// the server (it is going down, and the next server may write the same document).
    pub(in crate::collab) async fn fold_as_it_closes(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
    ) {
        if app.holds_server_lock()
            && slot
                .open
                .as_ref()
                .is_some_and(|open| !open.must_remake && open.state_seq < open.log_end)
            && let Err(error) = self.fold(app, card_id, slot, OnForget::Quiet).await
        {
            tracing::error!(%error, card_id, "cannot fold a document's log into its state as it closes");
        }
    }

    /// Stores the document's settled state in place of its log; returns `Ok(true)` if
    /// settling failed and the document was remade from its body instead. A document
    /// another process wrote since it was read here is closed: its numbers are the
    /// store's no more, and it is read again when it is next asked for.
    pub(super) async fn fold(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        on_forget: OnForget,
    ) -> Result<bool, AppError> {
        if slot.open.as_ref().is_some_and(|open| open.must_remake) {
            return Ok(false);
        }
        let state = match self.ask(app, card_id, slot, Request::State).await? {
            Answer::Bytes(state) => state,
            Answer::Remake => {
                if let Some(open) = slot.open.as_mut() {
                    open.must_remake = true;
                }
                return if self.remake_and_tell(app, card_id, slot, on_forget).await {
                    Ok(true)
                } else {
                    Err(refusals::unavailable())
                };
            }
            other => return Err(unexpected(&other)),
        };
        let open = slot.open.as_mut().expect("the document is open");
        let through = open.log_end;
        let folded = app
            .store()
            .fold_body_doc(card_id, &state, through, open.as_read())
            .await;
        match folded {
            Ok(()) => {
                open.state_seq = through;
                open.wants_fold = false;
                Ok(false)
            }
            Err(error @ StoreError::DocumentWritten { .. }) => {
                self.written_past(app, card_id, slot).await;
                Err(error.into())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Marks the open document of `card_id` in its worker so its next `Request::State`
    /// settle check fails and returns [`Answer::Remake`], for testing lossless settle
    /// failure recovery at fold, close, and open.
    #[cfg(feature = "test-util")]
    #[doc(hidden)]
    pub async fn fail_next_settle(&self, app: &App, card_id: &str) -> Result<(), AppError> {
        self.on_slot(
            app,
            card_id,
            move |collab, app, card_id, mut slot| async move {
                let (collab, app, card_id, slot) = (&collab, &app, card_id.as_str(), &mut slot);
                match collab
                    .ask(app, card_id, slot, Request::FailNextSettle)
                    .await?
                {
                    Answer::Done => Ok(()),
                    other => Err(unexpected(&other)),
                }
            },
        )
        .await
    }
}
