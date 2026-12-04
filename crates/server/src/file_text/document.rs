//! Structured document extraction for `.docx`, `.hwpx`, and `.hwp` files.
//!
//! Extracts headings (levels 1–3), paragraphs, and tables (with cell spans and header
//! markers) from uploaded document bytes while enforcing strict CPU, memory, and
//! decompression bounds and refusing encrypted, unsupported, or corrupt files.

use std::io::{Cursor, Read};

use unicode_normalization::UnicodeNormalization as _;
use zip::ZipArchive;

use super::cfb::{CFB_SIGNATURE, Cfb};
use super::docx_structured;
use super::hwp_structured;
use super::hwpx_structured;
use super::zip_docs::{DOCX_MAIN, HWPX_MIME_TYPE, HWPX_PACKAGE, MAX_ZIP_ENTRIES, MIMETYPE_PEEK};
use super::{MAX_EXTRACT_INPUT_BYTES, MAX_UNPACKED_BYTES, ZIP_EMPTY_ARCHIVE, ZIP_LOCAL_HEADER};

/// Maximum top-level structured blocks kept from a single document.
pub(crate) const MAX_DOC_BLOCKS: usize = 20_000;
/// Maximum cumulative UTF-8 text bytes collected across all blocks of a document (4 MiB).
pub(crate) const MAX_DOC_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Maximum cumulative table cells collected across all tables of a document.
pub(crate) const MAX_DOC_TABLE_CELLS: usize = 20_000;
/// Maximum UTF-8 bytes accepted in a single raw paragraph buffer before refusing.
pub(crate) const MAX_DOC_PARAGRAPH_BYTES: usize = 256 * 1024;

/// Supported structured document formats for wiki page import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentFormat {
    /// OOXML Word document (`.docx`).
    Docx,
    /// KS X 6101 OWPML document (`.hwpx`).
    Hwpx,
    /// Hancom HWP 5.0 OLE2 binary document (`.hwp`).
    Hwp,
}

impl DocumentFormat {
    /// Lower-case extension label for logging and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Hwpx => "hwpx",
            Self::Hwp => "hwp",
        }
    }
}

/// Structured content extracted from a `.docx`, `.hwpx`, or `.hwp` document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedDocument {
    /// Detected container/document format.
    pub format: DocumentFormat,
    /// Ordered sequence of headings, paragraphs, and tables.
    pub blocks: Vec<DocBlock>,
}

/// One top-level block extracted from a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocBlock {
    /// Section or outline heading (`level` in `1..=3`).
    Heading {
        /// Heading level in `1..=3`.
        level: u8,
        /// Normalized single-line heading text.
        text: String,
    },
    /// Plain-text paragraph (internal `\n` represents an explicit line break).
    Paragraph(String),
    /// Structured table with rows, cells, header flags, and spans.
    Table(DocTableData),
}

/// Extracted table consisting of ordered rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocTableData {
    /// Rows of the table in display order.
    pub rows: Vec<DocTableRow>,
}

/// One row of an extracted table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocTableRow {
    /// Cells belonging to this row, ordered left-to-right.
    pub cells: Vec<DocTableCell>,
}

/// One cell of an extracted table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocTableCell {
    /// Whether the cell is marked as a table header cell.
    pub header: bool,
    /// Horizontal span (`>= 1`).
    pub colspan: u16,
    /// Vertical span (`>= 1`).
    pub rowspan: u16,
    /// Paragraphs inside the cell (may be empty for a blank cell).
    pub paragraphs: Vec<String>,
}

/// Refusal reason returned by [`extract_document`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExtractDocumentError {
    /// The document is password-encrypted, DRM-protected, or distribution-locked.
    #[error("the uploaded document is encrypted or password-protected")]
    Encrypted,
    /// The file is not a supported `.hwp`, `.hwpx`, or `.docx` document.
    #[error("unsupported document format; upload a .hwp, .hwpx, or .docx file")]
    UnsupportedFormat,
    /// The document structure is corrupt, truncated, or malformed.
    #[error("the uploaded document is corrupt or truncated")]
    Corrupt,
    /// The document exceeded decompression, entry, cell, or text bounds.
    #[error("the uploaded document exceeds safe extraction limits")]
    LimitsExceeded,
}

