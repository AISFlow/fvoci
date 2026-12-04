//! Tests of the cards a spreadsheet's rows make ([`plan_cards`]) and of the warnings
//! an import gathers.

use serde_json::{Value, json};

use super::*;
use crate::block::{CARD_FIELDS_MAX_CHARS, CARD_VALUES_FIELD};
use crate::card_property::{CardPropertyDefinition, PropertyColor, PropertyOption};

fn row(number: u32, title: &str, cells: &[&str]) -> ImportRow {
    ImportRow {
        row: number,
        title: title.to_owned(),
        body: None,
        cells: cells.iter().map(|cell| (*cell).to_owned()).collect(),
    }
}

fn new_column(column: u32, name: &str, property_type: PropertyType) -> ImportColumn {
    ImportColumn::New {
        column,
        name: name.to_owned(),
        property_type,
    }
}

fn values_of(card: &crate::block::Block) -> &serde_json::Map<String, Value> {
    card.fields
        .get(CARD_VALUES_FIELD)
        .and_then(Value::as_object)
        .expect("a card has its values")
}

fn status() -> CardPropertyDefinition {
    CardPropertyDefinition {
        id: "status".to_owned(),
        name: "Status".to_owned(),
        property_type: PropertyType::Select,
        options: vec![PropertyOption::new("todo", "To do", PropertyColor::Gray)],
    }
}

#[test]
fn new_properties_take_their_options_from_every_row() {
    let cards = SpreadsheetCards {
        columns: vec![
            new_column(1, "Stage", PropertyType::Select),
            new_column(2, "Points", PropertyType::Number),
            new_column(3, "Due", PropertyType::Date),
            new_column(4, "Done", PropertyType::Checkbox),
            new_column(5, "Tags", PropertyType::MultiSelect),
        ],
        rows: vec![
            row(2, "One", &["Todo", "1,200", "2026.3.5", "예", "a, b"]),
            row(3, "Two", &["Done", "x", "soon", "no", "b;c;b"]),
        ],
    };
    let plan = plan_cards("board", &[], cards, NewOptions::Added).expect("the rows make cards");
    assert_eq!(plan.added_property_ids.len(), 5);
    let stage = &plan.card_properties[0];
    let labels: Vec<&str> = stage.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Todo", "Done"],
        "the options of every row, in order"
    );
    let tags = &plan.card_properties[4];
    assert_eq!(tags.options.len(), 3);

    let first = values_of(&plan.cards[0]);
    assert_eq!(first[&stage.id], json!(stage.options[0].id));
    assert_eq!(first[&plan.card_properties[1].id], json!("1200"));
    assert_eq!(
        first[&plan.card_properties[2].id],
        json!({"from": "2026-03-05"})
    );
    assert_eq!(first[&plan.card_properties[3].id], json!("true"));
    assert_eq!(first[&tags.id].as_array().map(Vec::len), Some(2));

    let second = values_of(&plan.cards[1]);
    assert!(
        !second.contains_key(&plan.card_properties[1].id),
        "no number"
    );
    assert!(!second.contains_key(&plan.card_properties[2].id), "no day");
    assert_eq!(second[&plan.card_properties[3].id], json!("false"));
    assert_eq!(second[&tags.id].as_array().map(Vec::len), Some(2), "b once");
    let dropped: Vec<_> = plan
        .warnings
        .into_list()
        .into_iter()
        .filter(|w| w.code == SpreadsheetWarningCode::ValueDropped)
        .collect();
    assert_eq!(dropped.len(), 2, "the number and the day of row 3");
    assert_eq!(dropped[0].row, Some(3));
    assert_eq!(plan.cards[0].title, "One");
    assert_eq!(plan.cards[0].container_id, "board");
}

#[test]
fn an_existing_property_keeps_its_options_and_gets_new_ones() {
    let cards = SpreadsheetCards {
        columns: vec![ImportColumn::Existing {
            column: 1,
            property_id: "status".to_owned(),
        }],
        rows: vec![row(2, "A", &["to DO"]), row(3, "B", &["Blocked"])],
    };
    let plan =
        plan_cards("board", &[status()], cards, NewOptions::Added).expect("the rows make cards");
    assert_eq!(plan.added_property_ids, Vec::<String>::new());
    let options = &plan.card_properties[0].options;
    assert_eq!(options.len(), 2);
    assert_eq!(options[0].id, "todo", "matched without case");
    assert_eq!(options[1].label, "Blocked");
    assert_eq!(values_of(&plan.cards[0])["status"], json!("todo"));
    assert_eq!(values_of(&plan.cards[1])["status"], json!(options[1].id));
}

