//! A spreadsheet's cards added to a board as planned: the write checks the board's
//! properties are those the plan was made against, and stores nothing where they are
//! not, or where the plan makes no cards; it refuses cards past the board's room before
//! it writes anything; and the cards it stores, all at once, are stored as the store
//! stores each new card, with everything that follows from them.

use fvoci_model::{
    Block, BlockError, BlockType, Body, CardPropertyDefinition, CardsPlan, Container,
    ContainerVisibility, DoneWhen, ImportColumn, ImportRow, NewOptions, PropertyColor,
    PropertyOption, PropertyType, SpreadsheetCards, SpreadsheetWarnings, new_id, plan_cards,
};
use fvoci_store::{BlockFilter, PlannedAppend, Previews, Store, StoreError};
use serde_json::{Value, json};

use crate::common;

fn property(id: &str, name: &str) -> CardPropertyDefinition {
    CardPropertyDefinition {
        id: id.to_owned(),
        name: name.to_owned(),
        property_type: PropertyType::Text,
        options: Vec::new(),
    }
}

/// Rows titled `titles`, each with a value of a new text property `Note`.
fn rows(titles: &[&str]) -> SpreadsheetCards {
    SpreadsheetCards {
        columns: vec![ImportColumn::New {
            column: 1,
            name: "Note".to_owned(),
            property_type: PropertyType::Text,
        }],
        rows: titles
            .iter()
            .zip(2..)
            .map(|(title, row)| ImportRow {
                row,
                title: (*title).to_owned(),
                body: None,
                cells: vec![format!("note of {title}")],
            })
            .collect(),
    }
}

/// What a write that stored its cards stored.
fn stored(answered: Result<PlannedAppend, StoreError>) -> Box<fvoci_store::SpreadsheetAppend> {
    match answered.expect("the write answers") {
        PlannedAppend::Stored(appended) => appended,
        PlannedAppend::Changed(now) => panic!("the properties changed to {now:?}"),
    }
}

async fn card_titles(store: &Store, board_id: &str) -> Vec<String> {
    let listed = store
        .get_listed_blocks(&BlockFilter::container(board_id), Previews::Without)
        .await
        .expect("the board's blocks are listed");
    let mut titles: Vec<String> = listed
        .into_iter()
        .map(|listed| listed.block.title)
        .collect();
    titles.sort();
    titles
}

#[tokio::test]
async fn a_plan_is_stored_only_against_the_properties_it_was_made_for() {
    let test = common::setup().await;
    let user_id = common::user(&test, "importer").await;
    let workspace_id = common::workspace_of(&test, &[&user_id]).await;
    let mut board = Container {
        id: new_id(),
        workspace_id,
        visibility: ContainerVisibility::Private,
        title: "board".to_owned(),
        card_properties: vec![property("stage", "Stage")],
        ..Container::default()
    };
    test.insert_container(&mut board, &user_id)
        .await
        .expect("the board is stored");
    let planned_against = board.card_properties.clone();
    let plan = plan_cards(
        &board.id,
        &planned_against,
        rows(&["a", "b"]),
        NewOptions::Added,
    )
    .expect("the rows make cards");

    // The properties change between the plan and the write: nothing is stored.
    board.card_properties.push(property("owner", "Owner"));
    test.insert_container(&mut board, &user_id)
        .await
        .expect("the board is stored again");
    let stale = test
        .append_planned_cards(&board.id, &planned_against, plan.clone(), &user_id)
        .await
        .expect("the write answers");
    assert_eq!(
        stale,
        PlannedAppend::Changed(board.card_properties.clone()),
        "the write says what the properties are now"
    );
    assert_eq!(card_titles(&test, &board.id).await, Vec::<String>::new());

    // Planned again against the properties as they are, it is stored whole.
    let now = board.card_properties.clone();
    let plan = plan_cards(&board.id, &now, rows(&["a", "b"]), NewOptions::Added)
        .expect("the rows make cards");
    let appended = stored(
        test.append_planned_cards(&board.id, &now, plan, &user_id)
            .await,
    );
    assert!(appended.properties_changed);
    assert_eq!(appended.board.card_properties.len(), 3);
    assert_eq!(card_titles(&test, &board.id).await, ["a", "b"]);

    // A plan of no cards stores nothing, not the property it would add either.
    let now = appended.board.card_properties.clone();
    let none = plan_cards(&board.id, &now, rows(&[]), NewOptions::Added).expect("no rows");
    let appended = stored(
        test.append_planned_cards(&board.id, &now, none, &user_id)
            .await,
    );
    assert!(!appended.properties_changed);
    assert_eq!(appended.board.card_properties, now);
    let stored = test
        .get_container(&board.id)
        .await
        .expect("the board is there");
    assert_eq!(stored.card_properties, now);
}

