//! Completing an upload: the file made from its parts in order, or the archive it
//! holds imported, and the session thrown away.

use std::path::Path;

use fvoci_model::{Upload, UploadPart, UploadPurpose};
use tokio::fs;

use super::super::doomed::Doomed;
use super::super::files::FilePlace;
use super::super::{App, Imported};
use super::{closed, join_parts, part_error, parts_reader, remove_dir_quietly};
use crate::auth::now_millis;
use crate::auth::secret::new_secret;
use crate::error::AppError;

impl App {
    /// Completes an upload: checks that every part is there, makes the file of the
    /// board from the parts in order, and throws the session away. Returns the file's
    /// identifier. The caller has checked again that the user may upload files to the
    /// board.
    ///
    /// # Errors
    ///
    /// Returns a bad request naming the parts that are missing, with the session left
    /// as it is; a conflict if the session is being completed or thrown away already;
    /// and a server error if the file cannot be made, with the session thrown away.
    pub async fn complete_upload(&self, upload: &Upload) -> Result<String, AppError> {
        if upload.purpose != UploadPurpose::File {
            return Err(AppError::bad_request(
                "the upload is of an archive; import it with importArchive",
            )
            .with_parameter("uploadId"));
        }
        // Before the session is closed, so that a missing part leaves it open.
        self.check_parts(upload).await?;
        let _turn = self.upload_turns().take(&upload.id).await;
        if !self.store().close_upload(&upload.id, now_millis()).await? {
            return Err(closed());
        }
        // Read again once closed: a part recorded in between replaced one read above,
        // and none is recorded now.
        let parts = match self.check_parts(upload).await {
            Ok(parts) => parts,
            Err(error) => {
                self.discard_in_turn(upload).await;
                return Err(error);
            }
        };
        if !upload.multipart_id.is_empty() {
            return self.complete_multipart(upload, &parts).await;
        }
        // The parts are moved out of the way first: a part that is still coming in, or an
        // abandonment, finds no directory to change under the completion.
        let directory = self.upload_dir(&upload.id);
        let working = directory.with_extension(format!("completing-{}", new_secret()));
        // An empty file has no part, and so no directory yet.
        let moved = match fs::create_dir_all(&directory).await {
            Ok(()) => fs::rename(&directory, &working).await,
            Err(error) => Err(error),
        };
        let saved = match moved {
            Ok(()) => self.save_parts(upload, &parts, &working).await,
            Err(error) => Err(part_error(&error)),
        };
        self.discard_in_turn(upload).await;
        remove_dir_quietly(&working).await;
        saved
    }

    /// Completes the multipart upload of a closed session in the object store, which
    /// makes the file at its place, and records the file.
    async fn complete_multipart(
        &self,
        upload: &Upload,
        parts: &[UploadPart],
    ) -> Result<String, AppError> {
        let size = u64::try_from(upload.size).unwrap_or_default();
        if let Err(error) = self.check_org_storage_room(size).await {
            self.discard_in_turn(upload).await;
            return Err(error);
        }
        let Some(files) = self.files().multipart() else {
            self.discard_in_turn(upload).await;
            return Err(AppError::internal(
                "the upload is in an object store that is not configured",
            ));
        };
        let part_ids = parts.iter().map(|part| part.part_id.clone()).collect();
        if let Err(error) = files
            .complete_multipart(&upload.path, &upload.multipart_id, part_ids)
            .await
        {
            // The completion may have taken effect with its answer lost: the object, which
            // has no record, goes with the session.
            self.discard_in_turn(upload).await;
            return Err(AppError::internal(format_args!(
                "the file could not be made from its parts: {error}"
            )));
        }
        // Recorded before the session is forgotten: a server that stops in between leaves
        // a closed session, which the clean-up throws away with the object if it has no
        // record.
        let place = FilePlace::at(&upload.path, &upload.name);
        let recorded = self.record_file(upload, place, size).await;
        // A record whose answer was lost may be there all the same.
        if recorded.is_err() && self.remove_if_unrecorded(upload).await.is_none() {
            // Left closed for the clean-up to look at again.
            return recorded;
        }
        // The upload is the file now, or gone: there is nothing left to abort.
        self.forget_upload(upload).await;
        recorded
    }