#[test]
fn a_property_gone_or_of_another_kind_is_refused() {
    let gone = SpreadsheetCards {
        columns: vec![ImportColumn::Existing {
            column: 2,
            property_id: "missing".to_owned(),
        }],
        rows: vec![row(2, "A", &["x"])],
    };
    assert_eq!(
        plan_cards("board", &[status()], gone, NewOptions::Added),
        Err(SpreadsheetPlanError::PropertyGone {
            column: 2,
            property_id: "missing".to_owned()
        })
    );
    let person = SpreadsheetCards {
        columns: vec![new_column(1, "Who", PropertyType::Person)],
        rows: vec![row(2, "A", &["x"])],
    };
    assert!(matches!(
        plan_cards("board", &[], person, NewOptions::Added),
        Err(SpreadsheetPlanError::NotImportable { column: 1, .. })
    ));
}

#[test]
fn options_past_the_limit_leave_no_value() {
    let labels: Vec<String> = (0..=SPREADSHEET_MAX_NEW_OPTIONS)
        .map(|n| format!("label {n}"))
        .collect();
    let rows = labels
        .iter()
        .enumerate()
        .map(|(n, label)| row(u32::try_from(n).unwrap_or(0) + 2, "r", &[label]))
        .collect();
    let cards = SpreadsheetCards {
        columns: vec![new_column(1, "Many", PropertyType::Select)],
        rows,
    };
    let plan = plan_cards("board", &[], cards, NewOptions::Added).expect("the rows make cards");
    assert_eq!(
        plan.card_properties[0].options.len(),
        SPREADSHEET_MAX_NEW_OPTIONS
    );
    let last = plan.cards.last().expect("a card per row");
    assert!(values_of(last).is_empty());
    let warnings = plan.warnings.into_list();
    assert_eq!(warnings[0].code, SpreadsheetWarningCode::OptionLimit);
}

#[test]
fn long_values_are_cut_to_fit_a_card() {
    let long = "가".repeat(40_000);
    let cards = SpreadsheetCards {
        columns: vec![
            new_column(1, "A", PropertyType::Text),
            new_column(2, "B", PropertyType::Text),
        ],
        rows: vec![row(2, &"t".repeat(20_000), &[&long, &long])],
    };
    let plan = plan_cards("board", &[], cards, NewOptions::Added).expect("the rows make cards");
    let card = &plan.cards[0];
    let fields = serde_json::to_string(&card.fields).expect("fields serialize");
    assert!(fields.chars().count() <= CARD_FIELDS_MAX_CHARS);
    assert_eq!(
        card.title.chars().count(),
        crate::block::BLOCK_TITLE_MAX_CHARS
    );
    let codes: Vec<_> = plan
        .warnings
        .into_list()
        .into_iter()
        .map(|w| w.code)
        .collect();
    assert!(codes.contains(&SpreadsheetWarningCode::TitleCut));
    assert!(codes.contains(&SpreadsheetWarningCode::ValueCut));
}

#[test]
fn a_typed_value_too_long_goes_whole_and_is_never_cut() {
    let address = format!("{}@example.com", "a".repeat(65_000));
    assert!(is_email_address(&address));
    let cards = SpreadsheetCards {
        columns: vec![new_column(1, "Mail", PropertyType::Email)],
        rows: vec![row(2, "t", &[&address])],
    };
    let plan = plan_cards("board", &[], cards, NewOptions::Added).expect("the row makes a card");
    assert!(values_of(&plan.cards[0]).is_empty());
    let codes: Vec<_> = plan
        .warnings
        .into_list()
        .into_iter()
        .map(|w| w.code)
        .collect();
    assert_eq!(codes, [SpreadsheetWarningCode::ValueDropped]);
}

#[test]
fn choices_past_a_cell_s_limit_and_labels_past_an_option_s_are_told() {
    let many: Vec<String> = (1..=22).map(|at| format!("c{at}")).collect();
    let long_a = format!("{} B", "A".repeat(199));
    let (same_x, same_y) = (
        format!("{}X", "Q".repeat(200)),
        format!("{}Y", "Q".repeat(200)),
    );
    let cards = SpreadsheetCards {
        columns: vec![
            new_column(1, "Tags", PropertyType::MultiSelect),
            new_column(2, "Kind", PropertyType::Select),
        ],
        rows: vec![
            row(2, "many", &[&many.join(","), &long_a]),
            row(3, "x", &["c1", &same_x]),
            row(4, "y", &["c2", &same_y]),
        ],
    };
    let plan = plan_cards("board", &[], cards, NewOptions::Added).expect("the rows make cards");
    let [tags, kind] = [&plan.card_properties[0], &plan.card_properties[1]];
    let first = values_of(&plan.cards[0]);
    assert_eq!(
        first.get(&tags.id).and_then(Value::as_array).map(Vec::len),
        Some(SPREADSHEET_MAX_CHOICES_PER_CELL)
    );
    // The label cut at 200 ends in a space: the option and the value meet all the same.
    assert_eq!(kind.options[0].label, "A".repeat(199));
    assert_eq!(first.get(&kind.id), Some(&json!(kind.options[0].id)));
    // Two values alike up to the cut are one option, and each says it was cut.
    assert_eq!(
        values_of(&plan.cards[1]).get(&kind.id),
        values_of(&plan.cards[2]).get(&kind.id)
    );
    let told: Vec<_> = plan
        .warnings
        .into_list()
        .into_iter()
        .map(|w| (w.row, w.code))
        .collect();
    assert_eq!(
        told,
        [
            (Some(2), SpreadsheetWarningCode::ValueDropped),
            (Some(2), SpreadsheetWarningCode::ValueCut),
            (Some(3), SpreadsheetWarningCode::ValueCut),
            (Some(4), SpreadsheetWarningCode::ValueCut),
        ]
    );
}