/// The properties of the boards the cards of a write are compared on: one of each kind
/// a card's row or the rows beside it follow from.
fn compared_properties() -> Vec<CardPropertyDefinition> {
    let mut stage = CardPropertyDefinition::new("stage", "Stage", PropertyType::Select);
    stage.options = vec![
        PropertyOption::new("open", "Open", PropertyColor::Blue),
        PropertyOption::new("shut", "Shut", PropertyColor::Green),
    ];
    vec![
        CardPropertyDefinition::new("note", "Note", PropertyType::Text),
        stage,
        CardPropertyDefinition::new("due", "Due", PropertyType::Date),
        CardPropertyDefinition::new("owner", "Owner", PropertyType::Person),
        CardPropertyDefinition::new("after", "After", PropertyType::Relation),
    ]
}

/// A board of `compared_properties` due by `due` and done at `shut`, of `user_id`.
async fn compared_board(test: &Store, workspace_id: &str, user_id: &str) -> Container {
    let mut board = Container {
        id: new_id(),
        workspace_id: workspace_id.to_owned(),
        visibility: ContainerVisibility::Open,
        title: "compared".to_owned(),
        card_properties: compared_properties(),
        due_date_property_id: Some("due".to_owned()),
        done_when: Some(DoneWhen {
            property_id: "stage".to_owned(),
            option_ids: vec!["shut".to_owned()],
        }),
        ..Container::default()
    };
    test.insert_container_with_admin(&mut board, user_id)
        .await
        .expect("the board is stored");
    board
}

/// New cards of `board_id`: one of each thing a new card's write follows, naming
/// `named` and the card `target` of the board.
fn compared_cards(board_id: &str, named: &str, target: &str) -> Vec<Block> {
    let card = |title: &str, values: Value, body: Option<Body>| {
        let mut fields = fvoci_model::JsonMap::new();
        fields.insert("properties".to_owned(), values);
        fields.insert("contentOrder".to_owned(), json!([]));
        Block {
            id: new_id(),
            container_id: board_id.to_owned(),
            block_type: BlockType::Card,
            title: title.to_owned(),
            fields,
            body,
            ..Block::default()
        }
    };
    let body = |content: Value| {
        Body::parse(json!({"type": "doc", "content": content})).expect("a document")
    };
    vec![
        card("plain", json!({"note": "a note"}), None),
        card(
            "due and done",
            json!({"stage": "shut", "due": {"from": "2026-03-05"}}),
            None,
        ),
        card(
            "open with tasks",
            json!({"stage": "open"}),
            body(json!([
                {"type": "paragraph", "content": [{"type": "text", "text": "words"}]},
                {"type": "taskList", "content": [
                    {"type": "taskItem", "attrs": {"checked": true},
                     "content": [{"type": "paragraph", "content": [{"type": "text", "text": "one"}]}]},
                    {"type": "taskItem", "attrs": {"checked": false},
                     "content": [{"type": "paragraph", "content": [{"type": "text", "text": "two"}]}]},
                ]},
            ])),
        ),
        card(
            "mentions and names",
            json!({}),
            body(json!([
                {"type": "paragraph", "content": [{"type": "mention", "attrs": {"userId": named}}]},
                {"type": "paragraph", "content": [{"type": "reference", "attrs": {"id": target}}]},
            ])),
        ),
        card("given", json!({"owner": named}), None),
        card("after", json!({"after": [{"card": target}]}), None),
    ]
}

