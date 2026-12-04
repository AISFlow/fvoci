//! The cards the rows of a spreadsheet make on a board, as the board's properties are
//! when it is held: the properties a mapping names are found again, new ones and the
//! options rows name are added, and each value is read by the type its property has
//! then.

use std::collections::HashMap;

use serde_json::Value;
use thiserror::Error;
use unicode_normalization::UnicodeNormalization as _;

use super::cells::{choices_of, is_email_address, parse_checkbox, parse_day, parse_number};
use super::{
    SPREADSHEET_MAX_CARD_BYTES, SPREADSHEET_MAX_CHOICES_PER_CELL, SPREADSHEET_MAX_NEW_OPTIONS,
    SpreadsheetWarningCode, SpreadsheetWarnings, is_importable_type,
};
use crate::JsonMap;
use crate::block::{
    BLOCK_TITLE_MAX_CHARS, Block, BlockError, BlockType, CARD_FIELDS_MAX_CHARS, CARD_VALUES_FIELD,
    CONTENT_ORDER_FIELD,
};
use crate::body::Body;
use crate::card_property::{
    CardPropertyDefinition, CardPropertyError, PropertyColor, PropertyOption, PropertyType,
    validate_card_property_kinds,
};
use crate::id::new_id;

/// The colors options an import adds are given, in turn.
const OPTION_COLORS: [PropertyColor; 9] = [
    PropertyColor::Blue,
    PropertyColor::Green,
    PropertyColor::Orange,
    PropertyColor::Purple,
    PropertyColor::Yellow,
    PropertyColor::Pink,
    PropertyColor::Gray,
    PropertyColor::Brown,
    PropertyColor::Red,
];

/// The most characters of an option's label an import makes; a longer label is cut.
const MAX_OPTION_LABEL_CHARS: usize = 200;

/// Room kept in a card's fields besides its property values: its content order and the
/// place a new board gives it.
const FIELDS_ROOM: usize = 160;

/// A column whose values become property values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportColumn {
    /// A property of the board, by its identifier.
    Existing {
        /// The column, counted from 0.
        column: u32,
        /// The property.
        property_id: String,
    },
    /// A property the import adds to the board.
    New {
        /// The column, counted from 0.
        column: u32,
        /// Its name.
        name: String,
        /// Its type.
        property_type: PropertyType,
    },
}

impl ImportColumn {
    fn column(&self) -> u32 {
        match self {
            Self::Existing { column, .. } | Self::New { column, .. } => *column,
        }
    }
}

/// One row of a sheet that makes a card.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportRow {
    /// The row of the sheet, counted from 1 with the header as row 1.
    pub row: u32,
    /// The card's title.
    pub title: String,
    /// The card's body, if a column was mapped to it.
    pub body: Option<Body>,
    /// The text of the row's cell of each column of [`SpreadsheetCards::columns`].
    pub cells: Vec<String>,
}

/// The rows of a sheet to make cards of, with the columns their values are of.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpreadsheetCards {
    /// The columns whose values become property values.
    pub columns: Vec<ImportColumn>,
    /// The rows, in the order of the sheet.
    pub rows: Vec<ImportRow>,
}

/// What the rows make: the board's properties after them, and the cards.
#[derive(Debug, Clone, PartialEq)]
pub struct CardsPlan {
    /// The board's card properties with the ones and the options the import adds.
    pub card_properties: Vec<CardPropertyDefinition>,
    /// The properties the import adds.
    pub added_property_ids: Vec<String>,
    /// The cards, in the order of the rows, each validated.
    pub cards: Vec<Block>,
    /// What it says of the rows.
    pub warnings: SpreadsheetWarnings,
}

/// Whether the rows may add options to a property of choices: only a reader who may
/// manage the board's properties grows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewOptions {
    /// A label a property lacks becomes one of its options.
    Added,
    /// A value naming a label the property lacks is left out, with a warning.
    Refused,
}

