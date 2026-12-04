use super::fixtures::{
    DocPiece, DocProtection, DocTable, HwpTableHeader, build_cfb_v3, build_doc, build_docx,
    build_encrypted_docx_cfb, build_encrypted_hwpx, build_hwp, build_hwp_with_doc_info,
    build_hwpx_with_parts, build_zip, hwp_para_header, hwp_para_shape, hwp_para_text_at,
    hwp_record, hwp_table_records,
};
use super::{
    DocBlock, DocTableCell, DocTableData, DocTableRow, DocumentFormat, ExtractDocumentError,
    extract_document,
};

mod nested_cells;

fn header_cell(colspan: u16, rowspan: u16, text: &str) -> DocTableCell {
    DocTableCell {
        header: true,
        colspan,
        rowspan,
        paragraphs: vec![text.to_owned()],
    }
}

fn body_cell(colspan: u16, rowspan: u16, text: &str) -> DocTableCell {
    DocTableCell {
        header: false,
        colspan,
        rowspan,
        paragraphs: vec![text.to_owned()],
    }
}

#[test]
fn docx_extracts_headings_paragraphs_tables_and_spans() {
    let styles = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:pPr><w:outlineLvl w:val="0"/></w:pPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="SubHead">
    <w:name w:val="Custom Sub"/>
    <w:basedOn w:val="Heading2"/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading2">
    <w:name w:val="heading 2"/>
    <w:pPr><w:outlineLvl w:val="1"/></w:pPr>
  </w:style>
</w:styles>"#;

    let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle w:val="Heading1"/></w:pPr>
      <w:r><w:t>연간 프로젝트 계획</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:pStyle w:val="SubHead"/></w:pPr>
      <w:r><w:t>일정 요약</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:t>첫 줄</w:t><w:br/><w:t>둘째 줄</w:t></w:r>
      <w:del><w:r><w:delText>삭제된 문구</w:delText></w:r></w:del>
    </w:p>
    <w:tbl>
      <w:tr>
        <w:trPr><w:tblHeader/></w:trPr>
        <w:tc><w:p><w:r><w:t>구분</w:t></w:r></w:p></w:tc>
        <w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>담당</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>개발</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>백엔드</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>김철수</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>
        <w:tc><w:p><w:r><w:t>프론트엔드</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>이영희</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;

    let bytes = build_docx(doc, &[("word/styles.xml", styles)]);
    let extracted = extract_document(&bytes).expect("docx extracts cleanly");
    assert_eq!(extracted.format, DocumentFormat::Docx);
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Heading {
                level: 1,
                text: "연간 프로젝트 계획".to_owned(),
            },
            DocBlock::Heading {
                level: 2,
                text: "일정 요약".to_owned(),
            },
            DocBlock::Paragraph("첫 줄\n둘째 줄".to_owned()),
            DocBlock::Table(DocTableData {
                rows: vec![
                    DocTableRow {
                        cells: vec![header_cell(1, 1, "구분"), header_cell(2, 1, "담당")],
                    },
                    DocTableRow {
                        cells: vec![
                            body_cell(1, 2, "개발"),
                            body_cell(1, 1, "백엔드"),
                            body_cell(1, 1, "김철수"),
                        ],
                    },
                    DocTableRow {
                        cells: vec![body_cell(1, 1, "프론트엔드"), body_cell(1, 1, "이영희")],
                    },
                ],
            }),
        ]
    );
}

