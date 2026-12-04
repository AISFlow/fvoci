//! Cards that repeat: completing one makes the next in the same write, once; the next
//! starts not done, due one period on in the completer's day, with its tasks unchecked;
//! only a board with a rule of done that names a due date property lets a card repeat,
//! and a template does not. The next card shows the completed one's files.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use fvoci_model::{
    Block, BlockError, BlockPatch, BlockType, Body, BodyChange, CardEventKind,
    CardPropertyDefinition, Container, ContainerVisibility, DoneWhen, DuplicateAs, FileRecord,
    PropertyColor, PropertyOption, PropertyType, UserSettingsPatch, new_id,
};
use fvoci_store::{BlockFilter, Paging, Previews, Store, StoreError};
use serde_json::{Value, json};

use crate::common::{self, TestStore};

/// 2027-01-15 12:00 UTC: the 16th already at UTC+14.
const NOON: i64 = 1_800_014_400_000;

/// 2024-01-01 12:00 UTC, before every due date of the chains.
const NEW_YEAR: i64 = 1_704_110_400_000;

const STATUS: &str = "status";
const DUE: &str = "due";
const TODO: &str = "todo";
const DOING: &str = "doing";
const DONE: &str = "done";

fn status() -> CardPropertyDefinition {
    CardPropertyDefinition {
        id: STATUS.to_owned(),
        name: "Status".to_owned(),
        property_type: PropertyType::Select,
        options: vec![
            PropertyOption::new(DONE.to_owned(), "Done", PropertyColor::Green),
            PropertyOption::new(TODO.to_owned(), "Todo", PropertyColor::Gray),
            PropertyOption::new(DOING.to_owned(), "Doing", PropertyColor::Blue),
        ],
    }
}

/// The rule of done of the boards: a status whose `done` is done.
fn done_rule() -> DoneWhen {
    DoneWhen {
        property_id: STATUS.to_owned(),
        option_ids: vec![DONE.to_owned()],
    }
}

/// A board on which cards repeat: a status whose `done` is done, and a due date it names.
async fn board(test: &TestStore, user_id: &str) -> String {
    board_ruled(test, user_id, Some(done_rule()), Some(DUE)).await
}

/// The same properties, `done_when` as the rule of done and `due` as the due date it names.
async fn board_ruled(
    test: &TestStore,
    user_id: &str,
    done_when: Option<DoneWhen>,
    due: Option<&str>,
) -> String {
    let workspace_id = common::workspace_of(test, &[user_id]).await;
    let mut board = Container {
        id: new_id(),
        workspace_id,
        visibility: ContainerVisibility::Open,
        title: "chores".to_owned(),
        card_properties: vec![
            status(),
            CardPropertyDefinition::new(DUE, "Due", PropertyType::Date),
        ],
        done_when,
        due_date_property_id: due.map(str::to_owned),
        ..Container::default()
    };
    test.insert_container(&mut board, user_id)
        .await
        .expect("the board is stored");
    board.id
}

fn weekly() -> Value {
    json!({"every": 1, "unit": "week", "anchor": "due"})
}

/// A card doing, due on the 15th, that repeats weekly, with a task done and an icon.
async fn chore(store: &Store, board_id: &str, user_id: &str) -> Block {
    let mut card = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title: "water the plants".to_owned(),
        body: Some(Body::from_stored(json!({"type": "doc", "content": [
            {"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": true},
                "content": [{"type": "paragraph", "content": [{"type": "text", "text": "the fern"}]}]}]}
        ]}))),
        ..Block::default()
    };
    card.fields.insert("icon".to_owned(), json!("🌿"));
    card.fields.insert(
        "properties".to_owned(),
        json!({STATUS: DOING, DUE: {"from": "2027-01-15"}}),
    );
    card.fields.insert("recurrence".to_owned(), weekly());
    store
        .insert_block(&mut card, user_id)
        .await
        .expect("the card is stored");
    card
}

fn set_status(value: &str) -> BlockPatch {
    let mut patch = BlockPatch::default();
    patch
        .property_changes
        .updated
        .insert(STATUS.to_owned(), json!(value));
    patch
}

async fn set(store: &Store, card: &Block, patch: &BlockPatch, user_id: &str) -> Block {
    store
        .patch_block(&card.id, patch, user_id)
        .await
        .expect("the card is changed")
}

/// The cards of the board, oldest first.
async fn cards(store: &Store, board_id: &str) -> Vec<Block> {
    store
        .get_listed_blocks(&BlockFilter::container(board_id), Previews::Without)
        .await
        .expect("the cards are listed")
        .into_iter()
        .map(|listed| listed.block)
        .filter(|block| block.block_type == BlockType::Card)
        .collect()
}

async fn block(store: &Store, id: &str) -> Block {
    store.get_block(id).await.expect("the card is there")
}

fn at_noon(store: &Store) {
    at(store, NOON);
}

