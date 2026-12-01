//! Writing the body of a document to its card: at once, or by a task when it is due,
//! and told to the card's listeners and the webhooks when it changed.

use fvoci_model::Body;
use fvoci_store::{Projection, StoreError, body_digest};
use serde_json::Value;
use tokio::time::{Instant, sleep_until};

use super::super::open::unexpected;
use super::super::place::{Held, OpenDoc};
use super::super::{Collab, WRITE_QUIET};
use crate::app::{App, Changes};
use crate::collab_worker::wire::{Answer, Request};
use crate::error::AppError;

/// How many times the body of a document is written to a card that keeps changing
/// meanwhile (its title, its fields) before the write is given up for now.
const PROJECTION_TRIES: u32 = 3;

impl Collab {
    /// Writes the body of the document to its card, if the card does not hold it yet:
    /// as the last writer changed it, with what any change of a body brings (its text,
    /// task counts, the files it shows), and told to the card's listeners and the
    /// webhooks. A body that is the card's already is only marked as written.
    ///
    /// A card whose body is no longer the one the document last matched was written
    /// past the document, whole: that body is not written over; the document is made
    /// again from it ([`DocChange::Replaced`](super::super::DocChange::Replaced)), and
    /// the updates the card did not hold are gone with the document before.
    ///
    /// The body the card then holds is kept as a version if one is due
    /// ([`Collab::version_if_due`]).
    pub(in crate::collab) async fn write_now(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
    ) -> Result<(), AppError> {
        self.write_or_replace(app, card_id, slot).await?;
        self.version_if_due(app, card_id, slot).await;
        Ok(())
    }

    /// As [`Collab::write_now`], keeping no version; whether the card was written past
    /// the document, and the document was made again from it.
    pub(in crate::collab) async fn write_or_replace(
        &self,
        app: &App,
        card_id: &str,
        slot: &mut Held,
    ) -> Result<bool, AppError> {
        let Some(open) = slot.open.as_ref() else {
            return Ok(false);
        };
        if open.written_seq >= open.log_end {
            return Ok(false);
        }
        let held = app.store().get_block(card_id).await?;
        if body_digest(held.body.as_ref()) != open.body_digest {
            self.replaced(app, card_id, slot, held.body.as_ref())
                .await?;
            return Ok(true);
        }
        let json = match self.ask(app, card_id, slot, Request::Body).await? {
            Answer::Body(json) => json,
            other => return Err(unexpected(&other)),
        };
        let body = match json {
            None => None,
            Some(json) => {
                let value: Value = serde_json::from_slice(&json).map_err(AppError::internal)?;
                // The worker's body is held to the allowlist again here, by the server.
                Body::parse(value).map_err(AppError::internal)?
            }
        };
        let digest = body_digest(body.as_ref());
        let open = slot.open.as_ref().expect("the document is open");
        let through = open.log_end;
        let changed = digest != open.body_digest;
        let last_writer = open.last_writer.clone();
        let as_read = open.as_read();
        let mut read_at = held.updated_at;
        #[cfg(feature = "test-util")]
        self.paused_before_projection().await;
        let mut tries = 0;
        loop {
            let projected = app
                .store()
                .project_body(
                    card_id,
                    if changed {
                        Projection::Written {
                            body: body.clone(),
                            read_at,
                        }
                    } else {
                        Projection::Held
                    },
                    through,
                    &digest,
                    &last_writer,
                    as_read,
                )
                .await;
            if let Err(error @ StoreError::DocumentWritten { .. }) = projected {
                self.written_past(app, card_id, slot).await;
                return Err(error.into());
            }
            let Err(StoreError::Stale { .. }) = projected else {
                projected?;
                break;
            };
            // The card changed since it was read: its body was written past the
            // document, or something else of it was (a title), and the body is written
            // again with the card as it is now.
            let held = app.store().get_block(card_id).await?;
            let open = slot.open.as_ref().expect("the document is open");
            if body_digest(held.body.as_ref()) != open.body_digest {
                self.replaced(app, card_id, slot, held.body.as_ref())
                    .await?;
                return Ok(true);
            }
            tries += 1;
            if tries >= PROJECTION_TRIES {
                return Err(AppError::conflict(
                    "the card kept changing while the body of its document was written to it",
                ));
            }
            read_at = held.updated_at;
        }
        let open = slot.open.as_mut().expect("the document is open");
        open.written_seq = through;
        open.body_digest = digest;
        open.first_unwritten = None;
        if changed {
            announce(app, card_id).await;
        }
        Ok(false)
    }

