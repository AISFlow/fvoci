//! Synthetic `.xlsx` workbooks for tests, made wholly in memory.

use std::fmt::Write as _;

use super::fixtures::build_zip;

/// One worksheet of a synthetic workbook.
#[derive(Debug, Clone, Copy)]
pub struct XlsxSheet<'a> {
    /// Its name.
    pub name: &'a str,
    /// What its `<sheetData>` holds: `<row>`s of `<c>`s.
    pub data: &'a str,
    /// Whether it is hidden.
    pub hidden: bool,
}

impl<'a> XlsxSheet<'a> {
    /// A visible sheet.
    #[must_use]
    pub const fn new(name: &'a str, data: &'a str) -> Self {
        Self {
            name,
            data,
            hidden: false,
        }
    }
}

/// The parts of a synthetic workbook besides its sheets.
#[derive(Debug, Clone, Copy, Default)]
pub struct XlsxParts<'a> {
    /// Its shared strings, in order.
    pub shared_strings: &'a [&'a str],
    /// Its `xl/styles.xml`, if it has one.
    pub styles: Option<&'a str>,
    /// Whether it counts days in the 1904 date system.
    pub date1904: bool,
}

/// A `styles.xml` whose cell formats (`s` of a cell) are, in order, the number formats
/// `formats` names: a built-in one by its number, or a custom one by its code.
#[must_use]
pub fn xlsx_styles(formats: &[Result<u32, &str>]) -> String {
    let mut custom = String::new();
    let mut cells = String::new();
    let mut next_custom = 164_u32;
    for format in formats {
        let id = match format {
            Ok(id) => *id,
            Err(code) => {
                let id = next_custom;
                next_custom += 1;
                let _ = write!(
                    custom,
                    r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
                    escape(code)
                );
                id
            }
        };
        let _ = write!(
            cells,
            r#"<xf numFmtId="{id}" fontId="0" applyNumberFormat="1"/>"#
        );
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts>{custom}</numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs>{cells}</cellXfs></styleSheet>"#
    )
}

/// Builds a workbook of `sheets` and `parts`.
#[must_use]
pub fn build_xlsx(sheets: &[XlsxSheet<'_>], parts: XlsxParts<'_>) -> Vec<u8> {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let mut listed = String::new();
    let mut workbook_rels = String::new();
    let mut parts_out: Vec<(String, Vec<u8>)> = Vec::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index + 1;
        let state = if sheet.hidden {
            r#" state="hidden""#
        } else {
            ""
        };
        let _ = write!(
            listed,
            r#"<sheet name="{}" sheetId="{number}"{state} r:id="rId{number}"/>"#,
            escape(sheet.name)
        );
        let _ = write!(
            workbook_rels,
            r#"<Relationship Id="rId{number}" Type="{RELS}/worksheet" Target="worksheets/sheet{number}.xml"/>"#
        );
        parts_out.push((
            format!("xl/worksheets/sheet{number}.xml"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{RELS}"><dimension ref="A1"/><sheetData>{}</sheetData></worksheet>"#,
                sheet.data
            )
            .into_bytes(),
        ));
    }
    let mut strings = String::new();
    for text in parts.shared_strings {
        let _ = write!(
            strings,
            r#"<si><t xml:space="preserve">{}</t></si>"#,
            escape(text)
        );
    }
    let _ = write!(
        workbook_rels,
        r#"<Relationship Id="rIdS" Type="{RELS}/sharedStrings" Target="sharedStrings.xml"/>"#
    );
    parts_out.push((
        "xl/sharedStrings.xml".to_owned(),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="{MAIN}" count="{0}" uniqueCount="{0}">{strings}</sst>"#,
            parts.shared_strings.len()
        )
        .into_bytes(),
    ));
    if let Some(styles) = parts.styles {
        let _ = write!(
            workbook_rels,
            r#"<Relationship Id="rIdT" Type="{RELS}/styles" Target="/xl/styles.xml"/>"#
        );
        parts_out.push(("xl/styles.xml".to_owned(), styles.as_bytes().to_vec()));
    }
    let date1904 = if parts.date1904 {
        r#"<workbookPr date1904="1"/>"#
    } else {
        "<workbookPr/>"
    };
    parts_out.push((
        "xl/workbook.xml".to_owned(),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{RELS}">{date1904}<sheets>{listed}</sheets></workbook>"#
        )
        .into_bytes(),
    ));
    parts_out.push((
        "xl/_rels/workbook.xml.rels".to_owned(),
        format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PACKAGE}">{workbook_rels}</Relationships>"#)
            .into_bytes(),
    ));
    parts_out.push((
        "_rels/.rels".to_owned(),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PACKAGE}"><Relationship Id="rId1" Type="{RELS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        )
        .into_bytes(),
    ));
    parts_out.push((
        "[Content_Types].xml".to_owned(),
        br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#.to_vec(),
    ));
    let entries: Vec<(&str, &[u8])> = parts_out
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    build_zip(&entries)
}

/// `text` with the characters XML gives meaning to written as references.
#[must_use]
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
