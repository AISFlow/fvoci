//! The room of a board for cards (`CARDS_PER_BOARD`), the cards' own manual order
//! (`order`), and cards set back as they were (`revert_cards`).

use std::time::Duration;

use fvoci_model::{
    Block, BlockError, BlockPatch, BlockType, CARD_ORDER_MAX_CHARS, CARD_ORDER_STORED_MAX_CHARS,
    CARDS_PER_BOARD, CardMovesRequest, CardPropertyDefinition, CardRevertBatch, CardRevertItem,
    Container, ContainerVisibility, DoneWhen, DuplicateAs, PlacedCard, PropertyColor,
    PropertyOption, PropertyType, Recurrence, TakeBackNext, card_order_of, is_order, new_id,
    order_between, sort_placed,
};
use fvoci_store::{DbType, StoreError};
use serde_json::json;

use crate::common::{self, TestStore, db_type};

const STATUS: &str = "status";
const DUE: &str = "due";
const TODO: &str = "todo";
const DONE: &str = "done";

/// A board on which cards repeat: a status whose `done` is done, and a due date.
async fn a_board(test: &TestStore, user_id: &str) -> String {
    let workspace_id = common::workspace_of(test, &[user_id]).await;
    let mut board = Container {
        id: new_id(),
        workspace_id,
        visibility: ContainerVisibility::Open,
        title: "room".to_owned(),
        card_properties: vec![
            CardPropertyDefinition {
                id: STATUS.to_owned(),
                name: "Status".to_owned(),
                property_type: PropertyType::Select,
                options: vec![
                    PropertyOption::new(TODO.to_owned(), "Todo", PropertyColor::Gray),
                    PropertyOption::new(DONE.to_owned(), "Done", PropertyColor::Green),
                ],
            },
            CardPropertyDefinition::new(DUE, "Due", PropertyType::Date),
        ],
        done_when: Some(DoneWhen {
            property_id: STATUS.to_owned(),
            option_ids: vec![DONE.to_owned()],
        }),
        due_date_property_id: Some(DUE.to_owned()),
        ..Container::default()
    };
    test.insert_container(&mut board, user_id)
        .await
        .expect("the board is stored");
    board.id
}

fn a_card(board_id: &str, title: &str) -> Block {
    Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title: title.to_owned(),
        ..Block::default()
    }
}

async fn card(test: &TestStore, board_id: &str, title: &str, user_id: &str) -> Block {
    let mut card = a_card(board_id, title);
    test.insert_block(&mut card, user_id)
        .await
        .expect("the card is stored");
    card
}

fn order_of(card: &Block) -> String {
    card_order_of(&card.fields)
        .expect("the card has a place")
        .to_owned()
}

fn too_many<T: std::fmt::Debug>(result: Result<T, StoreError>) {
    match result {
        Err(StoreError::InvalidBlock {
            source: BlockError::TooManyCards { limit },
            ..
        }) => assert_eq!(limit, CARDS_PER_BOARD, "the limit it names"),
        other => panic!("expected TooManyCards, got {other:?}"),
    }
}

/// Clones `seed` `count` times on its board, each with a number and a place of its own,
/// as fast as the database copies rows.
async fn clone_cards(test: &TestStore, seed: &Block, count: u32) {
    let system = test.system();
    let query = match db_type() {
        DbType::Sqlite => "SELECT name FROM pragma_table_info('blocks') ORDER BY cid",
        DbType::Postgres => {
            "SELECT column_name::text FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name = 'blocks' \
             ORDER BY ordinal_position"
        }
    };
    let columns = system.texts_unchecked(query).await.expect("columns");
    let (numbers, id, fields) = match db_type() {
        DbType::Sqlite => (
            format!(
                "(WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {count}) SELECT i FROM n) AS n"
            ),
            "printf('c1000000-0000-4000-8000-%012x', n.i)".to_owned(),
            "json_object('order', printf('W%06x1', n.i))".to_owned(),
        ),
        DbType::Postgres => (
            format!("generate_series(1, {count}) AS n(i)"),
            "('c1000000-0000-4000-8000-' || lpad(to_hex(n.i), 12, '0'))::uuid".to_owned(),
            "json_build_object('order', 'W' || lpad(to_hex(n.i), 6, '0') || '1')".to_owned(),
        ),
    };
    let values: Vec<String> = columns
        .iter()
        .map(|column| match column.as_str() {
            "id" => id.clone(),
            "fields" => fields.clone(),
            "number" => "1000000 + n.i".to_owned(),
            other => format!("t.{other}"),
        })
        .collect();
    system
        .execute_unchecked(&format!(
            "INSERT INTO blocks ({}) SELECT {} FROM {numbers}, \
             (SELECT * FROM blocks WHERE id = '{}' LIMIT 1) AS t",
            columns.join(", "),
            values.join(", "),
            seed.id
        ))
        .await
        .expect("cloned");
}

