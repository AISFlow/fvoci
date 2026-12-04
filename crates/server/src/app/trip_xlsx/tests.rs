//! The importer's cases: what a workbook becomes, and what it is refused or warned for.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::sync::Arc;

use zip::write::{SimpleFileOptions, ZipWriter};

use super::*;

fn build_test_xlsx(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        for (name, body) in entries {
            zw.start_file(*name, opts).expect("start entry");
            zw.write_all(body).expect("write entry");
        }
        zw.finish().expect("finish zip");
    }
    cursor.into_inner()
}

#[test]
fn parses_shared_strings_inline_str_and_hyperlink_formula() {
    let workbook = r#"<?xml version="1.0"?>
<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
<sheet name="일정" sheetId="1" r:id="rId1"/>
<sheet name="동행" sheetId="2" r:id="rId2"/>
<sheet name="경비" sheetId="3" r:id="rId3"/>
  </sheets>
</workbook>"#;
    let rels = r#"<?xml version="1.0"?>
<Relationships>
  <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Target="worksheets/sheet3.xml"/>
</Relationships>"#;
    let shared = r#"<?xml version="1.0"?>
<sst><si><t>날짜</t></si><si><t>제목</t></si><si><t>지도</t></si><si><t>도착</t></si></sst>"#;
    let sheet1 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c></row>
  <row r="2">
<c r="A2" t="inlineStr"><is><t>2026-08-01</t></is></c>
<c r="B2" t="inlineStr"><is><t>Mather Point</t></is></c>
<c r="C2"><f>HYPERLINK("https://www.google.com/maps/@36.0617,-112.1079,15z", "Maps")</f></c>
<c r="D2"><v>0.375</v></c>
  </row>
</sheetData></worksheet>"#;
    let sheet2 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="inlineStr"><is><t>이름</t></is></c></row>
  <row r="2"><c r="A2" t="inlineStr"><is><t>Alice</t></is></c></row>
</sheetData></worksheet>"#;
    let sheet3 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1">
<c r="A1" t="inlineStr"><is><t>날짜</t></is></c>
<c r="B1" t="inlineStr"><is><t>항목</t></is></c>
<c r="C1" t="inlineStr"><is><t>결제자</t></is></c>
<c r="D1" t="inlineStr"><is><t>금액</t></is></c>
<c r="E1" t="inlineStr"><is><t>통화</t></is></c>
  </row>
  <row r="2">
<c r="A2" t="inlineStr"><is><t>2026-08-01</t></is></c>
<c r="B2" t="inlineStr"><is><t>Dinner</t></is></c>
<c r="C2" t="inlineStr"><is><t>Alice</t></is></c>
<c r="D2"><v>45.50</v></c>
<c r="E2" t="inlineStr"><is><t>USD</t></is></c>
  </row>
</sheetData></worksheet>"#;
    let bytes = build_test_xlsx(&[
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/sharedStrings.xml", shared.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet1.as_bytes()),
        ("xl/worksheets/sheet2.xml", sheet2.as_bytes()),
        ("xl/worksheets/sheet3.xml", sheet3.as_bytes()),
    ]);
    let parsed =
        parse_xlsx_to_bundle(&bytes, "Fallback", ExternalGeoDefault::Blocked).expect("valid xlsx");
    assert_eq!(parsed.bundle.stops.len(), 1, "1 stop");
    assert_eq!(
        parsed.bundle.stops[0].arrive_time.as_deref(),
        Some("09:00"),
        "excel time"
    );
    assert!(
        (parsed.bundle.stops[0].lat.expect("lat") - 36.0617).abs() < 1e-4,
        "lat"
    );
    assert_eq!(parsed.bundle.expenses.len(), 1, "1 expense");
    assert_eq!(parsed.bundle.expenses[0].amount_minor, 4550, "USD cents");
    assert_eq!(
        parsed.bundle.expenses[0].paid_by_traveler_id.as_deref(),
        Some(parsed.bundle.travelers[0].id.as_str()),
        "payer matched"
    );
}

#[test]
fn rejects_invalid_or_zip_bomb_payload_with_422() {
    let bad = parse_xlsx_to_bundle(b"not a zip", "Bad", ExternalGeoDefault::Blocked);
    assert_eq!(bad.err().map(|e| e.status()), Some(422), "non-zip 422");

    let huge = vec![b' '; 40 * 1024 * 1024];
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("xl/workbook.xml", opts).expect("wb");
        zw.write_all(b"<workbook><sheets><sheet name=\"S1\" r:id=\"rId1\"/></sheets></workbook>")
            .expect("wb");
        zw.start_file("xl/sharedStrings.xml", opts).expect("ss");
        zw.write_all(&huge).expect("huge");
        zw.finish().expect("finish");
    }
    let bomb = parse_xlsx_to_bundle(&cursor.into_inner(), "Bomb", ExternalGeoDefault::Blocked);
    assert_eq!(bomb.err().map(|e| e.status()), Some(422), "zip bomb 422");
}