    /// Checks that every part of an upload was received with its size, and returns the
    /// parts by number.
    async fn check_parts(&self, upload: &Upload) -> Result<Vec<UploadPart>, AppError> {
        let parts = self.store().get_upload_parts(&upload.id).await?;
        let missing: Vec<i64> = (1..=upload.part_count())
            .filter(|number| {
                !parts.iter().any(|part| {
                    part.number == *number && Some(part.size) == upload.part_len(*number)
                })
            })
            .collect();
        if !missing.is_empty() {
            let shown: Vec<String> = missing.iter().take(20).map(i64::to_string).collect();
            let more = if missing.len() > shown.len() {
                ", …"
            } else {
                ""
            };
            return Err(AppError::bad_request(format_args!(
                "parts missing: {}{more}",
                shown.join(", ")
            )));
        }
        // By number, as the store reads them, and none but these: a part of another
        // number is refused before it is recorded.
        Ok(parts)
    }

    /// Makes the file of an upload from its parts in `directory`, which must be the size
    /// they were received with.
    async fn save_parts(
        &self,
        upload: &Upload,
        parts: &[UploadPart],
        directory: &Path,
    ) -> Result<String, AppError> {
        let mut reader = parts_reader(parts, directory).await?;
        self.save_upload(&mut reader, upload).await
    }

    /// Imports the archive of an upload into its workspace, as its user, and throws the
    /// upload away: checks that every part is there, joins them into one file on the
    /// local disk, and imports from that. The caller has checked again that the user may
    /// import into the workspace. Returns what the import left out.
    ///
    /// # Errors
    ///
    /// Returns a bad request for an upload of a file, or one that misses parts (left as
    /// it is); a conflict if it is being completed or thrown away already; and the
    /// errors of the import, with the upload thrown away.
    pub async fn import_upload(&self, upload: &Upload) -> Result<Imported, AppError> {
        let summary = self
            .import_upload_with_format(upload, super::super::ImportFormat::Fvoci)
            .await?;
        Ok(Imported {
            members_left_out: summary.members_left_out,
        })
    }

    /// Imports an upload in parts as `format` (`fvoci`, `trello`, or `notion`) into its
    /// workspace as its user, throwing the upload away once all parts are present.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`App::import_upload`] and [`App::import_external_archive`].
    pub async fn import_upload_with_format(
        &self,
        upload: &Upload,
        format: super::super::ImportFormat,
    ) -> Result<super::super::ImportSummary, AppError> {
        if upload.purpose != UploadPurpose::Import {
            return Err(AppError::bad_request(
                "the upload is of a file; complete it with completeUpload",
            )
            .with_field("uploadId"));
        }
        // Before the session is closed, so that a missing part leaves it open.
        self.check_parts(upload).await?;
        let turn = self.upload_turns().take(&upload.id).await;
        if !self.store().close_upload(&upload.id, now_millis()).await? {
            return Err(closed());
        }
        let parts = match self.check_parts(upload).await {
            Ok(parts) => parts,
            Err(error) => {
                self.discard_in_turn(upload).await;
                return Err(error);
            }
        };
        if let Err(error) = format.validate_upload(&upload.name, upload.size) {
            self.discard_in_turn(upload).await;
            return Err(error);
        }
        // Moved aside, as for a completion: the session's directory goes with it, the
        // archive stays until it is imported. A server that stops meanwhile leaves a
        // directory that is no session's, which the start-up sweep removes.
        let directory = self.upload_dir(&upload.id);
        // Removed however the import ends, also when its request is dropped meanwhile.
        let working =
            Doomed::directory(directory.with_extension(format!("importing-{}", new_secret())));
        let moved = match fs::create_dir_all(&directory).await {
            Ok(()) => fs::rename(&directory, working.path()).await,
            Err(error) => Err(error),
        };
        let archive = working.path().join("archive.fvoci");
        let joined = match moved {
            Ok(()) => join_parts(&parts, working.path(), &archive).await,
            Err(error) => Err(part_error(&error)),
        };
        self.discard_in_turn(upload).await;
        drop(turn);
        let imported = match joined {
            Ok(()) => {
                self.import_external_archive(
                    &archive,
                    format,
                    &upload.workspace_id,
                    &upload.user_id,
                )
                .await
            }
            Err(error) => Err(error),
        };
        working.remove().await;
        imported
    }
}
