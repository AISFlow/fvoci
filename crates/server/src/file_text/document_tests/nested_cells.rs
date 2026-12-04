//! Nested table cells in HWPX and DOCX: one flattened text per cell, bounded by the
//! document's text budget rather than by its paragraph count or a per-paragraph cap.

use crate::file_text::document::{MAX_DOC_PARAGRAPH_BYTES, MAX_DOC_TEXT_BYTES};
use crate::file_text::fixtures::{build_docx, build_hwpx_with_parts};
use crate::file_text::{DocBlock, ExtractDocumentError, extract_document};

/// Extracts, from an HWPX and a DOCX document alike, the outer cell's paragraphs of a table
/// whose one nested cell holds `paragraphs`, placed after `filler_bytes` of top-level text.
fn nested_cell_paragraphs(
    filler_bytes: usize,
    paragraphs: &[&str],
) -> [(&'static str, Result<Vec<String>, ExtractDocumentError>); 2] {
    let mut filler = Vec::new();
    let mut left = filler_bytes;
    while left > 0 {
        let len = left.min(MAX_DOC_PARAGRAPH_BYTES);
        filler.push("x".repeat(len));
        left -= len;
    }
    let hwpx_p = |text: &str| format!("<hp:p><hp:run><hp:t>{text}</hp:t></hp:run></hp:p>");
    let docx_p = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let hwpx = format!(
        r#"<?xml version="1.0"?><hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">{}<hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList>{}</hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p></hs:sec>"#,
        filler.iter().map(|text| hwpx_p(text)).collect::<String>(),
        paragraphs
            .iter()
            .map(|text| hwpx_p(text))
            .collect::<String>(),
    );
    let docx = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}<w:tbl><w:tr><w:tc><w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl></w:body></w:document>"#,
        filler.iter().map(|text| docx_p(text)).collect::<String>(),
        paragraphs
            .iter()
            .map(|text| docx_p(text))
            .collect::<String>(),
    );
    let outer_cell = |bytes: Vec<u8>| {
        extract_document(&bytes).map(|doc| match doc.blocks.last() {
            Some(DocBlock::Table(table)) => table.rows[0].cells[0].paragraphs.clone(),
            other => panic!("expected the table last, got {other:?}"),
        })
    };
    [
        ("hwpx", outer_cell(build_hwpx_with_parts(&[&hwpx], &[]))),
        ("docx", outer_cell(build_docx(&docx, &[]))),
    ]
}

#[test]
fn nested_cell_flattens_many_tiny_paragraphs_charging_each_separator() {
    // More 1-byte paragraphs than MAX_DOC_BLOCKS: nested paragraphs are bounded by their text
    // bytes alone, and they flatten into one space-separated cell text.
    let tiny = vec!["a"; 50_000];
    for (format, cell) in nested_cell_paragraphs(0, &tiny) {
        assert_eq!(
            cell,
            Ok(vec![tiny.join(" ")]),
            "{format}: tiny nested paragraphs flatten into one cell text"
        );
    }

    // N paragraphs cost N bytes of text plus N - 1 separators: 1,000 of them fit exactly in
    // the budget left after the filler, and the 1,001st crosses it by its byte and its space.
    let fits = vec!["a"; 1_000];
    let filler = MAX_DOC_TEXT_BYTES - (2 * fits.len() - 1);
    for (format, cell) in nested_cell_paragraphs(filler, &fits) {
        assert_eq!(
            cell,
            Ok(vec![fits.join(" ")]),
            "{format}: nested text that fills the budget exactly is kept"
        );
    }
    let over = vec!["a"; 1_001];
    for (format, cell) in nested_cell_paragraphs(filler, &over) {
        assert_eq!(
            cell,
            Err(ExtractDocumentError::LimitsExceeded),
            "{format}: separators count against MAX_DOC_TEXT_BYTES"
        );
    }
}

#[test]
fn nested_cell_holds_large_paragraphs_past_the_single_paragraph_cap() {
    let chunk_a = "A".repeat(150 * 1024);
    let chunk_b = "B".repeat(150 * 1024);
    for (format, cell) in nested_cell_paragraphs(0, &[&chunk_a, &chunk_b]) {
        let cell = cell.unwrap_or_else(|err| panic!("{format}: two 150 KiB paragraphs: {err:?}"));
        assert!(
            cell.len() == 1 && cell[0] == format!("{chunk_a} {chunk_b}"),
            "{format}: two 150 KiB nested paragraphs share one cell past MAX_DOC_PARAGRAPH_BYTES"
        );
    }
}
