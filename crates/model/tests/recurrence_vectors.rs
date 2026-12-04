//! The shared test vectors of `contracts/recurrence-vectors.json`: the next due date of
//! each case is the one the case says, as the web's `nextDueValue` gives it too.

use std::path::Path;

use fvoci_model::{Recurrence, TimeZone};
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Case {
    name: String,
    recurrence: Recurrence,
    due: Option<Value>,
    today: String,
    next: Value,
}

#[derive(Deserialize)]
struct Vectors {
    cases: Vec<Case>,
}

/// Noon UTC of `day`, in milliseconds.
fn noon_of(day: Date) -> i64 {
    jiff::tz::TimeZone::UTC
        .to_timestamp(day.to_datetime(jiff::civil::time(12, 0, 0, 0)))
        .expect("a time")
        .as_millisecond()
}

#[test]
fn every_next_due_date_is_the_one_the_vectors_say() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/recurrence-vectors.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is read: {error}", path.display()));
    let vectors: Vectors = serde_json::from_str(&text).expect("the vectors are well formed");
    assert!(vectors.cases.len() >= 42, "the vectors are found");
    for case in vectors.cases {
        assert_eq!(
            case.recurrence.next_due(
                case.due.as_ref(),
                noon_of(case.today.parse().expect("a date")),
                &TimeZone::default()
            ),
            Some(case.next),
            "{}",
            case.name
        );
    }
}
