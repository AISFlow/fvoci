//! What a column of a spreadsheet is inferred to be from its header and the values of
//! its first rows: the cards' titles, or a property of a type.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization as _;

use super::cells::{is_email_address, is_web_address, parse_checkbox, parse_day, parse_number};
use super::{SPREADSHEET_SELECT_MAX_LABEL_CHARS, SPREADSHEET_SELECT_MAX_LABELS};
use crate::card_property::PropertyType;

/// The headers of a column of titles, in lowercase.
const TITLE_HEADERS: [&str; 10] = [
    "제목", "이름", "할 일", "할일", "카드", "title", "name", "task", "summary", "subject",
];

/// The headers of a column of a few labels, in lowercase: such a column is a `select`
/// even where no label repeats in the rows read.
const SELECT_HEADERS: [&str; 13] = [
    "상태",
    "우선순위",
    "분류",
    "카테고리",
    "단계",
    "구분",
    "status",
    "priority",
    "stage",
    "type",
    "category",
    "state",
    "phase",
];

/// What a column is inferred as: the type of property its values fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredKind {
    /// The type of property.
    pub property_type: PropertyType,
    /// The labels of a `select`, in the order they first come; none otherwise.
    pub options: Vec<String>,
}

/// A header as it is compared: in NFC, without white space around it, in lowercase.
fn header_key(header: &str) -> String {
    header.nfc().collect::<String>().trim().to_lowercase()
}

/// The column of the cards' titles: the first whose header names titles
/// (`TITLE_HEADERS`), else the first whose values are text, else the first with
/// anything in it, else the first. `None` for a sheet without columns.
///
/// `columns` holds the values of each column of the rows read, empty ones left out.
#[must_use]
pub fn choose_title_column(headers: &[String], columns: &[Vec<&str>]) -> Option<usize> {
    if headers.is_empty() && columns.is_empty() {
        return None;
    }
    if let Some(named) = headers
        .iter()
        .position(|header| TITLE_HEADERS.contains(&header_key(header).as_str()))
    {
        return Some(named);
    }
    // Inferred under its own header, as the column will be: one that names a select is none.
    let texts = columns.iter().enumerate().position(|(at, values)| {
        let header = headers.get(at).map_or("", String::as_str);
        !values.is_empty() && infer_column(header, values).property_type == PropertyType::Text
    });
    texts
        .or_else(|| columns.iter().position(|values| !values.is_empty()))
        .or(Some(0))
}

/// The type of property the values of a column fit, its header taken into account.
///
/// In order: a box where every value says one, a day, a number, a web address, an email
/// address; then a `select` where its labels are few and short and either repeat or the
/// header names such a column (`SELECT_HEADERS`); text otherwise, and for a column with
/// nothing in it. `values` are the column's values of the rows read, empty ones left
/// out.
#[must_use]
pub fn infer_column(header: &str, values: &[&str]) -> InferredKind {
    let plain = |property_type| InferredKind {
        property_type,
        options: Vec::new(),
    };
    if values.is_empty() {
        return plain(PropertyType::Text);
    }
    let all = |fits: fn(&str) -> bool| values.iter().all(|value| fits(value));
    if all(|value| parse_checkbox(value).is_some()) {
        return plain(PropertyType::Checkbox);
    }
    if all(|value| parse_day(value).is_some()) {
        return plain(PropertyType::Date);
    }
    if all(|value| parse_number(value).is_some()) {
        return plain(PropertyType::Number);
    }
    if all(is_web_address) {
        return plain(PropertyType::Url);
    }
    if all(is_email_address) {
        return plain(PropertyType::Email);
    }
    if let Some(options) = select_labels(header, values) {
        return InferredKind {
            property_type: PropertyType::Select,
            options,
        };
    }
    plain(PropertyType::Text)
}

/// The labels of a column that is a `select`, or `None` if it is not one.
fn select_labels(header: &str, values: &[&str]) -> Option<Vec<String>> {
    let mut labels: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for value in values {
        let label = value.trim();
        if label.contains('\n') || label.chars().count() > SPREADSHEET_SELECT_MAX_LABEL_CHARS {
            return None;
        }
        if seen.insert(label.to_owned()) {
            if labels.len() == SPREADSHEET_SELECT_MAX_LABELS {
                return None;
            }
            labels.push(label.to_owned());
        }
    }
    let repeats = labels.len() < values.len();
    let named = SELECT_HEADERS.contains(&header_key(header).as_str());
    (repeats || named).then_some(labels)
}
