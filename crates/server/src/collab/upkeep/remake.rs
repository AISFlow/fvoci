//! Making a document again from its body: when an update was refused for its size or
//! for the steps it takes to read, when the card was written past it, and in the same
//! worker in place of the one before.

use fvoci_model::Body;
use fvoci_store::body_digest;
use tokio::time::Instant;

use super::super::open::Made;
use super::super::place::{Held, OpenDoc, Opening, Unanswered, died_over};
use super::super::versions::Versioned;
use super::super::{Collab, DocChange, REMAKE_RETRY, refusals};
use super::OnForget;
use crate::app::App;
use crate::error::{AppError, Reason};

impl Collab {
    /// Makes a document whose update was refused for the size of its state again from
    /// its body, if it grew since it was made (what was deleted is in its state), and
    /// one whose update was refused for the steps its reading would take, unless this
    /// server made it and it is as it was made (the steps are of what was written into
    /// it, and a body's own document has none: such an update may be the paragraph of
    /// an editor whose client is read before thousands of others its changes wait
    /// for), so that the editors who load it again can go on; whether it was made
    /// again. A document opened from what was stored is not known to be as it was
    /// made, and is made again for such an update once.
    pub(in crate::collab) async fn remake_refused(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        refused: &Unanswered,
    ) -> bool {
        let limit = self.inner.limits.state_bytes;
        let wanted = slot.open.as_ref().is_some_and(|open| match refused {
            Unanswered::TooManySteps(_) => open.state_bytes > open.made_bytes,
            Unanswered::Refused(error) => {
                error.reason() == Some(Reason::DocumentTooLarge) && open.remake_on_too_large(limit)
            }
            Unanswered::Died(_) => false,
        });
        wanted
            && self
                .remake_and_tell(app, card_id, slot, OnForget::Quiet)
                .await
    }

    /// Makes the document again from its body and tells the room, unless that failed
    /// a little before (it is tried again after [`REMAKE_RETRY`]); whether it was made
    /// again. A document that must be remade ([`OpenDoc::must_remake`]) is never kept
    /// open or folded if the remake cannot run or fails: it is closed (`forget`), and
    /// its logged updates stay in the store for the next opening or recovery. When
    /// `on_forget` is [`OnForget::TellClosed`], forgetting a `must_remake` document
    /// tells the room ([`DocChange::Closed`]) so its watcher retries opening and
    /// remaking instead of leaving the logged update unprojected.
    pub(in crate::collab) async fn remake_and_tell(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        on_forget: OnForget,
    ) -> bool {
        let must_remake = slot.open.as_ref().is_some_and(|open| open.must_remake);
        // A process that lost the lock of the server would be refused by `remake_from`;
        // it does not try, and so logs no failure.
        if !app.holds_server_lock()
            || (!must_remake
                && slot
                    .remake_failed_at
                    .is_some_and(|at| at.elapsed() < REMAKE_RETRY))
        {
            if must_remake {
                self.forget(slot).await;
                if on_forget == OnForget::TellClosed {
                    self.tell(app, card_id, DocChange::Closed);
                }
            }
            return false;
        }
        match self.remake(app, card_id, slot).await {
            Ok(replaced) => {
                // A card written past the document made it again from that, and the
                // room was told so.
                if !replaced {
                    self.tell(app, card_id, DocChange::Remade);
                }
                slot.remake_failed_at = None;
                true
            }
            Err(error) => {
                tracing::error!(%error, card_id, "cannot make a document that grew large again");
                if must_remake {
                    self.forget(slot).await;
                    if on_forget == OnForget::TellClosed {
                        self.tell(app, card_id, DocChange::Closed);
                    }
                }
                slot.remake_failed_at = Some(Instant::now());
                false
            }
        }
    }

    /// Closes a document another process wrote since it was read here, and tells its
    /// room ([`DocChange::Reopened`]): its numbers are the store's no more, and its
    /// editors may lack what the other wrote. The next request, the room's among them,
    /// reads it again as it is stored.
    pub(super) async fn written_past(&self, app: &App, card_id: &str, slot: &mut Held) {
        self.forget(slot).await;
        self.tell(app, card_id, DocChange::Reopened);
    }