/// Why the rows of a spreadsheet make no cards.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SpreadsheetPlanError {
    /// A column is mapped to a property the board does not have (any more).
    #[error("column {column} is mapped to property {property_id:?}, which the board does not have")]
    PropertyGone {
        /// The column, counted from 0.
        column: u32,
        /// The property it names.
        property_id: String,
    },
    /// A column is mapped to a property of a type a spreadsheet does not give values of.
    #[error(
        "column {column} is mapped to a {property_type} property, which takes no values from a spreadsheet"
    )]
    NotImportable {
        /// The column, counted from 0.
        column: u32,
        /// The property's type.
        property_type: PropertyType,
    },
    /// A card made of a row is not one that may be stored.
    #[error("the card of row {row} cannot be stored: {source}")]
    InvalidCard {
        /// The row, counted from 1 with the header as row 1.
        row: u32,
        /// Why.
        source: BlockError,
    },
    /// A value of a card made of a row does not fit its property.
    #[error("the card of row {row} cannot be stored: {source}")]
    InvalidValue {
        /// The row, counted from 1 with the header as row 1.
        row: u32,
        /// Why.
        source: CardPropertyError,
    },
    /// The cards up to a row hold more than [`SPREADSHEET_MAX_CARD_BYTES`] together.
    #[error(
        "the cards of the rows up to row {row} hold more than {SPREADSHEET_MAX_CARD_BYTES} bytes of values and bodies"
    )]
    TooLarge {
        /// The row whose card went past the bound, counted from 1 with the header as
        /// row 1.
        row: u32,
    },
}

/// The cards `cards` makes on the board `board_id`, whose card properties are
/// `existing` now: see the module. Where `new_options` is [`NewOptions::Refused`], a
/// property of choices gets no options, and a value naming one it lacks is left out with
/// a warning.
///
/// # Errors
///
/// Returns [`SpreadsheetPlanError::PropertyGone`] for a column mapped to a property the
/// board does not have, [`SpreadsheetPlanError::NotImportable`] for one mapped to a
/// property of a type that takes no values from a spreadsheet,
/// [`SpreadsheetPlanError::TooLarge`] at the first row whose card makes the cards hold
/// more than [`SPREADSHEET_MAX_CARD_BYTES`], and the other variants for a card that
/// could not be stored, which the values it is given are fitted to avoid.
pub fn plan_cards(
    board_id: &str,
    existing: &[CardPropertyDefinition],
    cards: SpreadsheetCards,
    new_options: NewOptions,
) -> Result<CardsPlan, SpreadsheetPlanError> {
    let SpreadsheetCards { columns, rows } = cards;
    let mut definitions = existing.to_vec();
    let mut added_property_ids = Vec::new();
    let at = resolve_columns(&columns, &mut definitions, &mut added_property_ids)?;
    let mut options = Options::of(&definitions);
    if new_options == NewOptions::Added {
        for (index, &property) in at.iter().enumerate() {
            let definition = &mut definitions[property];
            for row in &rows {
                let cell = row.cells.get(index).map_or("", String::as_str);
                for label in labels_of(definition.property_type, cell) {
                    options.add(property, definition, &label);
                }
            }
        }
    }
    let mut warnings = SpreadsheetWarnings::new();
    let mut made = Vec::with_capacity(rows.len());
    let mut held: usize = 0;
    for row in rows {
        let row_number = row.row;
        let mut values = JsonMap::new();
        for (index, column) in columns.iter().enumerate() {
            let cell = row.cells.get(index).map_or("", |cell| cell.trim());
            if cell.is_empty() {
                continue;
            }
            let definition = &definitions[at[index]];
            match value_of(definition, cell, options.keys(at[index])) {
                Ok(value) => {
                    let column = Some(column.column());
                    choice_warnings(
                        definition.property_type,
                        cell,
                        (row.row, column),
                        &mut warnings,
                    );
                    values.insert(definition.id.clone(), value);
                }
                Err(code) => warnings.push(
                    code,
                    Some(row.row),
                    Some(column.column()),
                    format!(
                        "the value does not fit the {} property",
                        definition.property_type
                    ),
                ),
            }
        }
        let card = card_of(board_id, row, values, &definitions, &mut warnings)?;
        held = held.saturating_add(card_bytes(&card));
        if held > SPREADSHEET_MAX_CARD_BYTES {
            return Err(SpreadsheetPlanError::TooLarge { row: row_number });
        }
        made.push(card);
    }
    Ok(CardsPlan {
        card_properties: definitions,
        added_property_ids,
        cards: made,
        warnings,
    })
}

