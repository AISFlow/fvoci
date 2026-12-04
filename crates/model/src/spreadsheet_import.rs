//! A spreadsheet (`.csv`, `.tsv` or `.xlsx`) read as the cards of a board: what its
//! preview says, how its columns are mapped, and what an import made.
//!
//! The server reads the file and infers what each column is ([`infer_column`]); the
//! reader maps each column to the card's title, its body, a property of the board, a
//! new property, or nothing. The cards are then made from the rows as the board's
//! properties are when the board is held ([`plan_cards`]): a property mapped since the
//! preview that is gone is refused, and an option a row names that the property does
//! not have is added to it.

mod cells;
mod infer;
mod plan;

use serde::{Deserialize, Serialize};

use crate::card_property::PropertyType;
use crate::container::Container;

pub use cells::{
    is_email_address, is_web_address, parse_checkbox, parse_day, parse_number, split_choices,
};
pub use infer::{InferredKind, choose_title_column, infer_column};
pub use plan::{
    CardsPlan, ImportColumn, ImportRow, NewOptions, SpreadsheetCards, SpreadsheetPlanError,
    json_bytes, plan_cards,
};

/// The largest spreadsheet file read (16 MiB).
pub const SPREADSHEET_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// The most bytes the parts of a workbook (`.xlsx`) may unpack to together (32 MiB).
pub const SPREADSHEET_MAX_UNPACKED_BYTES: u64 = 32 * 1024 * 1024;
/// The most sheets a workbook may have.
pub const SPREADSHEET_MAX_SHEETS: usize = 32;
/// The most columns a sheet may have.
pub const SPREADSHEET_MAX_COLUMNS: usize = 64;
/// The most rows a sheet may have below its header.
pub const SPREADSHEET_MAX_ROWS: usize = 5_000;
/// The most bytes of UTF-8 a cell may hold (64 KiB).
pub const SPREADSHEET_MAX_CELL_BYTES: usize = 64 * 1024;
/// The most bytes of UTF-8 all the cells of a sheet may hold together (32 MiB): a cell
/// of a workbook that names a shared text says it again, so a small file could
/// otherwise say a great deal.
pub const SPREADSHEET_MAX_TEXT_BYTES: usize = 32 * 1024 * 1024;
/// The most bytes the cards of a sheet may hold together, their values and their
/// bodies as JSON (32 MiB): a short label of a choice is an option's identifier of 36
/// characters in a card, so a small sheet could otherwise make a great deal of cards.
pub const SPREADSHEET_MAX_CARD_BYTES: usize = 32 * 1024 * 1024;
/// How many rows with something in them inference reads of each column.
pub const SPREADSHEET_INFERENCE_ROWS: usize = 200;
/// How many rows a preview shows.
pub const SPREADSHEET_PREVIEW_ROWS: usize = 10;
/// The most different labels a column inferred as `select` has.
pub const SPREADSHEET_SELECT_MAX_LABELS: usize = 24;
/// The most characters a label of a column inferred as `select` has.
pub const SPREADSHEET_SELECT_MAX_LABEL_CHARS: usize = 60;
/// The most options an import adds to one property; a row naming another keeps no
/// value there.
pub const SPREADSHEET_MAX_NEW_OPTIONS: usize = 100;
/// The most choices one cell of a `multiSelect` column gives a card.
pub const SPREADSHEET_MAX_CHOICES_PER_CELL: usize = 20;
/// The most warnings an answer lists; the rest are counted in the last one.
pub const SPREADSHEET_MAX_WARNINGS: usize = 100;

/// What kind of file a spreadsheet was read as.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum SpreadsheetFormat {
    /// Comma-separated values.
    #[default]
    Csv,
    /// Tab-separated values.
    Tsv,
    /// An OOXML workbook.
    Xlsx,
}