#[test]
fn hwpx_extracts_headings_paragraphs_tables_and_skips_headers() {
    let header_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<hh:head xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head">
  <hh:refList>
    <hh:paraProperties>
      <hh:paraPr id="0"><hh:heading type="NONE" level="0"/></hh:paraPr>
      <hh:paraPr id="1"><hh:heading type="OUTLINE" level="0"/></hh:paraPr>
      <hh:paraPr id="2"><hh:heading type="OUTLINE" level="2"/></hh:paraPr>
    </hh:paraProperties>
    <hh:styles>
      <hh:style id="0" type="PARA" name="바탕글" engName="Normal" paraPrIDRef="0"/>
      <hh:style id="1" type="PARA" name="개요 1" engName="Outline 1" paraPrIDRef="1"/>
    </hh:styles>
  </hh:refList>
</hh:head>"#;

    let section0 = r#"<?xml version="1.0" encoding="UTF-8"?>
<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">
  <hp:p paraPrIDRef="1" styleIDRef="1"><hp:run><hp:t>분기 업무 보고</hp:t></hp:run></hp:p>
  <hp:p paraPrIDRef="0" styleIDRef="0">
    <hp:run><hp:header><hp:subList><hp:p><hp:run><hp:t>머리글 무시</hp:t></hp:run></hp:p></hp:subList></hp:header></hp:run>
    <hp:run><hp:t>본문 설명 &amp; 메모</hp:t></hp:run>
  </hp:p>
  <hp:p paraPrIDRef="2" styleIDRef="0"><hp:run><hp:t>세부 지표</hp:t></hp:run></hp:p>
  <hp:p paraPrIDRef="0" styleIDRef="0">
    <hp:run>
      <hp:tbl rowCnt="2" colCnt="2">
        <hp:tr>
          <hp:tc header="1"><hp:subList><hp:p><hp:run><hp:t>항목</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="0" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
          <hp:tc header="1"><hp:subList><hp:p><hp:run><hp:t>결과</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="1" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
        </hp:tr>
        <hp:tr>
          <hp:tc header="0"><hp:subList><hp:p><hp:run><hp:t>가져오기</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="0" rowAddr="1"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
          <hp:tc header="0"><hp:subList><hp:p><hp:run><hp:t>완료</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="1" rowAddr="1"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
        </hp:tr>
      </hp:tbl>
    </hp:run>
  </hp:p>
</hs:sec>"#;

    let bytes = build_hwpx_with_parts(
        &[section0],
        &[("Contents/header.xml", header_xml.as_bytes())],
    );
    let extracted = extract_document(&bytes).expect("hwpx extracts cleanly");
    assert_eq!(extracted.format, DocumentFormat::Hwpx);
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Heading {
                level: 1,
                text: "분기 업무 보고".to_owned(),
            },
            DocBlock::Paragraph("본문 설명 & 메모".to_owned()),
            DocBlock::Heading {
                level: 3,
                text: "세부 지표".to_owned(),
            },
            DocBlock::Table(DocTableData {
                rows: vec![
                    DocTableRow {
                        cells: vec![
                            DocTableCell {
                                header: true,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["항목".to_owned()],
                            },
                            DocTableCell {
                                header: true,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["결과".to_owned()],
                            },
                        ],
                    },
                    DocTableRow {
                        cells: vec![
                            DocTableCell {
                                header: false,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["가져오기".to_owned()],
                            },
                            DocTableCell {
                                header: false,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["완료".to_owned()],
                            },
                        ],
                    },
                ],
            }),
        ]
    );
}

#[test]
fn hwp_extracts_outline_headings_paragraphs_and_tables_with_spans() {
    let mut doc_info = Vec::new();
    doc_info.extend_from_slice(&hwp_para_shape(None)); // id 0: normal
    doc_info.extend_from_slice(&hwp_para_shape(Some(0))); // id 1: H1
    doc_info.extend_from_slice(&hwp_para_shape(Some(1))); // id 2: H2

    let mut section = Vec::new();
    section.extend_from_slice(&hwp_para_header(0, 1, 0));
    section.extend_from_slice(&hwp_para_text_at(1, "한글 문서 제목"));

    section.extend_from_slice(&hwp_para_header(0, 0, 0));
    section.extend_from_slice(&hwp_para_text_at(1, "도입 문단입니다."));

    // Repeating page header should be skipped cleanly.
    section.extend_from_slice(&hwp_record(71, 1, b"daeh"));
    section.extend_from_slice(&hwp_para_header(2, 0, 0));
    section.extend_from_slice(&hwp_para_text_at(3, "반복 머리말"));

    section.extend_from_slice(&hwp_para_header(0, 2, 0));
    section.extend_from_slice(&hwp_para_text_at(1, "예산 표"));

    // Cells supplied out of row-major order to verify sorting by (row, col).
    let cells: &[(u16, u16, u16, u16, &[&str])] = &[
        (1, 0, 1, 1, &["서버"]),
        (0, 1, 1, 1, &["금액"]),
        (0, 0, 1, 1, &["내역"]),
        (1, 1, 1, 1, &["100만원"]),
    ];
    section.extend_from_slice(&hwp_table_records(
        1,
        HwpTableHeader::RepeatFirstRow,
        2,
        2,
        cells,
    ));

    let bytes = build_hwp_with_doc_info(1, Some(&doc_info), &[&section]);
    let extracted = extract_document(&bytes).expect("hwp extracts cleanly");
    assert_eq!(extracted.format, DocumentFormat::Hwp);
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Heading {
                level: 1,
                text: "한글 문서 제목".to_owned(),
            },
            DocBlock::Paragraph("도입 문단입니다.".to_owned()),
            DocBlock::Heading {
                level: 2,
                text: "예산 표".to_owned(),
            },
            DocBlock::Table(DocTableData {
                rows: vec![
                    DocTableRow {
                        cells: vec![
                            DocTableCell {
                                header: true,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["내역".to_owned()],
                            },
                            DocTableCell {
                                header: true,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["금액".to_owned()],
                            },
                        ],
                    },
                    DocTableRow {
                        cells: vec![
                            DocTableCell {
                                header: false,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["서버".to_owned()],
                            },
                            DocTableCell {
                                header: false,
                                colspan: 1,
                                rowspan: 1,
                                paragraphs: vec!["100만원".to_owned()],
                            },
                        ],
                    },
                ],
            }),
        ]
    );
}