/// What the rows of `board_id`'s cards and the rows beside them hold, by each card's
/// title, apart from identifiers and times: what two ways of storing the same cards
/// must agree on.
async fn rows_of(test: &Store, board_id: &str) -> Vec<String> {
    let of_cards = |columns: &str| {
        format!(
            "SELECT b.title || ' | ' || {columns} FROM blocks b \
             WHERE b.container_id = '{board_id}' AND b.type = 'card' \
             AND b.title <> 'target' ORDER BY b.number"
        )
    };
    let beside = |table: &str, on: &str, columns: &str| {
        format!(
            "SELECT b.title || ' | {table} | ' || {columns} FROM {table} t \
             JOIN blocks b ON b.id = t.{on} WHERE b.container_id = '{board_id}' \
             AND b.title <> 'target' ORDER BY 1"
        )
    };
    let queries = [
        of_cards(
            "CAST(b.number AS TEXT) || ' ' || CAST(b.fields AS TEXT) || ' ' || \
             COALESCE(CAST(b.body AS TEXT), '-') || ' ' || COALESCE(CAST(b.body_version AS TEXT), '-') \
             || ' ' || COALESCE(b.body_text, '-') || ' ' || CAST(b.body_tasks_total AS TEXT) || '/' \
             || CAST(b.body_tasks_done AS TEXT) || ' ' || COALESCE(b.body_first_image, '-') || ' ' \
             || COALESCE(b.due_date, '-') || ' ' || COALESCE(CAST(b.due_at AS TEXT), '-') || ' ' \
             || CAST(b.is_done AS TEXT) || ' ' || CAST(b.created_by AS TEXT) || ' ' \
             || CAST(b.modified_by AS TEXT) || ' ' || COALESCE(CAST(b.parent_id AS TEXT), '-') \
             || ' ' || CAST(b.created_at = b.updated_at AS TEXT)",
        ),
        beside(
            "card_events",
            "card_id",
            "t.kind || ' ' || COALESCE(CAST(t.actor_id AS TEXT), '-') || ' ' \
             || CAST(t.created_at = b.created_at AS TEXT)",
        ),
        beside("subscriptions", "block_id", "CAST(t.user_id AS TEXT)"),
        beside("body_links", "source_id", "CAST(t.target_id AS TEXT)"),
        beside("card_assignees", "card_id", "CAST(t.user_id AS TEXT)"),
        beside("search_outbox", "id", "t.scope"),
        beside(
            "notification_outbox",
            "block_id",
            "t.kind || ' ' || CAST(t.recipient_id AS TEXT) || ' ' \
             || COALESCE(CAST(t.actor_id AS TEXT), '-')",
        ),
        beside("file_refs", "block_id", "t.name"),
    ];
    let mut rows = Vec::new();
    for query in queries {
        rows.extend(
            test.texts_unchecked(&query)
                .await
                .unwrap_or_else(|error| panic!("{query}: {error}")),
        );
    }
    rows
}

/// A card titled `target` of `board_id`, stored as one card is, which cards name.
async fn target_card(test: &Store, board_id: &str, user_id: &str) -> String {
    let mut target = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title: "target".to_owned(),
        ..Block::default()
    };
    test.insert_block(&mut target, user_id)
        .await
        .expect("the target is stored");
    target.id
}

#[tokio::test]
async fn cards_stored_all_at_once_are_stored_as_each_new_card_is() {
    let test = common::setup().await;
    test.keep_search_outbox();
    let writer = common::user(&test, "writer").await;
    let named = common::user(&test, "named").await;
    let workspace_id = common::workspace_of(&test, &[&writer, &named]).await;

    // One board's cards are stored one at a time, as the store stores any blocks.
    let each = compared_board(&test, &workspace_id, &writer).await;
    let each_target = target_card(&test, &each.id, &writer).await;
    let mut one_by_one = compared_cards(&each.id, &named, &each_target);
    test.insert_blocks(&mut one_by_one, &writer)
        .await
        .expect("the cards are stored one by one");

    // The other's, all at once, as a spreadsheet's are.
    let all = compared_board(&test, &workspace_id, &writer).await;
    let all_target = target_card(&test, &all.id, &writer).await;
    let plan = CardsPlan {
        card_properties: all.card_properties.clone(),
        added_property_ids: Vec::new(),
        cards: compared_cards(&all.id, &named, &all_target),
        warnings: SpreadsheetWarnings::new(),
    };
    let appended = stored(
        test.append_planned_cards(&all.id, &all.card_properties, plan, &writer)
            .await,
    );

    let each_rows: Vec<String> = rows_of(&test, &each.id)
        .await
        .into_iter()
        .map(|row| row.replace(&each_target, "TARGET"))
        .collect();
    let all_rows: Vec<String> = rows_of(&test, &all.id)
        .await
        .into_iter()
        .map(|row| row.replace(&all_target, "TARGET"))
        .collect();
    assert_eq!(all_rows, each_rows);
    for kind in [
        "card_events",
        "subscriptions",
        "body_links",
        "card_assignees",
    ] {
        assert!(
            all_rows
                .iter()
                .any(|row| row.contains(&format!("| {kind} |"))),
            "the comparison sees rows of {kind}: {all_rows:#?}"
        );
    }
    // What the write answers with is what it stored.
    let listed = test
        .get_blocks(&BlockFilter::container(&all.id).with_type(BlockType::Card))
        .await
        .expect("the cards are read");
    for card in &appended.cards {
        let stored = listed
            .iter()
            .find(|listed| listed.id == card.id)
            .expect("the card is stored");
        assert_eq!(stored, card, "the answer is the card as stored");
    }
}