/// How the text of a `.csv` or `.tsv` file was decoded.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum SpreadsheetEncoding {
    /// UTF-8, with or without a byte order mark; a workbook's parts are always this.
    #[default]
    Utf8,
    /// UTF-16 with a byte order mark, as Excel saves "Unicode text".
    Utf16,
    /// Korean Windows (code page 949), as Excel saves a CSV on a Korean Windows.
    EucKr,
}

/// What a column is mapped to, in a preview's inference and in an import's mapping.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ColumnTarget {
    /// The title of each card.
    Title,
    /// A property of the board, named by `propertyId`.
    Property,
    /// A new property of the board, named `name`, of the type `propertyType`.
    NewProperty,
    /// The body of each card, read as Markdown.
    Body,
    /// Nothing: the column is not imported.
    #[default]
    Skip,
}

/// What a preview infers of one column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InferredColumn {
    /// The column, counted from 0.
    pub index: u32,
    /// The text of its header, or `Column N` for an empty one.
    pub header: String,
    /// `title` for the column of the cards' titles, `newProperty` for the others, and
    /// `skip` for one with nothing in it.
    pub target: ColumnTarget,
    /// The type of property its values fit, read from its first rows.
    pub property_type: PropertyType,
    /// The labels of a `select` column, in the order they first come.
    pub options: Vec<String>,
}

/// Why an import says something of the rows it read besides what it made.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum SpreadsheetWarningCode {
    /// A cell's control characters were taken out.
    ControlCharacters,
    /// A header was empty, or the same as another, and was named anew.
    HeaderRenamed,
    /// A title was longer than a card's may be, and was cut.
    TitleCut,
    /// A value was cut so that the card's values fit.
    ValueCut,
    /// A value did not fit its property's type, and the card keeps none there.
    ValueDropped,
    /// A property had as many options as an import adds, and the card keeps no value
    /// there.
    OptionLimit,
    /// A cell of a workbook holds a formula: its value as last saved was taken.
    FormulaValue,
    /// A body was not Markdown the server reads, and the card has none.
    BodyDropped,
    /// More warnings than an answer lists: `message` says how many more.
    More,
    /// Anything else.
    #[default]
    Other,
}

/// Something an import says of the rows it read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpreadsheetWarning {
    /// What it is about.
    pub code: SpreadsheetWarningCode,
    /// The row of the sheet it is about, counted from 1 with the header as row 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub row: Option<u32>,
    /// The column it is about, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub column: Option<u32>,
    /// What happened, in English.
    pub message: String,
}

/// What a spreadsheet's preview says: nothing is written to make it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpreadsheetPreview {
    /// The name of the file, in NFC.
    pub file_name: String,
    /// What it was read as.
    pub format: SpreadsheetFormat,
    /// How its text was decoded.
    pub encoding: SpreadsheetEncoding,
    /// The names of the sheets of a workbook, in its order; one, the file's name
    /// without its extension, for a `.csv` or a `.tsv`.
    pub sheets: Vec<String>,
    /// The sheet read: the one asked for, or the first with something in it.
    pub selected_sheet: String,
    /// The headers of its columns: its first row with something in it.
    pub headers: Vec<String>,
    /// Its first rows below the header ([`SPREADSHEET_PREVIEW_ROWS`]), each as wide
    /// as `headers`.
    pub sample_rows: Vec<Vec<String>>,
    /// What each column is inferred to be.
    pub inferred_columns: Vec<InferredColumn>,
    /// How many rows with something in them are below the header.
    pub total_rows: u32,
    /// What it says of its cells.
    pub warnings: Vec<SpreadsheetWarning>,
}

/// How one column of a sheet is imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColumnMapping {
    /// The column, counted from 0.
    pub column: u32,
    /// What it is mapped to.
    pub target: ColumnTarget,
    /// The property of the board, for `property`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub property_id: Option<String>,
    /// The name of the new property, for `newProperty`; left out, the header's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub name: Option<String>,
    /// The type of the new property, for `newProperty`: `text`, `number`, `select`,
    /// `multiSelect`, `date`, `checkbox`, `url`, `email` or `phone`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub property_type: Option<PropertyType>,
}

