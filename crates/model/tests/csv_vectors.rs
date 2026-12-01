//! The shared test vectors of `contracts/csv-vectors.json`: each text is held by its
//! cell as the case says, as the web's CSV of a view holds it too.

use std::path::Path;

use fvoci_model::guarded_csv_text;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    note: String,
    text: String,
    cell: String,
}

#[derive(Deserialize)]
struct Vectors {
    cases: Vec<Case>,
}

#[test]
fn every_text_is_guarded_as_the_vectors_say() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/csv-vectors.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is read: {error}", path.display()));
    let vectors: Vectors = serde_json::from_str(&text).expect("the vectors are well formed");
    assert!(vectors.cases.len() >= 40, "the vectors are found");
    for case in vectors.cases {
        assert_eq!(
            guarded_csv_text(&case.text),
            case.cell,
            "{}: {:?}",
            case.note,
            case.text
        );
    }
}