    /// Writes the document's body to its card, and makes the document again from it;
    /// whether the card was written past the document, and the document was made again
    /// from that instead.
    async fn remake(&self, app: &App, card_id: &str, slot: &mut Held) -> Result<bool, AppError> {
        if self.write_or_replace(app, card_id, slot).await? {
            return Ok(true);
        }
        self.version_if_due(app, card_id, slot).await;
        let body = app.store().get_block(card_id).await?.body;
        self.remake_held(app, card_id, slot, body.as_ref()).await?;
        Ok(false)
    }

    /// Makes the open document of a held slot again from `body`, the body its card was
    /// given whole past the document, and tells the room ([`DocChange::Replaced`]).
    pub(in crate::collab) async fn replaced(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        body: Option<&Body>,
    ) -> Result<(), AppError> {
        self.remake_held(app, card_id, slot, body).await?;
        // The body the card was written is no version until it is kept as one, and
        // who is put down as having written since the newest may be so no more: a
        // version kept with the write names them.
        let due = Versioned::Due(self.version_clock());
        if let Some(open) = slot.open.as_mut() {
            open.versioned = due;
            open.editors.clear();
        }
        self.tell(app, card_id, DocChange::Replaced);
        Ok(())
    }

    /// Makes the open document of a held slot again from `body`; a document that could
    /// not be made again is closed (the store holds it as it was, or as it was made).
    async fn remake_held(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        body: Option<&Body>,
    ) -> Result<(), AppError> {
        let Some(open) = slot.open.as_mut() else {
            return Ok(());
        };
        match self.remake_from(app, card_id, open, body).await {
            Ok(()) => Ok(()),
            Err(Opening::Refused(error)) => {
                self.forget(slot).await;
                Err(error)
            }
            Err(Opening::WrittenSince(error)) => {
                self.written_past(app, card_id, slot).await;
                Err(error)
            }
            Err(Opening::Died) => {
                self.lost(slot);
                died_over(slot);
                Err(refusals::unavailable())
            }
        }
    }

    /// Makes an open document again from `body`, the body its card holds, in the same
    /// worker, and stores it in place of the one before and its log. The one before is
    /// closed first, so that a worker that holds as many documents as it may has room
    /// for it; whatever fails, `open` is no document to go on with: the caller closes
    /// it (its number is the new one's once that is open). Refused to a process that
    /// lost the lock of the server: making a document again empties its log, as a fold
    /// does, and the log may hold what the server that took the lock wrote since. A
    /// process learns that it lost the lock a while after it did
    /// (`app/server_lock.rs`), so the store is told what was read of the document,
    /// and refuses one that was written since.
    pub(in crate::collab) async fn remake_from(
        &self,
        app: &App,
        card_id: &str,
        open: &mut OpenDoc,
        body: Option<&Body>,
    ) -> Result<(), Opening> {
        if !app.holds_server_lock() {
            return Err(Opening::Refused(refusals::unavailable()));
        }
        self.close_number(open.worker, open.generation, open.number)
            .await;
        let number = self.next_number();
        let Made {
            generation,
            state,
            state_bytes,
            clients,
            changes,
            client_changes,
            steps_ahead,
        } = self
            .open_from_body(open.worker, number, body, open.share())
            .await?;
        open.generation = generation;
        open.number = number;
        let digest = body_digest(body);
        open.epoch = app
            .store()
            .remake_body_doc(card_id, &state, &digest, open.as_read())
            .await?;
        open.state_seq = open.log_end;
        open.written_seq = open.log_end;
        open.body_digest = digest;
        open.state_bytes = state_bytes;
        open.made_bytes = state_bytes;
        open.clients = clients;
        open.changes = changes;
        open.made_changes = changes;
        open.client_changes = client_changes;
        open.steps_ahead = steps_ahead;
        open.must_remake = false;
        open.wants_fold = false;
        open.first_unwritten = None;
        Ok(())
    }
}