/// Where each column's property is among `definitions`, the new ones added to them.
fn resolve_columns(
    columns: &[ImportColumn],
    definitions: &mut Vec<CardPropertyDefinition>,
    added: &mut Vec<String>,
) -> Result<Vec<usize>, SpreadsheetPlanError> {
    let mut at = Vec::with_capacity(columns.len());
    for column in columns {
        let (index, property_type) = match column {
            ImportColumn::Existing {
                column,
                property_id,
            } => {
                let Some(index) = definitions.iter().position(|def| def.id == *property_id) else {
                    return Err(SpreadsheetPlanError::PropertyGone {
                        column: *column,
                        property_id: property_id.clone(),
                    });
                };
                (index, definitions[index].property_type)
            }
            ImportColumn::New {
                name,
                property_type,
                ..
            } => {
                let definition = CardPropertyDefinition {
                    id: new_id(),
                    name: name.clone(),
                    property_type: *property_type,
                    options: Vec::new(),
                };
                added.push(definition.id.clone());
                definitions.push(definition);
                (definitions.len() - 1, *property_type)
            }
        };
        if !is_importable_type(property_type) {
            return Err(SpreadsheetPlanError::NotImportable {
                column: column.column(),
                property_type,
            });
        }
        at.push(index);
    }
    Ok(at)
}

/// The labels a cell names of a property of choices; none for another type.
fn labels_of(property_type: PropertyType, cell: &str) -> Vec<String> {
    let cell = cell.trim();
    match property_type {
        PropertyType::Select if !cell.is_empty() => vec![option_label(cell)],
        PropertyType::MultiSelect => choices_of(cell)
            .take(SPREADSHEET_MAX_CHOICES_PER_CELL)
            .map(option_label)
            .collect(),
        _ => Vec::new(),
    }
}

/// A label as an option is made of it: in NFC, cut to [`MAX_OPTION_LABEL_CHARS`], without
/// white space around it after the cut too, so that a label made of a label is itself.
fn option_label(label: &str) -> String {
    let cut: String = label.trim().nfc().take(MAX_OPTION_LABEL_CHARS).collect();
    cut.trim_end().to_owned()
}

/// Warns of a cell of choices the import does not take whole, at `(row, column)`: one
/// with more choices than a cell keeps, the rest left out, and one with a choice longer
/// than an option's label, cut (two choices alike up to the cut are one option).
fn choice_warnings(
    property_type: PropertyType,
    cell: &str,
    (row, column): (u32, Option<u32>),
    warnings: &mut SpreadsheetWarnings,
) {
    let (choices, total): (Vec<&str>, usize) = match property_type {
        PropertyType::Select => (vec![cell.trim()], 1),
        PropertyType::MultiSelect => (
            choices_of(cell)
                .take(SPREADSHEET_MAX_CHOICES_PER_CELL)
                .collect(),
            choices_of(cell).count(),
        ),
        _ => return,
    };
    if let Some(past) = total.checked_sub(SPREADSHEET_MAX_CHOICES_PER_CELL)
        && past > 0
    {
        warnings.push(
            SpreadsheetWarningCode::ValueDropped,
            Some(row),
            column,
            format!(
                "{past} choices past the first {SPREADSHEET_MAX_CHOICES_PER_CELL} were left out"
            ),
        );
    }
    let long = choices
        .iter()
        .take(SPREADSHEET_MAX_CHOICES_PER_CELL)
        .any(|choice| choice.nfc().count() > MAX_OPTION_LABEL_CHARS);
    if long {
        warnings.push(
            SpreadsheetWarningCode::ValueCut,
            Some(row),
            column,
            format!("a choice was cut to {MAX_OPTION_LABEL_CHARS} characters"),
        );
    }
}

/// A label as options are matched by: in NFC, in lowercase, without white space around.
fn option_key(label: &str) -> String {
    option_label(label).to_lowercase()
}

/// The options of the properties of choices, by their labels, as the import adds them.
#[derive(Debug, Default)]
struct Options {
    /// For each property (by its place among the definitions), its options' identifiers
    /// by their keys ([`option_key`]).
    by_key: HashMap<usize, HashMap<String, String>>,
    /// How many options the import added to each property.
    added: HashMap<usize, usize>,
}