#[tokio::test]
async fn a_board_takes_ten_thousand_cards_and_templates_besides() {
    let test = common::setup().await;
    let user = common::user(&test, "filler").await;
    let board_id = a_board(&test, &user).await;
    let seed = card(&test, &board_id, "seed", &user).await;
    let kept = card(&test, &board_id, "kept", &user).await;
    clone_cards(&test, &seed, CARDS_PER_BOARD - 3).await;

    // 9,999 cards: the 10,000th is made, last in the order.
    let last = card(&test, &board_id, "the ten thousandth", &user).await;
    assert!(order_of(&last).as_str() > "W", "after every clone");
    too_many(
        test.insert_block(&mut a_card(&board_id, "one more"), &user)
            .await,
    );
    too_many(common::duplicate_card(&test, &board_id, &kept.id, &user, DuplicateAs::Copy).await);

    // A template is not counted, and is no card until it is made one.
    let mut template = a_card(&board_id, "a template");
    template.fields.insert("isTemplate".to_owned(), json!(true));
    test.insert_block(&mut template, &user)
        .await
        .expect("a template on a full board");
    assert_eq!(
        card_order_of(&template.fields),
        None,
        "a template has no place"
    );
    common::duplicate_card(&test, &board_id, &kept.id, &user, DuplicateAs::Template)
        .await
        .expect("a copy as a template");
    let mut made_a_card = BlockPatch::default();
    made_a_card
        .updated_fields
        .insert("isTemplate".to_owned(), json!(false));
    too_many(test.patch_block(&template.id, &made_a_card, &user).await);

    // What comes back from the trash is counted.
    test.delete_block(&kept.id, &user).await.expect("deleted");
    card(&test, &board_id, "in its room", &user).await;
    too_many(test.undelete_block(&kept.id, &user).await);
    too_many(
        test.batch_restore_cards(&board_id, std::slice::from_ref(&kept.id), &user)
            .await,
    );
    test.teardown().await;
}

#[tokio::test]
async fn completing_a_card_on_a_full_board_is_refused_for_its_next_card() {
    let test = common::setup().await;
    let user = common::user(&test, "repeater").await;
    let board_id = a_board(&test, &user).await;
    let mut chore = a_card(&board_id, "chore");
    chore.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": "2027-01-15"}}),
    );
    chore.fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": "week", "anchor": "due"}),
    );
    test.insert_block(&mut chore, &user).await.expect("stored");
    clone_cards(&test, &chore, CARDS_PER_BOARD - 1).await;
    let mut done = BlockPatch::default();
    done.property_changes
        .updated
        .insert(STATUS.to_owned(), json!(DONE));
    too_many(test.patch_block(&chore.id, &done, &user).await);
    let stored = test.get_block(&chore.id).await.expect("the chore");
    assert_eq!(
        stored.fields["properties"][STATUS],
        json!(TODO),
        "nothing written"
    );
    test.teardown().await;
}

