//! Cards moved in a view of a board (`moveCardsInView`) where the move may complete
//! them: the board has a rule of done, and the view groups by its property. What is
//! not a card of the board is refused alike, whatever it is, by the store under the
//! board's lock; a card that repeats makes its next one, told of after it.

use fvoci_model::{Block, BlockType, Card, ContainerVisibility, new_id};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::board_broadcasts::WorkspaceSocket;
use crate::card_recurrence::{DUE, STATUS, chores, weekly};
use crate::cards::cards_path;
use crate::common::{
    ApiResponse, Client, HIDDEN_WORKSPACE_ID, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer,
    UNKNOWN_ID,
};

/// A view of the board, made by `client`.
pub(crate) async fn view_of(client: &Client, board_id: &str) -> String {
    let made: Value = client
        .post(
            &format!("{TEST_WS}/boards/{board_id}/views"),
            &json!({"title": "Kanban", "viewType": "board"}),
        )
        .await
        .created_json();
    made["view"]["id"]
        .as_str()
        .expect("the view's identifier")
        .to_owned()
}

/// A card of the board, made by `client`.
async fn card_on(client: &Client, board_id: &str, card: &Value) -> Card {
    client
        .post(&cards_path(board_id), card)
        .await
        .created_json()
}

/// `client` moves `card_ids` in the view to the column of done of the board.
async fn move_to_done(
    client: &Client,
    board_id: &str,
    view_id: &str,
    card_ids: &[String],
) -> ApiResponse {
    client
        .post(
            &format!("{TEST_WS}/boards/{board_id}/views/{view_id}/card-moves"),
            &json!({
                "cardIds": card_ids, "afterCardId": "",
                "groupPropertyId": STATUS, "groupValue": "done",
            }),
        )
        .await
}

/// A card of a board in the workspace nobody of the test is let into, by somebody who
/// works there.
async fn card_of_a_hidden_workspace(ts: &TestServer) -> String {
    let maker = ts.stranger_in(HIDDEN_WORKSPACE_ID).await;
    let mut board = fvoci_model::Container {
        id: new_id(),
        workspace_id: HIDDEN_WORKSPACE_ID.to_owned(),
        visibility: ContainerVisibility::Open,
        ..fvoci_model::Container::default()
    };
    ts.app
        .store()
        .insert_container_with_admin(&mut board, &maker)
        .await
        .expect("a board of a workspace the users are not in");
    let mut card = Block {
        id: new_id(),
        container_id: board.id.clone(),
        block_type: BlockType::Card,
        title: "elsewhere".to_owned(),
        ..Block::default()
    };
    ts.app
        .store()
        .insert_block(&mut card, &maker)
        .await
        .expect("a card of that board");
    card.id
}

/// A card that is nowhere, one on a private board of another member of the
/// organization, and one in a workspace the mover is not in are each refused as one
/// that is not on the board: the answer does not tell which of them is there.
#[tokio::test]
async fn card_moves_refuse_what_is_not_on_the_board_alike_whatever_it_is() {
    let ts = Setup::native().start().await.init_basic().await;
    let board_id = chores(&ts.client).await;
    let view_id = view_of(&ts.client, &board_id).await;
    let own = card_on(&ts.client, &board_id, &json!({"title": "own"})).await;

    let theirs_board = chores(&ts.client2).await;
    let theirs = card_on(&ts.client2, &theirs_board, &json!({"title": "theirs"})).await;
    let hidden = card_of_a_hidden_workspace(&ts).await;

    let mut answers = Vec::new();
    for (what, foreign) in [
        ("a card that is nowhere", UNKNOWN_ID.to_owned()),
        ("a card of a private board of another", theirs.id.clone()),
        ("a card of a workspace one is not in", hidden),
    ] {
        let alone = move_to_done(
            &ts.client,
            &board_id,
            &view_id,
            std::slice::from_ref(&foreign),
        )
        .await;
        let with_own =
            move_to_done(&ts.client, &board_id, &view_id, &[own.id.clone(), foreign]).await;
        answers.push((what, alone.problem(), with_own.problem()));
    }
    let (_, first_alone, first_with_own) = &answers[0];
    assert_eq!(first_alone.0, StatusCode::BAD_REQUEST, "{first_alone:?}");
    for (what, alone, with_own) in &answers {
        assert_eq!(alone, first_alone, "{what}, alone");
        assert_eq!(with_own, first_with_own, "{what}, with a card of the board");
    }
    assert_eq!(first_alone, first_with_own, "one answer for all");

    // Nothing moved: the card of the board is not done, nor the other's.
    for (client, card_id) in [(&ts.client, &own.id), (&ts.client2, &theirs.id)] {
        let card: Value = client
            .get(&format!("{TEST_WS}/cards/{card_id}"))
            .await
            .ok_json();
        assert_eq!(card["properties"].get(STATUS), None, "{card}");
    }
    ts.teardown().await;
}

/// More cards than a move takes are refused before any of them is looked for.
#[tokio::test]
async fn card_moves_refuse_more_cards_than_a_batch_at_once() {
    let ts = Setup::native().start().await.init_basic().await;
    let board_id = chores(&ts.client).await;
    let view_id = view_of(&ts.client, &board_id).await;
    let too_many: Vec<String> = (0..=fvoci_model::MAX_CARD_BATCH)
        .map(|_| new_id())
        .collect();
    let refused = move_to_done(&ts.client, &board_id, &view_id, &too_many).await;
    let (status, problem) = refused.problem();
    assert_eq!(status, StatusCode::BAD_REQUEST, "{problem}");
    assert_eq!(problem["errors"][0]["pointer"], "/cardIds", "{problem}");
    ts.teardown().await;
}

/// A card that repeats, dragged to the column of done, makes its next card: the move
/// tells of the card, then of the next card, read as it is told; the view is not
/// written, so not told of.
#[tokio::test]
async fn card_moves_to_done_make_the_next_card_of_one_that_repeats() {
    let ts = Setup::native().start().await.init_basic().await;
    let board_id = chores(&ts.client).await;
    let view_id = view_of(&ts.client, &board_id).await;
    let card = card_on(
        &ts.client,
        &board_id,
        &json!({"title": "water", "recurrence": weekly(),
                "properties": {STATUS: "todo", DUE: {"from": "2099-01-15"}}}),
    )
    .await;
    let me = ts.client.me().await.id;
    let mut socket = WorkspaceSocket::subscribe(&ts, &ts.client, TEST_WORKSPACE_ID, &me).await;

    let moved: Value = move_to_done(
        &ts.client,
        &board_id,
        &view_id,
        std::slice::from_ref(&card.id),
    )
    .await
    .ok_json();
    let completed = &moved["cards"][0];
    assert_eq!(completed["id"], json!(card.id), "{moved}");
    assert_eq!(completed["properties"][STATUS], "done", "{moved}");
    let next_id = completed["recurredTo"]
        .as_str()
        .expect("the completed card names the next")
        .to_owned();
    for id in [&card.id, &next_id] {
        socket.expect("blockChanged", "/block/id", id).await;
    }

    let next: Value = ts
        .client
        .get(&format!("{TEST_WS}/cards/{next_id}"))
        .await
        .ok_json();
    assert_eq!(next["title"], "water", "{next}");
    assert_eq!(
        next["properties"],
        json!({STATUS: "todo", DUE: {"from": "2099-01-22"}}),
        "{next}"
    );
    ts.teardown().await;
}