#[test]
fn encrypted_documents_are_explicitly_rejected() {
    let encrypted_docx = build_encrypted_docx_cfb();
    assert_eq!(
        extract_document(&encrypted_docx),
        Err(ExtractDocumentError::Encrypted)
    );

    let encrypted_hwpx = build_encrypted_hwpx();
    assert_eq!(
        extract_document(&encrypted_hwpx),
        Err(ExtractDocumentError::Encrypted)
    );

    // HWP password (bit 1), distribution (bit 2), DRM (bit 4).
    for flag in [1 << 1, 1 << 2, 1 << 4, 1 << 8] {
        let encrypted_hwp = build_hwp(1 | flag, &[b"ignored"]);
        assert_eq!(
            extract_document(&encrypted_hwp),
            Err(ExtractDocumentError::Encrypted),
            "HWP flag {flag:#x} must be rejected as Encrypted"
        );
    }
}

#[test]
fn unsupported_corrupt_and_bomb_inputs_return_typed_errors() {
    assert_eq!(
        extract_document(b"plain text file"),
        Err(ExtractDocumentError::UnsupportedFormat)
    );
    let plain_zip = build_zip(&[("notes.txt", b"hello")]);
    assert_eq!(
        extract_document(&plain_zip),
        Err(ExtractDocumentError::UnsupportedFormat)
    );
    // Legacy Word .doc is unsupported for structured wiki import.
    let legacy_doc = build_doc(
        &[DocPiece::Cp1252(b"legacy")],
        DocTable::Table0,
        DocProtection::Plain,
    );
    assert_eq!(
        extract_document(&legacy_doc),
        Err(ExtractDocumentError::UnsupportedFormat)
    );

    // Corrupt ZIP with PK signature.
    assert_eq!(
        extract_document(b"PK\x03\x04truncated-garbage"),
        Err(ExtractDocumentError::Corrupt)
    );
    // Corrupt DOCX with unclosed XML tags.
    let broken_docx = build_docx("<w:document><w:body><w:p><w:r><w:t>cut", &[]);
    assert_eq!(
        extract_document(&broken_docx),
        Err(ExtractDocumentError::Corrupt)
    );
    // Corrupt HWP with bad deflate bytes in Section0.
    let mut header = vec![0_u8; 256];
    header[..17].copy_from_slice(b"HWP Document File");
    header[36..40].copy_from_slice(&1_u32.to_le_bytes());
    let broken_hwp = build_cfb_v3(
        &[("FileHeader", header.as_slice())],
        Some(("BodyText", &[("Section0", &[0xFF, 0xFE, 0xFD, 0xFC])])),
    );
    assert_eq!(
        extract_document(&broken_hwp),
        Err(ExtractDocumentError::Corrupt)
    );

    // ZIP decompression bomb: 40 MiB of spaces inside word/document.xml compresses tiny
    // but exceeds MAX_UNPACKED_BYTES (32 MiB).
    let mut bomb_xml = String::from(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>"#,
    );
    bomb_xml.push_str(&" ".repeat(34 * 1024 * 1024));
    bomb_xml.push_str("</w:t></w:r></w:p></w:body></w:document>");
    let bomb_docx = build_docx(&bomb_xml, &[]);
    assert_eq!(
        extract_document(&bomb_docx),
        Err(ExtractDocumentError::LimitsExceeded)
    );
}

