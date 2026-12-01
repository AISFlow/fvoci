//! Receiving a part of an upload: read and checked as it comes, kept on the disk or
//! sent on to the bucket, and recorded.

use std::io;
use std::path::Path;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::Stream;
use fvoci_model::{Upload, UploadPart};
use fvoci_store::PartRecord;
use tokio::fs;

use super::super::App;
use super::{PartDigest, closed, part_error, receive_part, remove_quietly};
use crate::auth::now_millis;
use crate::auth::secret::new_secret;
use crate::error::AppError;

impl App {
    /// Receives part `number` of an upload from `body`, whose length the request
    /// declared as `length`, and records it, replacing what was received under that
    /// number before. The part is checked as it is read: its length against the part's
    /// size, its bytes against `digest`. A part that fails a check is not kept.
    ///
    /// # Errors
    ///
    /// Returns a bad request for a number the upload has no part of, a declared length
    /// other than the part's size, a body that is longer or shorter than that, or one
    /// whose digest differs; a conflict if the session was closed meanwhile; and a
    /// server error if the part cannot be written.
    pub async fn put_upload_part<E>(
        &self,
        upload: &Upload,
        number: i64,
        length: u64,
        digest: &PartDigest,
        body: impl Stream<Item = Result<Bytes, E>> + Unpin,
    ) -> Result<(), AppError>
    where
        E: std::fmt::Display,
    {
        let Some(size) = upload.part_len(number) else {
            return Err(AppError::bad_request(format_args!(
                "the upload has parts 1 to {}",
                upload.part_count()
            ))
            .with_parameter("partNumber"));
        };
        let size = u64::try_from(size).unwrap_or_default();
        if length != size {
            return Err(AppError::bad_request(format_args!(
                "part {number} has {size} bytes; the request declares {length}"
            )));
        }
        if upload.closed_at.is_some() {
            return Err(closed());
        }
        let _receiving = self
            .receiving_parts()
            .enter(&upload.user_id, &upload.id, number)
            .await?;

        let directory = self.upload_dir(&upload.id);
        fs::create_dir_all(&directory)
            .await
            .map_err(|error| part_error(&error))?;
        // Every part that comes in gets a file of its own, which the record names: a part
        // sent again, or a request that is late, never touches a file that is recorded.
        let name = format!("{number}.{}", new_secret());
        let file = directory.join(&name);
        if let Err(error) = receive_part(&file, size, digest, body).await {
            remove_quietly(&file).await;
            return Err(error);
        }
        if !upload.multipart_id.is_empty() {
            // The part was received at the client's pace on the disk; the memory and the
            // turn are held only while it goes to the bucket.
            // The directory stays for the other parts that come in; it goes with the
            // session.
            let sent = self.send_multipart_part(upload, number, size, &file).await;
            remove_quietly(&file).await;
            return sent;
        }
        let record = self
            .store()
            .put_upload_part(
                &upload.id,
                &UploadPart {
                    number,
                    size: i64::try_from(size).unwrap_or(i64::MAX),
                    part_id: name,
                },
            )
            .await;
        match record {
            Ok(PartRecord::Recorded { replaced }) => {
                if let Some(replaced) = replaced.filter(|replaced| !replaced.is_empty()) {
                    remove_quietly(&directory.join(replaced)).await;
                }
                Ok(())
            }
            Ok(PartRecord::Closed) => {
                // The session was closed while the part came in. Whoever closed it owns
                // the directory, or has moved it away and this request made it again.
                remove_quietly(&file).await;
                if let Err(error) = fs::remove_dir(&directory).await {
                    // Not empty: what is left is the closer's, or another late part's.
                    tracing::debug!(%error, "the directory of a closed upload is left");
                }
                Err(closed())
            }
            Err(error) => {
                remove_quietly(&file).await;
                Err(error.into())
            }
        }
    }

    /// Sends a part of a multipart upload, received and checked in `file`, to the object
    /// store, where it replaces what was sent under its number, and records it.
    async fn send_multipart_part(
        &self,
        upload: &Upload,
        number: i64,
        size: u64,
        file: &Path,
    ) -> Result<(), AppError> {
        let Some(files) = self.files().multipart() else {
            return Err(AppError::internal(
                "the upload is in an object store that is not configured",
            ));
        };
        // The turn first: a part waiting for it holds no memory.
        let _turn = self.upload_turns().take(&upload.id).await;
        // Checked in the turn: a session closed meanwhile takes nothing more.
        self.check_open(upload).await?;
        let kib = u32::try_from(size.div_ceil(1024))
            .expect("a part is at most 5 GiB, checked when the server starts");
        let _memory = Arc::clone(self.part_memory())
            .acquire_many_owned(kib)
            .await
            .map_err(|_| AppError::internal("the memory for parts is closed"))?;
        let bytes = fs::read(file).await.map_err(|error| {
            // The session's directory went with it while the part came in.
            if error.kind() == io::ErrorKind::NotFound {
                closed()
            } else {
                part_error(&error)
            }
        })?;
        let bytes = Bytes::from(bytes);
        // Numbers start at 1, the object store's indexes at 0.
        let index = usize::try_from(number.saturating_sub(1)).unwrap_or_default();
        let part_id = match files
            .put_part(&upload.path, &upload.multipart_id, index, vec![bytes])
            .await
        {
            Ok(part_id) => part_id,
            Err(error) => {
                // The bucket may have taken it with its answer lost.
                self.forget_part(upload, number).await;
                return Err(AppError::internal(format_args!(
                    "the part could not be stored in the files storage: {error}"
                )));
            }
        };
        let part = UploadPart {
            number,
            size: i64::try_from(size).unwrap_or(i64::MAX),
            part_id,
        };
        match self.store().put_upload_part(&upload.id, &part).await {
            Ok(PartRecord::Recorded { .. }) => Ok(()),
            // Not in the turn, which closes it in its turn; left as an answer all the same.
            Ok(PartRecord::Closed) => Err(closed()),
            Err(error) => {
                self.forget_part(upload, number).await;
                Err(error.into())
            }
        }
    }

    /// Forgets the record of a part when the bucket may hold another part under its
    /// number, so that the number is sent again.
    async fn forget_part(&self, upload: &Upload, number: i64) {
        if let Err(error) = self.store().delete_upload_part(&upload.id, number).await {
            tracing::error!(%error, "the record of a part the bucket may have replaced could not be removed");
        }
    }

    /// Checks that a session is still open: a conflict if it was closed or has gone, as by
    /// a completion, an abandonment or the clean-up.
    async fn check_open(&self, upload: &Upload) -> Result<(), AppError> {
        match self
            .store()
            .get_upload(&upload.id, &upload.user_id, now_millis())
            .await
        {
            Ok(current) if current.closed_at.is_none() => Ok(()),
            Ok(_) => Err(closed()),
            Err(error) if error.is_not_found() => Err(closed()),
            Err(error) => Err(error.into()),
        }
    }
}