fn at(store: &Store, millis: i64) {
    let now = Arc::new(AtomicI64::new(millis));
    store.clock().set_source(move || now.load(Ordering::SeqCst));
}

/// A change of the due date to `day` and of how the card repeats to every `unit`.
fn due_and_repeat(day: &str, unit: &str) -> BlockPatch {
    let mut patch = BlockPatch::default();
    patch
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": day}));
    patch.updated_fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": unit, "anchor": "due"}),
    );
    patch
}

/// The card the completed one names as its next.
async fn next_of(store: &Store, completed: &Block) -> Block {
    let id = completed.fields["recurredTo"].as_str().expect("named");
    block(store, id).await
}

#[tokio::test]
async fn completing_a_card_that_repeats_makes_the_next_one() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let card = chore(&test, &board_id, &user).await;

    let completed = set(&test, &card, &set_status(DONE), &user).await;
    let next_id = completed.fields["recurredTo"]
        .as_str()
        .expect("the completed card names the next")
        .to_owned();
    assert_eq!(completed.fields.get("recurrence"), None, "handed on");
    assert_eq!(
        completed.fields.get("recurredToNumber"),
        Some(&json!(2)),
        "the completed card names the next card's number too"
    );
    assert_eq!(
        block(&test, &card.id).await.fields.get("recurredToNumber"),
        Some(&json!(2)),
        "stored in the same write"
    );
    let next = block(&test, &next_id).await;
    assert_eq!(next.title, card.title);
    assert_eq!(next.fields["icon"], json!("🌿"));
    assert_eq!(next.parent_id, card.parent_id);
    assert_eq!(next.created_by, user);
    assert_eq!(next.number, Some(2), "a card of its own");
    assert_eq!(
        next.fields["recurrence"],
        json!({"every": 1, "unit": "week", "anchor": "due", "from": "2027-01-15"}),
        "counted from the due date of the first card"
    );
    assert_eq!(next.fields.get("recurredTo"), None);
    assert_eq!(
        next.fields["properties"],
        json!({STATUS: DOING, DUE: {"from": "2027-01-22"}}),
        "as it was before it was done, due a week on"
    );
    let body = next.body.as_ref().expect("the body is copied");
    assert_eq!((body.tasks().total, body.tasks().done), (1, 0));
    assert_eq!(card.body.as_ref().map(|body| body.tasks().done), Some(1));

    // The completion is one change of the card; the next card was made.
    let every = Paging {
        page: 0,
        per_page: std::num::NonZeroU32::new(100).expect("a page size"),
    };
    let lines = test.card_events(&card.id, every).await.expect("read");
    assert_eq!(
        lines.iter().map(|line| line.kind).collect::<Vec<_>>(),
        [CardEventKind::Property, CardEventKind::Created]
    );
    let lines = test.card_events(&next_id, every).await.expect("read");
    assert_eq!(
        lines
            .iter()
            .map(|line| (line.kind, line.actor_id.as_deref()))
            .collect::<Vec<_>>(),
        [(CardEventKind::Created, Some(user.as_str()))]
    );
    test.teardown().await;
}

/// The next cards of a chain are counted from the due date of its first: a chain from
/// the 31st keeps the ends of the months, and one from the 29th of February comes back
/// to it in a leap year.
#[tokio::test]
async fn a_chain_of_next_cards_keeps_the_end_of_the_month_and_the_29th_of_february() {
    let test = common::setup().await;
    at(&test, NEW_YEAR);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    for (unit, first, dues) in [
        (
            "month",
            "2026-01-31",
            ["2026-02-28", "2026-03-31", "2026-04-30", "2026-05-31"],
        ),
        (
            "year",
            "2024-02-29",
            ["2025-02-28", "2026-02-28", "2027-02-28", "2028-02-29"],
        ),
    ] {
        let card = chore(&test, &board_id, &user).await;
        let mut card = set(&test, &card, &due_and_repeat(first, unit), &user).await;
        assert_eq!(card.fields["recurrence"].get("from"), None, "the first");
        for due in dues {
            let completed = set(&test, &card, &set_status(DONE), &user).await;
            card = next_of(&test, &completed).await;
            assert_eq!(
                card.fields["properties"][DUE],
                json!({"from": due}),
                "{unit}"
            );
            assert_eq!(card.fields["recurrence"]["from"], json!(first));
        }
    }
    test.teardown().await;
}