    /// Has a task write the body of the document when it is due ([`OpenDoc::write_at`]),
    /// unless one waits to already.
    pub(in crate::collab) fn schedule_write(&self, app: &App, card_id: &str, open: &mut OpenDoc) {
        if open.writing_scheduled {
            return;
        }
        #[cfg(feature = "test-util")]
        if self
            .inner
            .due_writes_left
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        open.writing_scheduled = true;
        let collab = self.clone();
        let app_of_task = app.clone();
        let card_id = card_id.to_owned();
        app.spawn_background(async move {
            collab.write_when_due(&app_of_task, &card_id).await;
        });
    }

    /// Waits until the body of a document is due to be written, and writes it.
    async fn write_when_due(&self, app: &App, card_id: &str) {
        loop {
            let due = {
                let Some(container_id) = self.existing_slot_container_id(app, card_id) else {
                    return;
                };
                let _gate = self.reading(app.store().tenant(), &container_id).await;
                let Some(mut slot) = self.existing_slot(app, card_id).await else {
                    return;
                };
                let Some(open) = slot.open.as_mut() else {
                    return;
                };
                let Some(due) = open.write_at() else {
                    open.writing_scheduled = false;
                    return;
                };
                due
            };
            sleep_until(due).await;
            let Some(container_id) = self.existing_slot_container_id(app, card_id) else {
                return;
            };
            let _gate = self.reading(app.store().tenant(), &container_id).await;
            let Some(mut slot) = self.existing_slot(app, card_id).await else {
                return;
            };
            if slot
                .open
                .as_ref()
                .and_then(OpenDoc::write_at)
                .is_some_and(|due| due > Instant::now())
            {
                continue;
            }
            if let Err(error) = self.write_now(app, card_id, &mut slot).await {
                tracing::error!(%error, card_id, "cannot write a card's body from its document");
                if error.is_not_found() {
                    // The card went (to the trash): its document waits in the store
                    // for the card to come back.
                    self.forget(&mut slot).await;
                    self.retire(&mut slot);
                    return;
                }
                // Tried again a little later, whether or not anyone types.
                if let Some(open) = slot.open.as_mut() {
                    open.retry_at = Some(Instant::now() + WRITE_QUIET);
                }
                continue;
            }
            if let Some(open) = slot.open.as_mut() {
                open.retry_at = None;
                open.writing_scheduled = false;
            }
            return;
        }
    }
}

/// Tells the card's listeners and the webhooks that its body changed, in the
/// background, as a patch of the card does. The card is read as a list reads it: the
/// summary of the body that was just stored comes from what the store worked out of it
/// then, and the body, which may be megabytes, is read again only for a webhook.
async fn announce(app: &App, card_id: &str) {
    let announced = async {
        let listed = app.store().get_listed_block(card_id).await?;
        let container = app
            .store()
            .get_container(&listed.block.container_id)
            .await?;
        Ok::<_, fvoci_store::StoreError>((listed, container))
    };
    let (listed, container) = match announced.await {
        Ok(read) => read,
        Err(error) => {
            tracing::error!(%error, card_id, "cannot read a card whose body was written to tell of it");
            return;
        }
    };
    app.tell(Changes::in_workspace(&container.workspace_id).summarized(listed));
}
