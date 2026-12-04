//! Tests of reading a spreadsheet and mapping its columns.

use fvoci_model::{
    ColumnMapping, ColumnTarget, ImportColumn, PropertyType, SpreadsheetEncoding,
    SpreadsheetFormat, SpreadsheetWarningCode,
};

use super::columns::{Destination, map_rows, preview_of};
use super::read::{column_letters, decode_text, file_stem, read_grid};
use crate::error::Reason;

fn reason_of(error: &crate::error::AppError) -> Option<Reason> {
    error.reason()
}

#[test]
fn text_is_decoded_by_its_mark_else_as_utf8_else_as_cp949() {
    let (text, encoding) = decode_text("\u{feff}a,b".as_bytes()).expect("UTF-8 with its mark");
    assert_eq!(
        (text.as_str(), encoding),
        ("a,b", SpreadsheetEncoding::Utf8)
    );
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain("가,b".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let (text, encoding) = decode_text(&utf16).expect("UTF-16 with its mark");
    assert_eq!(
        (text.as_str(), encoding),
        ("가,b", SpreadsheetEncoding::Utf16)
    );
    let (cp949, _, _) = encoding_rs::EUC_KR.encode("똠방각하,뷁");
    let (text, encoding) = decode_text(&cp949).expect("CP949");
    assert_eq!(
        (text.as_str(), encoding),
        ("똠방각하,뷁", SpreadsheetEncoding::EucKr)
    );
    let refused = decode_text(&[0xFF, 0x41]).expect_err("neither");
    assert_eq!(reason_of(&refused), Some(Reason::SpreadsheetUnreadable));
}

#[test]
fn rows_are_numbered_as_a_spreadsheet_numbers_them() {
    let text = "Title;Note\r\n\r\nfirst;\"two\r\nlines\"\r\nsecond;x\r\n";
    let grid = read_grid("rows.txt", text.as_bytes(), None).expect("read");
    assert_eq!(
        grid.format,
        SpreadsheetFormat::Csv,
        "semicolons are sniffed"
    );
    let numbers: Vec<u32> = grid.rows.iter().map(|row| row.number).collect();
    assert_eq!(
        numbers,
        [3, 4],
        "a blank line is a row, a quoted break none"
    );
    assert_eq!(grid.rows[0].cell(1), "two\nlines");
    assert_eq!(grid.skipped_empty_rows, 1);
}

#[test]
fn a_blank_line_first_is_passed_for_the_delimiter_and_a_row_cleaned_empty_goes() {
    let grid = read_grid("lead.csv", b"\r\n  \r\nTitle;Note\r\nA;B\r\n", None).expect("read");
    assert_eq!(grid.headers, ["Title", "Note"]);
    assert_eq!(grid.rows[0].cell(1), "B");
    assert_eq!(grid.rows[0].number, 4);

    // A first row of control characters alone is no header: it goes, with a warning.
    let grid = read_grid("bell.csv", b"\x07\nTitle\nTask\n", None).expect("read");
    assert_eq!(grid.headers, ["Title"]);
    let numbers: Vec<u32> = grid.rows.iter().map(|row| row.number).collect();
    assert_eq!(numbers, [3]);
    assert!(
        grid.warnings
            .into_list()
            .iter()
            .any(|warning| warning.code == SpreadsheetWarningCode::ControlCharacters)
    );
}

#[test]
fn a_row_of_delimiters_is_read_without_a_field_for_each() {
    let commas = ",".repeat(1 << 20);
    // What is past the 64th column, with something in it, refuses the sheet.
    let text = format!("Title\nTask{commas}x\n");
    let refused = read_grid("wide.csv", text.as_bytes(), None).expect_err("too wide");
    assert_eq!(reason_of(&refused), Some(Reason::SpreadsheetTooLarge));
    assert!(
        refused
            .to_string()
            .contains("row 2 has more than 64 columns")
    );
    // Blank, it is let go: the rows keep their numbers and the cells before it.
    let text = format!("Title\nTask{commas}\n{commas}\nNext\n");
    let grid = read_grid("blank.csv", text.as_bytes(), None).expect("read");
    let rows: Vec<(u32, Vec<String>)> = grid
        .rows
        .into_iter()
        .map(|row| (row.number, row.cells))
        .collect();
    assert_eq!(
        rows,
        [(2, vec!["Task".to_owned()]), (4, vec!["Next".to_owned()])]
    );
    // 64 columns are read whole.
    let row: Vec<String> = (1..=64).map(|at| format!("c{at}")).collect();
    let text = format!("{}\n{}\n", row.join(","), row.join(","));
    let grid = read_grid("full.csv", text.as_bytes(), None).expect("64 columns");
    assert_eq!(grid.rows[0].cells, row);
}

#[test]
fn quoted_fields_are_read_as_the_csv_crate_reads_them() {
    let text = "Title,Note\r\n\"a\"\"b\"c,\"x,y\"\rq\"r,\"\"\n\"open\nend";
    let grid = read_grid("quotes.csv", text.as_bytes(), None).expect("read");
    let rows: Vec<(u32, Vec<String>)> = grid
        .rows
        .into_iter()
        .map(|row| (row.number, row.cells))
        .collect();
    assert_eq!(
        rows,
        [
            (2, vec!["a\"bc".to_owned(), "x,y".to_owned()]),
            (3, vec!["q\"r".to_owned()]),
            (4, vec!["open\nend".to_owned()]),
        ]
    );
}

#[test]
fn a_cell_that_nfc_makes_too_long_is_refused() {
    // U+0344 is two bytes, and NFC makes it U+0308 U+0301: four.
    let cell = "\u{344}".repeat(20_000);
    let text = format!("Title\n{cell}\n");
    assert!(cell.len() <= fvoci_model::SPREADSHEET_MAX_CELL_BYTES);
    let refused = read_grid("nfc.csv", text.as_bytes(), None).expect_err("too long in NFC");
    assert_eq!(reason_of(&refused), Some(Reason::SpreadsheetTooLarge));
}

#[test]
fn headers_are_named_and_control_characters_go() {
    let text = "Name,,name,Name\na\u{0}b,c\u{7}\u{1b},,d\n";
    let grid = read_grid("h.csv", text.as_bytes(), None).expect("read");
    assert_eq!(grid.headers, ["Name", "B", "name (2)", "Name (3)"]);
    assert_eq!(grid.rows[0].cells, ["ab", "c", "", "d"]);
    let codes: Vec<SpreadsheetWarningCode> = grid
        .warnings
        .into_list()
        .into_iter()
        .map(|warning| warning.code)
        .collect();
    assert_eq!(
        codes,
        [
            SpreadsheetWarningCode::ControlCharacters,
            SpreadsheetWarningCode::HeaderRenamed,
            SpreadsheetWarningCode::HeaderRenamed,
            SpreadsheetWarningCode::HeaderRenamed,
        ]
    );
    let decomposed = "제목\n\u{1100}\u{1161}\n";
    let grid = read_grid("n.csv", decomposed.as_bytes(), None).expect("read");
    assert_eq!(grid.rows[0].cells, ["가"], "in NFC");
}

#[test]
fn names_are_read_as_a_spreadsheet_writes_them() {
    assert_eq!(column_letters(0), "A");
    assert_eq!(column_letters(25), "Z");
    assert_eq!(column_letters(26), "AA");
    assert_eq!(column_letters(63), "BL");
    assert_eq!(file_stem("dir/보고서.final.CSV"), "보고서.final");
    assert_eq!(file_stem("noext"), "noext");
}

#[test]
fn a_text_has_one_sheet_named_by_its_file() {
    let grid = read_grid("plan.csv", b"a\n1\n", Some("plan")).expect("its one sheet");
    assert_eq!(grid.sheets, ["plan"]);
    let refused = read_grid("plan.csv", b"a\n1\n", Some("other")).expect_err("no such sheet");
    assert_eq!(reason_of(&refused), Some(Reason::SpreadsheetSheetMissing));
}

#[test]
fn the_preview_infers_and_samples() {
    let text = "Id,Task,Stage\n1,Write,Todo\n2,Read,Todo\n";
    let grid = read_grid("t.csv", text.as_bytes(), None).expect("read");
    let preview = preview_of(grid, "t.csv".to_owned());
    let targets: Vec<(ColumnTarget, PropertyType)> = preview
        .inferred_columns
        .iter()
        .map(|column| (column.target, column.property_type))
        .collect();
    assert_eq!(
        targets,
        [
            (ColumnTarget::NewProperty, PropertyType::Number),
            (ColumnTarget::Title, PropertyType::Text),
            (ColumnTarget::NewProperty, PropertyType::Select),
        ]
    );
    assert_eq!(preview.inferred_columns[2].options, ["Todo"]);
    assert_eq!(preview.sample_rows.len(), 2);
    assert_eq!(preview.total_rows, 2);
}

#[test]
fn a_column_with_nothing_in_any_row_is_skipped() {
    let grid = read_grid("u.csv", b"Task,Unused\nWrite,\nRead,\n", None).expect("read");
    let preview = preview_of(grid, "u.csv".to_owned());
    let targets: Vec<ColumnTarget> = preview
        .inferred_columns
        .iter()
        .map(|column| column.target)
        .collect();
    assert_eq!(targets, [ColumnTarget::Title, ColumnTarget::Skip]);

    // A value past the rows sampled keeps the column.
    let text = format!(
        "Task,Late\n{}last,here\n",
        "t,\n".repeat(fvoci_model::SPREADSHEET_INFERENCE_ROWS + 1)
    );
    let grid = read_grid("l.csv", text.as_bytes(), None).expect("read");
    let preview = preview_of(grid, "l.csv".to_owned());
    assert_eq!(
        preview.inferred_columns[1].target,
        ColumnTarget::NewProperty
    );
}

#[test]
fn rows_are_mapped_and_empty_ones_skipped() {
    let text = "Task,Note,Points\nA,**b**,1\n,,\n,,3\n,ignored,\n";
    let grid = read_grid("t.csv", text.as_bytes(), None).expect("read");
    let columns = [
        ColumnMapping {
            column: 0,
            target: ColumnTarget::Title,
            property_id: None,
            name: None,
            property_type: None,
        },
        ColumnMapping {
            column: 2,
            target: ColumnTarget::NewProperty,
            property_id: None,
            name: Some("  ".to_owned()),
            property_type: Some(PropertyType::Number),
        },
    ];
    let mapped = map_rows(grid, &columns, Destination::NewBoard).expect("mapped");
    assert_eq!(
        mapped.cards.columns,
        [ImportColumn::New {
            column: 2,
            name: "Points".to_owned(),
            property_type: PropertyType::Number,
        }]
    );
    let rows: Vec<(u32, &str)> = mapped
        .cards
        .rows
        .iter()
        .map(|row| (row.row, row.title.as_str()))
        .collect();
    assert_eq!(rows, [(2, "A"), (4, "")]);
    assert_eq!(
        mapped.skipped_empty_rows, 2,
        "row 3 is blank, row 5 has nothing mapped"
    );
    assert!(
        mapped.cards.rows[0].body.is_none(),
        "the note is not mapped"
    );
}

#[test]
fn files_a_body_names_are_left_out_with_a_warning() {
    let text = "Task,Note\nA,\"see ![moon](fvoci-file://moon.png) and [r](fvoci-file://r.pdf)\"\nB,![only](fvoci-file://only.png)\n";
    let grid = read_grid("t.csv", text.as_bytes(), None).expect("read");
    let columns = [
        ColumnMapping {
            column: 0,
            target: ColumnTarget::Title,
            property_id: None,
            name: None,
            property_type: None,
        },
        ColumnMapping {
            column: 1,
            target: ColumnTarget::Body,
            property_id: None,
            name: None,
            property_type: None,
        },
    ];
    let mapped = map_rows(grid, &columns, Destination::NewBoard).expect("mapped");
    let first = mapped.cards.rows[0].body.as_ref().expect("text is left");
    assert!(first.file_ids().is_empty(), "no file is named");
    assert!(
        serde_json::to_string(first.document())
            .expect("JSON")
            .contains("see "),
        "the text around them stays"
    );
    assert!(
        mapped.cards.rows[1].body.is_none(),
        "a body of nothing but an image is no body"
    );
    let dropped: Vec<Option<u32>> = mapped
        .warnings
        .into_list()
        .iter()
        .filter(|warning| warning.code == SpreadsheetWarningCode::BodyDropped)
        .map(|warning| warning.row)
        .collect();
    assert_eq!(dropped, [Some(2), Some(3)]);
}

#[test]
fn bodies_that_hold_too_much_together_are_refused_as_they_are_made() {
    // Markdown makes a body many times its size: some 1.2 MB of JSON of each cell here.
    let note = "*a* ".repeat(16_000);
    let text: String = std::iter::once("Task,Note\n".to_owned())
        .chain((1..=40).map(|row| format!("row {row},{note}\n")))
        .collect();
    let grid = read_grid("t.csv", text.as_bytes(), None).expect("read");
    let columns = [
        ColumnMapping {
            column: 0,
            target: ColumnTarget::Title,
            property_id: None,
            name: None,
            property_type: None,
        },
        ColumnMapping {
            column: 1,
            target: ColumnTarget::Body,
            property_id: None,
            name: None,
            property_type: None,
        },
    ];
    let refused = map_rows(grid, &columns, Destination::NewBoard).expect_err("too much");
    assert_eq!(reason_of(&refused), Some(Reason::SpreadsheetTooLarge));
    assert!(
        refused.to_string().contains("up to row 27"),
        "refused at the row past the bound: {refused}"
    );
}