#[test]
fn docx_caps_vmerge_width_under_huge_grid_span_without_oom() {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl><w:tr>"#,
    );
    xml.push_str(
        r#"<w:tc><w:tcPr><w:gridSpan w:val="1000"/><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>first</w:t></w:r></w:p></w:tc>"#,
    );
    let empty_wide = r#"<w:tc><w:tcPr><w:gridSpan w:val="1000"/><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc>"#;
    for _ in 1..20_000 {
        xml.push_str(empty_wide);
    }
    let ok_docx = build_docx(&format!("{xml}</w:tr></w:tbl></w:body></w:document>"), &[]);
    let extracted = extract_document(&ok_docx).expect("20k wide cells must stay bounded");
    let [DocBlock::Table(table)] = extracted.blocks.as_slice() else {
        panic!("expected single table block, got {:?}", extracted.blocks);
    };
    assert_eq!(table.rows.len(), 1);
    assert_eq!(table.rows[0].cells.len(), 20_000);
    assert_eq!(table.rows[0].cells[0].paragraphs, vec!["first".to_owned()]);

    // One additional cell pushes past MAX_DOC_TABLE_CELLS (20,000) immediately.
    xml.push_str(empty_wide);
    let over_docx = build_docx(&format!("{xml}</w:tr></w:tbl></w:body></w:document>"), &[]);
    assert_eq!(
        extract_document(&over_docx),
        Err(ExtractDocumentError::LimitsExceeded)
    );
}