impl Options {
    fn of(definitions: &[CardPropertyDefinition]) -> Self {
        let by_key = definitions
            .iter()
            .enumerate()
            .map(|(index, definition)| {
                let mut keys = HashMap::new();
                for option in &definition.options {
                    keys.entry(option_key(&option.label))
                        .or_insert_with(|| option.id.clone());
                }
                (index, keys)
            })
            .collect();
        Self {
            by_key,
            added: HashMap::new(),
        }
    }

    /// Adds `label` to the property at `index` unless it has it, or has as many new
    /// options as an import adds.
    fn add(&mut self, index: usize, definition: &mut CardPropertyDefinition, label: &str) {
        let keys = self.by_key.entry(index).or_default();
        let key = option_key(label);
        if key.is_empty() || keys.contains_key(&key) {
            return;
        }
        let added = self.added.entry(index).or_default();
        if *added >= SPREADSHEET_MAX_NEW_OPTIONS {
            return;
        }
        let color = OPTION_COLORS[definition.options.len() % OPTION_COLORS.len()];
        let option = PropertyOption::new(new_id(), label, color);
        keys.insert(key, option.id.clone());
        definition.options.push(option);
        *added += 1;
    }

    fn keys(&self, index: usize) -> Option<&HashMap<String, String>> {
        self.by_key.get(&index)
    }
}

/// The value a property of `definition` takes of a cell's text, or why it takes none.
fn value_of(
    definition: &CardPropertyDefinition,
    cell: &str,
    options: Option<&HashMap<String, String>>,
) -> Result<Value, SpreadsheetWarningCode> {
    let dropped = SpreadsheetWarningCode::ValueDropped;
    let option_id = |label: &str| options.and_then(|keys| keys.get(&option_key(label)).cloned());
    match definition.property_type {
        PropertyType::Number => parse_number(cell).map(Value::String).ok_or(dropped),
        PropertyType::Date => {
            let day = parse_day(cell).ok_or(dropped)?;
            let mut date = JsonMap::new();
            date.insert("from".to_owned(), Value::String(day));
            Ok(Value::Object(date))
        }
        PropertyType::Checkbox => parse_checkbox(cell)
            .map(|checked| Value::String(checked.to_string()))
            .ok_or(dropped),
        PropertyType::Url => {
            let address = cell.trim();
            let fits = !address.chars().any(char::is_whitespace)
                && address.chars().any(char::is_alphanumeric);
            fits.then(|| Value::String(address.to_owned()))
                .ok_or(dropped)
        }
        PropertyType::Email => is_email_address(cell)
            .then(|| Value::String(cell.trim().to_owned()))
            .ok_or(dropped),
        PropertyType::Select => option_id(cell)
            .map(Value::String)
            .ok_or(SpreadsheetWarningCode::OptionLimit),
        PropertyType::MultiSelect => {
            let labels = labels_of(PropertyType::MultiSelect, cell);
            let mut ids: Vec<Value> = Vec::with_capacity(labels.len());
            for label in &labels {
                let id = option_id(label).ok_or(SpreadsheetWarningCode::OptionLimit)?;
                if !ids.iter().any(|seen| seen.as_str() == Some(id.as_str())) {
                    ids.push(Value::String(id));
                }
            }
            if ids.is_empty() {
                return Err(dropped);
            }
            Ok(Value::Array(ids))
        }
        _ => Ok(Value::String(cell.to_owned())),
    }
}