#[tokio::test]
async fn cards_take_places_of_their_own_and_moves_change_only_those() {
    let test = common::setup().await;
    let user = common::user(&test, "mover").await;
    let board_id = a_board(&test, &user).await;
    let mut cards = Vec::new();
    for title in ["a", "b", "c"] {
        cards.push(card(&test, &board_id, title, &user).await);
    }
    let orders: Vec<String> = cards.iter().map(order_of).collect();
    assert!(
        orders.windows(2).all(|pair| pair[0] < pair[1]),
        "{orders:?}"
    );
    assert!(orders.iter().all(|order| is_order(order)));

    // A change sends no place of its own: the stored one stays.
    let mut patch = BlockPatch::default();
    patch
        .updated_fields
        .insert("order".to_owned(), json!("0001"));
    patch.title = Some("a, renamed".to_owned());
    let renamed = test
        .patch_block(&cards[0].id, &patch, &user)
        .await
        .expect("patched");
    assert_eq!(order_of(&renamed), orders[0], "the order is the server's");

    // A copy comes right after its card.
    let copies = common::duplicate_card(&test, &board_id, &cards[0].id, &user, DuplicateAs::Copy)
        .await
        .expect("copied");
    let copy = order_of(&copies[0]);
    assert!(
        orders[0] < copy && copy < orders[1],
        "{copy} between a and b"
    );

    // c goes between a and its copy; nobody else moves.
    let views = test
        .create_board_view(
            &board_id,
            &fvoci_model::NewBoardView {
                title: "board".to_owned(),
                view_type: fvoci_model::ViewType::Board,
                ..fvoci_model::NewBoardView::default()
            },
            &user,
        )
        .await
        .expect("a view");
    let moved = test
        .move_cards_in_view(
            &board_id,
            &views.view.id,
            &CardMovesRequest {
                card_ids: vec![cards[2].id.clone()],
                after_card_id: Some(cards[0].id.clone()),
                ..CardMovesRequest::default()
            },
            &user,
        )
        .await
        .expect("moved");
    let placed = order_of(&moved.updated[0]);
    assert!(
        orders[0] < placed && placed < copy,
        "{placed} between a and its copy"
    );
    assert_eq!(moved.companions, Vec::<Block>::new(), "nobody else moves");
    assert_eq!(
        order_of(&test.get_block(&cards[1].id).await.expect("b")),
        orders[1]
    );
    test.teardown().await;
}

#[tokio::test]
async fn cards_set_back_take_their_values_places_and_next_cards_back() {
    let test = common::setup().await;
    let user = common::user(&test, "undoer").await;
    let board_id = a_board(&test, &user).await;
    let mut chore = a_card(&board_id, "chore");
    chore.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": "2027-01-15"}}),
    );
    let weekly = json!({"every": 1, "unit": "week", "anchor": "due"});
    chore.fields.insert("recurrence".to_owned(), weekly.clone());
    test.insert_block(&mut chore, &user).await.expect("stored");
    let other = card(&test, &board_id, "other", &user).await;
    let gone = card(&test, &board_id, "gone", &user).await;
    test.delete_block(&gone.id, &user).await.expect("deleted");

    let mut done = BlockPatch::default();
    done.property_changes
        .updated
        .insert(STATUS.to_owned(), json!(DONE));
    let completed = test
        .patch_block(&chore.id, &done, &user)
        .await
        .expect("completed");
    let next_id = completed.fields["recurredTo"]
        .as_str()
        .expect("next")
        .to_owned();
    let before_other = order_of(&other);

    let recurrence = Recurrence::of_fields(&chore.fields).expect("repeats");
    let batch = CardRevertBatch {
        cards: vec![
            CardRevertItem {
                card_id: chore.id.clone(),
                updated_properties: [(STATUS.to_owned(), json!(TODO))].into_iter().collect(),
                take_back_next: Some(TakeBackNext {
                    next_id: next_id.clone(),
                    recurrence,
                }),
                ..CardRevertItem::default()
            },
            CardRevertItem {
                card_id: other.id.clone(),
                order: Some("0V".to_owned()),
                ..CardRevertItem::default()
            },
            CardRevertItem {
                card_id: gone.id.clone(),
                updated_properties: [(STATUS.to_owned(), json!(DONE))].into_iter().collect(),
                ..CardRevertItem::default()
            },
        ],
    };

    // A next card the card does not name is refused, and nothing is written.
    let mut wrong = batch.clone();
    if let Some(take) = wrong.cards[0].take_back_next.as_mut() {
        take.next_id = other.id.clone();
    }
    assert!(matches!(
        test.revert_cards(&board_id, &wrong, &user).await,
        Err(StoreError::Refused(_))
    ));
    assert_eq!(
        order_of(&test.get_block(&other.id).await.expect("o")),
        before_other
    );

    let reverted = test
        .revert_cards(&board_id, &batch, &user)
        .await
        .expect("set back");
    let ids: Vec<&str> = reverted.cards.iter().map(|card| card.id.as_str()).collect();
    assert_eq!(
        ids,
        [chore.id.as_str(), other.id.as_str()],
        "the gone card passed over"
    );
    assert_eq!(reverted.deleted_next_ids, std::slice::from_ref(&next_id));
    let chore_now = &reverted.cards[0];
    assert_eq!(chore_now.fields["properties"][STATUS], json!(TODO));
    assert_eq!(chore_now.fields.get("recurredTo"), None);
    assert_eq!(chore_now.fields.get("recurredToNumber"), None);
    assert_eq!(
        Recurrence::of_fields(&chore_now.fields).map(|r| r.unit),
        Recurrence::of_fields(&chore.fields).map(|r| r.unit),
        "it repeats again"
    );
    assert_eq!(order_of(&reverted.cards[1]), "0V", "its place back");
    assert!(
        matches!(test.get_block(&next_id).await, Err(StoreError::NotFound(_))),
        "the next card is in the trash"
    );
    test.teardown().await;
}