/// The first date of a chain stays through any change but of how the card repeats or
/// of its due date, and an undone completion gives it back.
#[tokio::test]
async fn a_chain_starts_anew_when_how_the_card_repeats_or_its_due_date_changes() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let first = chore(&test, &board_id, &user).await;
    let first = set(&test, &first, &set_status(DONE), &user).await;
    let second = next_of(&test, &first).await;
    let chained = json!({"every": 1, "unit": "week", "anchor": "due", "from": "2027-01-15"});
    assert_eq!(second.fields["recurrence"], chained);

    let renamed = BlockPatch {
        title: Some("water the ferns".to_owned()),
        ..BlockPatch::default()
    };
    let mut same_rule = BlockPatch::default();
    same_rule
        .updated_fields
        .insert("recurrence".to_owned(), weekly());
    for patch in [renamed, same_rule] {
        let kept = set(&test, &second, &patch, &user).await;
        assert_eq!(kept.fields["recurrence"], chained, "{patch:?}");
    }

    let done = set(&test, &second, &set_status(DONE), &user).await;
    let third = next_of(&test, &done).await;
    let mut undo = set_status(DOING);
    undo.updated_fields
        .insert("recurrence".to_owned(), chained.clone());
    let undone = set(&test, &done, &undo, &user).await;
    assert_eq!(undone.fields["recurrence"], chained, "given back");

    let mut moved = BlockPatch::default();
    moved
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": "2027-02-01"}));
    let moved = set(&test, &undone, &moved, &user).await;
    assert_eq!(moved.fields["recurrence"], weekly(), "a new due date");
    let mut fortnightly = BlockPatch::default();
    fortnightly.updated_fields.insert(
        "recurrence".to_owned(),
        json!({"every": 2, "unit": "week", "anchor": "due", "from": "2027-01-15"}),
    );
    let changed = set(&test, &third, &fortnightly, &user).await;
    assert_eq!(
        changed.fields["recurrence"],
        json!({"every": 2, "unit": "week", "anchor": "due"}),
        "a new rule"
    );
    test.teardown().await;
}

/// A card done already makes no other next card, whatever else is changed on it.
#[tokio::test]
async fn a_done_card_changed_again_makes_no_other_next_card() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let card = chore(&test, &board_id, &user).await;
    let completed = set(&test, &card, &set_status(DONE), &user).await;
    let renamed = BlockPatch {
        title: Some("water the ferns".to_owned()),
        ..BlockPatch::default()
    };
    let mut moved = BlockPatch::default();
    moved
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": "2027-02-01"}));
    for patch in [renamed, set_status(DONE), moved] {
        let changed = set(&test, &completed, &patch, &user).await;
        assert_eq!(changed.fields["recurredTo"], completed.fields["recurredTo"]);
        assert_eq!(changed.fields.get("recurrence"), None, "{patch:?}");
    }
    assert_eq!(cards(&test, &board_id).await.len(), 2);
    test.teardown().await;
}

#[tokio::test]
async fn a_card_completed_reopened_and_completed_again_has_one_next_card() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let card = chore(&test, &board_id, &user).await;
    let first = set(&test, &card, &set_status(DONE), &user).await;
    set(&test, &card, &set_status(TODO), &user).await;
    let again = set(&test, &card, &set_status(DONE), &user).await;
    assert_eq!(cards(&test, &board_id).await.len(), 2);
    assert_eq!(again.fields["recurredTo"], first.fields["recurredTo"]);
    test.teardown().await;
}

#[tokio::test]
async fn a_completion_undone_and_done_again_makes_a_fresh_next_card() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let card = chore(&test, &board_id, &user).await;
    let first = set(&test, &card, &set_status(DONE), &user).await;
    let first_next = first.fields["recurredTo"]
        .as_str()
        .expect("named")
        .to_owned();
    // The undo: the status and the recurrence back, the next card gone.
    let mut undo = set_status(DOING);
    undo.updated_fields
        .insert("recurrence".to_owned(), weekly());
    let undone = set(&test, &card, &undo, &user).await;
    assert_eq!(
        undone.fields.get("recurredTo"),
        None,
        "set again, it repeats anew"
    );
    test.delete_block(&first_next, &user)
        .await
        .expect("the next card goes");

    let again = set(&test, &card, &set_status(DONE), &user).await;
    let second_next = again.fields["recurredTo"].as_str().expect("named");
    assert_ne!(second_next, first_next);
    assert_eq!(cards(&test, &board_id).await.len(), 2);
    test.teardown().await;
}

#[tokio::test]
async fn the_next_card_is_due_after_the_completers_today() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "far-east").await;
    test.patch_user_settings(
        &user,
        &UserSettingsPatch::from_members(
            json!({"timeZone": "Pacific/Kiritimati"})
                .as_object()
                .expect("members"),
        )
        .expect("a change of the settings"),
    )
    .await
    .expect("the zone is set");
    let board_id = board(&test, &user).await;
    let card = chore(&test, &board_id, &user).await;
    let mut daily_from_done = BlockPatch::default();
    daily_from_done.updated_fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": "day", "anchor": "done"}),
    );
    set(&test, &card, &daily_from_done, &user).await;
    let completed = set(&test, &card, &set_status(DONE), &user).await;
    let next = block(
        &test,
        completed.fields["recurredTo"].as_str().expect("named"),
    )
    .await;
    // Noon UTC on the 15th is the 16th at UTC+14: the day after is the 17th.
    assert_eq!(
        next.fields["properties"][DUE],
        json!({"from": "2027-01-17"})
    );
    test.teardown().await;
}

