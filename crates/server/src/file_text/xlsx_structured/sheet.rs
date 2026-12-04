//! The rows of one worksheet part (`xl/worksheets/sheetN.xml`): its `<sheetData>`'s
//! rows and cells, each cell's text as [`super`] says.

use fvoci_model::{
    SPREADSHEET_MAX_CELL_BYTES, SPREADSHEET_MAX_COLUMNS, SPREADSHEET_MAX_ROWS,
    SPREADSHEET_MAX_TEXT_BYTES,
};
use jiff::civil::Date;

use super::super::document::ExtractDocumentError;
use super::super::xml::{TagKind, TextMode, local_name};
use super::super::xml_strict::{StructuredXmlHandler, XmlAttr, attr_value};
use super::{CellContext, DateSystem, MAX_SERIAL_DAY, NumberKind, ReadWorkbookError, SheetRow};

/// The most letters of a cell's column (`XFD` is the last column of a sheet).
const MAX_COLUMN_LETTERS: usize = 3;
/// The bytes of an escape of a character in a cell's text as OOXML writes it (`_x0041_`).
const ESCAPE_BYTES: usize = 7;

/// What a sheet's rows came to.
#[derive(Debug, Default)]
pub(super) struct ReadSheet {
    /// Its rows with something in them.
    pub(super) rows: Vec<SheetRow>,
    /// How many of its cells hold a formula.
    pub(super) formulas: u32,
}

/// The type a cell's `t` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellType {
    Number,
    Shared,
    Inline,
    FormulaText,
    Boolean,
    Error,
    IsoDate,
}

impl CellType {
    fn of(value: Option<&str>) -> Self {
        match value {
            Some("s") => Self::Shared,
            Some("inlineStr") => Self::Inline,
            Some("str") => Self::FormulaText,
            Some("b") => Self::Boolean,
            Some("e") => Self::Error,
            Some("d") => Self::IsoDate,
            _ => Self::Number,
        }
    }
}

/// The cell being read.
#[derive(Debug)]
struct OpenCell {
    reference: String,
    column: usize,
    cell_type: CellType,
    style: usize,
    text: String,
}

/// Where character data goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capture {
    Nothing,
    Value,
    InlineText,
}

/// Reads the rows of a worksheet part.
pub(super) struct SheetHandler<'a> {
    context: CellContext<'a>,
    read: ReadSheet,
    in_data: bool,
    row: Option<(u32, Vec<String>)>,
    next_row: u32,
    next_column: usize,
    cell: Option<OpenCell>,
    capture: Capture,
    inline: bool,
    phonetic: usize,
    text_bytes: usize,
    failure: Option<ReadWorkbookError>,
}

impl<'a> SheetHandler<'a> {
    pub(super) fn new(context: CellContext<'a>) -> Self {
        Self {
            context,
            read: ReadSheet::default(),
            in_data: false,
            row: None,
            next_row: 1,
            next_column: 0,
            cell: None,
            capture: Capture::Nothing,
            inline: false,
            phonetic: 0,
            text_bytes: 0,
            failure: None,
        }
    }

