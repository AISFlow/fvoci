//! Bounded pure-Rust OOXML (`.xlsx`) reader using workspace `zip` crate.
//!
//! Enforces strict ZIP-bomb ceilings (`<= 128` entries, `<= 64` sheets, `<= 32 MiB` for what
//! the archive decompresses to and what its cells hold together, `<= 5,000` rows/sheet,
//! `<= 64` columns/row, `<= 32,767` characters a cell) and decodes `sharedStrings.xml`,
//! `inlineStr`, Excel serial dates/times, `<hyperlinks>`, and `=HYPERLINK("url", "label")`.
//!
//! A cell that shows a shared string holds the table's own text (`Arc<str>`), and every
//! shared-string entry and every cell is charged what it holds against the same budget as
//! the archive: a short sheet that names one long shared string many times, or a table of
//! millions of empty entries, is refused, not copied. Only the sheets the importer reads
//! are parsed; links other than `http`/`https` are dropped, and so are NUL and the other
//! control characters but tab and line ends.

use std::collections::HashMap;
use std::io::{Cursor, Read as _};
use std::sync::Arc;

use fvoci_model::{add_days, format_hhmm, is_calendar_date, is_web_url};
use zip::ZipArchive;

use crate::error::AppError;

/// Maximum total decompressed bytes read across all XML parts of one `.xlsx` archive, and
/// held by its parsed cells (32 MiB).
const MAX_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;
/// Maximum worksheets a workbook may list.
const MAX_SHEETS: usize = 64;
/// Maximum characters of one cell, as in Excel.
const MAX_CELL_CHARS: usize = 32_767;
/// Maximum ZIP entries accepted in a single `.xlsx` archive.
const MAX_ZIP_ENTRIES: usize = 128;
/// Maximum rows parsed per worksheet.
const MAX_SHEET_ROWS: usize = 5_000;
/// Maximum columns parsed per row.
const MAX_ROW_COLS: usize = 64;
/// What one shared-string entry is charged beyond its text: its slot in the table and the
/// allocation behind it (bytes). An empty entry is charged it too, so a table of millions
/// of `<si/>` is refused rather than held.
const SHARED_STRING_OVERHEAD: usize = 48;

/// A single parsed worksheet cell holding display text and an optional `http`/`https` link.
#[derive(Debug, Clone, Default)]
pub(super) struct XlsxCell {
    pub(super) text: Arc<str>,
    pub(super) hyperlink: Option<Arc<str>>,
    pub(super) is_numeric: bool,
}

/// One parsed worksheet: display name and rows of indexed cells.
#[derive(Debug, Clone)]
pub(super) struct ParsedSheet {
    pub(super) name: String,
    pub(super) rows: Vec<Vec<XlsxCell>>,
}

/// The sheets of a workbook the importer reads, parsed, and the names of those it does
/// not, which are not parsed.
#[derive(Debug, Default)]
pub(super) struct Workbook {
    pub(super) sheets: Vec<ParsedSheet>,
    pub(super) skipped: Vec<String>,
}

/// The refusal of a workbook whose cells would hold more than the budget.
fn over_budget() -> AppError {
    AppError::unprocessable_entity("xlsx cells exceed the safe size limit")
}

/// Takes `bytes` from `budget`, or refuses the workbook.
fn charge(budget: &mut usize, bytes: usize) -> Result<(), AppError> {
    *budget = budget.checked_sub(bytes).ok_or_else(over_budget)?;
    Ok(())
}

/// Refuses a cell longer than Excel's limit.
fn check_cell_chars(text: &str) -> Result<(), AppError> {
    if text.chars().count() > MAX_CELL_CHARS {
        return Err(AppError::unprocessable_entity(
            "an xlsx cell holds more than 32,767 characters",
        ));
    }
    Ok(())
}