#[tokio::test]
async fn a_card_repeats_only_on_a_board_with_rules_and_never_as_a_template() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    // A date property it falls back to, without naming it, is not enough.
    let unnamed = board_ruled(&test, &user, Some(done_rule()), None).await;
    let mut unnamed_card = Block {
        id: new_id(),
        container_id: unnamed,
        block_type: BlockType::Card,
        title: "dust".to_owned(),
        ..Block::default()
    };
    unnamed_card
        .fields
        .insert("recurrence".to_owned(), weekly());
    assert!(matches!(
        test.insert_block(&mut unnamed_card, &user).await,
        Err(StoreError::InvalidBlock {
            source: BlockError::RecurrenceNeedsBoardRules,
            ..
        })
    ));
    let bare = board_ruled(&test, &user, None, Some(DUE)).await;
    let mut card = Block {
        id: new_id(),
        container_id: bare.clone(),
        block_type: BlockType::Card,
        title: "sweep".to_owned(),
        ..Block::default()
    };
    card.fields.insert("recurrence".to_owned(), weekly());
    let refused = test
        .insert_block(&mut card.clone(), &user)
        .await
        .expect_err("no rules, no recurrence");
    assert!(
        matches!(
            refused,
            StoreError::InvalidBlock {
                source: BlockError::RecurrenceNeedsBoardRules,
                ..
            }
        ),
        "{refused:?}"
    );
    card.fields.remove("recurrence");
    test.insert_block(&mut card, &user)
        .await
        .expect("a card that does not repeat");
    let mut repeat = BlockPatch::default();
    repeat
        .updated_fields
        .insert("recurrence".to_owned(), weekly());
    assert!(matches!(
        test.patch_block(&card.id, &repeat, &user).await,
        Err(StoreError::InvalidBlock {
            source: BlockError::RecurrenceNeedsBoardRules,
            ..
        })
    ));

    // A template keeps how it repeats, and makes no next card.
    let ruled = board(&test, &user).await;
    let template = chore(&test, &ruled, &user).await;
    let mut make_template = BlockPatch::default();
    make_template
        .updated_fields
        .insert("isTemplate".to_owned(), json!(true));
    set(&test, &template, &make_template, &user).await;
    let completed = set(&test, &template, &set_status(DONE), &user).await;
    assert_eq!(completed.fields.get("recurredTo"), None);
    assert_eq!(completed.fields["recurrence"], weekly());
    assert_eq!(cards(&test, &ruled).await.len(), 1);
    test.teardown().await;
}

#[tokio::test]
async fn a_copy_repeats_anew_and_the_server_alone_names_the_next_card() {
    let test = common::setup().await;
    at_noon(&test);
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let card = chore(&test, &board_id, &user).await;
    let completed = set(&test, &card, &set_status(DONE), &user).await;
    let copies = common::duplicate_card(&test, &board_id, &card.id, &user, DuplicateAs::Copy)
        .await
        .expect("the completed card is copied");
    assert_eq!(
        copies[0].fields.get("recurredTo"),
        None,
        "a copy names no next card"
    );

    // What a write sends as the next card is not written.
    let mut forged = BlockPatch::default();
    forged
        .updated_fields
        .insert("recurredTo".to_owned(), json!(new_id()));
    let kept = set(&test, &card, &forged, &user).await;
    assert_eq!(kept.fields["recurredTo"], completed.fields["recurredTo"]);
    test.teardown().await;
}

/// The next card's body shows the completed card's files, of the same board: they stay
/// while it shows them, also once the completed card is gone for good.
#[tokio::test]
async fn the_files_of_the_next_body_outlive_the_completed_card() {
    let test = common::setup().await;
    let user = common::user(&test, "gardener").await;
    let board_id = board(&test, &user).await;
    let file = FileRecord {
        id: new_id(),
        container_id: board_id.clone(),
        stored_name: "7fern.png".to_owned(),
        path: format!("boards/{board_id}/7fern.png"),
        created_at: 1,
        ..FileRecord::default()
    };
    test.save_file_record(&file)
        .await
        .expect("the file is stored");
    let body = Body::from_stored(json!({"type": "doc", "content": [
        {"type": "image", "attrs": {"fileId": "7fern.png"}}
    ]}));
    let mut card = Block {
        id: new_id(),
        container_id: board_id.clone(),
        block_type: BlockType::Card,
        title: "photograph the fern".to_owned(),
        body: Some(body.clone()),
        ..Block::default()
    };
    card.fields
        .insert("properties".to_owned(), json!({STATUS: TODO}));
    card.fields.insert("recurrence".to_owned(), weekly());
    test.insert_block(&mut card, &user)
        .await
        .expect("the card is stored");
    let completed = set(&test, &card, &set_status(DONE), &user).await;
    let next_id = completed.fields["recurredTo"]
        .as_str()
        .expect("the next card")
        .to_owned();
    assert_eq!(block(&test, &next_id).await.body, Some(body.clone()));

    test.delete_block(&card.id, &user)
        .await
        .expect("the completed card is trashed");
    let system = test.system();
    system
        .purge_trash(i64::MAX)
        .await
        .expect("the trash is emptied");
    let collected = system
        .collect_unreferenced_files(i64::MAX)
        .await
        .expect("the unreferenced files are collected");
    assert!(
        collected.is_empty(),
        "the next card keeps it: {collected:?}"
    );
    assert_eq!(block(&test, &next_id).await.body, Some(body));
    test.teardown().await;
}