/// `count` rows titled by their places, of a text property `Note` the rows add.
fn numbered_rows(count: u32) -> SpreadsheetCards {
    let titles: Vec<String> = (1..=count).map(|n| format!("row {n:05}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    rows(&titles)
}

#[tokio::test]
async fn cards_past_the_room_of_one_order_after_another_number_the_board_anew_once() {
    let test = common::setup().await;
    let user_id = common::user(&test, "importer").await;
    let workspace_id = common::workspace_of(&test, &[&user_id]).await;
    let mut boards = common::create_test_boards(&test, &workspace_id, &user_id, 1).await;
    let board = boards.remove(0);
    let mut first = Block {
        id: new_id(),
        container_id: board.id.clone(),
        block_type: BlockType::Card,
        title: "row 00000".to_owned(),
        ..Block::default()
    };
    test.insert_block(&mut first, &user_id)
        .await
        .expect("a card is there before");

    // About sixty orders one after another add a character: two thousand do not fit.
    let plan = plan_cards(&board.id, &[], numbered_rows(2_000), NewOptions::Added)
        .expect("the rows make cards");
    let appended = stored(
        test.append_planned_cards(&board.id, &[], plan, &user_id)
            .await,
    );
    assert_eq!(appended.cards.len(), 2_000);
    assert_eq!(
        appended
            .renumbered
            .iter()
            .map(|card| card.id.as_str())
            .collect::<Vec<_>>(),
        [first.id.as_str()],
        "the card that was there is numbered anew, and given back"
    );
    let numbers: Vec<Option<u32>> = appended.cards.iter().map(|card| card.number).collect();
    let expected: Vec<Option<u32>> = (2..=2_001).map(Some).collect();
    assert_eq!(
        numbers, expected,
        "the cards take the next numbers in order"
    );

    // The board's manual order is the card that was there, then the rows in order.
    let cards = test
        .get_blocks(&BlockFilter::container(&board.id).with_type(BlockType::Card))
        .await
        .expect("the cards are read");
    let mut placed: Vec<(String, String)> = cards
        .iter()
        .map(|card| {
            let order = fvoci_model::card_order_of(&card.fields)
                .expect("every card has a place")
                .to_owned();
            assert!(order.len() <= fvoci_model::CARD_ORDER_MAX_CHARS, "{order}");
            (order, card.title.clone())
        })
        .collect();
    placed.sort();
    let titles: Vec<&str> = placed.iter().map(|(_, title)| title.as_str()).collect();
    let mut expected: Vec<String> = vec!["row 00000".to_owned()];
    expected.extend((1..=2_000).map(|n| format!("row {n:05}")));
    assert_eq!(titles, expected);
}

#[tokio::test]
async fn cards_past_the_room_of_the_board_are_refused_before_anything_is_written() {
    let test = common::setup().await;
    let user_id = common::user(&test, "importer").await;
    let workspace_id = common::workspace_of(&test, &[&user_id]).await;
    let mut boards = common::create_test_boards(&test, &workspace_id, &user_id, 1).await;
    let board = boards.remove(0);
    let plan = plan_cards(&board.id, &[], numbered_rows(5_000), NewOptions::Added)
        .expect("the rows make cards");
    stored(
        test.append_planned_cards(&board.id, &[], plan, &user_id)
            .await,
    );
    let properties = test
        .get_container(&board.id)
        .await
        .expect("the board is there")
        .card_properties;

    // Five thousand more, and one more than the room, which a property comes with.
    let mut rows = numbered_rows(5_001);
    rows.columns = vec![ImportColumn::New {
        column: 1,
        name: "More".to_owned(),
        property_type: PropertyType::Text,
    }];
    let plan =
        plan_cards(&board.id, &properties, rows, NewOptions::Added).expect("the rows make cards");
    let refused = test
        .append_planned_cards(&board.id, &properties, plan, &user_id)
        .await
        .expect_err("the board has no room");
    assert!(
        matches!(
            refused,
            StoreError::InvalidBlock {
                source: BlockError::TooManyCards { .. },
                ..
            }
        ),
        "{refused:?}"
    );
    let after = test
        .get_container(&board.id)
        .await
        .expect("the board is there");
    assert_eq!(after.card_properties, properties, "no property is added");
    let cards = test
        .get_blocks(&BlockFilter::container(&board.id).with_type(BlockType::Card))
        .await
        .expect("the cards are read");
    assert_eq!(cards.len(), 5_000);
    // No number was taken: the next card takes the one after the last.
    let mut next = Block {
        id: new_id(),
        container_id: board.id.clone(),
        block_type: BlockType::Card,
        title: "next".to_owned(),
        ..Block::default()
    };
    test.insert_block(&mut next, &user_id)
        .await
        .expect("a card is stored");
    assert_eq!(next.number, Some(5_001));
}