/// Parses `.xlsx` ZIP bytes into the worksheets `wanted` names, returning `422` on
/// malformed/oversized inputs.
pub(super) fn read_workbook_sheets(
    bytes: &[u8],
    wanted: impl Fn(&str) -> bool,
) -> Result<Workbook, AppError> {
    if bytes.len() < 4 || &bytes[..2] != b"PK" {
        return Err(AppError::unprocessable_entity(
            "uploaded file is not a valid .xlsx archive",
        ));
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| AppError::unprocessable_entity("cannot open .xlsx zip archive"))?;
    if archive.is_empty() || archive.len() > MAX_ZIP_ENTRIES {
        return Err(AppError::unprocessable_entity(
            "xlsx archive entry count is empty or exceeds safety bounds",
        ));
    }
    let mut budget = MAX_DECOMPRESSED_BYTES;
    let workbook_xml = read_zip_text(&mut archive, "xl/workbook.xml", &mut budget)?
        .ok_or_else(|| AppError::unprocessable_entity("xlsx archive is missing xl/workbook.xml"))?;
    let rels_xml =
        read_zip_text(&mut archive, "xl/_rels/workbook.xml.rels", &mut budget)?.unwrap_or_default();
    let shared_xml =
        read_zip_text(&mut archive, "xl/sharedStrings.xml", &mut budget)?.unwrap_or_default();

    let shared_strings = parse_shared_strings(&shared_xml, &mut budget)?;
    drop(shared_xml);
    let rel_targets = parse_relationships(&rels_xml);
    let sheet_refs = parse_workbook_sheets(&workbook_xml);
    if sheet_refs.is_empty() {
        return Err(AppError::unprocessable_entity(
            "xlsx workbook contains no worksheets",
        ));
    }
    if sheet_refs.len() > MAX_SHEETS {
        return Err(AppError::unprocessable_entity(
            "xlsx workbook lists more than 64 worksheets",
        ));
    }

    let mut book = Workbook::default();
    for (idx, (name, rid)) in sheet_refs.into_iter().enumerate() {
        if !wanted(&name) {
            book.skipped.push(name);
            continue;
        }
        let target = rel_targets.get(&rid).map_or_else(
            || format!("xl/worksheets/sheet{}.xml", idx + 1),
            |t| resolve_xl_path(t),
        );
        let Some(sheet_xml) = read_zip_text(&mut archive, &target, &mut budget)? else {
            continue;
        };
        let rels_path = sheet_rels_for(&target);
        let hyperlinks = read_zip_text(&mut archive, &rels_path, &mut budget)?
            .map_or_default(|xml| parse_relationships(&xml));
        let shared = Shared {
            strings: &shared_strings,
            rels: &hyperlinks,
        };
        let rows = parse_worksheet_rows(&sheet_xml, &shared, &mut budget)?;
        book.sheets.push(ParsedSheet { name, rows });
    }
    if book.sheets.is_empty() && book.skipped.is_empty() {
        return Err(AppError::unprocessable_entity(
            "xlsx workbook contains no readable worksheets",
        ));
    }
    Ok(book)
}

/// What every cell of a sheet may name: the shared strings and the sheet's relationships.
struct Shared<'a> {
    strings: &'a [Arc<str>],
    rels: &'a HashMap<String, String>,
}

/// Converts either `YYYY-MM-DD` text or an Excel 1900 serial date integer into `YYYY-MM-DD`.
pub(super) fn parse_cell_date(cell: &XlsxCell) -> Option<String> {
    let s = cell.text.trim();
    if s.is_empty() {
        return None;
    }
    let normalized = s.replace(['.', '/'], "-");
    if is_calendar_date(&normalized) {
        return Some(normalized);
    }
    if let Some(prefix) = normalized.get(..10)
        && is_calendar_date(prefix)
    {
        return Some(prefix.to_owned());
    }
    if cell.is_numeric
        && let Ok(serial) = s.parse::<f64>()
        && (1.0..=100_000.0).contains(&serial)
        && let Ok(days) = format!("{:.0}", serial.floor()).parse::<i64>()
    {
        return add_days("1899-12-30", days);
    }
    None
}