/// `advance_due` mode advances the same card's due date (preserving range length and
/// month-end chains), resets the done-rule property to the board's first open option,
/// unchecks body tasks, spawns zero extra cards, and stops cleanly past `until`.
#[tokio::test]
async fn advance_due_updates_same_card_in_place_and_respects_until() {
    let test = common::setup().await;
    at(&test, NEW_YEAR);
    let user = common::user(&test, "planner").await;
    let board_id = board(&test, &user).await;

    let mut card = Block {
        id: new_id(),
        container_id: board_id.clone(),
        block_type: BlockType::Card,
        title: "monthly closing".to_owned(),
        body: Some(Body::from_stored(json!({"type": "doc", "content": [
            {"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": true},
                "content": [{"type": "paragraph", "content": [{"type": "text", "text": "reconcile"}]}]}]}
        ]}))),
        ..Block::default()
    };
    card.fields.insert(
        "properties".to_owned(),
        json!({STATUS: DOING, DUE: {"from": "2026-01-31", "to": "2026-02-02"}}),
    );
    card.fields.insert(
        "recurrence".to_owned(),
        json!({
            "every": 1,
            "unit": "month",
            "anchor": "due",
            "until": "2026-03-31",
            "mode": "advance_due"
        }),
    );
    test.insert_block(&mut card, &user).await.expect("stored");

    // 1st completion: Jan 31..Feb 2 -> Feb 28..Mar 2 (2-day span preserved), reset to TODO.
    let step1 = set(&test, &card, &set_status(DONE), &user).await;
    assert_eq!(step1.id, card.id);
    assert_eq!(step1.fields.get("recurredTo"), None);
    assert_eq!(
        step1.fields["properties"],
        json!({STATUS: TODO, DUE: {"from": "2026-02-28", "to": "2026-03-02"}})
    );
    assert_eq!(
        step1.fields["recurrence"],
        json!({
            "every": 1,
            "unit": "month",
            "anchor": "due",
            "from": "2026-01-31",
            "until": "2026-03-31",
            "mode": "advance_due"
        })
    );
    assert_eq!(
        step1
            .body
            .as_ref()
            .map(|b| (b.tasks().total, b.tasks().done)),
        Some((1, 0)),
        "tasks reset on in-place advance"
    );
    assert_eq!(cards(&test, &board_id).await.len(), 1);

    // 2nd completion: Feb 28..Mar 2 -> Mar 31..Apr 2 (chain from Jan 31 restores 31st!).
    let step2 = set(&test, &step1, &set_status(DONE), &user).await;
    assert_eq!(
        step2.fields["properties"],
        json!({STATUS: TODO, DUE: {"from": "2026-03-31", "to": "2026-04-02"}})
    );
    assert_eq!(cards(&test, &board_id).await.len(), 1);

    // 3rd completion: Apr 30 exceeds until=2026-03-31 -> stays done, recurrence cleared.
    let finished = set(&test, &step2, &set_status(DONE), &user).await;
    assert_eq!(finished.fields["properties"][STATUS], json!(DONE));
    assert_eq!(finished.fields.get("recurrence"), None);
    assert_eq!(finished.fields.get("recurredTo"), None);
    assert_eq!(cards(&test, &board_id).await.len(), 1);

    test.teardown().await;
}