#[test]
fn wide_cells_of_choices_are_planned_in_linear_time() {
    // 16,384 distinct choices (`aaa,baa,…`) in a cell of 64 KiB, eight times over: split
    // as each choice was compared with those before it, this took seconds a cell.
    let letters = |at: usize| char::from(b'a' + u8::try_from(at % 26).expect("a letter"));
    let cell: String = (0..16_384)
        .flat_map(|at| [letters(at), letters(at / 26), letters(at / 676), ','])
        .collect();
    assert_eq!(cell.len(), 64 * 1024);
    assert_eq!(split_choices(&cell).len(), 16_384);
    let cards = SpreadsheetCards {
        columns: vec![new_column(1, "Tags", PropertyType::MultiSelect)],
        rows: (2..10).map(|number| row(number, "t", &[&cell])).collect(),
    };
    let started = std::time::Instant::now();
    let plan = plan_cards("board", &[], cards, NewOptions::Added).expect("the rows make cards");
    let took = started.elapsed();
    assert!(
        took < std::time::Duration::from_secs(5),
        "eight cells of 64 KiB took {took:?}"
    );
    assert_eq!(plan.cards.len(), 8);
    assert_eq!(
        plan.card_properties[0].options.len(),
        SPREADSHEET_MAX_CHOICES_PER_CELL
    );
}

#[test]
fn warnings_past_the_limit_are_counted() {
    let mut warnings = SpreadsheetWarnings::new();
    for _ in 0..SPREADSHEET_MAX_WARNINGS + 3 {
        warnings.push(SpreadsheetWarningCode::Other, None, None, "w");
    }
    let listed = warnings.into_list();
    assert_eq!(listed.len(), SPREADSHEET_MAX_WARNINGS + 1);
    let last = listed.last().expect("the count");
    assert_eq!(last.code, SpreadsheetWarningCode::More);
    assert_eq!(last.message, "3 more warnings");
}

#[test]
fn without_adding_options_unknown_labels_leave_no_value() {
    let cards = SpreadsheetCards {
        columns: vec![ImportColumn::Existing {
            column: 1,
            property_id: "status".to_owned(),
        }],
        rows: vec![row(2, "A", &["To do"]), row(3, "B", &["Blocked"])],
    };
    let plan =
        plan_cards("board", &[status()], cards, NewOptions::Refused).expect("the rows make cards");
    assert_eq!(plan.card_properties, [status()], "no option is added");
    assert_eq!(values_of(&plan.cards[0])["status"], json!("todo"));
    assert!(values_of(&plan.cards[1]).is_empty());
    let warnings = plan.warnings.into_list();
    assert_eq!(warnings[0].code, SpreadsheetWarningCode::OptionLimit);
    assert_eq!(warnings[0].row, Some(3));
}

/// Rows of 63 `multiSelect` columns of 20 two-letter choices each, of 100 labels: a
/// sheet of a few megabytes of text whose cards hold fifty thousand characters each.
fn wide_choices(rows: u32) -> SpreadsheetCards {
    let columns: u32 = 63;
    SpreadsheetCards {
        columns: (0..columns)
            .map(|column| {
                new_column(
                    column + 1,
                    &format!("Tags {column}"),
                    PropertyType::MultiSelect,
                )
            })
            .collect(),
        rows: (0..rows)
            .map(|at| {
                let cell: Vec<String> = (0..20)
                    .map(|choice| format!("{:02}", (at + choice) % 100))
                    .collect();
                ImportRow {
                    row: at + 2,
                    title: String::new(),
                    body: None,
                    cells: vec![cell.join(";"); usize::try_from(columns).expect("a count")],
                }
            })
            .collect(),
    }
}

#[test]
fn rows_whose_cards_hold_too_much_together_are_refused_at_the_row_past_the_bound() {
    // Every card of these rows holds as many bytes: as many choices of two letters, each
    // an option's identifier of as many characters.
    let one = plan_cards("board", &[], wide_choices(1), NewOptions::Added).expect("a row fits");
    let each = serde_json::to_vec(&one.cards[0].fields)
        .expect("JSON")
        .len();
    assert!(each > 50_000, "a card holds {each} bytes");
    let refused = plan_cards("board", &[], wide_choices(700), NewOptions::Added)
        .expect_err("700 such cards hold more than 32 MiB");
    let first_past = SPREADSHEET_MAX_CARD_BYTES / each;
    assert_eq!(
        refused,
        SpreadsheetPlanError::TooLarge {
            row: u32::try_from(first_past).expect("a row") + 2
        },
        "the row refused is the first whose card goes past the bound"
    );
}
