//! Uploads in parts.
//!
//! A user opens a session for a file of a board, sends the file in numbered parts of a
//! size the server sets, and completes the session, which makes the file. Nothing of the
//! parts is a file before.
//!
//! With the local file storage, the parts are kept on the local disk under the temporary
//! directory, `uploads/<session>/`, each in a file of its own that the record of the
//! part names (`<number>.<random>`), until the session is completed or thrown away. With
//! S3, a session that has bytes to send is a multipart upload of the object store, made
//! at the file's final place when the session is opened: each part is received into a
//! file of that directory and checked as on the local disk, then sent to the bucket and
//! the file removed, and the record of the part names the object store's identifier of
//! it.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use fvoci_model::{Upload, UploadPart};
use tokio::fs;
use tokio::sync::{OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};

use super::App;
use crate::auth::now_millis;
use crate::error::{AppError, OrMissing};

/// How long a session lasts after it is opened.
pub const UPLOAD_LIFETIME_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// How many sessions one user may have open at once.
pub const MAX_OPEN_UPLOADS: i64 = 8;

/// How long a closed session that is still there is left to whoever closed it before
/// the clean-up throws it away: a completion takes far less, and one that takes this
/// long has failed with the server.
pub const CLOSED_UPLOAD_GRACE_MILLIS: i64 = 60 * 60 * 1000;

/// The longest file name a session takes, in characters.
pub const MAX_UPLOAD_NAME_CHARS: usize = 255;

/// How many parts of the configured size the uploads to the object store hold in memory
/// at once, while each is read from its file and sent to the bucket. A part that would
/// take more waits on the disk until the memory is there.
pub const PARTS_IN_MEMORY: u64 = 8;

/// Maximum concurrent part streams received on local disk for one user at a time.
pub(super) const MAX_RECEIVING_PARTS_PER_USER: usize = 8;

/// Maximum idle gap between incoming body chunks while receiving an upload.
pub(crate) const PART_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// What a refusal says a session is that is not there: none of that identifier, another
/// user's, or one that has ended.
const UPLOAD: &str = "upload";

/// The SHA-256 digest of a part, as the client sent it.
pub type PartDigest = [u8; 32];

/// What a clean-up of the upload sessions did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CleanedUp {
    /// The sessions thrown away.
    pub removed: usize,
    /// The sessions that could not wholly be thrown away.
    pub left: usize,
}

/// The memory of [`PARTS_IN_MEMORY`] parts of `part_bytes`, in KiB.
pub(crate) fn part_memory_kib(part_bytes: u64) -> usize {
    let kib = part_bytes.div_ceil(1024).saturating_mul(PARTS_IN_MEMORY);
    usize::try_from(kib)
        .unwrap_or(usize::MAX)
        .min(Semaphore::MAX_PERMITS)
}

/// A turn for each session. A part of an upload to the object store is checked against
/// its session, sent to the bucket and recorded in the session's turn, and the session is
/// closed and completed, abandoned or thrown away in it: what the bucket holds under a
/// number is the part recorded under it, and nothing reaches the bucket once the session
/// is closed. The object store keeps one part to a number, where the local disk keeps a
/// file to each part that comes in. Kept in the server's memory: one server serves a
/// database (`docs/configuration.md`). A turn is there while someone holds or waits for
/// it, and no longer.
#[derive(Debug, Default)]
pub(crate) struct UploadTurns(Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl UploadTurns {
    /// Waits for the turn of a session.
    async fn take(&self, upload_id: &str) -> Turn<'_> {
        let turn = {
            let mut turns = self.0.lock().expect("the upload turns are not poisoned");
            Arc::clone(turns.entry(upload_id.to_owned()).or_default())
        };
        Turn {
            turns: self,
            upload_id: upload_id.to_owned(),
            guard: Some(turn.lock_owned().await),
        }
    }
}

/// The turn of a session, which is given up when this is dropped. The guard is an
/// `Option` only so that the drop can look at the count while it still holds it.
#[derive(Debug)]
struct Turn<'turns> {
    turns: &'turns UploadTurns,
    upload_id: String,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let Some(guard) = self.guard.take() else {
            return;
        };
        let mut turns = self
            .turns
            .0
            .lock()
            .expect("the upload turns are not poisoned");
        // The map's and this one: nobody else holds or waits for the turn, and nobody
        // can start to while the map is locked.
        if Arc::strong_count(OwnedMutexGuard::mutex(&guard)) == 2 {
            turns.remove(&self.upload_id);
        }
        drop(guard);
    }
}