/// The task items a completion that advanced a card in place unchecked come back with its
/// undo (`restore_tasks_before_completion`) while the body is as the completion left it:
/// not for a card never completed, nor of another board, nor a second time, nor once the
/// body was written since, which stays as it was written.
#[tokio::test]
async fn the_tasks_a_completion_unchecked_come_back_while_its_body_is_as_it_left_it() {
    let test = common::setup().await;
    at(&test, NEW_YEAR);
    let user = common::user(&test, "planner").await;
    let board_id = board(&test, &user).await;
    let mut card = chore(&test, &board_id, &user).await;
    let mut advancing = BlockPatch::default();
    advancing.updated_fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": "month", "anchor": "due", "mode": "advance_due"}),
    );
    card = set(&test, &card, &advancing, &user).await;
    let checked = card.body.clone();
    let restore = async |board: &str| {
        test.restore_tasks_before_completion(board, &card.id, &user)
            .await
            .expect("asked")
    };
    assert!(!restore(&board_id).await, "never completed");

    let done = set(&test, &card, &set_status(DONE), &user).await;
    assert_eq!(
        done.fields["properties"][DUE],
        json!({"from": "2027-02-15"})
    );
    let tasks = |block: &Block| block.body.as_ref().map(|body| body.tasks().done);
    assert_eq!(tasks(&done), Some(0), "the completion unchecks them");
    assert!(!restore(&new_id()).await, "of another board");
    assert!(restore(&board_id).await, "as the completion left it");
    let restored = block(&test, &card.id).await;
    assert_eq!(restored.body, checked, "the tasks are checked again");
    assert_eq!(
        restored.fields["properties"][DUE],
        json!({"from": "2027-02-15"}),
        "the values are the revert's own"
    );
    assert!(!restore(&board_id).await, "a second time");

    let again = set(&test, &restored, &set_status(DONE), &user).await;
    assert_eq!(tasks(&again), Some(0));
    let mut typed = again.body.clone().expect("a body").document().clone();
    typed["content"]
        .as_array_mut()
        .expect("blocks")
        .push(json!({"type": "paragraph", "content": [{"type": "text", "text": "since"}]}));
    let writing = BlockPatch {
        body: BodyChange::Set(Body::from_stored(typed)),
        ..BlockPatch::default()
    };
    let written = set(&test, &again, &writing, &user).await;
    assert!(!restore(&board_id).await, "written since");
    assert_eq!(
        block(&test, &card.id).await.body,
        written.body,
        "what was written stays"
    );
    test.teardown().await;
}

/// The undo of a completion that advanced a card in place gives back its due date before,
/// a date of its chain: the chain is kept, so that completing the card again (the redo)
/// advances it to the date it was advanced to, not a step from the date given back. A
/// due date off the chain starts it anew.
#[tokio::test]
async fn a_due_date_given_back_onto_its_chain_keeps_the_chain() {
    let test = common::setup().await;
    at(&test, NEW_YEAR);
    let user = common::user(&test, "planner").await;
    let board_id = board(&test, &user).await;
    let mut card = Block {
        id: new_id(),
        container_id: board_id.clone(),
        block_type: BlockType::Card,
        title: "monthly closing".to_owned(),
        ..Block::default()
    };
    card.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": "2026-01-31"}}),
    );
    card.fields.insert(
        "recurrence".to_owned(),
        json!({"every": 1, "unit": "month", "anchor": "due", "mode": "advance_due"}),
    );
    test.insert_block(&mut card, &user).await.expect("stored");
    let chain = json!({
        "every": 1, "unit": "month", "anchor": "due", "from": "2026-01-31", "mode": "advance_due"
    });

    let step1 = set(&test, &card, &set_status(DONE), &user).await;
    let step2 = set(&test, &step1, &set_status(DONE), &user).await;
    assert_eq!(
        step2.fields["properties"][DUE],
        json!({"from": "2026-03-31"})
    );

    // Undone: the due date and the status before.
    let mut undo = set_status(TODO);
    undo.property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": "2026-02-28"}));
    let undone = set(&test, &step2, &undo, &user).await;
    assert_eq!(
        undone.fields["properties"],
        json!({STATUS: TODO, DUE: {"from": "2026-02-28"}})
    );
    assert_eq!(undone.fields["recurrence"], chain, "the chain is kept");

    // Redone: the 31st of March again, not the 28th.
    let redone = set(&test, &undone, &set_status(DONE), &user).await;
    assert_eq!(
        redone.fields["properties"],
        json!({STATUS: TODO, DUE: {"from": "2026-03-31"}})
    );
    assert_eq!(redone.fields["recurrence"], chain);

    // A date off the chain starts it anew from that date.
    let mut moved = BlockPatch::default();
    moved
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": "2026-04-15"}));
    let moved = set(&test, &redone, &moved, &user).await;
    assert_eq!(
        moved.fields["recurrence"],
        json!({"every": 1, "unit": "month", "anchor": "due", "mode": "advance_due"})
    );
    test.teardown().await;
}

/// Weekly `byWeekday` rules step across selected days and `spawn_next` stops cleanly when
/// the next occurrence would exceed `until`.
#[tokio::test]
async fn by_weekday_and_until_stop_spawn_next_cleanly() {
    let test = common::setup().await;
    at(&test, NEW_YEAR);
    let user = common::user(&test, "planner").await;
    let board_id = board(&test, &user).await;

    let mut card = Block {
        id: new_id(),
        container_id: board_id.clone(),
        block_type: BlockType::Card,
        title: "standup".to_owned(),
        ..Block::default()
    };
    // 2026-04-06 is Monday.
    card.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": "2026-04-06"}}),
    );
    card.fields.insert(
        "recurrence".to_owned(),
        json!({
            "every": 1,
            "unit": "week",
            "anchor": "due",
            "byWeekday": ["mon", "wed"],
            "until": "2026-04-08"
        }),
    );
    test.insert_block(&mut card, &user).await.expect("stored");

    // Mon 2026-04-06 -> spawns Wed 2026-04-08 (inclusive of until).
    let done1 = set(&test, &card, &set_status(DONE), &user).await;
    let wed = next_of(&test, &done1).await;
    assert_eq!(wed.fields["properties"][DUE], json!({"from": "2026-04-08"}));
    assert_eq!(wed.fields["recurrence"]["byWeekday"], json!(["mon", "wed"]));

    // Wed 2026-04-08 -> Mon 2026-04-13 > until 2026-04-08 -> series ends, no 3rd card.
    let done2 = set(&test, &wed, &set_status(DONE), &user).await;
    assert_eq!(done2.fields.get("recurrence"), None);
    assert_eq!(done2.fields.get("recurredTo"), None);
    assert_eq!(cards(&test, &board_id).await.len(), 2);

    test.teardown().await;
}

