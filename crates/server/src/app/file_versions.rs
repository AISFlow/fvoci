//! The versions kept of a board's file (`fvoci_store`'s `file_versions`), as the
//! board's readers are given them and as its editors write a new one: from an uploaded
//! file, or by going back to an older one.

use std::sync::Arc;
use std::time::Duration;

use fvoci_model::{ATTACHMENT_FILE_FIELD, ATTACHMENT_SIZE_FIELD};
use fvoci_model::{BlockPatch, BlockType, FileVersion, FileVersionDiff, JsonMap};
use fvoci_store::{
    BlockFilter, FileVersionText, KeptFileVersion, RestoredCopy, UnusableUpload, VersionAdded,
    VersionRestored, VersionSearchText,
};
use serde_json::Value;

use super::App;
use super::blocks::ChangeNotification;
use super::files::{FILE, StoredTextExtraction, stored_extension};
use crate::error::{AppError, OrMissing, Reason};
use crate::file_text::{ExtractedText, compute_line_diff, is_text_diffable_extension};

/// What a request misses that asks for a version a file has not, or has no more.
const VERSION: &str = "version";

/// Maximum concurrent file-version diff and lazy extraction runs per server process.
pub(super) const MAX_CONCURRENT_FILE_VERSION_DIFFS: usize = 4;

/// Maximum time a diff request waits for a concurrency permit before returning 503.
const DIFF_SEMAPHORE_WAIT: Duration = Duration::from_secs(3);

impl App {
    /// The versions kept of a file of a board, the newest first.
    ///
    /// # Errors
    ///
    /// Returns a not-found error if the board has no such file, and the store's error.
    pub async fn file_versions(
        &self,
        container_id: &str,
        file_id: &str,
    ) -> Result<Vec<FileVersion>, AppError> {
        Ok(self
            .kept_file_versions(container_id, file_id)
            .await?
            .into_iter()
            .map(described)
            .collect())
    }

    /// A version kept of a file of a board, with the place of its bytes.
    ///
    /// # Errors
    ///
    /// Returns a not-found error if the board has no such file or the file no such
    /// version (any more), and the store's error.
    pub(crate) async fn kept_file_version(
        &self,
        container_id: &str,
        file_id: &str,
        version: i64,
    ) -> Result<KeptFileVersion, AppError> {
        self.kept_file_versions(container_id, file_id)
            .await?
            .into_iter()
            .find(|kept| kept.version == version)
            .ok_or_else(|| AppError::not_found(VERSION))
    }

    /// Exposes the file-version diff concurrency semaphore for integration tests.
    #[cfg(feature = "test-util")]
    pub fn file_version_diff_permits(&self) -> Arc<tokio::sync::Semaphore> {
        Arc::clone(&self.inner.file_version_diffs)
    }

    /// Computes a bounded line-by-line plain-text diff between two kept versions of a file.
    ///
    /// For supported document formats (`.hwp`, `.hwpx`, `.docx`, `.doc`), if a requested
    /// version has `NULL` `search_text`, its stored object is lazily extracted within
    /// parser bounds and best-effort backfilled to the store (caching confirmed empty,
    /// encrypted, or corrupt documents as `""` so they are never re-read). Concurrency is
    /// bounded by a server-wide semaphore so burst requests cannot exhaust memory or CPU.
    ///
    /// # Errors
    ///
    /// Returns a not-found error if the container has no such file or either version is
    /// missing (or no longer kept), 503 if too many diffs are already running, and a
    /// server error if the store or diff worker fails.
    pub async fn diff_file_versions(
        &self,
        container_id: &str,
        file_id: &str,
        from_version: i64,
        to_version: i64,
    ) -> Result<FileVersionDiff, AppError> {
        let pair = self
            .store()
            .file_version_pair(container_id, file_id, from_version, to_version)
            .await
            .or_missing(VERSION)?;
        let supported = is_text_diffable_extension(&pair.extension)
            || pair
                .from
                .search_text
                .as_deref()
                .is_some_and(|t| !t.is_empty())
            || pair
                .to
                .search_text
                .as_deref()
                .is_some_and(|t| !t.is_empty());
        if !supported {
            return Ok(FileVersionDiff {
                from_version,
                to_version,
                supported: false,
                truncated: false,
                added_lines: 0,
                removed_lines: 0,
                hunks: Vec::new(),
            });
        }
        if from_version == to_version {
            return Ok(FileVersionDiff {
                from_version,
                to_version,
                supported: true,
                truncated: false,
                added_lines: 0,
                removed_lines: 0,
                hunks: Vec::new(),
            });
        }
        let permit = tokio::time::timeout(
            DIFF_SEMAPHORE_WAIT,
            Arc::clone(&self.inner.file_version_diffs).acquire_owned(),
        )
        .await
        .map_err(|_| {
            AppError::service_unavailable(
                "too many file version diffs are running; try again later",
            )
        })?
        .map_err(|_| AppError::service_unavailable("file version diff service is unavailable"))?;
        let from_resolved = self
            .resolve_version_text(container_id, file_id, &pair.extension, pair.from)
            .await;
        let to_resolved = self
            .resolve_version_text(container_id, file_id, &pair.extension, pair.to)
            .await;
        let source_truncated = from_resolved.truncated || to_resolved.truncated;
        let from_text = from_resolved.text;
        let to_text = to_resolved.text;
        let summary = tokio::task::spawn_blocking(move || {
            let result = compute_line_diff(&from_text, &to_text);
            drop(permit);
            result
        })
        .await
        .map_err(|error| {
            tracing::error!(%error, container_id, file_id, "file version diff worker failed");
            AppError::internal("file version diff failed")
        })?;
        Ok(FileVersionDiff {
            from_version,
            to_version,
            supported: true,
            truncated: summary.truncated || source_truncated,
            added_lines: summary.added_lines,
            removed_lines: summary.removed_lines,
            hunks: summary.hunks,
        })
    }