/// How a spreadsheet is imported: the part `options` of an import's form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpreadsheetImportOptions {
    /// The title of the new board; left out or blank, the file's name without its
    /// extension. Not taken by an import into a board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub board_title: Option<String>,
    /// The sheet of a workbook to read, by its name; left out, the first with something
    /// in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub sheet: Option<String>,
    /// How each column is imported; a column it does not name is not imported. Left
    /// out or empty, as the preview infers.
    #[serde(default)]
    pub columns: Vec<ColumnMapping>,
}

/// What an import of a spreadsheet as a new board made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpreadsheetBoardImported {
    /// The new board.
    pub board_id: String,
    /// The view to open it at: its first.
    pub view_id: String,
    /// The new board as stored.
    pub board: Container,
    /// The cards made, in the order of the rows.
    pub created_card_ids: Vec<String>,
    /// How many cards were made.
    pub imported_count: u32,
    /// How many rows below the header had nothing in what was imported.
    pub skipped_empty_rows: u32,
    /// What it says of the rows.
    pub warnings: Vec<SpreadsheetWarning>,
}

/// What an import of a spreadsheet into a board made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SpreadsheetCardsImported {
    /// The board.
    pub board_id: String,
    /// The board as stored after the import, with any property or option it added.
    pub board: Container,
    /// The cards made, in the order of the rows, after the board's other cards.
    pub created_card_ids: Vec<String>,
    /// The properties the import added to the board.
    pub added_property_ids: Vec<String>,
    /// How many cards were made.
    pub imported_count: u32,
    /// How many rows below the header had nothing in what was imported.
    pub skipped_empty_rows: u32,
    /// What it says of the rows.
    pub warnings: Vec<SpreadsheetWarning>,
}

/// The warnings of an import as they are gathered: up to
/// [`SPREADSHEET_MAX_WARNINGS`], the rest counted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpreadsheetWarnings {
    listed: Vec<SpreadsheetWarning>,
    more: usize,
}

impl SpreadsheetWarnings {
    /// No warnings yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a warning, or counts it once as many are listed as an answer takes.
    pub fn push(
        &mut self,
        code: SpreadsheetWarningCode,
        row: Option<u32>,
        column: Option<u32>,
        message: impl Into<String>,
    ) {
        if self.listed.len() < SPREADSHEET_MAX_WARNINGS {
            self.listed.push(SpreadsheetWarning {
                code,
                row,
                column,
                message: message.into(),
            });
        } else {
            self.more = self.more.saturating_add(1);
        }
    }

    /// Adds every warning of `other` after these.
    pub fn extend(&mut self, other: Self) {
        for warning in other.listed {
            self.push(warning.code, warning.row, warning.column, warning.message);
        }
        self.more = self.more.saturating_add(other.more);
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.listed.is_empty() && self.more == 0
    }

    /// The warnings an answer lists, the last saying how many more there were.
    #[must_use]
    pub fn into_list(self) -> Vec<SpreadsheetWarning> {
        let mut listed = self.listed;
        if self.more > 0 {
            listed.push(SpreadsheetWarning {
                code: SpreadsheetWarningCode::More,
                row: None,
                column: None,
                message: format!("{} more warnings", self.more),
            });
        }
        listed
    }
}

/// Whether a property of this type takes the values of a column: what a person, a file,
/// a relation or what the server keeps itself is is not read from a spreadsheet.
#[must_use]
pub const fn is_importable_type(property_type: PropertyType) -> bool {
    matches!(
        property_type,
        PropertyType::Text
            | PropertyType::Number
            | PropertyType::Select
            | PropertyType::MultiSelect
            | PropertyType::Date
            | PropertyType::Checkbox
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
    )
}

#[cfg(test)]
mod tests;