/// Bounded accumulator used by format-specific structured extractors.
///
/// Enforces global caps on blocks, table rows, table cells, and cumulative text bytes
/// incrementally as structures are parsed so hostile uploads abort immediately rather than
/// buffering unbounded memory until a closing table tag.
#[derive(Debug, Default)]
pub(crate) struct DocBuilder {
    blocks: Vec<DocBlock>,
    block_count: usize,
    text_bytes: usize,
    cell_count: usize,
    table_row_count: usize,
}

impl DocBuilder {
    /// Adds a heading block if its normalized text is non-empty.
    pub(crate) fn push_heading(
        &mut self,
        level: u8,
        raw: &str,
    ) -> Result<(), ExtractDocumentError> {
        let text = normalize_heading_text(raw);
        if text.is_empty() {
            return Ok(());
        }
        self.charge_block(text.len())?;
        self.blocks.push(DocBlock::Heading {
            level: level.clamp(1, 3),
            text,
        });
        Ok(())
    }

    /// Adds a paragraph block if its normalized text is non-empty.
    pub(crate) fn push_paragraph(&mut self, raw: &str) -> Result<(), ExtractDocumentError> {
        let text = normalize_paragraph_text(raw);
        if text.is_empty() {
            return Ok(());
        }
        self.charge_block(text.len())?;
        self.blocks.push(DocBlock::Paragraph(text));
        Ok(())
    }

    /// Charges one table row (top-level or nested) against [`MAX_DOC_BLOCKS`].
    pub(crate) fn charge_table_row(&mut self) -> Result<(), ExtractDocumentError> {
        self.charge_table_rows(1)
    }

    /// Charges `count` table rows against [`MAX_DOC_BLOCKS`].
    pub(crate) fn charge_table_rows(&mut self, count: usize) -> Result<(), ExtractDocumentError> {
        self.table_row_count = self.table_row_count.saturating_add(count);
        if self.table_row_count > MAX_DOC_BLOCKS {
            return Err(ExtractDocumentError::LimitsExceeded);
        }
        Ok(())
    }

    /// Charges one table cell (top-level or nested) against [`MAX_DOC_TABLE_CELLS`].
    pub(crate) fn charge_table_cell(&mut self) -> Result<(), ExtractDocumentError> {
        self.cell_count = self.cell_count.saturating_add(1);
        if self.cell_count > MAX_DOC_TABLE_CELLS {
            return Err(ExtractDocumentError::LimitsExceeded);
        }
        Ok(())
    }

    /// Charges one in-cell paragraph (or flattened nested-table line) against both
    /// [`MAX_DOC_BLOCKS`] and [`MAX_DOC_TEXT_BYTES`].
    pub(crate) fn charge_table_paragraph(
        &mut self,
        bytes: usize,
    ) -> Result<(), ExtractDocumentError> {
        self.charge_block(bytes)
    }

    /// Charges `bytes` of extracted text against [`MAX_DOC_TEXT_BYTES`].
    pub(crate) fn charge_text_bytes(&mut self, bytes: usize) -> Result<(), ExtractDocumentError> {
        self.text_bytes = self.text_bytes.saturating_add(bytes);
        if self.text_bytes > MAX_DOC_TEXT_BYTES {
            return Err(ExtractDocumentError::LimitsExceeded);
        }
        Ok(())
    }

    /// Appends one nested-table paragraph to the flattened text of its cell, space-separated,
    /// charging the paragraph and its separator against [`MAX_DOC_TEXT_BYTES`].
    ///
    /// The cell is one `String` rather than a list of paragraphs, so its memory follows its
    /// charged text bytes however many tiny paragraphs it holds. It has no
    /// [`MAX_DOC_PARAGRAPH_BYTES`] cap of its own: several large nested paragraphs may share
    /// one cell within the document's text budget.
    ///
    /// # Errors
    ///
    /// Returns [`ExtractDocumentError::LimitsExceeded`] when the document's text budget runs
    /// out; the cell is then left unchanged.
    pub(crate) fn push_nested_cell_text(
        &mut self,
        cell: &mut String,
        text: &str,
    ) -> Result<(), ExtractDocumentError> {
        let sep = usize::from(!cell.is_empty());
        self.charge_text_bytes(text.len().saturating_add(sep))?;
        if sep == 1 {
            cell.push(' ');
        }
        cell.push_str(text);
        Ok(())
    }

