//! Taking an update, and keeping a document and its card in step afterwards: writing
//! the body to the card, folding the log into the state, and making a document that
//! grew too large again from its body.

mod closing;
mod remake;
mod writing;

use fvoci_model::BlockError;
use fvoci_store::{BodyBefore, ByAgent, StoreError};
use tokio::time::Instant;

use super::open::unexpected;
use super::place::{AskedFor, Held, Unanswered};
use super::senders::SenderOf;
use super::{Collab, DocChange, FOLD_AFTER, Taken};
use crate::app::App;
use crate::collab_worker::wire::{Answer, Request};
use crate::error::{AppError, Reason};

/// Whether [`Collab::remake_and_tell`] should emit [`DocChange::Closed`] when a
/// required remake (`must_remake`) cannot run or fails and forgets the open slot.
/// Callers with an active room (`keep_up`) tell the room so its watcher retries
/// opening and remaking; callers that already run inside `ensure_open` or closing
/// stay quiet so the watcher does not spin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OnForget {
    Quiet,
    TellClosed,
}

/// Who sent an update: the user, and the agent they sent it through, if one.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sent<'a> {
    pub(super) user_id: &'a str,
    pub(super) agent: Option<ByAgent<'a>>,
}

/// An update as it was sent: its bytes, and who sent it.
#[derive(Debug, Clone, Copy)]
struct Sending<'a> {
    update: &'a [u8],
    by: Sent<'a>,
}

/// What the worker says the document holds after it took an update: what its repair
/// changed, and what the body shows that is logged by its rules.
#[derive(Debug, Clone, Copy)]
struct Shows<'a> {
    repair: Option<&'a [u8]>,
    files: &'a [String],
    board_views: u64,
}

impl Collab {
    /// Takes an update into the document of a held slot and logs it with what a repair
    /// deleted; a document whose log could not be written is closed, so that the next
    /// request opens it as it is stored. An update that ends the worker is put down to
    /// its sender ([`super::senders`]).
    pub(super) async fn take_in(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        epoch: i64,
        user_id: &str,
        update: &[u8],
    ) -> Result<Taken, Unanswered> {
        #[cfg(feature = "test-util")]
        let stall = self.stall_for(app, card_id);
        let request = |doc| {
            #[cfg(feature = "test-util")]
            if let Some(millis) = stall {
                self.stop_at_document(doc, millis);
            }
            Request::Take {
                doc,
                update: update.to_vec(),
            }
        };
        self.at_epoch(app, card_id, slot, epoch).await?;
        let answer = match self
            .ask_for(
                app,
                card_id,
                slot,
                request,
                AskedFor::Sender(user_id.into()),
            )
            .await
        {
            Err(refused @ (Unanswered::Refused(_) | Unanswered::TooManySteps(_))) => {
                self.remake_refused(app, card_id, slot, &refused).await;
                return Err(refused.into_error().into());
            }
            answered => answered?,
        };
        let by = Sent {
            user_id,
            agent: None,
        };
        self.record_taken(app, card_id, slot, epoch, Sending { update, by }, answer)
            .await
    }

    /// Adds nodes (`nodes`, the JSON of a list of a body's top-level nodes) after the
    /// last of the document of a held slot, as `by` through `sender` (the key its
    /// deaths are put down to, [`super::senders`]), and logs the update that added them
    /// as an editor's is logged, an agent's as sent through its token. Returns the
    /// update, for the editors.
    pub(super) async fn append_in(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        by: Sent<'_>,
        sender: &str,
        nodes: &[u8],
    ) -> Result<(Vec<u8>, i64, Taken), Unanswered> {
        self.ensure_open(app, card_id, slot).await?;
        let epoch = slot.open.as_ref().expect("the document is open").epoch;
        let request = |doc| Request::Append {
            doc,
            nodes: nodes.to_vec(),
        };
        let answer = match self
            .ask_for(
                app,
                card_id,
                slot,
                request,
                AskedFor::Sender(SenderOf {
                    key: sender,
                    owner: by.user_id,
                }),
            )
            .await
        {
            Err(refused @ (Unanswered::Refused(_) | Unanswered::TooManySteps(_))) => {
                self.remake_refused(app, card_id, slot, &refused).await;
                return Err(refused.into_error().into());
            }
            answered => answered?,
        };
        let Answer::Appended { update, taken } = answer else {
            return Err(unexpected(&answer).into());
        };
        let taken = self
            .record_taken(
                app,
                card_id,
                slot,
                epoch,
                Sending {
                    update: &update,
                    by,
                },
                *taken,
            )
            .await?;
        Ok((update, epoch, taken))
    }