/// The card of a row, its values fitted to what a card's fields hold.
fn card_of(
    board_id: &str,
    row: ImportRow,
    mut values: JsonMap,
    definitions: &[CardPropertyDefinition],
    warnings: &mut SpreadsheetWarnings,
) -> Result<Block, SpreadsheetPlanError> {
    let ImportRow {
        row, title, body, ..
    } = row;
    let mut title = title;
    if title.chars().count() > BLOCK_TITLE_MAX_CHARS {
        title = title.chars().take(BLOCK_TITLE_MAX_CHARS).collect();
        warnings.push(
            SpreadsheetWarningCode::TitleCut,
            Some(row),
            None,
            format!("the title was cut to {BLOCK_TITLE_MAX_CHARS} characters"),
        );
    }
    // Only text is cut: a number, a day, an address cut is no longer one, and goes whole.
    let is_text = |property_id: &str| {
        definitions
            .iter()
            .any(|def| def.id == property_id && def.property_type == PropertyType::Text)
    };
    let limit = CARD_FIELDS_MAX_CHARS - FIELDS_ROOM;
    for (property_id, fitted) in fit_values(&mut values, limit, is_text) {
        let (code, verb) = match fitted {
            Fitted::Cut => (SpreadsheetWarningCode::ValueCut, "cut"),
            Fitted::Dropped => (SpreadsheetWarningCode::ValueDropped, "left out"),
        };
        let name = definitions
            .iter()
            .find(|def| def.id == property_id)
            .map_or("", |def| def.name.as_str());
        warnings.push(
            code,
            Some(row),
            None,
            format!("the value of {name:?} was {verb} so that the card's values fit"),
        );
    }
    validate_card_property_kinds(&values, definitions)
        .map_err(|source| SpreadsheetPlanError::InvalidValue { row, source })?;
    let mut fields = JsonMap::new();
    fields.insert(CARD_VALUES_FIELD.to_owned(), Value::Object(values));
    fields.insert(CONTENT_ORDER_FIELD.to_owned(), Value::Array(Vec::new()));
    let card = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title,
        fields,
        body,
        ..Block::default()
    };
    card.validate()
        .map_err(|source| SpreadsheetPlanError::InvalidCard { row, source })?;
    Ok(card)
}

/// How many bytes `card` holds of what [`SPREADSHEET_MAX_CARD_BYTES`] bounds: its fields
/// and its body, as JSON in UTF-8.
fn card_bytes(card: &Block) -> usize {
    let body = card
        .body
        .as_ref()
        .map_or(0, |body| json_bytes(body.document()));
    json_bytes(&card.fields).saturating_add(body)
}

/// How many bytes `value` is as JSON in UTF-8, counted as it is written out, without
/// keeping it: what [`SPREADSHEET_MAX_CARD_BYTES`] counts of a card's fields and body.
#[must_use]
pub fn json_bytes(value: &impl serde::Serialize) -> usize {
    /// A writer that keeps nothing of what it is given but how much.
    struct Counted(usize);
    impl std::io::Write for Counted {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counted = Counted(0);
    // Writing a value of JSON fails only for a writer that fails, which this is not.
    serde_json::to_writer(&mut counted, value).map_or(usize::MAX, |()| counted.0)
}

/// What fitting did to a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fitted {
    /// It was cut.
    Cut,
    /// It was left out.
    Dropped,
}

/// How many characters `value` is as JSON.
fn json_chars(value: &Value) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |json| json.chars().count())
}

/// Cuts the largest of `values`, or leaves it out where it is not of a property of text
/// (`is_text`), until they are no more than `limit` characters as JSON; says which it
/// changed, and how.
fn fit_values(
    values: &mut JsonMap,
    limit: usize,
    is_text: impl Fn(&str) -> bool,
) -> Vec<(String, Fitted)> {
    let mut changed: Vec<(String, Fitted)> = Vec::new();
    loop {
        let total: usize = values
            .iter()
            .map(|(id, value)| id.chars().count().saturating_add(json_chars(value) + 4))
            .fold(2_usize, usize::saturating_add);
        if total <= limit {
            return changed;
        }
        let excess = total - limit;
        let Some(largest) = values
            .iter()
            .max_by_key(|(_, value)| json_chars(value))
            .map(|(id, _)| id.clone())
        else {
            return changed;
        };
        let cuttable = is_text(&largest);
        let fitted = match values.get_mut(&largest) {
            Some(Value::String(text)) if cuttable && text.chars().count() > excess + 1 => {
                let keep = text.chars().count() - excess - 1;
                let end = text
                    .char_indices()
                    .nth(keep)
                    .map_or(text.len(), |(at, _)| at);
                text.truncate(end);
                text.push('…');
                Fitted::Cut
            }
            _ => {
                values.remove(&largest);
                Fitted::Dropped
            }
        };
        match changed.iter_mut().find(|(id, _)| *id == largest) {
            Some(entry) => entry.1 = fitted,
            None => changed.push((largest, fitted)),
        }
    }
}