/// Creates a board with assignee/due/status properties and one assigned card due `due_date`.
async fn assigned_due_card(test: &TestStore, user: &str, due_date: &str) -> Block {
    let workspace_id = common::workspace_of(test, &[user]).await;
    let mut due_board = Container {
        id: new_id(),
        workspace_id,
        visibility: ContainerVisibility::Open,
        title: "Sprint".to_owned(),
        card_properties: vec![
            status(),
            CardPropertyDefinition::new(DUE, "Due", PropertyType::Date),
            CardPropertyDefinition::new("owner", "Owner", PropertyType::Person),
        ],
        done_when: Some(done_rule()),
        due_date_property_id: Some(DUE.to_owned()),
        ..Container::default()
    };
    test.insert_container(&mut due_board, user)
        .await
        .expect("board");
    let mut item = Block {
        id: new_id(),
        container_id: due_board.id,
        block_type: BlockType::Card,
        title: "Ship release".to_owned(),
        ..Block::default()
    };
    item.fields.insert(
        "properties".to_owned(),
        json!({STATUS: TODO, DUE: {"from": due_date}, "owner": user}),
    );
    test.insert_block(&mut item, user).await.expect("card");
    item
}

/// The mail of a due reminder is asked about again before it is sent: not to an
/// assignee who turned due-date reminders off, or whose address is no longer the one
/// the sweep read.
#[tokio::test]
async fn a_due_reminder_mail_stands_only_while_its_assignee_still_takes_it() {
    let test = common::setup().await;
    let user = common::user(&test, "mailed").await;
    assigned_due_card(&test, &user, "2026-05-10").await;
    let system = test.system();
    let candidate = system
        .due_soon_card_candidates(Some("2026-05-08"), "2026-05-12", None, 50)
        .await
        .expect("candidates")
        .pop()
        .expect("the card");
    let stands = async || {
        system
            .is_due_reminder_mail_still_eligible(&candidate)
            .await
            .expect("asked")
    };
    let notify_due = |on: bool| {
        UserSettingsPatch::from_members(json!({"notifyDue": on}).as_object().expect("members"))
            .expect("a change of the settings")
    };
    assert!(stands().await, "the card of a shared organization");
    test.patch_user_settings(&user, &notify_due(false))
        .await
        .expect("turned off");
    assert!(!stands().await, "reminders turned off");
    test.patch_user_settings(&user, &notify_due(true))
        .await
        .expect("turned on");
    assert!(stands().await, "reminders turned on again");
    let hash = test
        .account_by_id(&user)
        .await
        .expect("the account")
        .password_hash;
    test.change_email_now(&user, &hash, "moved@example.com", 1)
        .await
        .expect("the address is changed")
        .expect("the account is held");
    assert!(!stands().await, "written to the address before");
    test.teardown().await;
}