/// Converts a booking's start or end cell into `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`: text
/// `YYYY-MM-DD` followed by nothing, by `THH:MM` or by a space and `HH:MM` (seconds
/// dropped), or an Excel serial whose fraction is the time of day. A serial on the minute
/// of midnight is the day alone, as Excel writes a date; a time that is not one is
/// dropped and the day kept.
pub(super) fn parse_cell_date_time(cell: &XlsxCell) -> Option<String> {
    let s = cell.text.trim();
    if cell.is_numeric
        && let Ok(serial) = s.parse::<f64>()
    {
        return serial_date_time(serial);
    }
    let day = parse_cell_date(cell)?;
    let clock = s
        .get(10..)
        .and_then(|rest| {
            rest.strip_prefix(['T', 't'])
                .or_else(|| rest.starts_with(char::is_whitespace).then_some(rest))
        })
        .and_then(|time| clock_of(time.trim()));
    Some(match clock {
        Some(hhmm) => format!("{day}T{hhmm}"),
        None => day,
    })
}

/// An Excel 1900 serial as `YYYY-MM-DD`, with `THH:MM` unless it falls on midnight: the
/// whole serial is rounded to the minute first, so `23:59:59.9` is the next day.
fn serial_date_time(serial: f64) -> Option<String> {
    if !(1.0..=100_000.0).contains(&serial) {
        return None;
    }
    let minutes: i64 = format!("{:.0}", (serial * 1440.0).round()).parse().ok()?;
    let day = add_days("1899-12-30", minutes.div_euclid(1440))?;
    let of_day = minutes.rem_euclid(1440);
    if of_day == 0 {
        return Some(day);
    }
    let hhmm = format_hhmm(i32::try_from(of_day).ok()?)?;
    Some(format!("{day}T{hhmm}"))
}

/// `H:MM` or `HH:MM`, with or without `:SS` (and a fraction of a second), as `HH:MM`.
fn clock_of(text: &str) -> Option<String> {
    let digits = |part: &str, len: std::ops::RangeInclusive<usize>| {
        len.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    };
    let mut parts = text.split(':');
    let (hour, minute) = (parts.next()?, parts.next()?);
    if let Some(second) = parts.next() {
        let whole = second.split_once('.').map_or(second, |(whole, _)| whole);
        if !digits(whole, 2..=2) {
            return None;
        }
    }
    if parts.next().is_some() || !digits(hour, 1..=2) || !digits(minute, 2..=2) {
        return None;
    }
    let (hh, mm): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    (hh < 24 && mm < 60).then(|| format!("{hh:02}:{mm:02}"))
}

/// Converts `HH:MM`, `H:MM`, or Excel fractional-day float (`0.375` -> `"09:00"`) into `HH:MM`.
pub(super) fn parse_cell_time(cell: &XlsxCell) -> Option<String> {
    let s = cell.text.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((h, m)) = s.split_once(':')
        && let (Ok(hh), Ok(mm)) = (
            h.trim().parse::<u32>(),
            m.trim().get(..2).unwrap_or(m.trim()).parse::<u32>(),
        )
        && hh < 24
        && mm < 60
    {
        return Some(format!("{hh:02}:{mm:02}"));
    }
    if cell.is_numeric
        && let Ok(val) = s.parse::<f64>()
        && val.is_finite()
        && val >= 0.0
    {
        let total = (val.fract() * 1440.0).round();
        if (0.0..1440.0).contains(&total)
            && let Ok(mins) = format!("{total:.0}").parse::<i32>()
        {
            return format_hhmm(mins);
        }
    }
    None
}

fn read_zip_text(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    path: &str,
    budget: &mut usize,
) -> Result<Option<String>, AppError> {
    let normalized = path.trim_start_matches('/');
    let mut entry = match archive.by_name(normalized) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(_) => return Err(AppError::unprocessable_entity("invalid xlsx zip entry")),
    };
    let max_read = (*budget).saturating_add(1);
    let mut buf = Vec::new();
    entry
        .by_ref()
        .take(u64::try_from(max_read).unwrap_or(u64::MAX))
        .read_to_end(&mut buf)
        .map_err(|_| AppError::unprocessable_entity("corrupt or unreadable xlsx entry"))?;
    if buf.len() > *budget {
        return Err(AppError::unprocessable_entity(
            "xlsx archive exceeds safe decompression limit",
        ));
    }
    *budget = budget.saturating_sub(buf.len());
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| AppError::unprocessable_entity("xlsx xml entry is not valid UTF-8"))
}