#[tokio::test]
async fn a_template_or_a_card_of_no_board_of_these_is_not_set_back() {
    let test = common::setup().await;
    let user = common::user(&test, "undoer").await;
    let board_id = a_board(&test, &user).await;
    let mut template = a_card(&board_id, "template");
    template.fields.insert("isTemplate".to_owned(), json!(true));
    test.insert_block(&mut template, &user)
        .await
        .expect("stored");
    for card_id in [template.id.clone(), new_id()] {
        let batch = CardRevertBatch {
            cards: vec![CardRevertItem {
                card_id,
                ..CardRevertItem::default()
            }],
        };
        assert!(matches!(
            test.revert_cards(&board_id, &batch, &user).await,
            Err(StoreError::Refused(_))
        ));
    }
    test.teardown().await;
}

#[tokio::test]
async fn a_card_going_last_or_between_two_past_the_longest_place_numbers_the_board_anew() {
    let test = common::setup().await;
    let user = common::user(&test, "appender").await;
    let board_id = a_board(&test, &user).await;
    // The board's last place is as long as a place between two cards may be.
    let longest = "z".repeat(CARD_ORDER_MAX_CHARS);
    let mut chore = a_card(&board_id, "chore");
    chore.fields.insert("order".to_owned(), json!(longest));
    chore.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": "2027-01-15"}}),
    );
    chore.fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": "week", "anchor": "due"}),
    );
    test.insert_block(&mut chore, &user).await.expect("stored");
    assert_eq!(
        order_of(&chore),
        longest,
        "a new card keeps a place it comes with"
    );

    // A new card still goes last: above the greatest place there is only a longer one,
    // so the board is numbered anew, as short as it can be, and the card after it.
    let after = card(&test, &board_id, "after", &user).await;
    let chore_now = order_of(&test.get_block(&chore.id).await.expect("the chore"));
    assert_ne!(chore_now, longest, "the board is numbered anew");
    assert!(order_of(&after) > chore_now, "after the chore");
    assert!(order_of(&after).len() <= CARD_ORDER_MAX_CHARS);

    // So does the next card of one that repeats.
    let mut done = BlockPatch::default();
    done.property_changes
        .updated
        .insert(STATUS.to_owned(), json!(DONE));
    let completed = test
        .patch_block(&chore.id, &done, &user)
        .await
        .expect("completed");
    let next_id = completed.fields["recurredTo"]
        .as_str()
        .expect("next")
        .to_owned();
    let next = test.get_block(&next_id).await.expect("the next card");
    assert!(order_of(&next) > order_of(&after));

    // A card that comes back from the trash keeps its place.
    test.delete_block(&after.id, &user).await.expect("deleted");
    let restored = test
        .undelete_block(&after.id, &user)
        .await
        .expect("restored");
    assert_eq!(order_of(&restored), order_of(&after));

    // A copy between two of those places would be longer still: the board is numbered anew.
    let copies = common::duplicate_card(&test, &board_id, &chore.id, &user, DuplicateAs::Copy)
        .await
        .expect("copied");
    let mut places = Vec::new();
    for id in [&chore.id, &copies[0].id, &after.id, &next_id] {
        places.push(order_of(&test.get_block(id).await.expect("a card")));
    }
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "chore, its copy, after, next: {places:?}"
    );
    assert!(
        places
            .iter()
            .all(|place| place.len() <= CARD_ORDER_MAX_CHARS),
        "{places:?}"
    );
    test.teardown().await;
}

