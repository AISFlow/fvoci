//! Tests of reading a workbook's sheet.

use std::fmt::Write as _;

use super::format::{NumberFormat, builtin_kind, custom_kind};
use super::*;
use crate::file_text::fixtures::build_zip;
use crate::file_text::xlsx_fixtures::{XlsxParts, XlsxSheet, build_xlsx, xlsx_styles};

fn texts(sheet: &WorkbookSheet) -> Vec<Vec<&str>> {
    sheet
        .rows
        .iter()
        .map(|row| row.cells.iter().map(String::as_str).collect())
        .collect()
}

#[test]
fn every_kind_of_cell_reads_as_it_shows() {
    let styles = xlsx_styles(&[
        Ok(0),
        Ok(14),
        Err("yyyy\"년\" m\"월\" d\"일\""),
        Ok(22),
        Ok(20),
        Err("#,##0.00 \"d\""),
    ]);
    let data = r#"
        <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="inlineStr"><is><t>Due</t></is></c><c r="E1" t="s"><v>2</v></c></row>
        <row r="2"><c r="A2" t="inlineStr"><is><r><t>Ri</t></r><r><t>ch</t></r><rPh sb="0" eb="1"><t>ふり</t></rPh></is></c><c r="B2" t="b"><v>1</v></c><c r="C2" s="1"><v>45000</v></c><c r="D2" s="2"><v>45000.25</v></c><c r="E2" s="5"><v>1200.5</v></c></row>
        <row r="4"><c r="A4" t="str"><f>A2&amp;"!"</f><v>Rich!</v></c><c r="B4" t="b"><v>0</v></c><c r="C4" s="3"><v>45000.5</v></c><c r="D4" s="4"><v>0.75</v></c><c r="E4" t="e"><v>#N/A</v></c></row>
        <row r="5"><c r="A5" s="3"/></row>
    "#;
    let bytes = build_xlsx(
        &[XlsxSheet::new("Tasks", data)],
        XlsxParts {
            shared_strings: &["Title", "Done", "Amount"],
            styles: Some(&styles),
            date1904: false,
        },
    );
    let sheet = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(sheet.sheet_names, ["Tasks"]);
    assert_eq!(sheet.selected, "Tasks");
    assert_eq!(sheet.formula_cells, 1);
    assert_eq!(
        texts(&sheet),
        [
            vec!["Title", "Done", "Due", "", "Amount"],
            vec!["Rich", "TRUE", "2023-03-15", "2023-03-15", "1200.5"],
            vec!["Rich!", "FALSE", "2023-03-15 12:00", "18:00", "#N/A"],
        ]
    );
    let numbers: Vec<u32> = sheet.rows.iter().map(|row| row.number).collect();
    assert_eq!(numbers, [1, 2, 4]);
}

#[test]
fn spans_of_time_keep_their_days_and_escapes_are_undone() {
    let styles = xlsx_styles(&[Ok(46), Err("[h]:mm"), Err("[mm]:ss"), Ok(20)]);
    let data = r#"
        <row><c s="0"><v>1.5</v></c><c s="1"><v>2.25</v></c><c s="2"><v>0.0625</v></c><c s="3"><v>1.5</v></c></row>
        <row><c t="s"><v>0</v></c><c t="inlineStr"><is><t>x_x005F_x0041_y</t></is></c><c t="str"><f>A1</f><v>one_x000D__x000A_two</v></c><c t="inlineStr"><is><t>_xD800_ _x41_ _x0041</t></is></c></row>
    "#;
    let bytes = build_xlsx(
        &[XlsxSheet::new("S", data)],
        XlsxParts {
            shared_strings: &["a_x000D_b"],
            styles: Some(&styles),
            date1904: false,
        },
    );
    let sheet = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(
        texts(&sheet),
        [
            // 1.5 days as `[h]:mm:ss` is 36 hours; as `h:mm` it is noon.
            vec!["36:00", "54:00", "01:30", "12:00"],
            vec!["a\rb", "x_x0041_y", "one\r\ntwo", "_xD800_ _x41_ _x0041"],
        ]
    );
}