fn resolve_xl_path(target: &str) -> String {
    let trimmed = target.trim_start_matches('/');
    if trimmed.starts_with("xl/") {
        trimmed.to_owned()
    } else {
        format!("xl/{trimmed}")
    }
}

fn sheet_rels_for(sheet_path: &str) -> String {
    match sheet_path.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{sheet_path}.rels"),
    }
}

/// The entries of `sharedStrings.xml`, each charged against `budget` before it is held
/// ([`SHARED_STRING_OVERHEAD`] and its text); the empty ones share one allocation.
fn parse_shared_strings(xml: &str, budget: &mut usize) -> Result<Vec<Arc<str>>, AppError> {
    let empty: Arc<str> = Arc::from("");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = find_tag_start(rest, "si") {
        rest = &rest[start..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        if rest[..tag_end].ends_with('/') {
            charge(budget, SHARED_STRING_OVERHEAD)?;
            out.push(Arc::clone(&empty));
            rest = &rest[tag_end + 1..];
            continue;
        }
        let body_start = tag_end + 1;
        let Some(close) = rest[body_start..].find("</si>") else {
            break;
        };
        let text = collect_text_elements(&rest[body_start..body_start + close]);
        check_cell_chars(&text)?;
        let trimmed = text.trim();
        charge(budget, SHARED_STRING_OVERHEAD + trimmed.len())?;
        out.push(if trimmed.is_empty() {
            Arc::clone(&empty)
        } else {
            Arc::from(trimmed)
        });
        rest = &rest[body_start + close + 5..];
    }
    Ok(out)
}

fn parse_relationships(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut rest = xml;
    while let Some(pos) = find_tag_start(rest, "Relationship") {
        rest = &rest[pos..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        if let (Some(id), Some(target)) = (xml_attr(tag, "Id"), xml_attr(tag, "Target")) {
            map.insert(id, target);
        }
        rest = &rest[end + 1..];
    }
    map
}

fn parse_workbook_sheets(xml: &str) -> Vec<(String, String)> {
    let mut sheets = Vec::new();
    let mut rest = xml;
    while let Some(pos) = find_tag_start(rest, "sheet") {
        rest = &rest[pos..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        if let Some(name) = xml_attr(tag, "name") {
            let rid = xml_attr(tag, "r:id")
                .or_else(|| xml_attr(tag, "id"))
                .unwrap_or_default();
            sheets.push((name, rid));
        }
        rest = &rest[end + 1..];
    }
    sheets
}

fn parse_worksheet_rows(
    xml: &str,
    shared: &Shared<'_>,
    budget: &mut usize,
) -> Result<Vec<Vec<XlsxCell>>, AppError> {
    let cell_links = parse_sheet_hyperlinks(xml, shared.rels);
    let mut rows = Vec::new();
    let mut rest = xml;
    while let Some(pos) = find_tag_start(rest, "row") {
        rest = &rest[pos..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        if rest[..tag_end].ends_with('/') {
            rest = &rest[tag_end + 1..];
            continue;
        }
        let body_start = tag_end + 1;
        let Some(close) = rest[body_start..].find("</row>") else {
            break;
        };
        if rows.len() >= MAX_SHEET_ROWS {
            return Err(AppError::unprocessable_entity(
                "xlsx worksheet exceeds maximum row count",
            ));
        }
        let cells = parse_row_cells(
            &rest[body_start..body_start + close],
            shared.strings,
            &cell_links,
            budget,
        )?;
        if cells
            .iter()
            .any(|c| !c.text.is_empty() || c.hyperlink.is_some())
        {
            rows.push(cells);
        }
        rest = &rest[body_start + close + 6..];
    }
    Ok(rows)
}

fn parse_sheet_hyperlinks(xml: &str, rels: &HashMap<String, String>) -> HashMap<String, Arc<str>> {
    let mut links = HashMap::new();
    let mut rest = xml;
    while let Some(pos) = find_tag_start(rest, "hyperlink") {
        rest = &rest[pos..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        if let (Some(cell_ref), Some(rid)) = (xml_attr(tag, "ref"), xml_attr(tag, "r:id"))
            && let Some(target) = rels.get(&rid).filter(|target| is_web_url(target.trim()))
        {
            links.insert(cell_ref.to_ascii_uppercase(), Arc::from(target.trim()));
        }
        rest = &rest[end + 1..];
    }
    links
}

fn parse_row_cells(
    row_body: &str,
    shared_strings: &[Arc<str>],
    cell_links: &HashMap<String, Arc<str>>,
    budget: &mut usize,
) -> Result<Vec<XlsxCell>, AppError> {
    let mut cells: Vec<XlsxCell> = Vec::new();
    let mut rest = row_body;
    let mut auto_col = 0_usize;
    while let Some(pos) = find_tag_start(rest, "c") {
        rest = &rest[pos..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        let open_tag = &rest[..=tag_end];
        let cell_ref = xml_attr(open_tag, "r").unwrap_or_default();
        let col_idx = col_index_from_ref(&cell_ref).unwrap_or(auto_col);
        auto_col = col_idx + 1;
        let cell_type = xml_attr(open_tag, "t").unwrap_or_default();
        let inner = if rest[..tag_end].ends_with('/') {
            rest = &rest[tag_end + 1..];
            ""
        } else {
            let body_start = tag_end + 1;
            let Some(close) = rest[body_start..].find("</c>") else {
                break;
            };
            let body = &rest[body_start..body_start + close];
            rest = &rest[body_start + close + 4..];
            body
        };
        if col_idx >= MAX_ROW_COLS {
            continue;
        }
        let cell = decode_cell(&cell_type, inner, &cell_ref, shared_strings, cell_links)?;
        // Every cell is charged what it holds, the cells a gap fills in included: a
        // shared string is charged each time a cell shows it.
        let held = cell.text.len() + cell.hyperlink.as_deref().map_or(0, str::len);
        let new_cells = (col_idx + 1).saturating_sub(cells.len());
        charge(budget, held + new_cells * size_of::<XlsxCell>())?;
        if cells.len() <= col_idx {
            cells.resize_with(col_idx + 1, XlsxCell::default);
        }
        cells[col_idx] = cell;
    }
    Ok(cells)
}

fn decode_cell(
    cell_type: &str,
    inner: &str,
    cell_ref: &str,
    shared_strings: &[Arc<str>],
    cell_links: &HashMap<String, Arc<str>>,
) -> Result<XlsxCell, AppError> {
    let formula = extract_element_text(inner, "f");
    let formula_link = formula.as_deref().and_then(parse_hyperlink_formula);
    let mut hyperlink = cell_links.get(&cell_ref.to_ascii_uppercase()).cloned();
    if hyperlink.is_none()
        && let Some((url, _)) = &formula_link
        && is_web_url(url)
    {
        hyperlink = Some(Arc::from(url.as_str()));
    }
    if cell_type == "s" {
        let shared = extract_element_text(inner, "v")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .and_then(|idx| shared_strings.get(idx).cloned())
            .unwrap_or_default();
        return Ok(XlsxCell {
            text: shared,
            hyperlink,
            is_numeric: false,
        });
    }
    let mut is_numeric = false;
    let mut text = match cell_type {
        "inlineStr" => collect_text_elements(inner),
        "str" | "e" => extract_element_text(inner, "v").unwrap_or_default(),
        "b" => match extract_element_text(inner, "v").as_deref() {
            Some("1") => "true".to_owned(),
            _ => "false".to_owned(),
        },
        _ => {
            is_numeric = true;
            extract_element_text(inner, "v").unwrap_or_default()
        }
    };
    if text.trim().is_empty()
        && let Some((url, label)) = formula_link
    {
        text = label.unwrap_or(url);
        is_numeric = false;
    }
    check_cell_chars(&text)?;
    Ok(XlsxCell {
        text: Arc::from(text.trim()),
        hyperlink,
        is_numeric,
    })
}

fn parse_hyperlink_formula(formula: &str) -> Option<(String, Option<String>)> {
    let trimmed = formula.trim().trim_start_matches('=').trim();
    if !trimmed.to_ascii_uppercase().starts_with("HYPERLINK(") {
        return None;
    }
    let args_str = trimmed.get(10..)?.trim_end().strip_suffix(')')?;
    let mut quoted = Vec::new();
    let mut chars = args_str.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut val = String::new();
            while let Some(c) = chars.next() {
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        let _ = chars.next();
                        val.push('"');
                    } else {
                        break;
                    }
                } else {
                    val.push(c);
                }
            }
            quoted.push(val);
        }
    }
    let url = quoted.first()?.trim().to_owned();
    if url.is_empty() {
        return None;
    }
    let label = quoted
        .get(1)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    Some((url, label))
}

fn find_tag_start(xml: &str, name: &str) -> Option<usize> {
    let needle = format!("<{name}");
    let mut offset = 0;
    while let Some(pos) = xml[offset..].find(&needle) {
        let abs = offset + pos;
        let after = abs + needle.len();
        if let Some(next) = xml[after..].bytes().next()
            && matches!(next, b' ' | b'>' | b'/' | b'\t' | b'\r' | b'\n')
        {
            return Some(abs);
        }
        offset = after;
    }
    None
}

fn xml_attr(tag: &str, attr: &str) -> Option<String> {
    for (delim, quote) in [(format!("{attr}=\""), '"'), (format!("{attr}='"), '\'')] {
        let mut offset = 0;
        while let Some(pos) = tag[offset..].find(&delim) {
            let abs = offset + pos;
            if abs > 0 && tag.as_bytes()[abs - 1].is_ascii_whitespace() {
                let start = abs + delim.len();
                let end = tag[start..].find(quote)?;
                return Some(unescape_xml(&tag[start..start + end]));
            }
            offset = abs + delim.len();
        }
    }
    None
}

fn extract_element_text(inner: &str, tag: &str) -> Option<String> {
    let start = find_tag_start(inner, tag)?;
    let rest = &inner[start..];
    let tag_end = rest.find('>')?;
    if rest[..tag_end].ends_with('/') {
        return Some(String::new());
    }
    let body_start = tag_end + 1;
    let close_tag = format!("</{tag}>");
    let close = rest[body_start..].find(&close_tag)?;
    Some(unescape_xml(&rest[body_start..body_start + close]))
}

fn collect_text_elements(inner: &str) -> String {
    let mut out = String::new();
    let mut rest = inner;
    while let Some(start) = find_tag_start(rest, "t") {
        rest = &rest[start..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        if rest[..tag_end].ends_with('/') {
            rest = &rest[tag_end + 1..];
            continue;
        }
        let body_start = tag_end + 1;
        let Some(close) = rest[body_start..].find("</t>") else {
            break;
        };
        out.push_str(&unescape_xml(&rest[body_start..body_start + close]));
        rest = &rest[body_start + close + 4..];
    }
    out
}

/// Whether `ch` stays in a cell's text: anything but NUL and the other control
/// characters, tab and line ends kept.
fn kept_char(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r') || !ch.is_control()
}

/// Decodes the entities of `raw` and drops the characters [`kept_char`] does not keep,
/// whether written as they are or as `&#0;`.
fn unescape_xml(raw: &str) -> String {
    let mut decoded = decode_entities(raw);
    decoded.retain(kept_char);
    decoded
}

fn decode_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        let Some(semi) = rest.find(';') else {
            out.push('&');
            out.push_str(rest);
            return out;
        };
        let entity = &rest[..semi];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                if let Ok(code) = u32::from_str_radix(&entity[2..], 16)
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                }
            }
            _ if entity.starts_with('#') => {
                if let Ok(code) = entity[1..].parse::<u32>()
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                }
            }
            _ => {
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &rest[semi + 1..];
    }
    out.push_str(rest);
    out
}

fn col_index_from_ref(cell_ref: &str) -> Option<usize> {
    let mut col = 0_usize;
    let mut saw_letter = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            saw_letter = true;
            let digit = usize::from(b.to_ascii_uppercase() - b'A') + 1;
            col = col.checked_mul(26)?.checked_add(digit)?;
        } else {
            break;
        }
    }
    saw_letter.then(|| col.saturating_sub(1))
}