    /// Returns cached `search_text` and truncation state for `entry`, lazily extracting
    /// from object storage and best-effort backfilling only when `search_text` is `None`.
    async fn resolve_version_text(
        &self,
        container_id: &str,
        file_id: &str,
        extension: &str,
        entry: FileVersionText,
    ) -> ExtractedText {
        if let Some(text) = entry.search_text {
            return ExtractedText {
                text,
                truncated: entry.search_text_truncated,
            };
        }
        let Ok(size) = u64::try_from(entry.version.size) else {
            return ExtractedText::EMPTY;
        };
        let StoredTextExtraction::Completed(extracted) = self
            .extract_stored_file_text(&entry.version.path, extension, size)
            .await
        else {
            return ExtractedText::EMPTY;
        };
        if let Err(error) = self
            .store()
            .backfill_file_version_search_text(
                container_id,
                file_id,
                entry.version.version,
                &entry.version.path,
                VersionSearchText {
                    text: &extracted.text,
                    truncated: extracted.truncated,
                },
            )
            .await
        {
            tracing::warn!(
                %error,
                container_id,
                file_id,
                version = entry.version.version,
                "failed to backfill lazily extracted file version text"
            );
        }
        extracted
    }

    /// Writes the size of a file's newest version on the attachments of the board that
    /// give the file, as `user_id`; who listens to the board is told as of any change
    /// of a block. An attachment says the size it was made with, and a card shows that
    /// one and the viewer holds the file to its limit by it.
    ///
    /// The version is written by now, so nothing here fails the request: what could
    /// not be read or changed is logged, and the attachment says an older size until
    /// the next version is written. The size is read here and not taken from the
    /// write, so of two versions written close together the later one's is what is
    /// read; the block is still patched outside the write's lock.
    async fn resize_attachments(&self, container_id: &str, file_id: &str, user_id: &str) {
        let size = match self.file_record(container_id, file_id).await {
            Ok(Some(record)) => record.size,
            // Gone meanwhile, with its board or collected: nothing gives it any more.
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%error, container_id, file_id, "a file with a new version was not read");
                return;
            }
        };
        let attachments = BlockFilter {
            block_type: Some(BlockType::Attachment),
            ..BlockFilter::container(container_id)
        };
        let blocks = match self.store().get_blocks(&attachments).await {
            Ok(blocks) => blocks,
            Err(error) => {
                tracing::warn!(%error, container_id, "the attachments of a board were not read");
                return;
            }
        };
        let stale = blocks.iter().filter(|block| {
            let fields = &block.fields;
            fields.get(ATTACHMENT_FILE_FIELD).and_then(Value::as_str) == Some(file_id)
                && fields.get(ATTACHMENT_SIZE_FIELD).and_then(Value::as_i64) != Some(size)
        });
        for block in stale {
            let mut updated_fields = JsonMap::new();
            updated_fields.insert(ATTACHMENT_SIZE_FIELD.to_owned(), Value::from(size));
            let patch = BlockPatch {
                updated_fields,
                ..BlockPatch::default()
            };
            let patched = self
                .patch_block(&block.id, &patch, user_id, ChangeNotification::default())
                .await;
            if let Err(error) = patched {
                tracing::warn!(%error, block_id = %block.id, "an attachment keeps its file's older size");
            }
        }
    }

    async fn kept_file_versions(
        &self,
        container_id: &str,
        file_id: &str,
    ) -> Result<Vec<KeptFileVersion>, AppError> {
        self.store()
            .file_versions(container_id, file_id)
            .await
            .or_missing(FILE)
    }

    /// Makes the uploaded file `upload` of the board the new version of its file
    /// `file_id`, written by `user_id` from the version `base`. The upload is no file
    /// of its own after: its identifier names nothing.
    ///
    /// # Errors
    ///
    /// Returns a not-found error if the board has no such file; a conflict with the
    /// reason `file_version_stale` if the file's newest version is not `base` (the
    /// upload is left as it is); a bad request at `/fileId` for an upload that cannot
    /// become a version; and the store's error.
    pub async fn add_file_version(
        &self,
        container_id: &str,
        file_id: &str,
        base: i64,
        upload: &str,
        user_id: &str,
    ) -> Result<FileVersion, AppError> {
        let added = self
            .store()
            .add_file_version(container_id, file_id, base, upload, user_id)
            .await;
        match added.or_missing(FILE)? {
            VersionAdded::Written(kept) => {
                self.resize_attachments(container_id, file_id, user_id)
                    .await;
                Ok(described(kept))
            }
            VersionAdded::Stale { current } => Err(stale(base, current)),
            VersionAdded::Unusable(why) => {
                Err(AppError::bad_request(unusable(why)).with_pointer("/fileId"))
            }
        }
    }

    /// Takes a file of the board back to its version `version`, as `user_id`, from the
    /// version `base`: the bytes of the older version are copied, and the copy is the
    /// file's new version. A file whose newest version is the one asked for is left as
    /// it is.
    ///
    /// # Errors
    ///
    /// Returns a not-found error if the board has no such file or the file no such
    /// version (any more); a conflict with the reason `file_version_stale` if the
    /// file's newest version is not `base`; and a server error if the bytes cannot be
    /// copied or the version recorded.
    pub async fn restore_file_version(
        &self,
        container_id: &str,
        file_id: &str,
        version: i64,
        base: i64,
        user_id: &str,
    ) -> Result<FileVersion, AppError> {
        let kept = self.kept_file_versions(container_id, file_id).await?;
        let current = kept
            .iter()
            .find(|kept| kept.is_current)
            .ok_or_else(|| AppError::not_found(FILE))?;
        if current.version != base {
            return Err(stale(base, current.version));
        }
        let Some(source) = kept.iter().find(|kept| kept.version == version) else {
            return Err(AppError::not_found(VERSION));
        };
        if source.is_current {
            return Ok(described(source.clone()));
        }
        let size = u64::try_from(source.size).unwrap_or(0);
        self.check_org_storage_room(size).await?;
        let path = self.new_version_place(container_id).await?;
        let written = self
            .mark_place(&path)
            .await?
            .copy_from(&source.path, size)
            .await?;
        let extension = stored_extension(file_id);
        let extracted = self
            .extract_stored_file_text(written.path(), &extension, size)
            .await;
        let search_text = match &extracted {
            StoredTextExtraction::Completed(found) => Some(VersionSearchText {
                text: &found.text,
                truncated: found.truncated,
            }),
            StoredTextExtraction::TransientFailure => None,
        };
        let copy = RestoredCopy {
            from: version,
            path: written.path(),
            by: user_id,
            search_text,
        };
        let restored = self
            .store()
            .restore_file_version(container_id, file_id, base, copy)
            .await;
        match restored {
            Ok(VersionRestored::Written(kept)) => {
                written.settled_in_transaction();
                self.resize_attachments(container_id, file_id, user_id)
                    .await;
                Ok(described(kept))
            }
            Ok(VersionRestored::GivenUp) => {
                written.settled_in_transaction();
                Err(AppError::internal(
                    "the copy of the version was given up while it was written",
                ))
            }
            Ok(VersionRestored::Stale { current }) => {
                written.give_up().await;
                Err(stale(base, current))
            }
            Err(error) => {
                written.give_up().await;
                if error.is_not_found() {
                    Err(AppError::not_found(VERSION))
                } else {
                    Err(error.into())
                }
            }
        }
    }
}

/// A kept version as a reader is given it: without the place of its bytes.
fn described(kept: KeptFileVersion) -> FileVersion {
    FileVersion {
        version: kept.version,
        created_at: kept.created_at,
        created_by: kept.created_by,
        size: kept.size,
        is_current: kept.is_current,
        restored_from: kept.restored_from,
    }
}

/// The refusal of a write made from the version `base` of a file whose newest is
/// `current`.
fn stale(base: i64, current: i64) -> AppError {
    AppError::conflict(format_args!(
        "the file's newest version is {current}, not {base}"
    ))
    .with_reason(Reason::FileVersionStale)
}

/// What is said of an upload that cannot become a version.
fn unusable(why: UnusableUpload) -> &'static str {
    match why {
        UnusableUpload::Missing => "the board has no uploaded file of that identifier",
        UnusableUpload::SameFile => "a file is no new version of itself",
        UnusableUpload::OtherExtension => {
            "the uploaded file has another extension than the file it is to be a version of"
        }
        UnusableUpload::Shown => "the uploaded file is shown by a block",
        UnusableUpload::HasVersions => "the uploaded file has versions of its own",
    }
}
