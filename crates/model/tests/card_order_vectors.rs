//! The shared test vectors of `contracts/card-order-vectors.json`: the places of a
//! board's cards come out as the vectors say, byte for byte, as the web app's do.

use std::path::Path;

use fvoci_model::{PlacedCard, order_between, place_cards_at, spread_view_orders};
use serde::Deserialize;

#[derive(Deserialize)]
struct Between {
    before: Option<String>,
    after: Option<String>,
    order: String,
}

#[derive(Deserialize)]
struct Spread {
    count: usize,
    orders: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Other {
    id: String,
    order: Option<String>,
    created_at: i64,
}

#[derive(Deserialize)]
struct Place {
    note: String,
    others: Vec<Other>,
    at: usize,
    count: usize,
    orders: Vec<String>,
    renumbered: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Vectors {
    between: Vec<Between>,
    spread: Vec<Spread>,
    place: Vec<Place>,
}

fn vectors() -> Vectors {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/card-order-vectors.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is read: {error}", path.display()));
    serde_json::from_str(&text).expect("the vectors are well formed")
}

#[test]
fn a_place_between_two_is_the_one_the_vectors_say() {
    let cases = vectors().between;
    assert!(cases.len() > 5, "the vectors are found");
    for case in cases {
        let order = order_between(case.before.as_deref(), case.after.as_deref())
            .unwrap_or_else(|error| panic!("{:?} {:?}: {error:?}", case.before, case.after));
        assert_eq!(order, case.order, "{:?} {:?}", case.before, case.after);
    }
}

#[test]
fn a_board_numbered_anew_has_the_places_the_vectors_say() {
    for case in vectors().spread {
        assert_eq!(
            spread_view_orders(case.count),
            case.orders,
            "{}",
            case.count
        );
    }
}

#[test]
fn cards_placed_among_others_take_the_places_the_vectors_say() {
    for case in vectors().place {
        let others: Vec<PlacedCard> = case
            .others
            .into_iter()
            .map(|other| PlacedCard {
                id: other.id,
                order: other.order,
                created_at: other.created_at,
            })
            .collect();
        let placing = place_cards_at(&others, case.at, case.count);
        assert_eq!(placing.orders, case.orders, "{}", case.note);
        assert_eq!(placing.renumbered, case.renumbered, "{}", case.note);
    }
}
