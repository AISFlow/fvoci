//! Converts structured `.hwp`, `.hwpx`, and `.docx` documents into validated
//! `ProseMirror` [`Body`] values and imports them as editable wiki pages.

use fvoci_model::{
    BLOCK_TITLE_MAX_CHARS, Body, NewPage, Page, TABLE_MAX_COLUMNS, TABLE_MAX_ROWS, TableGrid,
};
use serde_json::{Map, Value, json};
use unicode_normalization::UnicodeNormalization as _;

use crate::app::blocks::ChangeAction;
use crate::app::{App, CREATE_PAGE_DENIED, Reached};
use crate::error::{AppError, Reason};
use crate::file_text::{
    DocBlock, DocTableData, ExtractDocumentError, ExtractedDocument, extract_document,
};
use crate::permissions::ContainerPermission;

/// Converts an [`ExtractedDocument`] into a validated `ProseMirror` [`Body`], or `None`
/// if the document contains no non-empty blocks.
///
/// Tables exceeding [`TABLE_MAX_ROWS`] (200) or [`TABLE_MAX_COLUMNS`] (20) are degraded
/// cleanly into `" | "`-delimited paragraphs so valid large tables still import without
/// violating the editor schema.
///
/// # Errors
///
/// Returns `422` (`document_unreadable`) if the resulting document exceeds `BODY_MAX_BYTES`
/// or `BODY_MAX_NODES` or fails allowlist validation.
pub(crate) fn document_to_body(doc: &ExtractedDocument) -> Result<Option<Body>, AppError> {
    let mut nodes: Vec<Value> = Vec::with_capacity(doc.blocks.len());
    for block in &doc.blocks {
        match block {
            DocBlock::Heading { level, text } => {
                if let Some(node) = heading_node(*level, text) {
                    nodes.push(node);
                }
            }
            DocBlock::Paragraph(text) => {
                if let Some(node) = paragraph_node(text) {
                    nodes.push(node);
                }
            }
            DocBlock::Table(table) => {
                if let Some(node) = build_normalized_table(table) {
                    nodes.push(node);
                } else {
                    nodes.extend(table_fallback_paragraphs(table));
                }
            }
        }
    }
    if nodes.is_empty() {
        return Ok(None);
    }
    let mut root = Map::with_capacity(2);
    root.insert("type".to_owned(), Value::String("doc".to_owned()));
    root.insert("content".to_owned(), Value::Array(nodes));
    Body::parse(Value::Object(root)).map_err(|error| {
        AppError::unprocessable_entity(error).with_reason(Reason::DocumentUnreadable)
    })
}

/// Derives the imported page title from an optional explicit title or the uploaded
/// filename stem (stripping `.hwp`, `.hwpx`, or `.docx`).
#[must_use]
pub(crate) fn derive_import_title(explicit_title: Option<&str>, filename: &str) -> String {
    if let Some(explicit) = explicit_title {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return trimmed.nfc().collect();
        }
    }
    let normalized_filename: String = filename.nfc().collect();
    let base = normalized_filename.rsplit(['/', '\\']).next().unwrap_or("");
    let stem = strip_document_extension(base);
    let cleaned: String = stem
        .chars()
        .filter(|ch| *ch != '\0' && !ch.is_control())
        .collect();
    cleaned.trim().nfc().take(BLOCK_TITLE_MAX_CHARS).collect()
}

fn strip_document_extension(name: &str) -> &str {
    for suffix in [".docx", ".hwpx", ".hwp"] {
        if name.len() > suffix.len() {
            let split = name.len() - suffix.len();
            if name.is_char_boundary(split) && name[split..].eq_ignore_ascii_case(suffix) {
                return &name[..split];
            }
        }
    }
    name
}

/// Maps a low-level [`ExtractDocumentError`] into a `422` Problem Details [`AppError`].
#[must_use]
pub(crate) fn map_extract_error(error: ExtractDocumentError) -> AppError {
    let reason = match error {
        ExtractDocumentError::Encrypted => Reason::DocumentEncrypted,
        ExtractDocumentError::UnsupportedFormat => Reason::DocumentUnsupported,
        ExtractDocumentError::Corrupt | ExtractDocumentError::LimitsExceeded => {
            Reason::DocumentUnreadable
        }
    };
    AppError::unprocessable_entity(error).with_reason(reason)
}