    /// What the sheet came to, or why it was not read: the handler's own reason first,
    /// then the parser's.
    pub(super) fn finish(
        self,
        parsed: Result<(), ReadWorkbookError>,
    ) -> Result<ReadSheet, ReadWorkbookError> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        parsed.map(|()| self.read)
    }

    fn fail(&mut self, failure: ReadWorkbookError) -> ExtractDocumentError {
        self.failure = Some(failure);
        ExtractDocumentError::LimitsExceeded
    }

    fn open_row(&mut self, attrs: &[XmlAttr]) -> Result<(), ExtractDocumentError> {
        let number = match attr_value(attrs, "r") {
            Some(text) => match text.trim().parse::<u32>() {
                Ok(number) if number >= 1 => number,
                _ => return Err(self.fail(ReadWorkbookError::Corrupt)),
            },
            None => self.next_row,
        };
        self.next_row = number.saturating_add(1);
        self.next_column = 0;
        self.row = Some((number, Vec::new()));
        Ok(())
    }

    fn close_row(&mut self) -> Result<(), ExtractDocumentError> {
        let Some((number, mut cells)) = self.row.take() else {
            return Ok(());
        };
        while cells.last().is_some_and(|cell| cell.trim().is_empty()) {
            cells.pop();
        }
        if cells.is_empty() {
            return Ok(());
        }
        if self.read.rows.len() > SPREADSHEET_MAX_ROWS {
            return Err(self.fail(ReadWorkbookError::TooManyRows));
        }
        self.read.rows.push(SheetRow { number, cells });
        Ok(())
    }

    fn open_cell(&mut self, attrs: &[XmlAttr]) -> Result<(), ExtractDocumentError> {
        let (reference, column) = if let Some(reference) = attr_value(attrs, "r") {
            let Some(column) = column_of(reference) else {
                return Err(self.fail(ReadWorkbookError::Corrupt));
            };
            (reference.to_owned(), column)
        } else {
            let row = self.row.as_ref().map_or(0, |(number, _)| *number);
            (format!("R{row}C{}", self.next_column + 1), self.next_column)
        };
        let style = attr_value(attrs, "s")
            .and_then(|style| style.trim().parse::<usize>().ok())
            .unwrap_or(0);
        self.next_column = column.saturating_add(1);
        self.cell = Some(OpenCell {
            reference,
            column,
            cell_type: CellType::of(attr_value(attrs, "t")),
            style,
            text: String::new(),
        });
        Ok(())
    }

    fn close_cell(&mut self) -> Result<(), ExtractDocumentError> {
        let Some(cell) = self.cell.take() else {
            return Ok(());
        };
        let Some(text) = self.cell_text(&cell) else {
            return Err(self.fail(ReadWorkbookError::Corrupt));
        };
        if text.trim().is_empty() {
            return Ok(());
        }
        if cell.column >= SPREADSHEET_MAX_COLUMNS {
            return Err(self.fail(ReadWorkbookError::TooManyColumns));
        }
        if text.len() > SPREADSHEET_MAX_CELL_BYTES {
            return Err(self.fail(ReadWorkbookError::CellTooLarge(cell.reference)));
        }
        self.text_bytes = self.text_bytes.saturating_add(text.len());
        if self.text_bytes > SPREADSHEET_MAX_TEXT_BYTES {
            return Err(self.fail(ReadWorkbookError::TooMuchText));
        }
        if let Some((_, cells)) = self.row.as_mut() {
            if cells.len() <= cell.column {
                cells.resize(cell.column + 1, String::new());
            }
            cells[cell.column] = text;
        }
        Ok(())
    }

    /// The text a cell shows, or `None` for a shared string it names that is not there.
    fn cell_text(&self, cell: &OpenCell) -> Option<String> {
        let raw = cell.text.as_str();
        Some(match cell.cell_type {
            CellType::Shared => {
                if raw.trim().is_empty() {
                    return Some(String::new());
                }
                let index = raw.trim().parse::<usize>().ok()?;
                unescape_text(self.context.shared.get(index)?)
            }
            CellType::Inline | CellType::FormulaText => unescape_text(raw),
            CellType::Error | CellType::IsoDate => raw.to_owned(),
            CellType::Boolean => match raw.trim() {
                "1" | "true" => "TRUE".to_owned(),
                "" => String::new(),
                _ => "FALSE".to_owned(),
            },
            CellType::Number => {
                let raw = raw.trim();
                let kind = self
                    .context
                    .formats
                    .get(cell.style)
                    .map_or(NumberKind::Number, |format| format.kind_for(raw));
                number_text(raw, kind, self.context.days)
            }
        })
    }
}