#[test]
fn enforces_incremental_row_paragraph_and_nested_cell_budgets() {
    // 1. Empty <w:tr> flood (> 20,000 rows).
    let docx_empty_rows = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl>{}</w:tbl></w:body></w:document>"#,
        "<w:tr></w:tr>".repeat(20_001)
    );
    assert_eq!(
        extract_document(&build_docx(&docx_empty_rows, &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );

    // 2. Empty <hp:tr> flood (> 20,000 rows) in HWPX.
    let hwpx_empty_rows = format!(
        r#"<?xml version="1.0"?><hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph"><hp:p><hp:run><hp:tbl>{}</hp:tbl></hp:run></hp:p></hs:sec>"#,
        "<hp:tr></hp:tr>".repeat(20_001)
    );
    assert_eq!(
        extract_document(&build_hwpx_with_parts(&[&hwpx_empty_rows], &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );

    // 3. In-cell paragraph count flood (> 20,000 non-empty <w:p> inside one <w:tc>).
    let cell_para_count = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl></w:body></w:document>"#,
        "<w:p><w:r><w:t>a</w:t></w:r></w:p>".repeat(20_001)
    );
    assert_eq!(
        extract_document(&build_docx(&cell_para_count, &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );

    // 4. In-cell paragraph byte flood (~5 MiB across 100 paragraphs inside one <w:tc>,
    //    each under MAX_DOC_PARAGRAPH_BYTES so cumulative MAX_DOC_TEXT_BYTES triggers).
    let para_50k = format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", "x".repeat(50_000));
    let cell_para_bytes = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl></w:body></w:document>"#,
        para_50k.repeat(100)
    );
    assert_eq!(
        extract_document(&build_docx(&cell_para_bytes, &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );

    // 5. Nested table cell floods in DOCX and HWPX (> 20,000 cells at table_depth > 1).
    let docx_nested = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl><w:tr><w:tc><w:tbl><w:tr>{}</w:tr></w:tbl></w:tc></w:tr></w:tbl></w:body></w:document>"#,
        "<w:tc/>".repeat(20_001)
    );
    assert_eq!(
        extract_document(&build_docx(&docx_nested, &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );
    let hwpx_nested = format!(
        r#"<?xml version="1.0"?><hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph"><hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:tbl><hp:tr>{}</hp:tr></hp:tbl></hp:run></hp:p></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p></hs:sec>"#,
        "<hp:tc/>".repeat(20_001)
    );
    assert_eq!(
        extract_document(&build_hwpx_with_parts(&[&hwpx_nested], &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );
}

#[test]
fn rejects_xml_comment_and_skipped_element_decompression_bombs() {
    // 34 MiB inside an XML comment emits zero text into DocBuilder, directly exercising
    // StrictByteSource's MAX_UNPACKED_BYTES (32 MiB) cap.
    let mut comment_bomb = String::with_capacity(34 * 1024 * 1024 + 256);
    comment_bomb.push_str(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><!-- "#,
    );
    comment_bomb.push_str(&"a".repeat(34 * 1024 * 1024));
    comment_bomb.push_str(" --><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>");
    assert_eq!(
        extract_document(&build_docx(&comment_bomb, &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );

    // 34 MiB inside a skipped <w:del> revision also emits zero text into DocBuilder.
    let mut del_bomb = String::with_capacity(34 * 1024 * 1024 + 256);
    del_bomb.push_str(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:del><w:r><w:delText>"#,
    );
    del_bomb.push_str(&"b".repeat(34 * 1024 * 1024));
    del_bomb
        .push_str("</w:delText></w:r></w:del><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>");
    assert_eq!(
        extract_document(&build_docx(&del_bomb, &[])),
        Err(ExtractDocumentError::LimitsExceeded)
    );
}

#[test]
fn docx_preserves_explicit_body_text_outline_handles_style_cycles_and_xml_strictness() {
    let styles = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:pPr><w:outlineLvl w:val="9"/></w:pPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="SubBody">
    <w:basedOn w:val="Heading1"/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="CycleA">
    <w:basedOn w:val="CycleB"/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="CycleB">
    <w:basedOn w:val="CycleA"/>
  </w:style>
</w:styles>"#;
    let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Explicit body text</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="SubBody"/></w:pPr><w:r><w:t>Inherited body text</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="CycleA"/></w:pPr><w:r><w:t>Cycle terminates</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
    let extracted = extract_document(&build_docx(doc, &[("word/styles.xml", styles)]))
        .expect("explicit body-text outline and cyclic basedOn extract cleanly");
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Paragraph("Explicit body text".to_owned()),
            DocBlock::Paragraph("Inherited body text".to_owned()),
            DocBlock::Paragraph("Cycle terminates".to_owned()),
        ]
    );

    // Exceeding MAX_XML_DEPTH (256) is refused as Corrupt.
    let deep = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}x{}</w:body></w:document>"#,
        "<w:r>".repeat(260),
        "</w:r>".repeat(260)
    );
    assert_eq!(
        extract_document(&build_docx(&deep, &[])),
        Err(ExtractDocumentError::Corrupt)
    );

    // Trailing non-whitespace bytes or a second root element after root close are refused.
    let trailing = r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>junk"#;
    assert_eq!(
        extract_document(&build_docx(trailing, &[])),
        Err(ExtractDocumentError::Corrupt)
    );
    let two_roots = r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document><extra/>"#;
    assert_eq!(
        extract_document(&build_docx(two_roots, &[])),
        Err(ExtractDocumentError::Corrupt)
    );
}

#[test]
fn hwp_preserves_trailing_rowspan_rows_and_accurate_plain_stream_budget() {
    // 1. 3-row HWP table where row 2 is fully covered by vertical merges from rows 0 and 1.
    let mut section = Vec::new();
    let cells: &[(u16, u16, u16, u16, &[&str])] = &[
        (0, 0, 1, 3, &["병합"]),
        (0, 1, 1, 1, &["1행"]),
        (1, 1, 1, 2, &["2-3행"]),
    ];
    section.extend_from_slice(&hwp_table_records(1, HwpTableHeader::Plain, 3, 2, cells));
    let hwp = build_hwp_with_doc_info(1, None, &[&section]);
    let extracted = extract_document(&hwp).expect("hwp trailing rowspan extracts");
    let [DocBlock::Table(table)] = extracted.blocks.as_slice() else {
        panic!("expected table, got {:?}", extracted.blocks);
    };
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[0].cells[0].rowspan, 3);
    assert_eq!(table.rows[1].cells[0].rowspan, 2);
    assert_eq!(table.rows[2].cells, Vec::<DocTableCell>::new());

    // 2. Uncompressed HWP (flags = 0, StreamCompression::Plain) totaling ~120 KiB across
    //    DocInfo + Section0 must NOT be double-charged against a 180 KiB budget
    //    (double charging would consume ~240 KiB and fail with LimitsExceeded).
    let dummy_payload = vec![0_u8; 40_000];
    let dummy_record = hwp_record(99, 0, &dummy_payload);
    let mut big_doc_info = Vec::with_capacity(dummy_record.len() * 3);
    for _ in 0..3 {
        big_doc_info.extend_from_slice(&dummy_record);
    }
    let mut plain_section = Vec::new();
    plain_section.extend_from_slice(&hwp_para_header(0, 0, 0));
    plain_section.extend_from_slice(&hwp_para_text_at(1, "비압축 본문"));
    let plain_hwp = build_hwp_with_doc_info(0, Some(&big_doc_info), &[&plain_section]);
    let cfb = super::cfb::Cfb::parse(&plain_hwp).expect("valid CFB");
    let mut tight_budget = 180 * 1024_u64;
    let plain_extracted = super::hwp_structured::extract_hwp_document(&cfb, &mut tight_budget)
        .expect("recognized as HWP")
        .expect("120 KiB plain HWP must not be double-charged against 180 KiB budget");
    assert_eq!(
        plain_extracted.blocks,
        vec![DocBlock::Paragraph("비압축 본문".to_owned())]
    );

    // 3. Cfb::read_stream_strict surfaces LimitsExceeded instead of silently returning empty.
    let mut tiny_budget = 512_u64;
    let limited = super::hwp_structured::extract_hwp_document(&cfb, &mut tiny_budget);
    assert_eq!(limited, Some(Err(ExtractDocumentError::LimitsExceeded)));
}

#[test]
fn hwpx_preserves_reading_order_around_inline_nested_table() {
    let section0 = r#"<?xml version="1.0" encoding="UTF-8"?>
<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">
  <hp:p>
    <hp:run>
      <hp:tbl rowCnt="1" colCnt="1">
        <hp:tr>
          <hp:tc header="0">
            <hp:subList>
              <hp:p>
                <hp:run><hp:t>Before</hp:t></hp:run>
                <hp:run>
                  <hp:tbl rowCnt="1" colCnt="2">
                    <hp:tr>
                      <hp:tc><hp:subList><hp:p><hp:run><hp:t>N1</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                      <hp:tc><hp:subList><hp:p><hp:run><hp:t>N2</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                    </hp:tr>
                  </hp:tbl>
                </hp:run>
                <hp:run><hp:t>After</hp:t></hp:run>
              </hp:p>
            </hp:subList>
            <hp:cellAddr colAddr="0" rowAddr="0"/>
            <hp:cellSpan colSpan="1" rowSpan="1"/>
          </hp:tc>
        </hp:tr>
      </hp:tbl>
    </hp:run>
  </hp:p>
</hs:sec>"#;
    let bytes = build_hwpx_with_parts(&[section0], &[]);
    let extracted = extract_document(&bytes).expect("inline nested table extracts cleanly");
    let [DocBlock::Table(table)] = extracted.blocks.as_slice() else {
        panic!("expected table, got {:?}", extracted.blocks);
    };
    assert_eq!(
        table.rows[0].cells[0].paragraphs,
        vec![
            "Before".to_owned(),
            "N1 | N2".to_owned(),
            "After".to_owned()
        ]
    );
}

#[test]
fn extracts_script_and_html_tags_as_plain_literal_text() {
    let payload = "<script>alert(1)</script><img src=x onerror=alert(2)>";
    let escaped = "&lt;script&gt;alert(1)&lt;/script&gt;&lt;img src=x onerror=alert(2)&gt;";

    let docx = build_docx(
        &format!(
            r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{escaped}</w:t></w:r></w:p></w:body></w:document>"#
        ),
        &[],
    );
    let hwpx = build_hwpx_with_parts(
        &[&format!(
            r#"<?xml version="1.0"?><hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph"><hp:p><hp:run><hp:t>{escaped}</hp:t></hp:run></hp:p></hs:sec>"#
        )],
        &[],
    );
    let mut hwp_sec = Vec::new();
    hwp_sec.extend_from_slice(&hwp_para_header(0, 0, 0));
    hwp_sec.extend_from_slice(&hwp_para_text_at(1, payload));
    let hwp = build_hwp_with_doc_info(1, None, &[&hwp_sec]);

    for (label, bytes) in [("docx", docx), ("hwpx", hwpx), ("hwp", hwp)] {
        let extracted = extract_document(&bytes).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(
            extracted.blocks,
            vec![DocBlock::Paragraph(payload.to_owned())],
            "{label} must preserve HTML/script payload strictly as literal text"
        );
    }
}

#[test]
fn hwpx_flattens_triple_nested_table_into_parent_cell_in_reading_order() {
    let section0 = r#"<?xml version="1.0" encoding="UTF-8"?>
<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">
  <hp:p>
    <hp:run>
      <hp:tbl rowCnt="1" colCnt="1">
        <hp:tr>
          <hp:tc header="0">
            <hp:subList>
              <hp:p><hp:run><hp:t>OuterBefore</hp:t></hp:run></hp:p>
              <hp:p>
                <hp:run>
                  <hp:tbl rowCnt="1" colCnt="2">
                    <hp:tr>
                      <hp:tc>
                        <hp:subList>
                          <hp:p>
                            <hp:run><hp:t>Before</hp:t></hp:run>
                            <hp:run>
                              <hp:tbl rowCnt="2" colCnt="2">
                                <hp:tr>
                                  <hp:tc><hp:subList><hp:p><hp:run><hp:t>I1</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                                  <hp:tc><hp:subList><hp:p><hp:run><hp:t>I2</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                                </hp:tr>
                                <hp:tr>
                                  <hp:tc><hp:subList><hp:p><hp:run><hp:t>I3</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                                  <hp:tc><hp:subList><hp:p><hp:run><hp:t>I4</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                                </hp:tr>
                              </hp:tbl>
                            </hp:run>
                            <hp:run><hp:t>After</hp:t></hp:run>
                          </hp:p>
                        </hp:subList>
                      </hp:tc>
                      <hp:tc><hp:subList><hp:p><hp:run><hp:t>MidRight</hp:t></hp:run></hp:p></hp:subList></hp:tc>
                    </hp:tr>
                  </hp:tbl>
                </hp:run>
              </hp:p>
              <hp:p><hp:run><hp:t>OuterAfter</hp:t></hp:run></hp:p>
            </hp:subList>
            <hp:cellAddr colAddr="0" rowAddr="0"/>
            <hp:cellSpan colSpan="1" rowSpan="1"/>
          </hp:tc>
        </hp:tr>
      </hp:tbl>
    </hp:run>
  </hp:p>
</hs:sec>"#;
    let bytes = build_hwpx_with_parts(&[section0], &[]);
    let extracted = extract_document(&bytes).expect("triple nested hwpx table extracts cleanly");
    let [DocBlock::Table(table)] = extracted.blocks.as_slice() else {
        panic!("expected single table block, got {:?}", extracted.blocks);
    };
    assert_eq!(
        table.rows[0].cells[0].paragraphs,
        vec![
            "OuterBefore".to_owned(),
            "Before I1 | I2 I3 | I4 After | MidRight".to_owned(),
            "OuterAfter".to_owned(),
        ],
        "3-level nested HWPX table must flatten into immediate parent cell in reading order"
    );
}

#[test]
fn docx_selects_single_supported_branch_in_mc_alternate_content() {
    let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document
  xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
  xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
  xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
  xmlns:v="urn:schemas-microsoft-com:vml"
  xmlns:ext="http://example.com/unsupported-ooxml-ext">
  <w:body>
    <w:p>
      <w:r>
        <mc:AlternateContent>
          <mc:Choice Requires="wps">
            <wps:txbx><w:txbxContent><w:p><w:r><w:t>텍스트 상자 본문</w:t></w:r></w:p></w:txbxContent></wps:txbx>
          </mc:Choice>
          <mc:Fallback>
            <v:textbox><w:txbxContent><w:p><w:r><w:t>폴백 상자 중복</w:t></w:r></w:p></w:txbxContent></v:textbox>
          </mc:Fallback>
        </mc:AlternateContent>
      </w:r>
    </w:p>
    <w:p>
      <w:r>
        <mc:AlternateContent>
          <mc:Choice Requires="ext">
            <w:p><w:r><w:t>지원되지 않는 분기</w:t></w:r></w:p>
          </mc:Choice>
          <mc:Fallback>
            <mc:AlternateContent>
              <mc:Choice Requires="wps">
                <w:p><w:r><w:t>중첩 선택 분기</w:t></w:r></w:p>
              </mc:Choice>
              <mc:Fallback>
                <w:p><w:r><w:t>중첩 폴백 중복</w:t></w:r></w:p>
              </mc:Fallback>
            </mc:AlternateContent>
          </mc:Fallback>
        </mc:AlternateContent>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#;
    let extracted =
        extract_document(&build_docx(doc, &[])).expect("mc:AlternateContent extracts cleanly");
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Paragraph("텍스트 상자 본문".to_owned()),
            DocBlock::Paragraph("중첩 선택 분기".to_owned()),
        ],
        "mc:AlternateContent must extract exactly one supported branch per frame"
    );
}

#[test]
fn docx_extracts_custom_and_strict_ooxml_wordprocessingml_namespaces() {
    let styles = r#"<?xml version="1.0" encoding="UTF-8"?>
<word:styles xmlns:word="http://purl.oclc.org/ooxml/wordprocessingml/main">
  <word:style word:type="paragraph" word:styleId="CustomH1">
    <word:name word:val="Custom Heading"/>
    <word:pPr><word:outlineLvl word:val="0"/></word:pPr>
  </word:style>
</word:styles>"#;

    let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<word:document xmlns:word="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <word:body>
    <word:p>
      <word:pPr><word:pStyle word:val="CustomH1"/></word:pPr>
      <t>접두사 없는 요소 무시</t>
      <word:r><word:t>커스텀 접두사 제목</word:t></word:r>
    </word:p>
    <ns0:p xmlns:ns0="http://purl.oclc.org/ooxml/wordprocessingml/main">
      <ns0:r><ns0:t>Strict OOXML 문단</ns0:t></ns0:r>
      <other:scope xmlns:word="http://example.com/non-wordml" xmlns:other="http://example.com/other">
        <word:t>비-WordML 스코프 텍스트 무시</word:t>
      </other:scope>
      <word:r><word:tab/><word:t>복원된 스코프</word:t></word:r>
    </ns0:p>
    <p xmlns="http://purl.oclc.org/ooxml/wordprocessingml/main">
      <foreign xmlns=""><t>기본 해제 무시</t></foreign>
      <r><t>기본 네임스페이스 문단</t></r>
    </p>
  </word:body>
</word:document>"#;

    let bytes = build_docx(doc, &[("word/styles.xml", styles)]);
    let extracted =
        extract_document(&bytes).expect("custom and strict OOXML prefixes extract cleanly");
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Heading {
                level: 1,
                text: "커스텀 접두사 제목".to_owned(),
            },
            DocBlock::Paragraph("Strict OOXML 문단 복원된 스코프".to_owned()),
            DocBlock::Paragraph("기본 네임스페이스 문단".to_owned()),
        ],
        "scoped XML namespace bindings must resolve custom, strict OOXML, and default prefixes"
    );
}

#[test]
fn docx_handles_truncated_requires_body_alternate_content_and_style_mc() {
    let styles = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles
  xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
  xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
  xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
  xmlns:ext="http://example.com/unsupported">
  <w:style w:type="paragraph" w:styleId="McHeading">
    <mc:AlternateContent>
      <mc:Choice Requires="wps">
        <w:pPr><w:outlineLvl w:val="1"/></w:pPr>
      </mc:Choice>
      <mc:Fallback>
        <w:pPr><w:outlineLvl w:val="9"/></w:pPr>
      </mc:Fallback>
    </mc:AlternateContent>
    <mc:AlternateContent>
      <mc:Choice Requires="ext">
        <w:pPr><w:outlineLvl w:val="9"/></w:pPr>
      </mc:Choice>
    </mc:AlternateContent>
  </w:style>
</w:styles>"#;

    let long_requires = format!("{} ext", "wps ".repeat(300));
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document
  xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
  xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
  xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
  xmlns:ext="http://example.com/unsupported">
  <mc:AlternateContent>
    <mc:Choice Requires="wps">
      <w:body>
        <w:p>
          <w:pPr><w:pStyle w:val="McHeading"/></w:pPr>
          <w:r><w:t>본문 래핑 제목</w:t></w:r>
        </w:p>
        <w:p>
          <mc:AlternateContent>
            <mc:Choice Requires="{long_requires}">
              <w:r><w:t>잘린 Requires 오선택</w:t></w:r>
            </mc:Choice>
            <mc:Fallback>
              <w:r><w:t>잘린 Requires 폴백</w:t></w:r>
            </mc:Fallback>
          </mc:AlternateContent>
        </w:p>
      </w:body>
    </mc:Choice>
    <mc:Fallback>
      <w:body><w:p><w:r><w:t>폴백 본문 무시</w:t></w:r></w:p></w:body>
    </mc:Fallback>
  </mc:AlternateContent>
</w:document>"#
    );

    let extracted = extract_document(&build_docx(&doc, &[("word/styles.xml", styles)]))
        .expect("body/style AlternateContent and truncated Requires extract cleanly");
    assert_eq!(
        extracted.blocks,
        vec![
            DocBlock::Heading {
                level: 2,
                text: "본문 래핑 제목".to_owned(),
            },
            DocBlock::Paragraph("잘린 Requires 폴백".to_owned()),
        ],
        "body/style mc:AlternateContent and truncated Requires must select exact supported branches"
    );
}