impl App {
    /// Parses a `.hwp`, `.hwpx`, or `.docx` payload on a blocking thread, converts its
    /// headings, paragraphs, and tables into a validated `ProseMirror` body, and creates
    /// a new wiki page atomically under `parent_id` (or at the top of the wiki).
    ///
    /// # Errors
    ///
    /// Returns:
    /// - `403` (`CREATE_PAGE_DENIED`) if the caller may not edit the wiki,
    /// - `400` if `title` or `parent_id` is invalid or the wiki tree limits are exceeded,
    /// - `422` (`document_encrypted`, `document_unsupported`, `document_unreadable`) if the
    ///   uploaded file cannot be safely parsed and converted,
    /// - `500` on unexpected worker or store failures.
    pub async fn import_document_page(
        &self,
        on: &Reached,
        bytes: Vec<u8>,
        filename: &str,
        title: Option<String>,
        parent_id: String,
    ) -> Result<Page, AppError> {
        let wiki = on.require(ContainerPermission::ManageCards, CREATE_PAGE_DENIED)?;
        let new_page = NewPage {
            title: derive_import_title(title.as_deref(), filename),
            icon: String::new(),
            parent_id,
            after: None,
        };
        new_page.check_request()?;

        let body = tokio::task::spawn_blocking(move || {
            let extracted = extract_document(&bytes).map_err(map_extract_error)?;
            document_to_body(&extracted)
        })
        .await
        .map_err(|error| {
            AppError::internal(format_args!("document import worker failed: {error}"))
        })??;

        let (wiki_id, user_id) = (on.container_id(), on.user_id());
        let limits = self.limits().pages;
        let page = self
            .write_tree(wiki, ChangeAction::Add, async move || {
                self.store()
                    .create_page_with_body(wiki_id, &new_page, body, limits, user_id)
                    .await
            })
            .await?;
        Ok(Page::from(page))
    }
}

fn inline_nodes(text: &str) -> Vec<Value> {
    let mut nodes = Vec::new();
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            nodes.push(json!({"type": "hardBreak"}));
        }
        if !line.is_empty() {
            nodes.push(json!({"type": "text", "text": line}));
        }
    }
    nodes
}

fn heading_node(level: u8, text: &str) -> Option<Value> {
    let content = inline_nodes(text);
    if content.is_empty() {
        return None;
    }
    Some(json!({
        "type": "heading",
        "attrs": {"level": level.clamp(1, 3)},
        "content": content,
    }))
}

fn paragraph_node(text: &str) -> Option<Value> {
    let content = inline_nodes(text);
    if content.is_empty() {
        return None;
    }
    Some(json!({
        "type": "paragraph",
        "content": content,
    }))
}

#[derive(Debug)]
struct PlacedCell<'a> {
    header: bool,
    colspan: u16,
    rowspan: u16,
    paragraphs: &'a [String],
}

/// Normalizes an extracted table into a `ProseMirror` `table` node guaranteed to satisfy
/// [`TableGrid::is_filled`], or returns `None` when the table exceeds editor limits or
/// contains no cells.
fn build_normalized_table(table: &DocTableData) -> Option<Value> {
    let row_count = table.rows.len();
    if row_count == 0 || row_count > usize::from(TABLE_MAX_ROWS) {
        return None;
    }
    let max_cols = usize::from(TABLE_MAX_COLUMNS);
    let mut covered: Vec<Vec<bool>> = vec![Vec::new(); row_count];
    let mut placed_rows: Vec<Vec<PlacedCell<'_>>> = Vec::with_capacity(row_count);

    for (row_idx, row) in table.rows.iter().enumerate() {
        let mut col = 0_usize;
        let mut placed = Vec::with_capacity(row.cells.len());
        for cell in &row.cells {
            while is_covered(&covered, row_idx, col) {
                col += 1;
            }
            let wanted_cols = usize::from(cell.colspan.max(1));
            if col >= max_cols || wanted_cols > max_cols - col {
                return None;
            }
            let colspan = (col..col + wanted_cols)
                .take_while(|&c| !is_covered(&covered, row_idx, c))
                .count();
            if colspan == 0 {
                return None;
            }
            let rowspan = usize::from(cell.rowspan.max(1)).min(row_count - row_idx);
            for target_row in row_idx..row_idx + rowspan {
                mark_covered(&mut covered, target_row, col..col + colspan);
            }
            placed.push(PlacedCell {
                header: cell.header,
                colspan: u16::try_from(colspan).ok()?,
                rowspan: u16::try_from(rowspan).ok()?,
                paragraphs: &cell.paragraphs,
            });
            col += colspan;
        }
        placed_rows.push(placed);
    }

    let width = covered.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 || width > max_cols {
        return None;
    }

    let mut row_values = Vec::with_capacity(row_count);
    for (row_idx, cells) in placed_rows.into_iter().enumerate() {
        let mut cell_values: Vec<Value> = cells.iter().map(cell_to_json).collect();
        let covered_count = covered[row_idx].iter().filter(|&&used| used).count();
        for _ in 0..width.saturating_sub(covered_count) {
            cell_values.push(empty_cell_json());
        }
        let row_json = if cell_values.is_empty() {
            json!({"type": "tableRow"})
        } else {
            json!({"type": "tableRow", "content": cell_values})
        };
        row_values.push(row_json);
    }

    let table_value = json!({"type": "table", "content": row_values});
    TableGrid::of(&table_value)
        .ok()
        .filter(TableGrid::is_filled)
        .map(|_| table_value)
}