/// A card whose assignee was reminded on its due day is no candidate of the sweep any
/// more, matched by the due point it has now: the reminders of a due time before (a
/// card that repeats in place keeps its identifier) do not keep its next due time out,
/// and the records go once they are old.
#[tokio::test]
async fn a_card_reminded_on_its_due_day_is_no_candidate_until_its_due_point_moves() {
    use fvoci_model::DueReminderKind;

    let test = common::setup().await;
    let user = common::user(&test, "assignee").await;
    // A date: reminded on its due day only (it was made that day), it is done with.
    let dated = assigned_due_card(&test, &user, "2026-05-10").await;
    // A time: 2026-05-10 09:00 UTC.
    let first_time: i64 = 1_778_403_600_000;
    let mut timed_due = BlockPatch::default();
    timed_due
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": first_time}));
    let timed = assigned_due_card(&test, &user, "2026-05-10").await;
    set(&test, &timed, &timed_due, &user).await;

    let system = test.system();
    let candidates = async || {
        let mut found: Vec<String> = system
            .due_soon_card_candidates(Some("2026-05-09"), "2026-05-12", None, 50)
            .await
            .expect("candidates")
            .into_iter()
            .map(|candidate| candidate.card_id)
            .collect();
        found.sort();
        found
    };
    let mut both = vec![dated.id.clone(), timed.id.clone()];
    both.sort();
    assert_eq!(candidates().await, both);
    let listed = system
        .due_soon_card_candidates(Some("2026-05-09"), "2026-05-12", None, 50)
        .await
        .expect("candidates");
    for candidate in &listed {
        for (kind, at) in [
            (DueReminderKind::DayBefore, 1_000),
            (DueReminderKind::DueDay, 2_000),
        ] {
            if candidate.card_id == dated.id && kind == DueReminderKind::DayBefore {
                continue;
            }
            assert!(
                system
                    .notify_due_soon_card(candidate, "2026-05-10", kind, at, 100)
                    .await
                    .expect("reminded")
            );
        }
    }
    assert_eq!(candidates().await, Vec::<String>::new(), "both reminded");

    // Advanced a day, as a card that repeats in place: its next due time is a
    // candidate again, though the day before it was reminded of its due day.
    let mut next_due = BlockPatch::default();
    next_due
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": first_time + 86_400_000}));
    set(&test, &timed, &next_due, &user).await;
    assert_eq!(candidates().await, vec![timed.id.clone()]);

    // The records older than what is kept go; the card due on a date that was reminded
    // is a candidate again, whose reminders the sweep then records anew.
    assert_eq!(
        system
            .forget_due_reminders_sent_before(1_500)
            .await
            .expect("forgotten"),
        1,
        "the reminder of the day before the time"
    );
    assert_eq!(candidates().await, vec![timed.id.clone()]);
    assert_eq!(
        system
            .forget_due_reminders_sent_before(2_500)
            .await
            .expect("forgotten"),
        2
    );
    assert_eq!(candidates().await, both);
    test.teardown().await;
}

/// `due_reminder_sent` records `(day_before, due_day)` independently, prevents duplicates,
/// re-checks eligibility atomically against TOCTOU due-date changes or completion, and
/// keeps `claim_due_reminder` idempotent for future reminder targets.
#[tokio::test]
async fn due_reminder_sent_deduplicates_and_guards_toctou() {
    use fvoci_model::{DueReminderKind, NotificationFilter, NotificationKind};
    use fvoci_store::{DueSoonCardCandidate, Making, NotificationReader};

    let test = common::setup().await;
    let user = common::user(&test, "assignee").await;
    let item = assigned_due_card(&test, &user, "2026-05-10").await;

    let system = test.system();
    let found = system
        .due_soon_card_candidates(Some("2026-05-08"), "2026-05-12", None, 50)
        .await
        .expect("candidates");
    assert_eq!(found.len(), 1);
    let candidate: DueSoonCardCandidate = found[0].clone();

    // D-1 and D-0 fire once each, then deduplicate and skip from candidate scan.
    for (kind, t1, t2) in [
        (DueReminderKind::DayBefore, 1_000, 2_000),
        (DueReminderKind::DueDay, 3_000, 4_000),
    ] {
        assert!(
            system
                .notify_due_soon_card(&candidate, "2026-05-10", kind, t1, 100)
                .await
                .expect("first")
        );
        assert!(
            !system
                .notify_due_soon_card(&candidate, "2026-05-10", kind, t2, 100)
                .await
                .expect("dup")
        );
    }
    assert_eq!(
        system
            .due_soon_card_candidates(Some("2026-05-08"), "2026-05-12", None, 50)
            .await
            .expect("remaining"),
        []
    );

    let reader = NotificationReader {
        user_id: &user,
        making: Making::with_password(),
    };
    let page = Paging {
        page: 0,
        per_page: std::num::NonZeroU32::new(10).expect("page"),
    };
    let listed = system
        .notifications_found(reader, NotificationFilter::default(), page)
        .await
        .expect("notifications");
    let kinds: Vec<NotificationKind> = listed.iter().map(|n| n.kind).collect();
    assert!(kinds.contains(&NotificationKind::DueSoon));
    assert!(kinds.contains(&NotificationKind::DueToday));

    let mut moved = BlockPatch::default();
    moved
        .property_changes
        .updated
        .insert(DUE.to_owned(), json!({"from": "2026-05-15"}));
    set(&test, &item, &moved, &user).await;
    assert!(
        !system
            .is_due_reminder_mail_still_eligible(&candidate)
            .await
            .expect("eligibility")
    );
    assert!(
        !system
            .notify_due_soon_card(
                &candidate,
                "2026-05-15",
                DueReminderKind::DayBefore,
                5_000,
                100
            )
            .await
            .expect("stale candidate rejected")
    );

    let lodging_id = new_id();
    for (time, expected) in [(6_000, true), (7_000, false)] {
        assert_eq!(
            test.claim_due_reminder(
                &candidate.org_id,
                &user,
                &lodging_id,
                "2026-06-01",
                DueReminderKind::DayBefore,
                time
            )
            .await
            .expect("claim"),
            expected
        );
    }
    test.teardown().await;
}