impl StructuredXmlHandler for SheetHandler<'_> {
    fn on_start(
        &mut self,
        name: &str,
        attrs: &[XmlAttr],
        kind: TagKind,
    ) -> Result<(), ExtractDocumentError> {
        let local = local_name(name);
        if local == "sheetData" {
            self.in_data = kind == TagKind::Open;
            return Ok(());
        }
        if !self.in_data {
            return Ok(());
        }
        match local {
            "row" => {
                self.open_row(attrs)?;
                if kind == TagKind::SelfClosing {
                    self.close_row()?;
                }
            }
            "c" if self.row.is_some() => {
                self.open_cell(attrs)?;
                if kind == TagKind::SelfClosing {
                    self.close_cell()?;
                }
            }
            "f" if self.cell.is_some() => self.read.formulas = self.read.formulas.saturating_add(1),
            "v" if self.cell.is_some() && kind == TagKind::Open => self.capture = Capture::Value,
            "is" if self.cell.is_some() && kind == TagKind::Open => self.inline = true,
            "rPh" if self.inline && kind == TagKind::Open => self.phonetic += 1,
            "t" if self.inline && self.phonetic == 0 && kind == TagKind::Open => {
                self.capture = Capture::InlineText;
            }
            _ => {}
        }
        Ok(())
    }

    fn on_end(&mut self, name: &str) -> Result<(), ExtractDocumentError> {
        match local_name(name) {
            "sheetData" => self.in_data = false,
            "row" if self.in_data => self.close_row()?,
            "c" if self.in_data => self.close_cell()?,
            "v" | "t" => self.capture = Capture::Nothing,
            "is" => self.inline = false,
            "rPh" => self.phonetic = self.phonetic.saturating_sub(1),
            _ => {}
        }
        Ok(())
    }

    fn on_text(&mut self, text: &str) -> Result<(), ExtractDocumentError> {
        let Some(cell) = self.cell.as_mut() else {
            return Ok(());
        };
        cell.text.push_str(text);
        // The text as written: an escape (`_xHHHH_`, seven bytes) stands for a character
        // of one byte or more, so a cell whose text fits is no more than seven times as
        // long here. `close_cell` bounds the text it stands for.
        if cell.text.len() > SPREADSHEET_MAX_CELL_BYTES.saturating_mul(ESCAPE_BYTES) {
            let reference = cell.reference.clone();
            return Err(self.fail(ReadWorkbookError::CellTooLarge(reference)));
        }
        Ok(())
    }

    fn text_mode(&self) -> TextMode {
        if self.capture == Capture::Nothing {
            TextMode::Skip
        } else {
            TextMode::Emit
        }
    }
}

/// The column of a cell reference (`B3` is 1), counted from 0; `None` for a reference
/// that is not one.
fn column_of(reference: &str) -> Option<usize> {
    let letters = reference
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .collect::<Vec<u8>>();
    let digits = &reference[letters.len()..];
    let fits = !letters.is_empty()
        && letters.len() <= MAX_COLUMN_LETTERS
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    if !fits {
        return None;
    }
    let number = letters.iter().fold(0_usize, |number, letter| {
        number * 26 + usize::from(letter.to_ascii_uppercase() - b'A' + 1)
    });
    Some(number - 1)
}

/// The text a number shows in a format of `kind`: itself, a day, a day and its time, a
/// time of day, or a span of time in hours.
fn number_text(raw: &str, kind: NumberKind, days: DateSystem) -> String {
    if raw.is_empty() {
        return String::new();
    }
    if kind == NumberKind::Number {
        return shown_number(raw);
    }
    let Ok(value) = raw.parse::<f64>() else {
        return raw.to_owned();
    };
    if !value.is_finite() || value < 0.0 || value > MAX_SERIAL_DAY {
        return raw.to_owned();
    }
    let seconds = seconds_of_day(value);
    match kind {
        NumberKind::Number => raw.to_owned(),
        NumberKind::Time => clock(u64::from(seconds)),
        NumberKind::Elapsed => whole(value * 86_400.0)
            .and_then(|seconds| u64::try_from(seconds).ok())
            .map_or_else(|| raw.to_owned(), clock),
        NumberKind::Date | NumberKind::DateTime => {
            let Some(day) = serial_day(value, days) else {
                return raw.to_owned();
            };
            if kind == NumberKind::DateTime {
                format!("{day} {}", clock(u64::from(seconds)))
            } else {
                day
            }
        }
    }
}