fn is_covered(covered: &[Vec<bool>], row: usize, col: usize) -> bool {
    covered
        .get(row)
        .and_then(|line| line.get(col))
        .copied()
        .unwrap_or(false)
}

fn mark_covered(covered: &mut [Vec<bool>], row: usize, cols: std::ops::Range<usize>) {
    if let Some(line) = covered.get_mut(row) {
        if line.len() < cols.end {
            line.resize(cols.end, false);
        }
        line[cols].fill(true);
    }
}

fn cell_to_json(cell: &PlacedCell<'_>) -> Value {
    let mut blocks: Vec<Value> = cell
        .paragraphs
        .iter()
        .filter_map(|text| paragraph_node(text))
        .collect();
    if blocks.is_empty() {
        blocks.push(json!({"type": "paragraph"}));
    }
    let kind = if cell.header {
        "tableHeader"
    } else {
        "tableCell"
    };
    let mut obj = Map::with_capacity(3);
    obj.insert("type".to_owned(), Value::String(kind.to_owned()));
    if cell.colspan > 1 || cell.rowspan > 1 {
        let mut attrs = Map::new();
        if cell.colspan > 1 {
            attrs.insert("colspan".to_owned(), Value::from(cell.colspan));
        }
        if cell.rowspan > 1 {
            attrs.insert("rowspan".to_owned(), Value::from(cell.rowspan));
        }
        obj.insert("attrs".to_owned(), Value::Object(attrs));
    }
    obj.insert("content".to_owned(), Value::Array(blocks));
    Value::Object(obj)
}

fn empty_cell_json() -> Value {
    json!({
        "type": "tableCell",
        "content": [{"type": "paragraph"}],
    })
}