/// The cards of `board_id` in its manual order, read anew: ordered by place, and those
/// without one after them by when they were made.
async fn in_manual_order(test: &TestStore, ids: &[&str]) -> Vec<String> {
    let mut cards = Vec::new();
    for id in ids {
        let block = test.get_block(id).await.expect("a card");
        cards.push(PlacedCard {
            order: card_order_of(&block.fields).map(str::to_owned),
            created_at: block.created_at,
            id: block.id,
        });
    }
    sort_placed(&mut cards);
    cards.into_iter().map(|card| card.id).collect()
}

/// A card made after the last of a board's cards, a millisecond on at least.
async fn card_after(test: &TestStore, board_id: &str, title: &str, user_id: &str) -> Block {
    tokio::time::sleep(Duration::from_millis(2)).await;
    card(test, board_id, title, user_id).await
}

#[tokio::test]
async fn on_a_board_of_cards_without_places_a_new_card_goes_last_and_a_copy_after_its_card() {
    let test = common::setup().await;
    let user = common::user(&test, "importer").await;
    let board_id = a_board(&test, &user).await;
    let first = card(&test, &board_id, "first", &user).await;
    let second = card_after(&test, &board_id, "second", &user).await;
    // As an archive of cards without places leaves them: set back to none.
    let unplace = |card_id: &str| CardRevertItem {
        card_id: card_id.to_owned(),
        order: Some(String::new()),
        ..CardRevertItem::default()
    };
    let batch = CardRevertBatch {
        cards: vec![unplace(&first.id), unplace(&second.id)],
    };
    test.revert_cards(&board_id, &batch, &user)
        .await
        .expect("the places taken away");

    // Placed, it would come before them; without a place it comes after, the last made.
    let third = card_after(&test, &board_id, "third", &user).await;
    assert_eq!(card_order_of(&third.fields), None, "no place of its own");
    let ids = [first.id.as_str(), second.id.as_str(), third.id.as_str()];
    assert_eq!(
        in_manual_order(&test, &ids).await,
        [first.id.clone(), second.id.clone(), third.id.clone()],
        "the new card last"
    );

    // A copy of a card without a place comes right after it: the board is numbered.
    let copies = common::duplicate_card(&test, &board_id, &first.id, &user, DuplicateAs::Copy)
        .await
        .expect("copied");
    let all = [ids[0], copies[0].id.as_str(), ids[1], ids[2]];
    for id in all {
        let block = test.get_block(id).await.expect("a card");
        assert!(card_order_of(&block.fields).is_some(), "{id} has a place");
    }
    assert_eq!(
        in_manual_order(&test, &all).await,
        all.map(str::to_owned),
        "first, its copy, second, third"
    );
    test.teardown().await;
}