#[test]
fn hwpx_allows_multiple_large_nested_rows_within_parent_cell() {
    let chunk_a = "A".repeat(150 * 1024);
    let chunk_b = "B".repeat(150 * 1024);
    let section0 = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section"
        xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">
  <hp:p><hp:run><hp:tbl rowCnt="1" colCnt="1">
    <hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:tbl rowCnt="1" colCnt="1">
      <hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:tbl rowCnt="2" colCnt="1">
        <hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:t>{chunk_a}</hp:t></hp:run></hp:p></hp:subList></hp:tc></hp:tr>
        <hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:t>{chunk_b}</hp:t></hp:run></hp:p></hp:subList></hp:tc></hp:tr>
      </hp:tbl></hp:run></hp:p></hp:subList></hp:tc></hp:tr>
    </hp:tbl></hp:run></hp:p></hp:subList></hp:tc></hp:tr>
  </hp:tbl></hp:run></hp:p>
</hs:sec>"#
    );
    let extracted = extract_document(&build_hwpx_with_parts(&[&section0], &[]))
        .expect("two 150 KiB nested rows inside one parent cell must succeed");
    let [DocBlock::Table(table)] = extracted.blocks.as_slice() else {
        panic!("expected table block, got {:?}", extracted.blocks);
    };
    assert_eq!(
        table.rows[0].cells[0].paragraphs[0].len(),
        chunk_a.len() + 1 + chunk_b.len(),
        "combined 300 KiB parent cell must not fail single-paragraph MAX_DOC_PARAGRAPH_BYTES"
    );
}