/// A workbook of `sheets` (name, worksheet XML) and the shared strings `shared`.
fn workbook(sheets: &[(&str, String)], shared: &str) -> Vec<u8> {
    let mut book = String::from("<workbook><sheets>");
    let mut rels = String::from("<Relationships>");
    for (i, (name, _)) in sheets.iter().enumerate() {
        let n = i + 1;
        write!(
            book,
            "<sheet name=\"{name}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>"
        )
        .expect("a String takes it");
        write!(
            rels,
            "<Relationship Id=\"rId{n}\" Target=\"worksheets/sheet{n}.xml\"/>"
        )
        .expect("a String takes it");
    }
    book.push_str("</sheets></workbook>");
    rels.push_str("</Relationships>");
    let paths: Vec<String> = (1..=sheets.len())
        .map(|n| format!("xl/worksheets/sheet{n}.xml"))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("xl/workbook.xml", book.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/sharedStrings.xml", shared.as_bytes()),
    ];
    for (path, (_, xml)) in paths.iter().zip(sheets) {
        entries.push((path.as_str(), xml.as_bytes()));
    }
    build_test_xlsx(&entries)
}

/// A worksheet whose rows are the inline-string cells of `rows`.
fn inline_sheet(rows: &[&[&str]]) -> String {
    let mut xml = String::from("<worksheet><sheetData>");
    for (r, cells) in rows.iter().enumerate() {
        write!(xml, "<row r=\"{}\">", r + 1).expect("a String takes it");
        for cell in *cells {
            write!(xml, "<c t=\"inlineStr\"><is><t>{cell}</t></is></c>")
                .expect("a String takes it");
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

/// A worksheet of `rows` rows of 64 cells, each showing shared string 0.
fn shared_bomb_sheet(rows: usize) -> String {
    let row: String = "<c t=\"s\"><v>0</v></c>".repeat(64);
    let mut xml = String::from("<worksheet><sheetData>");
    for r in 0..rows {
        write!(xml, "<row r=\"{}\">{row}</row>", r + 1).expect("a String takes it");
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

fn parse(bytes: &[u8]) -> Result<ParsedWorkbook, AppError> {
    parse_xlsx_to_bundle(bytes, "Fallback", ExternalGeoDefault::Blocked)
}

#[test]
fn one_long_shared_string_shown_by_many_cells_is_refused_not_copied() {
    let shared = format!("<sst><si><t>{}</t></si></sst>", "가".repeat(30_000));
    let bytes = workbook(&[("일정", shared_bomb_sheet(200))], &shared);
    assert_eq!(
        parse(&bytes).err().map(|e| e.status()),
        Some(422),
        "12,800 cells of 90 KB each go past the budget"
    );
}

#[test]
fn a_shared_string_table_of_millions_of_empty_entries_is_refused() {
    // 6.6 million `<si/>`: 33 MB of XML, under the 32 MiB the archive may decompress to,
    // which held one slot each would cost hundreds of MiB.
    let mut shared = String::with_capacity(6_600_000 * 5 + 16);
    shared.push_str("<sst>");
    for _ in 0..6_600_000 {
        shared.push_str("<si/>");
    }
    shared.push_str("</sst>");
    let book =
        r#"<workbook><sheets><sheet name="일정" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    let rels = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#;
    let sheet = inline_sheet(&[&["날짜", "제목"]]);
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in [
            ("xl/workbook.xml", book.as_bytes()),
            ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
            ("xl/sharedStrings.xml", shared.as_bytes()),
            ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
        ] {
            zw.start_file(name, opts).expect("start entry");
            zw.write_all(body).expect("write entry");
        }
        zw.finish().expect("finish zip");
    }
    drop(shared);
    let bytes = cursor.into_inner();
    assert!(
        bytes.len() < 64 * 1024,
        "a small upload: {} bytes",
        bytes.len()
    );
    let refused = parse(&bytes).err().expect("refused");
    assert_eq!(refused.status(), 422, "unprocessable");
    assert_eq!(
        refused.body().detail,
        "xlsx cells exceed the safe size limit",
        "refused by the budget, not by the decompression cap"
    );
}

#[test]
fn a_cell_longer_than_excel_allows_is_refused() {
    let shared = format!("<sst><si><t>{}</t></si></sst>", "x".repeat(32_768));
    let bytes = workbook(&[("일정", shared_bomb_sheet(1))], &shared);
    assert_eq!(
        parse(&bytes).err().map(|e| e.status()),
        Some(422),
        "shared string"
    );

    let title = "x".repeat(50_000);
    let sheet = inline_sheet(&[&["날짜", "제목"], &["2026-08-01", &title]]);
    let bytes = workbook(&[("일정", sheet)], "<sst/>");
    assert_eq!(
        parse(&bytes).err().map(|e| e.status()),
        Some(422),
        "50k-char title"
    );
}

#[test]
fn a_sheet_the_importer_does_not_read_is_not_parsed() {
    let shared = format!("<sst><si><t>{}</t></si></sst>", "가".repeat(30_000));
    let bytes = workbook(&[("Notes", shared_bomb_sheet(200))], &shared);
    let parsed = parse(&bytes).expect("the unread sheet costs nothing");
    assert_eq!(
        parsed.warnings,
        ["skipped unrecognized sheet: Notes"],
        "named, not parsed"
    );
}

#[test]
fn rows_go_through_the_api_checks_and_links_are_web_links_only() {
    let long_title = "t".repeat(5_000);
    let stops = inline_sheet(&[
        &["날짜", "제목", "지도"],
        &["2026-08-01", "A&#0;B", ""],
        &["2026-08-01", &long_title, ""],
        &["2026-08-01", "Linked", ""],
        &["2026-08-01", "Web", ""],
    ])
    .replace(
        "<is><t>Linked</t></is></c><c t=\"inlineStr\"><is><t></t></is></c>",
        "<is><t>Linked</t></is></c><c><f>HYPERLINK(\"javascript:alert(1)\", \"x\")</f></c>",
    )
    .replace(
        "<is><t>Web</t></is></c><c t=\"inlineStr\"><is><t></t></is></c>",
        "<is><t>Web</t></is></c><c><f>HYPERLINK(\"https://example.com/map\", \"y\")</f></c>",
    );
    assert!(
        stops.contains("javascript:alert"),
        "the link is in the sheet"
    );
    assert!(
        stops.contains("https://example.com/map"),
        "and the web link"
    );
    let packing = inline_sheet(&[&["품목", "수량"], &["여권", "1"]]);
    let bytes = workbook(&[("일정", stops), ("준비물", packing)], "<sst/>");
    let parsed = parse(&bytes).expect("valid workbook");
    let titles: Vec<&str> = parsed
        .bundle
        .stops
        .iter()
        .map(|s| s.title.as_str())
        .collect();
    assert_eq!(
        titles,
        ["AB", "Linked", "Web"],
        "NUL dropped, the long title skipped"
    );
    let links: Vec<&str> = parsed
        .bundle
        .stops
        .iter()
        .map(|s| s.maps_url.as_str())
        .collect();
    assert_eq!(
        links,
        ["", "", "https://example.com/map"],
        "no javascript: link, the web link kept"
    );
    assert!(
        parsed
            .warnings
            .iter()
            .any(|w| w.starts_with("일정 row 2: skipped")),
        "the skipped row is named: {:?}",
        parsed.warnings
    );
    assert_eq!(
        parsed.bundle.packing_items.len(),
        1,
        "준비물 is the packing list"
    );
    assert!(parsed.bundle.tasks.is_empty(), "not the tasks");
}

#[test]
fn a_list_takes_no_more_rows_than_a_trip_holds_and_warnings_are_bounded() {
    let mut rows: Vec<Vec<String>> = vec![vec!["이름".to_owned()]];
    rows.extend((0..250).map(|i| vec![format!("T{i}")]));
    let refs: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| row.iter().map(String::as_str).collect())
        .collect();
    let slices: Vec<&[&str]> = refs.iter().map(Vec::as_slice).collect();
    let travelers = inline_sheet(&slices);
    let unread: Vec<(String, String)> = (0..60)
        .map(|i| (format!("Other {i}"), inline_sheet(&[&["x"]])))
        .collect();
    let mut sheets: Vec<(&str, String)> = vec![("동행", travelers)];
    sheets.extend(
        unread
            .iter()
            .map(|(name, xml)| (name.as_str(), xml.clone())),
    );
    let parsed = parse(&workbook(&sheets, "<sst/>")).expect("valid workbook");
    assert_eq!(
        parsed.bundle.travelers.len(),
        200,
        "a trip holds 200 travelers"
    );
    assert_eq!(
        parsed.warnings.len(),
        MAX_WARNINGS + 1,
        "bounded, then counted"
    );
    assert!(
        parsed
            .warnings
            .iter()
            .any(|w| w == "travelers: only the first 200 rows are imported"),
        "the cap is said once"
    );
    assert_eq!(
        parsed.warnings.last().map(String::as_str),
        Some("…and 11 more warnings"),
        "60 unread sheets and one cap"
    );
}

#[test]
fn more_than_64_sheets_are_refused() {
    let sheets: Vec<(String, String)> = (0..65)
        .map(|i| (format!("S{i}"), inline_sheet(&[&["x"]])))
        .collect();
    let refs: Vec<(&str, String)> = sheets
        .iter()
        .map(|(name, xml)| (name.as_str(), xml.clone()))
        .collect();
    let bytes = workbook(&refs, "<sst/>");
    assert_eq!(
        parse(&bytes).err().map(|e| e.status()),
        Some(422),
        "65 sheets"
    );
}

/// A cell of text, as a string cell holds it.
fn text_cell(text: &str) -> XlsxCell {
    XlsxCell {
        text: Arc::from(text),
        ..XlsxCell::default()
    }
}

/// A numeric cell (a `<v>` with no type) that holds `value`.
fn number_cell(value: &str) -> XlsxCell {
    XlsxCell {
        is_numeric: true,
        ..text_cell(value)
    }
}

#[test]
fn a_booking_cell_keeps_its_time_of_day() {
    let cases = [
        (text_cell("2026-07-10"), Some("2026-07-10")),
        (text_cell("2026-07-10 14:30"), Some("2026-07-10T14:30")),
        (text_cell("2026-07-10T14:30"), Some("2026-07-10T14:30")),
        (text_cell("2026/07/10 9:05:59"), Some("2026-07-10T09:05")),
        (
            text_cell("2026.07.10T14:30:00.000"),
            Some("2026-07-10T14:30"),
        ),
        (text_cell("2026-07-10 noon"), Some("2026-07-10")),
        (text_cell("2026-07-10 25:00"), Some("2026-07-10")),
        (text_cell("2026-07-10 14:30 PM"), Some("2026-07-10")),
        (text_cell("2026-07-1014:30"), Some("2026-07-10")),
        (number_cell("46213"), Some("2026-07-10")),
        (number_cell("46213.604166666664"), Some("2026-07-10T14:30")),
        (number_cell("46213.25"), Some("2026-07-10T06:00")),
        (number_cell("46213.99999"), Some("2026-07-11")),
        (number_cell("0.5"), None),
        (text_cell("not a date"), None),
        (text_cell(""), None),
    ];
    for (cell, want) in cases {
        assert_eq!(
            ooxml::parse_cell_date_time(&cell).as_deref(),
            want,
            "{:?} (numeric: {})",
            cell.text,
            cell.is_numeric
        );
    }
}

#[test]
fn an_imported_booking_keeps_its_start_and_end_times() {
    let sheet = inline_sheet(&[
        &["종류", "업체", "시작", "종료"],
        &["숙소", "Text", "2026-07-10 14:30", "2026-07-12T11:00"],
        &["숙소", "Serial", "S1", "S2"],
        &["숙소", "Days", "2026-07-10", "S3"],
    ])
    .replace(
        "<c t=\"inlineStr\"><is><t>S1</t></is></c>",
        "<c><v>46213.604166666664</v></c>",
    )
    .replace(
        "<c t=\"inlineStr\"><is><t>S2</t></is></c>",
        "<c><v>46213.75</v></c>",
    )
    .replace(
        "<c t=\"inlineStr\"><is><t>S3</t></is></c>",
        "<c><v>46214</v></c>",
    );
    let parsed = parse(&workbook(&[("예약", sheet)], "<sst/>")).expect("valid workbook");
    let times: Vec<(&str, &str, &str)> = parsed
        .bundle
        .bookings
        .iter()
        .map(|b| (b.provider.as_str(), b.start_at.as_str(), b.end_at.as_str()))
        .collect();
    assert_eq!(
        times,
        [
            ("Text", "2026-07-10T14:30", "2026-07-12T11:00"),
            ("Serial", "2026-07-10T14:30", "2026-07-10T18:00"),
            ("Days", "2026-07-10", "2026-07-11"),
        ],
        "warnings: {:?}",
        parsed.warnings
    );
}