    /// Adds a finalized table block (whose rows, cells, and in-cell paragraphs were already
    /// charged incrementally) if it contains at least one cell.
    pub(crate) fn push_table(&mut self, table: DocTableData) -> Result<(), ExtractDocumentError> {
        let has_cell = table.rows.iter().any(|row| !row.cells.is_empty());
        if !has_cell {
            return Ok(());
        }
        self.charge_block(0)?;
        self.blocks.push(DocBlock::Table(table));
        Ok(())
    }

    fn charge_block(&mut self, bytes: usize) -> Result<(), ExtractDocumentError> {
        self.block_count = self.block_count.saturating_add(1);
        if self.block_count > MAX_DOC_BLOCKS {
            return Err(ExtractDocumentError::LimitsExceeded);
        }
        self.charge_text_bytes(bytes)
    }

    pub(crate) fn finish(self, format: DocumentFormat) -> ExtractedDocument {
        ExtractedDocument {
            format,
            blocks: self.blocks,
        }
    }
}

/// Appends `text` into a raw paragraph buffer while capping growth at [`MAX_DOC_PARAGRAPH_BYTES`].
pub(crate) fn append_bounded(buf: &mut String, text: &str) -> Result<(), ExtractDocumentError> {
    if buf.len().saturating_add(text.len()) > MAX_DOC_PARAGRAPH_BYTES {
        return Err(ExtractDocumentError::LimitsExceeded);
    }
    buf.push_str(text);
    Ok(())
}

/// Normalizes paragraph text: strips NUL and non-newline control characters, collapses
/// runs of inline spaces per line, preserves explicit line breaks (`\n`), and trims outer
/// empty lines.
pub(crate) fn normalize_paragraph_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut pending_space = false;

    for ch in raw.chars() {
        match ch {
            '\0' | '\r' => {}
            '\n' => {
                lines.push(std::mem::take(&mut current));
                pending_space = false;
            }
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    pending_space = true;
                }
            }
            c if c.is_control() => {}
            c => {
                if pending_space {
                    current.push(' ');
                    pending_space = false;
                }
                current.push(c);
            }
        }
    }
    lines.push(current);

    let first = lines.iter().position(|line| !line.is_empty());
    let Some(start) = first else {
        return String::new();
    };
    let end = lines
        .iter()
        .rposition(|line| !line.is_empty())
        .unwrap_or(start);

    let mut out = String::new();
    let mut prev_empty = false;
    for line in &lines[start..=end] {
        if line.is_empty() {
            if !prev_empty {
                out.push('\n');
                prev_empty = true;
            }
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
        prev_empty = false;
    }
    out.nfc().collect()
}

/// Normalizes heading text into a single clean line with NUL/control characters stripped.
pub(crate) fn normalize_heading_text(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for ch in raw.chars() {
        match ch {
            '\0' => {}
            c if c.is_whitespace() => {
                if !out.is_empty() {
                    pending_space = true;
                }
            }
            c if c.is_control() => {}
            c => {
                if pending_space {
                    out.push(' ');
                    pending_space = false;
                }
                out.push(c);
            }
        }
    }
    out.nfc().collect()
}

/// Maps a 0-based outline level (`0..=8`) to a `ProseMirror` heading level (`1..=3`).
/// Level `9` (OOXML body text) or higher returns `None`.
pub(crate) fn outline_level_to_heading(level: u32) -> Option<u8> {
    match level {
        0 => Some(1),
        1 => Some(2),
        2..=8 => Some(3),
        _ => None,
    }
}

/// Infers a heading level (`1..=3`) from a common English or Korean style name / style ID.
pub(crate) fn heading_level_from_style_name(name: &str) -> Option<u8> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "title" || trimmed == "제목" || trimmed == "문서 제목" {
        return Some(1);
    }
    if lower == "subtitle" || trimmed == "부제" || trimmed == "부제목" {
        return Some(2);
    }
    for prefix in ["heading ", "heading", "outline ", "outline", "toc "] {
        if let Some(rest) = lower.strip_prefix(prefix)
            && let Ok(num) = rest.trim().parse::<u8>()
            && (1..=9).contains(&num)
        {
            return Some(num.clamp(1, 3));
        }
    }
    for prefix in ["제목 ", "제목", "개요 ", "개요", "표제 ", "표제"] {
        if let Some(rest) = trimmed.strip_prefix(prefix)
            && let Ok(num) = rest.trim().parse::<u8>()
            && (1..=9).contains(&num)
        {
            return Some(num.clamp(1, 3));
        }
    }
    None
}