/// Guards in-flight `putUploadPart` streams so two requests never stream the same
/// `(upload_id, part_number)` concurrently (`409 Conflict`) and one user holds at most
/// [`MAX_RECEIVING_PARTS_PER_USER`] active part receivers at once.
#[derive(Debug, Default)]
pub(crate) struct ReceivingParts {
    active: Mutex<HashSet<(String, i64)>>,
    per_user: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl ReceivingParts {
    async fn enter(
        &self,
        user_id: &str,
        upload_id: &str,
        number: i64,
    ) -> Result<Receiving<'_>, AppError> {
        let key = (upload_id.to_owned(), number);
        {
            let mut active = self.active.lock().expect("receiving parts lock poisoned");
            if !active.insert(key.clone()) {
                return Err(AppError::conflict(format_args!(
                    "part {number} of the upload is already being received"
                )));
            }
        }
        let part_guard = ActivePart {
            parts: self,
            key: Some(key),
        };
        let semaphore = {
            let mut per_user = self.per_user.lock().expect("receiving users lock poisoned");
            Arc::clone(
                per_user
                    .entry(user_id.to_owned())
                    .or_insert_with(|| Arc::new(Semaphore::new(MAX_RECEIVING_PARTS_PER_USER))),
            )
        };
        let permit = Arc::clone(&semaphore)
            .acquire_owned()
            .await
            .map_err(|_| AppError::internal("receiving part semaphore closed"))?;
        Ok(Receiving {
            _part: part_guard,
            parts: self,
            user_id: user_id.to_owned(),
            semaphore,
            permit: Some(permit),
        })
    }
}

struct ActivePart<'a> {
    parts: &'a ReceivingParts,
    key: Option<(String, i64)>,
}

impl Drop for ActivePart<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.parts
                .active
                .lock()
                .expect("receiving parts lock poisoned")
                .remove(&key);
        }
    }
}

struct Receiving<'a> {
    _part: ActivePart<'a>,
    parts: &'a ReceivingParts,
    user_id: String,
    semaphore: Arc<Semaphore>,
    permit: Option<OwnedSemaphorePermit>,
}

impl Drop for Receiving<'_> {
    fn drop(&mut self) {
        let Some(permit) = self.permit.take() else {
            return;
        };
        drop(permit);
        let mut per_user = self
            .parts
            .per_user
            .lock()
            .expect("receiving users lock poisoned");
        // Map entry + `self.semaphore` = 2 strong refs when nobody else holds or waits.
        if Arc::strong_count(&self.semaphore) == 2
            && self.semaphore.available_permits() == MAX_RECEIVING_PARTS_PER_USER
        {
            per_user.remove(&self.user_id);
        }
    }
}

impl App {
    /// Returns the user's session and the parts it has received.
    ///
    /// # Errors
    ///
    /// Returns a not-found error if the user has no such session that is still going:
    /// none of that identifier, another user's, or one that has ended. And the store's
    /// error.
    pub async fn upload(
        &self,
        upload_id: &str,
        user_id: &str,
    ) -> Result<(Upload, Vec<UploadPart>), AppError> {
        let upload = self
            .store()
            .get_upload(upload_id, user_id, now_millis())
            .await
            .or_missing(UPLOAD)?;
        let parts = self.store().get_upload_parts(&upload.id).await?;
        Ok((upload, parts))
    }

    /// Abandons a session at the request of its user, and throws it away.
    ///
    /// # Errors
    ///
    /// Returns a conflict if the session is being completed or thrown away already, and
    /// the store's error.
    pub async fn abandon_upload(&self, upload: &Upload) -> Result<(), AppError> {
        let _turn = self.upload_turns().take(&upload.id).await;
        if !self.store().close_upload(&upload.id, now_millis()).await? {
            return Err(closed());
        }
        self.discard_in_turn(upload).await;
        Ok(())
    }