    /// Keeps what the worker answered (`answer`) of an update it took (`sending`) into
    /// the document of a held slot at `epoch`: logs the update with what a repair
    /// deleted, and the document's numbers as they are now.
    async fn record_taken(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        epoch: i64,
        sending: Sending<'_>,
        answer: Answer,
    ) -> Result<Taken, Unanswered> {
        let user_id = sending.by.user_id;
        let Answer::Taken {
            repair,
            state_bytes,
            clients,
            changes,
            client_changes,
            steps_ahead,
            files,
            board_views,
            remake,
            fold,
        } = answer
        else {
            return Err(unexpected(&answer).into());
        };
        if super::place::still_at_epoch(slot, epoch).is_err() {
            // Made again while the update was asked (a worker that ended, and a card
            // written past the document): the new document took an update made against
            // the one before, which is not logged, so it is closed.
            self.forget(slot).await;
            return Err(super::refusals::out_of_step().into());
        }
        let seqs = self
            .log_taken(
                app,
                card_id,
                slot,
                sending,
                Shows {
                    repair: repair.as_deref(),
                    files: &files,
                    board_views,
                },
            )
            .await?;
        let open = slot.open.as_mut().expect("the document is open");
        let now = Instant::now();
        open.log_end = seqs.last().copied().unwrap_or(open.log_end);
        open.state_bytes = state_bytes;
        open.clients = clients;
        open.changes = changes;
        open.client_changes = client_changes;
        open.steps_ahead = steps_ahead;
        open.must_remake |= remake;
        open.wants_fold |= fold;
        user_id.clone_into(&mut open.last_writer);
        open.last_update = now;
        open.first_unwritten.get_or_insert(now);
        self.schedule_write(app, card_id, open);
        self.updated_by(slot, user_id);
        let remade = self.keep_up(app, card_id, slot).await;
        Ok(Taken {
            seq: seqs.first().copied().unwrap_or_default(),
            repair,
            remade,
        })
    }

    /// Logs an update that the worker took (`sending`), with its repair if any, noting
    /// its writer for versions and holding any new files it names.
    async fn log_taken(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        sending: Sending<'_>,
        shows: Shows<'_>,
    ) -> Result<Vec<i64>, AppError> {
        let Shows {
            repair,
            files,
            board_views,
        } = shows;
        let open = slot.open.as_ref().expect("the document is open");
        if board_views > 0 && !open.block_type.shows_board_views() {
            let refused = AppError::bad_request(BlockError::BoardViewNotAllowed)
                .with_reason(Reason::UpdateRefused);
            return Err(self.unlogged(app, card_id, slot, refused).await);
        }
        let Sending { update, by } = sending;
        let user_id = by.user_id;
        let mut entries: Vec<(&[u8], &str)> = vec![(update, user_id)];
        if let Some(repair) = repair {
            entries.push((repair, ""));
        }
        // Put down as having written since the newest version, unless they are: a
        // body kept first is by those put down before.
        let body_before = self.body_before_update(slot);
        let known = user_id.is_empty()
            || body_before == BodyBefore::Leave
                && slot
                    .open
                    .as_ref()
                    .is_some_and(|open| open.editors.iter().any(|editor| editor == user_id));
        let new_editors: &[&str] = if known { &[] } else { &[user_id] };
        let as_read = slot.open.as_ref().expect("the document is open").as_read();
        #[cfg(feature = "test-util")]
        self.paused_before_log().await;
        // An agent's update is logged as sent through its token: what it typed is the
        // agent's when the body is written and kept, whoever writes it.
        let store = match by.agent {
            Some(agent) => app.store().by_agent(agent),
            None => app.store().clone(),
        };
        let logged = store
            .append_body_updates(card_id, &entries, as_read, files, new_editors, body_before)
            .await;
        let seqs = match logged {
            Ok(seqs) => seqs,
            Err(error) => return Err(self.not_logged(app, card_id, slot, error).await),
        };
        if body_before == BodyBefore::Keep {
            // The store kept the body the card held, by those put down before.
            super::versions::kept(slot);
        }
        Ok(seqs)
    }

