//! What comes back from the trash closes no cycle of an active Gantt dependency
//! relation: a relation value may name a card in the trash, so a cycle can be written
//! while one of its cards is there, and it is the restore that would close it. Neither
//! a card, nor two cards of a batch together, nor a Gantt view that makes the relation
//! active comes back then, and the trash keeps them.

use fvoci_model::{
    Block, BlockError, BlockPatch, BlockType, CardPropertyDefinition, ContainerPatch, JsonMap,
    NewBoardView, PropertyChanges, PropertyType, RelationError, RelationProblem, ViewType, new_id,
};
use fvoci_store::StoreError;
use serde_json::json;

use crate::common::{self, TestStore};

/// A board with a relation `dep` and, if `gantt`, a Gantt view that makes it the
/// board's dependencies. Returns the board, the relation and the view.
pub(crate) async fn board_with_dependencies(
    test: &TestStore,
    alice: &str,
) -> (String, String, String) {
    let boards = common::create_test_boards(test, &test.workspace_id, alice, 1).await;
    let board_id = boards[0].id.clone();
    let dep_id = new_id();
    test.patch_container(
        &board_id,
        &ContainerPatch {
            updated_card_properties: vec![CardPropertyDefinition::new(
                dep_id.clone(),
                "Depends on",
                PropertyType::Relation,
            )],
            ..ContainerPatch::default()
        },
        alice,
    )
    .await
    .expect("the relation is defined");
    let mut fields = JsonMap::new();
    fields.insert("dependencyPropertyId".to_owned(), json!(dep_id));
    let view = test
        .create_board_view(
            &board_id,
            &NewBoardView {
                title: "Timeline".to_owned(),
                view_type: ViewType::Gantt,
                after: None,
                fields: Some(fields),
            },
            alice,
        )
        .await
        .expect("the Gantt view is made");
    (board_id, dep_id, view.view.id)
}

pub(crate) async fn card(test: &TestStore, board_id: &str, title: &str, alice: &str) -> String {
    let mut card = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title: title.to_owned(),
        ..Block::default()
    };
    test.insert_blocks(std::slice::from_mut(&mut card), alice)
        .await
        .expect("the card is stored");
    card.id
}

/// Writes that `card_id` depends on `on`.
pub(crate) async fn depends(test: &TestStore, card_id: &str, dep_id: &str, on: &str, alice: &str) {
    let mut updated = JsonMap::new();
    updated.insert(dep_id.to_owned(), json!([{ "card": on }]));
    test.patch_block(
        card_id,
        &BlockPatch {
            property_changes: PropertyChanges {
                updated,
                deleted: Vec::new(),
            },
            ..BlockPatch::default()
        },
        alice,
    )
    .await
    .unwrap_or_else(|error| panic!("{card_id} depends on {on}: {error:?}"));
}

/// The identifiers of the blocks of `board_id` in `table`, in their order.
async fn ids_in(test: &TestStore, table: &str, board_id: &str) -> Vec<String> {
    let mut ids = test
        .texts_unchecked(&format!(
            "SELECT CAST(id AS TEXT) FROM {table} WHERE CAST(container_id AS TEXT) = '{board_id}'"
        ))
        .await
        .expect("read");
    ids.sort_unstable();
    ids
}

#[track_caller]
fn assert_cycle_refused(result: Result<impl std::fmt::Debug, StoreError>, at: &str, dep_id: &str) {
    match result {
        Err(StoreError::NotRestorable {
            id,
            source:
                BlockError::InvalidRelation(RelationError {
                    property,
                    problem: RelationProblem::Cycle,
                }),
        }) => assert_eq!(
            (id.as_str(), property.as_str()),
            (at, dep_id),
            "refused at the block, for the relation"
        ),
        other => panic!("the cycle at {at} is refused: {other:?}"),
    }
}