/// A number as a spreadsheet shows it, to the 15 significant digits it keeps: a sum
/// stored as `0.30000000000000004` is `0.3`. The digits of its shortest form are rounded,
/// half up, so the web app's reader, which has the same digits, rounds them alike. It is
/// left as written where that changes nothing, where it is a whole number (an ID of 16
/// digits keeps its last), and where the rounded form would take an exponent (below
/// 1e-6, from 1e21), as the web app's reader writes no other.
fn shown_number(raw: &str) -> String {
    let Ok(value) = raw.parse::<f64>() else {
        return raw.to_owned();
    };
    if !value.is_finite() || value.fract() == 0.0 {
        return raw.to_owned();
    }
    let shortest = format!("{:e}", value.abs());
    let Some((mantissa, exponent)) = shortest.split_once('e') else {
        return raw.to_owned();
    };
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    let (Some(kept), Some(&next), Ok(exponent)) = (
        digits.get(..SHOWN_DIGITS),
        digits.get(SHOWN_DIGITS),
        exponent.parse::<i32>(),
    ) else {
        return raw.to_owned();
    };
    let kept = kept
        .iter()
        .fold(0_u64, |sum, &digit| sum * 10 + u64::from(digit - b'0'));
    let kept = kept + u64::from(next >= b'5');
    let sign = if value < 0.0 { "-" } else { "" };
    let Ok(rounded) = format!("{sign}{kept}e{}", exponent - 14).parse::<f64>() else {
        return raw.to_owned();
    };
    if !(1e-6..1e21).contains(&rounded.abs()) {
        return raw.to_owned();
    }
    rounded.to_string()
}

/// The significant digits a spreadsheet keeps of a number.
const SHOWN_DIGITS: usize = 15;

/// The seconds into its day of a serial time, rounded to the second.
fn seconds_of_day(value: f64) -> u32 {
    let fraction = value.fract();
    // A fraction of a day is less than 86,400 seconds; rounding may reach it.
    let seconds = whole(fraction * 86_400.0).and_then(|seconds| u32::try_from(seconds).ok());
    seconds.map_or(0, |seconds| seconds.min(86_399))
}

/// `value` rounded to a whole number, as an integer: exact for any value an import
/// bounds ([`MAX_SERIAL_DAY`] days of seconds is far below 2^53).
fn whole(value: f64) -> Option<i64> {
    format!("{:.0}", value.round()).parse().ok()
}

/// A time as `HH:MM`, with `:SS` where it has seconds: of a day, or a span of time of
/// as many hours as it has (`36:00`).
fn clock(seconds: u64) -> String {
    let hours = seconds / 3_600;
    let minutes = seconds % 3_600 / 60;
    let rest = seconds % 60;
    if rest == 0 {
        format!("{hours:02}:{minutes:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{rest:02}")
    }
}

/// Text with OOXML's `_xHHHH_` escapes undone in one pass, as Excel writes them in its
/// strings: `_x000D_` is a carriage return, and `_x005F_` an underscore, so that
/// `_x005F_x0041_` is the text `_x0041_`. An escape of no character (a surrogate) stays
/// as it is.
fn unescape_text(text: &str) -> String {
    if !text.contains("_x") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        out.push_str(&rest[..at]);
        let escape = &rest[at..];
        let character = escape
            .get(2..6)
            .filter(|hex| hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .filter(|_| escape.as_bytes().get(6) == Some(&b'_'))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        if let Some(character) = character {
            out.push(character);
            // `_x`, four hexadecimal digits and `_`: seven bytes of ASCII.
            rest = &escape[7..];
        } else {
            out.push('_');
            rest = &escape[1..];
        }
    }
    out.push_str(rest);
    out
}

/// The day a serial number names, as `YYYY-MM-DD`: in the 1904 date system, days after
/// 1904-01-01; in the 1900 system, day 1 is 1900-01-01 and day 60 is 1900-02-29, a day
/// that never was, so days from 61 on are a day earlier than they count. `None` before
/// day 1 of the 1900 system.
fn serial_day(value: f64, system: DateSystem) -> Option<String> {
    let days = i32::try_from(whole(value.trunc())?).ok()?;
    if system == DateSystem::From1904 {
        return shifted(Date::new(1904, 1, 1).ok()?, days);
    }
    match days {
        ..=0 => None,
        60 => Some("1900-02-29".to_owned()),
        1..=59 => shifted(Date::new(1899, 12, 31).ok()?, days),
        _ => shifted(Date::new(1899, 12, 30).ok()?, days),
    }
}

fn shifted(start: Date, days: i32) -> Option<String> {
    let day = start
        .checked_add(jiff::Span::new().days(i64::from(days)))
        .ok()?;
    Some(day.strftime("%Y-%m-%d").to_string())
}