    /// Opens again, as it is stored and at once, a document that holds an update its
    /// worker took and the store did not log, so that what others typed is still
    /// written; what the update is refused with. So is a document another process
    /// wrote since it was read here, and its room is told: what its editors hold
    /// lacks what that one wrote.
    async fn not_logged(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        error: StoreError,
    ) -> AppError {
        self.forget_and_reopen(app, card_id, slot).await;
        match error {
            StoreError::InvalidBlock { .. } => AppError::bad_request(
                "the update names a file (of an image or a file block) the board or wiki \
                 does not have",
            )
            .with_reason(Reason::UpdateRefused),
            StoreError::DocumentWritten { .. } => {
                self.tell(app, card_id, DocChange::Reopened);
                error.into()
            }
            other => other.into(),
        }
    }

    /// Opens again, as it is stored and at once, a document whose worker took an update
    /// that is not logged for what it leaves in the body (`refused`, which it is
    /// refused with): a board view in a body that shows none.
    async fn unlogged(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
        refused: AppError,
    ) -> AppError {
        self.forget_and_reopen(app, card_id, slot).await;
        refused
    }

    /// Forgets the document its worker holds and opens it again as it is stored.
    async fn forget_and_reopen(&self, app: &App, card_id: &str, slot: &mut Held) {
        self.forget(slot).await;
        if let Err(reopened) = self.ensure_open(app, card_id, slot).await {
            tracing::warn!(%reopened, card_id, "cannot open a document again after an update that was not logged");
        }
    }

    /// Makes the document again from its body if its state is near its limit, it
    /// names many clients or one more client may leave it with many steps to read
    /// ([`OpenDoc::crowded`](super::place::OpenDoc::crowded)), and folds its log into
    /// its state if it is long, after writing the body to its card
    /// ([`Collab::write_now`]); whether it was made
    /// again, by itself or because its card was written past it. The
    /// update before is logged whatever happens here: what fails is logged, and tried
    /// again after a later update.
    async fn keep_up(&self, app: &App, card_id: &str, slot: &mut Held) -> bool {
        let Some(open) = slot.open.as_ref() else {
            return false;
        };
        let limit = self.inner.limits.state_bytes;
        if (open.grown_near_limit(limit) || open.crowded())
            && self
                .remake_and_tell(app, card_id, slot, OnForget::TellClosed)
                .await
        {
            return true;
        }
        let long = |slot: &Held| {
            slot.open.as_ref().is_some_and(|open| {
                !open.must_remake
                    && (open.wants_fold || open.log_end - open.state_seq >= FOLD_AFTER)
            })
        };
        // Not by a process that lost the lock of the server, as at closing.
        if !app.holds_server_lock() || !long(slot) {
            return false;
        }
        // The body first: the log says who sent which update, which is how a name in
        // the body is known to be somebody's doing, and a fold takes that away. A
        // body that cannot be written now is written later, by its last typist's
        // name alone.
        match self.write_or_replace(app, card_id, slot).await {
            Ok(true) => return true,
            Ok(false) => self.version_if_due(app, card_id, slot).await,
            Err(error) => {
                tracing::warn!(%error, card_id, "cannot write a card's body before its log is folded");
            }
        }
        if long(slot) {
            match self.fold(app, card_id, slot, OnForget::TellClosed).await {
                Ok(remade) => return remade,
                Err(error) => {
                    tracing::error!(%error, card_id, "cannot fold a document's log into its state");
                }
            }
        }
        false
    }
}
