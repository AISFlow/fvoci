//! Opening a session of an upload: its checks of the name, the size and what the user
//! and the server hold back already, and the multipart upload of S3 it starts.

use fvoci_model::{Upload, UploadPurpose, new_id};
use unicode_normalization::UnicodeNormalization as _;

use super::super::App;
use super::{FileToUpload, MAX_OPEN_UPLOADS, UPLOAD_LIFETIME_MILLIS, file_to_upload};
use crate::auth::now_millis;
use crate::error::{AppError, Reason};
use crate::storage::S3Files;

impl App {
    /// Opens a session for `user_id` to upload a file to `container_id`. The caller has
    /// checked that the user may upload files to the board.
    ///
    /// # Errors
    ///
    /// Returns a bad request for an empty or too long name, a negative size or a content
    /// type that is too long; a 413 with the reason `file_too_large` for a file larger than
    /// `max_file_bytes`; a 429 if the user has [`MAX_OPEN_UPLOADS`] sessions open, or the
    /// open sessions would hold back more bytes than the user's share (twice the largest
    /// upload, a file or an archive) or the server's (`max_pending_upload_bytes`); and
    /// the store's error.
    pub async fn create_upload(
        &self,
        user_id: &str,
        container_id: &str,
        new: FileToUpload,
    ) -> Result<Upload, AppError> {
        self.open_upload(user_id, UploadPurpose::File, container_id, new)
            .await
    }

    /// Opens a session for `user_id` to upload an archive to import into `workspace_id`.
    /// Its parts are kept on the local disk whatever the file storage: the import reads the
    /// archive at random. The caller has checked that the user may import into the
    /// workspace.
    ///
    /// # Errors
    ///
    /// Those of [`App::create_upload`], with a 413 with the reason `archive_too_large`
    /// for an archive larger than `max_import_bytes`.
    pub async fn create_import_upload(
        &self,
        user_id: &str,
        workspace_id: &str,
        new: FileToUpload,
    ) -> Result<Upload, AppError> {
        self.open_upload(user_id, UploadPurpose::Import, workspace_id, new)
            .await
    }

    /// Opens a session for a purpose, to a board (a file) or a workspace (an import).
    async fn open_upload(
        &self,
        user_id: &str,
        purpose: UploadPurpose,
        target: &str,
        mut new: FileToUpload,
    ) -> Result<Upload, AppError> {
        // Normalize macOS NFD filenames before checking the 255-char ceiling so
        // 100-syllable Korean names don't inflate past the limit or persist as NFD.
        new.name = new.name.nfc().collect();
        new.check()?;
        let limit = match purpose {
            UploadPurpose::File => self.limits().largest_file,
            UploadPurpose::Import => self.limits().largest_import,
        };
        // Checked above: the size is no less than zero.
        if new.size.unsigned_abs() > limit.get() {
            return Err(file_to_upload::too_large(purpose, limit));
        }

        // One server serves a database (`docs/configuration.md`): a lock in it is
        // enough to keep the check and the insertion together.
        let turn = self.opening_upload_turn().await;
        if purpose == UploadPurpose::File {
            self.check_org_storage_room(u64::try_from(new.size).unwrap_or(0))
                .await?;
        }
        let now = now_millis();
        let usage = self.store().upload_usage(user_id, now).await?;
        if usage.user_sessions >= MAX_OPEN_UPLOADS {
            return Err(AppError::limited(
                format_args!("{MAX_OPEN_UPLOADS} uploads are open; complete or abandon one first"),
                Reason::TooManyUploads,
            ));
        }
        let user_share = self.limits().open_upload_bytes_of_a_user();
        if usage.user_bytes.saturating_add(new.size) > user_share {
            return Err(AppError::limited(
                format_args!(
                    "the open uploads would hold back more than {user_share} bytes; \
                     complete or abandon one first"
                ),
                Reason::UploadsPending,
            ));
        }
        let server_share =
            i64::try_from(self.config().max_pending_upload_bytes).unwrap_or(i64::MAX);
        if usage.server_bytes.saturating_add(new.size) > server_share {
            return Err(AppError::limited(
                "the server holds back as many bytes of uploads as it may; try again later",
                Reason::ServerUploadsPending,
            ));
        }
        let part_size = i64::try_from(self.config().upload_part_bytes).unwrap_or(i64::MAX);
        // An empty file has no part to send: its parts, none, are on the disk, as an archive's.
        let multipart = self
            .files()
            .multipart()
            .filter(|_| new.size > 0 && purpose == UploadPurpose::File);
        let path = match multipart {
            Some(_) => self.new_file_place(target, &new.name).await?.path,
            None => String::new(),
        };
        let (container_id, workspace_id) = match purpose {
            UploadPurpose::File => (target.to_owned(), String::new()),
            UploadPurpose::Import => (String::new(), target.to_owned()),
        };
        let upload = Upload {
            id: new_id(),
            user_id: user_id.to_owned(),
            purpose,
            container_id,
            workspace_id,
            name: new.name,
            size: new.size,
            content_type: new.content_type,
            part_size,
            created_at: now,
            expires_at: now.saturating_add(UPLOAD_LIFETIME_MILLIS),
            closed_at: None,
            multipart_id: String::new(),
            path,
        };
        self.store().create_upload(&upload).await?;
        drop(turn);
        match multipart {
            Some(files) => self.start_multipart(upload, files).await,
            None => Ok(upload),
        }
    }

    /// Starts the multipart upload of a session in the object store and records it. Done
    /// once the session is stored, out of the turn of opening: the object store may be
    /// slow to answer, and the session holds its place in the limits meanwhile. A session
    /// that cannot be started is thrown away.
    async fn start_multipart(
        &self,
        mut upload: Upload,
        files: &S3Files,
    ) -> Result<Upload, AppError> {
        let multipart_id = match files.create_multipart(&upload.path).await {
            Ok(multipart_id) => multipart_id,
            Err(error) => {
                self.discard_upload(&upload).await;
                return Err(AppError::internal(format_args!(
                    "the upload could not be started in the files storage: {error}"
                )));
            }
        };
        upload.multipart_id = multipart_id;
        let recorded = self
            .store()
            .set_upload_multipart(&upload.id, &upload.multipart_id)
            .await;
        match recorded {
            Ok(true) => Ok(upload),
            Ok(false) => {
                self.discard_upload(&upload).await;
                Err(AppError::internal("the upload went away as it was started"))
            }
            Err(error) => {
                self.discard_upload(&upload).await;
                Err(error.into())
            }
        }
    }
}
