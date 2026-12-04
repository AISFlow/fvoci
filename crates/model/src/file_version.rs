//! The versions kept of a file.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A version kept of a file: the bytes the file had, when they were written and by
/// whom.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileVersion {
    /// The place of the version among the file's, counted from 1. The server keeps the
    /// newest ones: the lowest numbers go as new versions come.
    pub version: i64,
    /// When the version was written, in milliseconds since the Unix epoch: for the
    /// first, when the file was uploaded.
    pub created_at: i64,
    /// Who wrote the version; empty where nobody is known to have (the first version
    /// of a file from before versions were kept, and of a copy).
    pub created_by: String,
    /// The size of the version in bytes.
    pub size: i64,
    /// Whether the version is the file's newest: what `getFile` gives.
    pub is_current: bool,
    /// The version whose bytes this one took, for one made by `restoreFileVersion`;
    /// `null` for any other.
    pub restored_from: Option<i64>,
}

/// An uploaded file that is to become a file's new version.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewFileVersion {
    /// The number of the version the new one was made from: the file's newest, as
    /// `getFileVersions` gave it when the bytes were read.
    pub base_version: i64,
    /// The identifier of the uploaded file whose bytes become the version, as
    /// `uploadFile` or `completeUpload` answered it.
    pub file_id: String,
}

/// From which version a file is taken back to an older one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileVersionBase {
    /// The number of the file's newest version, as `getFileVersions` gave it.
    pub base_version: i64,
}

/// The kind of a line inside a file version diff hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum FileVersionDiffLineKind {
    /// Context line unchanged between both versions.
    Equal,
    /// Line present only in `toVersion`.
    Added,
    /// Line present only in `fromVersion`.
    Removed,
}

/// One line inside a hunk of a file version diff.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileVersionDiffLine {
    /// Whether this line is unchanged context (`equal`), inserted (`added`), or deleted (`removed`).
    pub kind: FileVersionDiffLineKind,
    /// 1-based line number in `fromVersion`, or `null` for an `added` line.
    pub from_line: Option<u32>,
    /// 1-based line number in `toVersion`, or `null` for a `removed` line.
    pub to_line: Option<u32>,
    /// Plain text of the line without its trailing newline.
    pub text: String,
}

impl fmt::Debug for FileVersionDiffLine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FileVersionDiffLine")
            .field("kind", &self.kind)
            .field("from_line", &self.from_line)
            .field("to_line", &self.to_line)
            .field("text_bytes", &self.text.len())
            .finish()
    }
}

/// One contiguous region of changes with surrounding unchanged context lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileVersionDiffHunk {
    /// 1-based starting line number in `fromVersion` (`0` when inserting into an empty base).
    pub from_start: u32,
    /// Number of lines from `fromVersion` covered by this hunk.
    pub from_count: u32,
    /// 1-based starting line number in `toVersion` (`0` when deleting all lines).
    pub to_start: u32,
    /// Number of lines from `toVersion` covered by this hunk.
    pub to_count: u32,
    /// Diff lines belonging to this hunk, in reading order.
    pub lines: Vec<FileVersionDiffLine>,
}

/// Line-by-line plain-text diff between two kept versions of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileVersionDiff {
    /// Base version number compared from.
    pub from_version: i64,
    /// Target version number compared to.
    pub to_version: i64,
    /// Whether this file supports plain-text comparison (`.hwp`, `.hwpx`, `.docx`, `.doc`).
    pub supported: bool,
    /// Whether either side's text or the diff computation hit safety limits and was truncated.
    pub truncated: bool,
    /// Total number of `added` lines returned across all hunks.
    pub added_lines: u32,
    /// Total number of `removed` lines returned across all hunks.
    pub removed_lines: u32,
    /// Changed hunks with surrounding context; empty when `supported` is `false` or both texts match.
    pub hunks: Vec<FileVersionDiffHunk>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_debug_output_redacts_line_text() {
        let secret = "CONFIDENTIAL_DIFF_LINE_MARKER_98765";
        let line = FileVersionDiffLine {
            kind: FileVersionDiffLineKind::Added,
            from_line: None,
            to_line: Some(1),
            text: secret.to_owned(),
        };
        let hunk = FileVersionDiffHunk {
            from_start: 0,
            from_count: 0,
            to_start: 1,
            to_count: 1,
            lines: vec![line.clone()],
        };
        let diff = FileVersionDiff {
            from_version: 1,
            to_version: 2,
            supported: true,
            truncated: false,
            added_lines: 1,
            removed_lines: 0,
            hunks: vec![hunk.clone()],
        };
        for rendered in [
            format!("{line:?}"),
            format!("{hunk:?}"),
            format!("{diff:?}"),
        ] {
            assert!(
                !rendered.contains(secret),
                "Debug output leaked line text: {rendered}"
            );
            assert!(
                rendered.contains(&format!("text_bytes: {}", secret.len())),
                "Debug output should report byte count: {rendered}"
            );
        }
    }
}