/// Extracts headings, paragraphs, and tables from a `.docx`, `.hwpx`, or `.hwp` file.
///
/// Format detection inspects byte signatures and internal container structure rather than
/// trusting filenames or client-supplied MIME types.
///
/// # Errors
///
/// Returns:
/// - [`ExtractDocumentError::Encrypted`] for password-, DRM-, or distribution-protected files,
/// - [`ExtractDocumentError::UnsupportedFormat`] for files other than `.docx`, `.hwpx`, `.hwp`,
/// - [`ExtractDocumentError::Corrupt`] for truncated, malformed, or structurally broken files,
/// - [`ExtractDocumentError::LimitsExceeded`] when decompression or structure caps are hit.
pub fn extract_document(bytes: &[u8]) -> Result<ExtractedDocument, ExtractDocumentError> {
    if bytes.len() > MAX_EXTRACT_INPUT_BYTES {
        return Err(ExtractDocumentError::LimitsExceeded);
    }
    if bytes.len() < 4 {
        return Err(ExtractDocumentError::UnsupportedFormat);
    }

    let mut budget = MAX_UNPACKED_BYTES;

    if bytes.get(..4) == Some(ZIP_LOCAL_HEADER.as_slice())
        || bytes.get(..4) == Some(ZIP_EMPTY_ARCHIVE.as_slice())
    {
        return extract_zip_structured(bytes, &mut budget);
    }

    if bytes.get(..8) == Some(CFB_SIGNATURE.as_slice()) {
        let cfb = Cfb::parse(bytes).ok_or(ExtractDocumentError::Corrupt)?;
        // Password-protected OOXML (.docx / .xlsx / .pptx) is wrapped in an OLE2 CFB
        // container holding `EncryptionInfo` and `EncryptedPackage` streams.
        if cfb.root_stream("EncryptionInfo").is_some()
            && cfb.root_stream("EncryptedPackage").is_some()
        {
            return Err(ExtractDocumentError::Encrypted);
        }
        if let Some(result) = hwp_structured::extract_hwp_document(&cfb, &mut budget) {
            return result;
        }
        return Err(ExtractDocumentError::UnsupportedFormat);
    }

    Err(ExtractDocumentError::UnsupportedFormat)
}

/// Checks whether a named entry in `archive` has the ZIP encryption bit set.
pub(crate) fn zip_entry_is_encrypted(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> bool {
    let Some(index) = archive.index_for_name(name) else {
        return false;
    };
    archive
        .by_index_raw(index)
        .is_ok_and(|entry| entry.encrypted())
}

fn extract_zip_structured(
    bytes: &[u8],
    budget: &mut u64,
) -> Result<ExtractedDocument, ExtractDocumentError> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|_| ExtractDocumentError::Corrupt)?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(ExtractDocumentError::LimitsExceeded);
    }
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(std::borrow::Cow::into_owned))
        .collect();

    if names.iter().any(|name| name == DOCX_MAIN) {
        return docx_structured::extract_docx_document(&mut archive, &names, budget);
    }
    if is_hwpx_structured(&mut archive, &names)? {
        return hwpx_structured::extract_hwpx_document(&mut archive, &names, budget);
    }
    Err(ExtractDocumentError::UnsupportedFormat)
}

fn is_hwpx_structured(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
) -> Result<bool, ExtractDocumentError> {
    if names.iter().any(|name| name == HWPX_PACKAGE) {
        return Ok(true);
    }
    if names.iter().any(|name| name == "META-INF/manifest.xml")
        && names.iter().any(|name| {
            name.starts_with("Contents/section")
                && std::path::Path::new(name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"))
        })
    {
        return Ok(true);
    }
    if !names.iter().any(|name| name == "mimetype") {
        return Ok(false);
    }
    if zip_entry_is_encrypted(archive, "mimetype") {
        return Err(ExtractDocumentError::Encrypted);
    }
    let entry = archive
        .by_name("mimetype")
        .map_err(|_| ExtractDocumentError::Corrupt)?;
    let mut buf = Vec::with_capacity(32);
    entry
        .take(MIMETYPE_PEEK)
        .read_to_end(&mut buf)
        .map_err(|_| ExtractDocumentError::Corrupt)?;
    Ok(buf.trim_ascii() == HWPX_MIME_TYPE)
}