fn table_fallback_paragraphs(table: &DocTableData) -> Vec<Value> {
    let mut out = Vec::new();
    for row in &table.rows {
        let cells: Vec<String> = row
            .cells
            .iter()
            .map(|cell| cell.paragraphs.join(" ").trim().to_owned())
            .collect();
        if cells.iter().all(String::is_empty) {
            continue;
        }
        let line = cells.join(" | ");
        if let Some(node) = paragraph_node(&line) {
            out.push(node);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_text::{DocTableCell, DocTableRow, DocumentFormat};

    #[test]
    fn converts_headings_paragraphs_and_jagged_tables_into_valid_body() {
        let doc = ExtractedDocument {
            format: DocumentFormat::Docx,
            blocks: vec![
                DocBlock::Heading {
                    level: 1,
                    text: "개요".to_owned(),
                },
                DocBlock::Paragraph("첫째 줄\n둘째 줄".to_owned()),
                DocBlock::Table(DocTableData {
                    rows: vec![
                        DocTableRow {
                            cells: vec![
                                DocTableCell {
                                    header: true,
                                    colspan: 1,
                                    rowspan: 2,
                                    paragraphs: vec!["분류".to_owned()],
                                },
                                DocTableCell {
                                    header: true,
                                    colspan: 2,
                                    rowspan: 1,
                                    paragraphs: vec!["세부".to_owned()],
                                },
                            ],
                        },
                        // Intentionally short row: should pad the missing 3rd column.
                        DocTableRow {
                            cells: vec![DocTableCell {
                                header: false,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["A".to_owned()],
                            }],
                        },
                    ],
                }),
            ],
        };

        let body = document_to_body(&doc)
            .expect("valid body")
            .expect("non-empty body");
        let content = body.document()["content"].as_array().expect("doc content");
        assert_eq!(content.len(), 3);
        assert_eq!(content[0]["type"], "heading");
        assert_eq!(content[0]["attrs"]["level"], 1);
        assert_eq!(content[1]["type"], "paragraph");
        assert_eq!(content[1]["content"][1]["type"], "hardBreak");
        assert_eq!(content[2]["type"], "table");
        let grid = TableGrid::of(&content[2]).expect("valid grid");
        assert!(grid.is_filled());
        assert_eq!(grid.width(), 3);
    }

    #[test]
    fn degrades_oversized_tables_past_editor_limits_to_paragraphs() {
        let wide_cells: Vec<DocTableCell> = (0..25)
            .map(|i| DocTableCell {
                header: false,
                colspan: 1,
                rowspan: 1,
                paragraphs: vec![format!("C{i}")],
            })
            .collect();
        let doc = ExtractedDocument {
            format: DocumentFormat::Hwpx,
            blocks: vec![DocBlock::Table(DocTableData {
                rows: vec![DocTableRow { cells: wide_cells }],
            })],
        };

        let body = document_to_body(&doc)
            .expect("degrades cleanly")
            .expect("non-empty");
        let content = body.document()["content"].as_array().expect("content");
        assert_eq!(content[0]["type"], "paragraph");
        assert!(body.text().contains("C0 | C1"));
        assert!(body.text().contains("C24"));
    }

    #[test]
    fn derives_title_from_explicit_or_filename_stem() {
        assert_eq!(
            derive_import_title(Some("  직접 제목  "), "file.hwp"),
            "직접 제목"
        );
        assert_eq!(
            derive_import_title(Some("   "), "2026_회의록.hwpx"),
            "2026_회의록"
        );
        assert_eq!(derive_import_title(None, "docs/주간보고.DOCX"), "주간보고");
        assert_eq!(derive_import_title(None, "C:\\tmp\\안내문.hwp"), "안내문");
        let nfd_file = "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8}.hwpx";
        assert_eq!(
            derive_import_title(None, nfd_file),
            "회의록",
            "NFD filename stem normalizes to NFC"
        );
        let nfd_title = "  \u{110E}\u{1169}\u{110B}\u{1161}\u{11AB}  ";
        assert_eq!(
            derive_import_title(Some(nfd_title), "ignored.hwp"),
            "초안",
            "explicit NFD title normalizes to NFC"
        );
    }

    #[test]
    fn fallback_paragraphs_preserve_empty_columns_and_skip_blank_rows() {
        let make_row = |values: &[&str]| DocTableRow {
            cells: values
                .iter()
                .map(|val| DocTableCell {
                    header: false,
                    colspan: 1,
                    rowspan: 1,
                    paragraphs: if val.is_empty() {
                        Vec::new()
                    } else {
                        vec![(*val).to_owned()]
                    },
                })
                .collect(),
        };
        let mut header: Vec<String> = (0..22).map(|i| format!("H{i}")).collect();
        let header_refs: Vec<&str> = header.iter_mut().map(|s| s.as_str()).collect();
        let mut sparse = vec![""; 22];
        sparse[0] = "0";
        sparse[2] = "2";
        sparse[3] = "3";
        let blank = vec![""; 22];

        let doc = ExtractedDocument {
            format: DocumentFormat::Docx,
            blocks: vec![DocBlock::Table(DocTableData {
                rows: vec![make_row(&header_refs), make_row(&sparse), make_row(&blank)],
            })],
        };
        let body = document_to_body(&doc)
            .expect("degrades cleanly")
            .expect("non-empty");
        let content = body.document()["content"].as_array().expect("content");
        // Blank row is omitted while empty cells inside a non-blank row keep separators.
        assert_eq!(content.len(), 2);
        let row1_text = content[1]["content"][0]["text"].as_str().expect("row text");
        assert!(
            row1_text.starts_with("0 |  | 2 | 3"),
            "expected preserved empty column slot, got: {row1_text}"
        );
    }

    #[test]
    fn converts_hwp_trailing_rowspan_rows_and_literal_script_text() {
        let doc = ExtractedDocument {
            format: DocumentFormat::Hwp,
            blocks: vec![
                DocBlock::Paragraph("<script>alert(1)</script>".to_owned()),
                DocBlock::Table(DocTableData {
                    rows: vec![
                        DocTableRow {
                            cells: vec![
                                DocTableCell {
                                    header: false,
                                    colspan: 1,
                                    rowspan: 3,
                                    paragraphs: vec!["병합".to_owned()],
                                },
                                DocTableCell {
                                    header: false,
                                    colspan: 1,
                                    rowspan: 1,
                                    paragraphs: vec!["1행".to_owned()],
                                },
                            ],
                        },
                        DocTableRow {
                            cells: vec![DocTableCell {
                                header: false,
                                colspan: 1,
                                rowspan: 2,
                                paragraphs: vec!["2-3행".to_owned()],
                            }],
                        },
                        // Row 2 is fully covered by rowspans from rows 0 and 1.
                        DocTableRow { cells: Vec::new() },
                    ],
                }),
            ],
        };

        let body = document_to_body(&doc)
            .expect("valid body")
            .expect("non-empty body");
        let content = body.document()["content"].as_array().expect("content");
        assert_eq!(content[0]["content"][0]["type"], "text");
        assert_eq!(
            content[0]["content"][0]["text"],
            "<script>alert(1)</script>"
        );
        assert!(content[0]["content"][0].get("marks").is_none());

        let table = &content[1];
        assert_eq!(table["type"], "table");
        let rows = table["content"].as_array().expect("rows");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["content"][0]["attrs"]["rowspan"], 3);
        assert_eq!(rows[1]["content"][0]["attrs"]["rowspan"], 2);
        assert!(rows[2].get("content").is_none());
        let grid = TableGrid::of(table).expect("valid grid");
        assert!(grid.is_filled());
        assert_eq!(grid.width(), 2);
    }
}