#[tokio::test]
async fn a_place_longer_than_a_card_may_be_stored_with_is_refused_or_let_go() {
    let test = common::setup().await;
    let user = common::user(&test, "sender").await;
    let board_id = a_board(&test, &user).await;
    let too_long = "z".repeat(CARD_ORDER_STORED_MAX_CHARS + 1);
    let mut sent = a_card(&board_id, "sent");
    sent.fields.insert("order".to_owned(), json!(too_long));
    assert!(
        matches!(
            test.insert_block(&mut sent, &user).await,
            Err(StoreError::InvalidBlock { .. })
        ),
        "a new card with a place too long is refused"
    );
    let kept = card(&test, &board_id, "kept", &user).await;
    let batch = CardRevertBatch {
        cards: vec![CardRevertItem {
            card_id: kept.id.clone(),
            order: Some(too_long.clone()),
            ..CardRevertItem::default()
        }],
    };
    assert!(
        matches!(
            test.revert_cards(&board_id, &batch, &user).await,
            Err(StoreError::Refused(_))
        ),
        "so is one set back to it"
    );
    assert_eq!(
        order_of(&test.get_block(&kept.id).await.expect("kept")),
        order_of(&kept)
    );

    // One stored before (as a database of before the bound may hold) is no place: a
    // change of the card lets it go, and a new card is placed as on a board of cards
    // without places.
    let set_old_place = match db_type() {
        DbType::Sqlite => format!("json_set(fields, '$.order', '{too_long}')"),
        DbType::Postgres => {
            format!("jsonb_set(fields, '{{order}}', '\"{too_long}\"')")
        }
    };
    test.execute_unchecked(&format!(
        "UPDATE blocks SET fields = {set_old_place} WHERE id = '{}'",
        kept.id
    ))
    .await
    .expect("the old place stored");
    let after = card_after(&test, &board_id, "after", &user).await;
    assert_eq!(
        card_order_of(&after.fields),
        None,
        "after one without a place"
    );
    let retitled = BlockPatch {
        title: Some("kept, changed".to_owned()),
        ..BlockPatch::default()
    };
    let changed = test
        .patch_block(&kept.id, &retitled, &user)
        .await
        .expect("a card with a place too long is changed");
    assert_eq!(changed.fields.get("order"), None, "its place let go");
    test.teardown().await;
}

/// A batch that turns a Gantt dependency around (A on B, where B was on A) closes no
/// cycle: the dependencies are checked once every card of it is set back, in either
/// order of the batch. A batch that leaves a cycle is refused.
#[tokio::test]
async fn cards_set_back_turn_a_dependency_around_in_either_order() {
    use crate::restored_dependencies::{board_with_dependencies, card, depends};
    for a_first in [true, false] {
        let test = common::setup().await;
        let alice = common::user(&test, "alice").await;
        let (board_id, dep_id, _) = board_with_dependencies(&test, &alice).await;
        let a = card(&test, &board_id, "a", &alice).await;
        let b = card(&test, &board_id, "b", &alice).await;
        depends(&test, &b, &dep_id, &a, &alice).await;
        let on_b = CardRevertItem {
            card_id: a.clone(),
            updated_properties: [(dep_id.clone(), json!([{ "card": b }]))]
                .into_iter()
                .collect(),
            ..CardRevertItem::default()
        };
        let on_nothing = CardRevertItem {
            card_id: b.clone(),
            deleted_properties: vec![dep_id.clone()],
            ..CardRevertItem::default()
        };
        let cycle = CardRevertBatch {
            cards: vec![on_b.clone()],
        };
        assert!(
            test.revert_cards(&board_id, &cycle, &alice).await.is_err(),
            "a on b while b is on a"
        );
        let cards = if a_first {
            vec![on_b, on_nothing]
        } else {
            vec![on_nothing, on_b]
        };
        test.revert_cards(&board_id, &CardRevertBatch { cards }, &alice)
            .await
            .unwrap_or_else(|error| panic!("a first: {a_first}: {error:?}"));
        let a_now = test.get_block(&a).await.expect("a");
        let b_now = test.get_block(&b).await.expect("b");
        assert_eq!(
            a_now.fields["properties"][&dep_id][0]["card"],
            json!(b),
            "a on b"
        );
        assert_eq!(b_now.fields["properties"].get(&dep_id), None);
        test.teardown().await;
    }
}

/// A repeating card with the status `todo` and a due date, at `order`.
fn a_chore(board_id: &str, order: &str) -> Block {
    let mut chore = a_card(board_id, "chore");
    chore.fields.insert("order".to_owned(), json!(order));
    chore.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": "2027-01-15"}}),
    );
    chore.fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": "week", "anchor": "due"}),
    );
    chore
}

