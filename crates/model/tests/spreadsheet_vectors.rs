//! The shared test vectors of `contracts/spreadsheet-vectors.json`: each cell is read as
//! the case says, and each column inferred as it says, as the web app's in-memory
//! backend reads them too.

use std::path::Path;

use fvoci_model::{
    PropertyType, choose_title_column, infer_column, is_email_address, is_web_address,
    parse_checkbox, parse_day, parse_number, split_choices,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Column {
    header: String,
    values: Vec<String>,
    #[serde(rename = "type")]
    property_type: PropertyType,
    options: Vec<String>,
}

#[derive(Deserialize)]
struct Titles {
    headers: Vec<String>,
    columns: Vec<Vec<String>>,
    title: usize,
}

#[derive(Deserialize)]
struct Vectors {
    checkbox: Vec<(String, Option<bool>)>,
    number: Vec<(String, Option<String>)>,
    day: Vec<(String, Option<String>)>,
    url: Vec<(String, bool)>,
    email: Vec<(String, bool)>,
    choices: Vec<(String, Vec<String>)>,
    columns: Vec<Column>,
    titles: Vec<Titles>,
}

fn vectors() -> Vectors {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/spreadsheet-vectors.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is read: {error}", path.display()));
    serde_json::from_str(&text).expect("the vectors are well formed")
}

#[test]
fn every_cell_is_read_as_the_vectors_say() {
    let vectors = vectors();
    assert!(vectors.checkbox.len() >= 15, "the vectors are found");
    for (text, checked) in vectors.checkbox {
        assert_eq!(parse_checkbox(&text), checked, "checkbox {text:?}");
    }
    for (text, number) in vectors.number {
        assert_eq!(parse_number(&text), number, "number {text:?}");
    }
    for (text, day) in vectors.day {
        assert_eq!(parse_day(&text), day, "day {text:?}");
    }
    for (text, is_url) in vectors.url {
        assert_eq!(is_web_address(&text), is_url, "url {text:?}");
    }
    for (text, is_email) in vectors.email {
        assert_eq!(is_email_address(&text), is_email, "email {text:?}");
    }
    for (text, choices) in vectors.choices {
        assert_eq!(split_choices(&text), choices, "choices {text:?}");
    }
}

#[test]
fn every_column_is_inferred_as_the_vectors_say() {
    let vectors = vectors();
    for column in vectors.columns {
        let values: Vec<&str> = column.values.iter().map(String::as_str).collect();
        let inferred = infer_column(&column.header, &values);
        assert_eq!(
            inferred.property_type, column.property_type,
            "column {:?}",
            column.header
        );
        assert_eq!(
            inferred.options, column.options,
            "column {:?}",
            column.header
        );
    }
    for case in vectors.titles {
        let columns: Vec<Vec<&str>> = case
            .columns
            .iter()
            .map(|values| values.iter().map(String::as_str).collect())
            .collect();
        assert_eq!(
            choose_title_column(&case.headers, &columns),
            Some(case.title),
            "headers {:?}",
            case.headers
        );
    }
}