#[test]
fn the_1900_and_1904_systems_name_their_days() {
    let styles = xlsx_styles(&[Ok(14)]);
    let data = r#"<row><c s="0"><v>1</v></c><c s="0"><v>59</v></c><c s="0"><v>60</v></c><c s="0"><v>61</v></c></row>"#;
    let bytes = build_xlsx(
        &[XlsxSheet::new("S", data)],
        XlsxParts {
            styles: Some(&styles),
            ..XlsxParts::default()
        },
    );
    let sheet = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(
        texts(&sheet),
        [vec!["1900-01-01", "1900-02-28", "1900-02-29", "1900-03-01"]]
    );
    let bytes = build_xlsx(
        &[XlsxSheet::new(
            "S",
            r#"<row><c s="0"><v>0</v></c><c s="0"><v>43538</v></c></row>"#,
        )],
        XlsxParts {
            styles: Some(&styles),
            date1904: true,
            ..XlsxParts::default()
        },
    );
    let sheet = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(texts(&sheet), [vec!["1904-01-01", "2023-03-15"]]);
}

#[test]
fn a_sheet_is_chosen_by_name_or_as_the_first_with_cells() {
    let sheets = [
        XlsxSheet::new("Empty", r#"<row r="1"><c r="A1" s="0"/></row>"#),
        XlsxSheet {
            hidden: true,
            ..XlsxSheet::new(
                "Hidden",
                r#"<row><c t="inlineStr"><is><t>h</t></is></c></row>"#,
            )
        },
        XlsxSheet::new(
            "Second",
            r#"<row><c t="inlineStr"><is><t>two</t></is></c></row>"#,
        ),
        XlsxSheet::new(
            "Third",
            r#"<row><c t="inlineStr"><is><t>three</t></is></c></row>"#,
        ),
    ];
    let bytes = build_xlsx(&sheets, XlsxParts::default());
    let first = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(first.sheet_names, ["Empty", "Hidden", "Second", "Third"]);
    assert_eq!(first.selected, "Second");
    let named = read_workbook(&bytes, Some("Third")).expect("the sheet is read");
    assert_eq!(texts(&named), [vec!["three"]]);
    assert_eq!(
        read_workbook(&bytes, Some("Fourth")),
        Err(ReadWorkbookError::NoSuchSheet("Fourth".to_owned()))
    );
}

#[test]
fn numbers_are_shown_to_fifteen_significant_digits() {
    // As the web app's reader shows them (`spreadsheet-xlsx.test.ts`): a tie rounds up,
    // a whole number of 16 digits is kept.
    let values = [
        "0.30000000000000004",
        "45000",
        "1.5",
        "1.2345678901234567E+25",
        "-2.0000000000000004",
        "10000000000000.25",
        "-10000000000000.25",
        "1234567890123456",
        "1.0000000000000001E-7",
    ];
    let data = values
        .map(|value| ["<c><v>", value, "</v></c>"].concat())
        .concat();
    let bytes = build_xlsx(
        &[XlsxSheet::new("S", &format!("<row>{data}</row>"))],
        XlsxParts::default(),
    );
    let read = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(
        texts(&read),
        [vec![
            "0.3",
            "45000",
            "1.5",
            "1.2345678901234567E+25",
            "-2",
            "10000000000000.3",
            "-10000000000000.3",
            "1234567890123456",
            "1.0000000000000001E-7",
        ]]
    );
}

#[test]
fn a_first_sheet_of_nothing_but_control_characters_is_passed_over() {
    let sheets = [
        XlsxSheet::new(
            "Bell",
            r#"<row><c t="inlineStr"><is><t>_x0007_ _xFEFF_</t></is></c></row>"#,
        ),
        XlsxSheet::new(
            "Data",
            r#"<row><c t="inlineStr"><is><t>Title</t></is></c></row>"#,
        ),
    ];
    let bytes = build_xlsx(&sheets, XlsxParts::default());
    let read = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(read.selected, "Data");
    assert_eq!(texts(&read), [vec!["Title"]]);
    let asked = read_workbook(&bytes, Some("Bell")).expect("the sheet is read by name");
    assert_eq!(
        asked.selected, "Bell",
        "a sheet asked for by name is read as it is"
    );
}

#[test]
fn a_hidden_first_sheet_is_read_where_no_visible_sheet_has_cells() {
    let sheets = [
        XlsxSheet {
            hidden: true,
            ..XlsxSheet::new(
                "Data",
                r#"<row><c t="inlineStr"><is><t>kept</t></is></c></row>"#,
            )
        },
        XlsxSheet::new("Blank", r#"<row r="1"><c r="A1" s="0"/></row>"#),
    ];
    let bytes = build_xlsx(&sheets, XlsxParts::default());
    let read = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(read.selected, "Data");
    assert_eq!(texts(&read), [vec!["kept"]]);
}

#[test]
fn a_sheet_past_a_bound_of_its_own_is_passed_over_for_the_next_that_fits() {
    let wide = r#"<row><c r="BM1" t="inlineStr"><is><t>x</t></is></c></row>"#;
    let summary = r#"<row><c t="inlineStr"><is><t>sum</t></is></c></row>"#;
    let sheets = [
        XlsxSheet::new("Raw", wide),
        XlsxSheet::new("Summary", summary),
    ];
    let bytes = build_xlsx(&sheets, XlsxParts::default());
    let read = read_workbook(&bytes, None).expect("the sheet that fits is read");
    assert_eq!(read.selected, "Summary");
    assert_eq!(
        read.passed_over,
        [("Raw".to_owned(), ReadWorkbookError::TooManyColumns)]
    );
    assert_eq!(
        read_workbook(&bytes, Some("Raw")),
        Err(ReadWorkbookError::TooManyColumns),
        "asked for by name, it is refused"
    );
    let alone = build_xlsx(&[XlsxSheet::new("Raw", wide)], XlsxParts::default());
    assert_eq!(
        read_workbook(&alone, None),
        Err(ReadWorkbookError::TooManyColumns),
        "where none fits, the first one's bound is the answer"
    );
}

#[test]
fn an_inline_cell_is_bounded_by_the_text_its_escapes_stand_for() {
    // 9,000 escapes of `A` (63,000 bytes as written) and 1,000 more bytes: 10,000 bytes.
    let written = format!("{}{}", "_x0041_".repeat(9_000), "b".repeat(5_000));
    assert!(written.len() > SPREADSHEET_MAX_CELL_BYTES);
    let cell = format!(r#"<row><c r="A1" t="inlineStr"><is><t>{written}</t></is></c></row>"#);
    let bytes = build_xlsx(&[XlsxSheet::new("S", &cell)], XlsxParts::default());
    let read = read_workbook(&bytes, None).expect("the text it stands for fits");
    assert_eq!(read.rows[0].cells[0].len(), 14_000);
}

#[test]
fn bounds_are_held() {
    let wide = r#"<row><c r="BM1" t="inlineStr"><is><t>x</t></is></c></row>"#;
    let bytes = build_xlsx(&[XlsxSheet::new("S", wide)], XlsxParts::default());
    assert_eq!(
        read_workbook(&bytes, None),
        Err(ReadWorkbookError::TooManyColumns)
    );

    let styled = r#"<row><c r="A1" t="inlineStr"><is><t>x</t></is></c><c r="ZZ1" s="1"/></row>"#;
    let bytes = build_xlsx(&[XlsxSheet::new("S", styled)], XlsxParts::default());
    assert!(
        read_workbook(&bytes, None).is_ok(),
        "an empty cell far right is no column"
    );

    let tall = (1..=SPREADSHEET_MAX_ROWS + 2).fold(String::new(), |mut rows, n| {
        write!(rows, r#"<row r="{n}"><c r="A{n}"><v>{n}</v></c></row>"#)
            .expect("a String takes any text");
        rows
    });
    let bytes = build_xlsx(&[XlsxSheet::new("S", &tall)], XlsxParts::default());
    assert_eq!(
        read_workbook(&bytes, None),
        Err(ReadWorkbookError::TooManyRows)
    );

    let big = "a".repeat(SPREADSHEET_MAX_CELL_BYTES + 1);
    let cell = format!(r#"<row><c r="C7" t="inlineStr"><is><t>{big}</t></is></c></row>"#);
    let bytes = build_xlsx(&[XlsxSheet::new("S", &cell)], XlsxParts::default());
    assert_eq!(
        read_workbook(&bytes, None),
        Err(ReadWorkbookError::CellTooLarge("C7".to_owned()))
    );

    let repeated = "b".repeat(60_000);
    let row: String = (0..SPREADSHEET_MAX_COLUMNS)
        .map(|_| r#"<c t="s"><v>0</v></c>"#)
        .collect();
    let rows = (0..20).fold(String::new(), |mut rows, _| {
        write!(rows, "<row>{row}</row>").expect("a String takes any text");
        rows
    });
    let bytes = build_xlsx(
        &[XlsxSheet::new("S", &rows)],
        XlsxParts {
            shared_strings: &[&repeated],
            ..XlsxParts::default()
        },
    );
    assert_eq!(
        read_workbook(&bytes, None),
        Err(ReadWorkbookError::TooMuchText)
    );
}

#[test]
fn a_part_that_unpacks_past_the_budget_is_refused() {
    let padding = " ".repeat(usize::try_from(SPREADSHEET_MAX_UNPACKED_BYTES).unwrap_or(0) + 1);
    let data = format!("<row><c><v>1</v></c></row>{padding}");
    let bytes = build_xlsx(&[XlsxSheet::new("S", &data)], XlsxParts::default());
    assert!(bytes.len() < 1_000_000, "the padding packs small");
    assert_eq!(
        read_workbook(&bytes, None),
        Err(ReadWorkbookError::Unpacked)
    );
}

#[test]
fn other_files_are_no_workbooks() {
    assert_eq!(
        read_workbook(b"a,b\n1,2\n", None),
        Err(ReadWorkbookError::NotWorkbook)
    );
    let docx = build_zip(&[("word/document.xml", b"<w:document/>")]);
    assert_eq!(
        read_workbook(&docx, None),
        Err(ReadWorkbookError::NotWorkbook)
    );
    // Its package names its main part, which is no workbook.
    let rels = br#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let docx = build_zip(&[
        ("_rels/.rels", rels.as_slice()),
        ("word/document.xml", b"<w:document><w:body/></w:document>"),
    ]);
    assert_eq!(
        read_workbook(&docx, None),
        Err(ReadWorkbookError::NotWorkbook)
    );
    let broken = build_zip(&[(
        "xl/workbook.xml",
        b"<workbook><sheets><sheet name=\"a\" r:id=\"rId1\"/>",
    )]);
    assert_eq!(
        read_workbook(&broken, None),
        Err(ReadWorkbookError::Corrupt)
    );
}

#[test]
fn a_number_takes_the_kind_of_the_section_that_shows_it() {
    let signed = NumberFormat::custom("0.00;[Red]-0.00;h:mm");
    assert_eq!(signed.kind_for("1.5"), NumberKind::Number);
    assert_eq!(signed.kind_for("-2"), NumberKind::Number);
    assert_eq!(signed.kind_for("0"), NumberKind::Time);
    assert_eq!(
        NumberFormat::custom("h:mm").kind_for("1.5"),
        NumberKind::Time
    );
    let two = NumberFormat::custom("yyyy-mm-dd;\"before\"");
    assert_eq!(two.kind_for("0"), NumberKind::Date);
    assert_eq!(two.kind_for("-1"), NumberKind::Number);
    let conditioned = NumberFormat::custom("[<1]h:mm;0.00");
    assert_eq!(conditioned.kind_for("0.5"), NumberKind::Time);
    assert_eq!(conditioned.kind_for("3"), NumberKind::Number);
    // A `;` quoted or escaped parts no sections.
    let quoted = NumberFormat::custom("0\"a;b\"\\;0;h");
    assert_eq!(quoted.kind_for("-1"), NumberKind::Time);

    let styles = xlsx_styles(&[Err("0.00;[Red]-0.00;h:mm")]);
    let data = r#"<row><c s="0"><v>1.5</v></c><c s="0"><v>0</v></c></row>"#;
    let bytes = build_xlsx(
        &[XlsxSheet::new("S", data)],
        XlsxParts {
            styles: Some(&styles),
            ..XlsxParts::default()
        },
    );
    let read = read_workbook(&bytes, None).expect("the workbook is read");
    assert_eq!(texts(&read), [vec!["1.5", "00:00"]]);
}

#[test]
fn custom_formats_are_told_apart() {
    assert_eq!(custom_kind("yyyy-mm-dd"), NumberKind::Date);
    assert_eq!(custom_kind("yyyy-mm-dd hh:mm"), NumberKind::DateTime);
    assert_eq!(custom_kind("h:mm AM/PM"), NumberKind::Time);
    assert_eq!(custom_kind("[h]:mm:ss"), NumberKind::Elapsed);
    assert_eq!(custom_kind("[$-412][mm]:ss"), NumberKind::Elapsed);
    assert_eq!(custom_kind("mmm"), NumberKind::Date);
    assert_eq!(custom_kind("[Red]#,##0.00"), NumberKind::Number);
    assert_eq!(custom_kind("#,##0 \"days\""), NumberKind::Number);
    assert_eq!(custom_kind("[$-412]yyyy\"년\" m\"월\""), NumberKind::Date);
    assert_eq!(custom_kind("General"), NumberKind::Number);
    assert_eq!(builtin_kind(14), NumberKind::Date);
    assert_eq!(builtin_kind(46), NumberKind::Elapsed);
    assert_eq!(builtin_kind(47), NumberKind::Time);
    assert_eq!(builtin_kind(4), NumberKind::Number);
}