/// The first of two cards of one write takes the last place there is after the board's
/// last, and the second numbers the board anew, the first with it: both come back with
/// the places and times they are stored with, and the write names the other card it
/// numbered anew. A card added alone after the last place names it as well.
#[tokio::test]
async fn cards_a_write_numbers_anew_come_back_as_stored_and_the_others_are_named() {
    let test = common::setup().await;
    let user = common::user(&test, "batcher").await;
    let board_id = a_board(&test, &user).await;
    let almost = format!("{}y", "z".repeat(CARD_ORDER_MAX_CHARS - 1));
    let fits = order_between(Some(&almost), None).expect("a place after");
    assert!(fits.len() <= CARD_ORDER_MAX_CHARS, "{fits}");
    let past = order_between(Some(&fits), None).expect("a place after");
    assert!(past.len() > CARD_ORDER_MAX_CHARS, "{past}");
    let mut kept = a_card(&board_id, "kept");
    kept.fields.insert("order".to_owned(), json!(almost));
    test.insert_block(&mut kept, &user).await.expect("stored");

    let mut added = [a_card(&board_id, "first"), a_card(&board_id, "second")];
    let renumbered = test
        .insert_blocks_renumbering(&mut added, &user)
        .await
        .expect("stored");
    let kept_now = test.get_block(&kept.id).await.expect("kept");
    assert_eq!(
        renumbered,
        std::slice::from_ref(&kept_now),
        "the other card, as stored"
    );
    assert_ne!(order_of(&added[0]), fits, "the first numbered anew");
    for block in &added {
        let stored = test.get_block(&block.id).await.expect("a card");
        assert_eq!(order_of(block), order_of(&stored), "{}", block.title);
        assert_eq!(block.updated_at, stored.updated_at, "{}", block.title);
    }
    let places = [
        order_of(&kept_now),
        order_of(&added[0]),
        order_of(&added[1]),
    ];
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "{places:?}"
    );

    let mut at_end = a_card(&board_id, "at the end");
    at_end
        .fields
        .insert("order".to_owned(), json!("z".repeat(CARD_ORDER_MAX_CHARS)));
    test.insert_block(&mut at_end, &user).await.expect("stored");
    let mut alone = a_card(&board_id, "alone");
    let renumbered = test
        .insert_block_renumbering(&mut alone, &user)
        .await
        .expect("stored");
    let mut others = vec![kept.id, added[0].id.clone(), added[1].id.clone(), at_end.id];
    others.sort();
    let mut named: Vec<String> = renumbered.into_iter().map(|card| card.id).collect();
    named.sort();
    assert_eq!(named, others);
    test.teardown().await;
}

/// A card that repeats, completed at the last place there is, has its next card go
/// last, which numbers the board anew, the completed card with it: it keeps the place it
/// is given then, before its next card, in the answer and read again.
#[tokio::test]
async fn a_card_completed_keeps_the_place_its_next_card_numbered_it_anew_with() {
    let test = common::setup().await;
    let user = common::user(&test, "repeater").await;
    let board_id = a_board(&test, &user).await;
    let other = card(&test, &board_id, "other", &user).await;
    let longest = "z".repeat(CARD_ORDER_MAX_CHARS);
    let mut chore = a_chore(&board_id, &longest);
    test.insert_block(&mut chore, &user).await.expect("stored");

    let mut done = BlockPatch::default();
    done.property_changes
        .updated
        .insert(STATUS.to_owned(), json!(DONE));
    let (completed, renumbered) = test
        .patch_block_renumbering(&chore.id, &done, &user, None)
        .await
        .expect("completed");
    let other_now = test.get_block(&other.id).await.expect("the other card");
    assert_eq!(renumbered, [other_now], "the other card, as stored");
    let stored = test.get_block(&chore.id).await.expect("the chore");
    assert_eq!(
        order_of(&completed),
        order_of(&stored),
        "answered as stored"
    );
    assert_eq!(completed.updated_at, stored.updated_at);
    assert_eq!(completed.fields, stored.fields);
    assert_ne!(order_of(&stored), longest, "numbered anew");
    let next_id = stored.fields["recurredTo"].as_str().expect("its next card");
    assert!(stored.fields.contains_key("recurredToNumber"), "{stored:?}");
    assert_eq!(
        in_manual_order(&test, &[next_id, &chore.id, &other.id]).await,
        [other.id.as_str(), chore.id.as_str(), next_id],
    );
    test.teardown().await;
}