    /// Throws a session away: its record, and the parts on the disk or in the object
    /// store. What is gone already is left gone; what cannot be removed is logged, and
    /// found again by the clean-up of the temporary directory, or by the bucket's rule
    /// for incomplete multipart uploads (`docs/fvoci-cdn.md`). Returns whether all of it
    /// went: false if something was logged.
    pub async fn discard_upload(&self, upload: &Upload) -> bool {
        let _turn = self.upload_turns().take(&upload.id).await;
        self.discard_in_turn(upload).await
    }

    /// [`App::discard_upload`] in the session's turn, which the caller holds.
    async fn discard_in_turn(&self, upload: &Upload) -> bool {
        let mut settled = true;
        // Closed first: a part still coming in is refused rather than recorded.
        if let Err(error) = self.store().close_upload(&upload.id, now_millis()).await {
            tracing::warn!(%error, "an upload could not be closed before it was thrown away");
            settled = false;
        }
        if !upload.multipart_id.is_empty()
            && let Some(files) = self.files().multipart()
            && let Err(error) = files
                .abort_multipart(&upload.path, &upload.multipart_id)
                .await
        {
            tracing::warn!(%error, "the parts of an upload could not be thrown away in the files storage");
            settled = false;
        }
        if !upload.multipart_id.is_empty() {
            match self.remove_if_unrecorded(upload).await {
                // Left closed for the clean-up to look at again, once its grace is over.
                None => return false,
                Some(removed) => settled &= removed,
            }
        }
        self.forget_upload(upload).await && settled
    }

    /// Removes the object at the place of a multipart upload unless something of any
    /// organization holds it (`Store::held_objects`): a completion that took effect
    /// without its record, as when the answer was lost, leaves an object nothing gives
    /// out. Doomed first, it is removed by the housekeeping if not now. Returns `None`
    /// if that is not settled (the holds or the doom failed); else whether it went now.
    async fn remove_if_unrecorded(&self, upload: &Upload) -> Option<bool> {
        let paths = [upload.path.as_str()];
        match self.store().held_objects(&paths, Some(&upload.id)).await {
            Ok(held) if !held.is_empty() => Some(true),
            Ok(_) => match self.store().doom_unrecorded(&paths).await {
                Ok(_) => Some(self.remove_doomed_now(&upload.path).await),
                Err(error) => {
                    tracing::warn!(%error, "an uploaded file without a record could not be doomed");
                    None
                }
            },
            Err(error) => {
                tracing::warn!(%error, "whether an uploaded file has a record could not be read");
                None
            }
        }
    }

    /// Removes the record of a closed session and its directory of parts. Returns
    /// whether both went.
    async fn forget_upload(&self, upload: &Upload) -> bool {
        let forgotten = match self.store().delete_upload(&upload.id).await {
            Ok(()) => true,
            Err(error) => {
                tracing::error!(%error, "the record of an upload could not be removed");
                false
            }
        };
        let removed = remove_dir_quietly(&self.upload_dir(&upload.id)).await;
        forgotten && removed
    }

    /// Throws away the sessions that have ended at `now`, and those closed for longer
    /// than [`CLOSED_UPLOAD_GRACE_MILLIS`] that are still there. Returns how many went,
    /// and how many could not wholly go (logged; the next clean-up finds them again).
    ///
    /// # Errors
    ///
    /// Returns a 503 error if this process does not hold the lock of the server, and
    /// the store's error if the sessions cannot be read.
    pub async fn clean_up_uploads(&self, now: i64) -> Result<CleanedUp, AppError> {
        self.require_server_lock()?;
        let uploads = self
            .store()
            .uploads_to_clean_up(now, now.saturating_sub(CLOSED_UPLOAD_GRACE_MILLIS))
            .await?;
        let mut cleaned = CleanedUp::default();
        for upload in &uploads {
            // A server that lost its lock leaves the rest to the next.
            self.require_server_lock()?;
            if self.discard_upload(upload).await {
                cleaned.removed += 1;
            } else {
                cleaned.left += 1;
            }
        }
        Ok(cleaned)
    }

    /// The directory that holds the parts of an upload.
    pub(crate) fn upload_dir(&self, upload_id: &str) -> PathBuf {
        self.config().tmp_dir().join("uploads").join(upload_id)
    }
}

mod completing;
mod file_to_upload;
mod opening;
mod parts_io;
mod receiving;

pub use file_to_upload::FileToUpload;
use parts_io::{
    closed, join_parts, part_error, parts_reader, receive_part, remove_dir_quietly, remove_quietly,
};