/// A card that comes back into a cycle written while it was in the trash is refused
/// and stays there; so is the second of two that close the cycle together, alone or
/// in one batch, where neither comes back.
#[tokio::test]
async fn a_card_that_would_close_a_dependency_cycle_stays_in_the_trash() {
    let test = common::setup().await;
    let alice = common::user(&test, "alice").await;
    let (board_id, dep_id, _view) = board_with_dependencies(&test, &alice).await;

    // One card: b depends on a, b goes to the trash, and a is written to depend on b,
    // which closes no cycle while b is there.
    let a = card(&test, &board_id, "a", &alice).await;
    let b = card(&test, &board_id, "b", &alice).await;
    depends(&test, &b, &dep_id, &a, &alice).await;
    test.delete_block(&b, &alice).await.expect("b is deleted");
    depends(&test, &a, &dep_id, &b, &alice).await;
    assert_cycle_refused(test.undelete_block(&b, &alice).await, &b, &dep_id);
    assert!(
        ids_in(&test, "deleted_blocks", &board_id)
            .await
            .contains(&b)
    );
    assert!(!ids_in(&test, "blocks", &board_id).await.contains(&b));

    // Two cards in the trash that name each other: one comes back, the other does not;
    // asked together, neither does.
    let c = card(&test, &board_id, "c", &alice).await;
    let d = card(&test, &board_id, "d", &alice).await;
    depends(&test, &c, &dep_id, &d, &alice).await;
    test.delete_block(&c, &alice).await.expect("c is deleted");
    depends(&test, &d, &dep_id, &c, &alice).await;
    test.delete_block(&d, &alice).await.expect("d is deleted");
    let both = [c.clone(), d.clone()];
    // The first of the batch that is in the cycle once all are back.
    assert_cycle_refused(
        test.batch_restore_cards(&board_id, &both, &alice).await,
        &c,
        &dep_id,
    );
    let trashed = ids_in(&test, "deleted_blocks", &board_id).await;
    assert!(trashed.contains(&c) && trashed.contains(&d), "{trashed:?}");
    test.undelete_block(&c, &alice)
        .await
        .expect("c alone closes nothing");
    assert_cycle_refused(test.undelete_block(&d, &alice).await, &d, &dep_id);
    assert_cycle_refused(
        test.batch_restore_cards(&board_id, std::slice::from_ref(&d), &alice)
            .await,
        &d,
        &dep_id,
    );
    let live = ids_in(&test, "blocks", &board_id).await;
    assert!(live.contains(&c) && !live.contains(&d), "{live:?}");

    // A card that names no card before it is in no cycle, however many name it: it
    // comes back alone and in a batch, where the check passes the relation by.
    let first = card(&test, &board_id, "first", &alice).await;
    depends(&test, &c, &dep_id, &first, &alice).await;
    test.delete_block(&first, &alice)
        .await
        .expect("first is deleted");
    test.undelete_block(&first, &alice)
        .await
        .expect("first names no card before it");
    test.delete_block(&first, &alice)
        .await
        .expect("first is deleted again");
    test.batch_restore_cards(&board_id, std::slice::from_ref(&first), &alice)
        .await
        .expect("first comes back in a batch");
    test.teardown().await;
}

/// A Gantt view in the trash makes no relation active, so a cycle may be written
/// meanwhile; the view does not come back into it, and does once the cycle is gone.
#[tokio::test]
async fn a_gantt_view_does_not_come_back_onto_a_dependency_cycle() {
    let test = common::setup().await;
    let alice = common::user(&test, "alice").await;
    let (board_id, dep_id, view_id) = board_with_dependencies(&test, &alice).await;
    test.delete_block(&view_id, &alice)
        .await
        .expect("the view is deleted");
    let e = card(&test, &board_id, "e", &alice).await;
    let f = card(&test, &board_id, "f", &alice).await;
    depends(&test, &e, &dep_id, &f, &alice).await;
    depends(&test, &f, &dep_id, &e, &alice).await;

    assert_cycle_refused(
        test.undelete_block(&view_id, &alice).await,
        &view_id,
        &dep_id,
    );
    assert!(
        ids_in(&test, "deleted_blocks", &board_id)
            .await
            .contains(&view_id)
    );

    let mut deleted = JsonMap::new();
    deleted.insert(dep_id.clone(), json!([]));
    test.patch_block(
        &f,
        &BlockPatch {
            property_changes: PropertyChanges {
                updated: deleted,
                deleted: Vec::new(),
            },
            ..BlockPatch::default()
        },
        &alice,
    )
    .await
    .expect("f depends on nothing");
    test.undelete_block(&view_id, &alice)
        .await
        .expect("the view comes back once there is no cycle");
    test.teardown().await;
}
