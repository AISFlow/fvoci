//! Cards that repeat through the API: only a board with a rule of done and a due date
//! property lets a card repeat (`recurrence_needs_board_rules`), and the write that
//! completes one answers the card naming its next one, which is on the board and is
//! told of to whoever listens.

use fvoci_model::Card;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::board_broadcasts::WorkspaceSocket;
use crate::cards::cards_path;
use crate::common::{Client, Setup, TEST_WORKSPACE_ID, TEST_WS};

/// The property of the rule of done, and its options.
pub(crate) const STATUS: &str = "status";
/// The due date property.
pub(crate) const DUE: &str = "due";

/// How a card repeats every week from its due date.
pub(crate) fn weekly() -> Value {
    json!({"every": 1, "unit": "week", "anchor": "due"})
}

/// How the next card of one due on the 15th of January 2099 that repeats weekly does:
/// counted from that due date, the first of its chain.
fn weekly_from_the_15th() -> Value {
    json!({"every": 1, "unit": "week", "anchor": "due", "from": "2099-01-15"})
}

/// A board of the test workspace with a status (`todo`, `done`) and a due date, `done`
/// its rule of done and `due` the due date it names: its cards may repeat.
pub(crate) async fn chores(client: &Client) -> String {
    chores_ruled(
        client,
        Some(json!({"propertyId": STATUS, "optionIds": ["done"]})),
    )
    .await
}

/// The same board, `done_when` its rule of done; with one, it names `due` as its due date.
async fn chores_ruled(client: &Client, done_when: Option<Value>) -> String {
    let mut board = json!({
        "workspaceId": TEST_WORKSPACE_ID, "visibility": "private", "title": "Chores",
        "cardProperties": [
            {"id": STATUS, "name": "Status", "type": "select", "options": [
                {"id": "todo", "label": "Todo"}, {"id": "done", "label": "Done"},
            ]},
            {"id": DUE, "name": "Due", "type": "date", "options": []},
        ],
    });
    if let Some(rule) = done_when {
        board["doneWhen"] = rule;
        board["dueDatePropertyId"] = json!(DUE);
    }
    let made: Value = client
        .post(&format!("{TEST_WS}/boards"), &board)
        .await
        .created_json();
    made["id"].as_str().expect("an identifier").to_owned()
}

fn card_path(card_id: &str) -> String {
    format!("{TEST_WS}/cards/{card_id}")
}

#[tokio::test]
async fn a_card_repeats_only_where_the_board_has_the_rules_for_it() {
    let th = Setup::native().start().await.init_basic().await;
    let bare = chores_ruled(&th.client, None).await;
    let refused = th
        .client
        .post(
            &cards_path(&bare),
            &json!({"title": "sweep", "recurrence": weekly()}),
        )
        .await;
    refused.check_status(StatusCode::BAD_REQUEST);
    let problem: Value = refused.json();
    assert_eq!(
        problem["reason"], "recurrence_needs_board_rules",
        "{problem}"
    );
    assert_eq!(problem["errors"][0]["pointer"], "/recurrence", "{problem}");
    let card: Card = th
        .client
        .post(&cards_path(&bare), &json!({"title": "sweep"}))
        .await
        .created_json();
    th.client
        .patch(&card_path(&card.id), &json!({"recurrence": weekly()}))
        .await
        .check_status(StatusCode::BAD_REQUEST);
    th.client
        .post(
            &cards_path(&bare),
            &json!({"title": "sweep", "recurrence": {"every": 0, "unit": "day", "anchor": "due"}}),
        )
        .await
        .check_status(StatusCode::BAD_REQUEST);
    th.teardown().await;
}

#[tokio::test]
async fn completing_a_card_that_repeats_makes_and_announces_the_next() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = chores(&th.client).await;
    let card: Card = th
        .client
        .post(
            &cards_path(&board_id),
            &json!({"title": "water", "recurrence": weekly(),
                    "properties": {STATUS: "todo", DUE: {"from": "2099-01-15"}}}),
        )
        .await
        .created_json();
    assert_eq!(
        serde_json::to_value(card.recurrence).expect("JSON"),
        weekly()
    );
    let me = th.client.me().await.id;
    let mut socket = WorkspaceSocket::subscribe(&th, &th.client, TEST_WORKSPACE_ID, &me).await;

    let completed: Value = th
        .client
        .patch(
            &card_path(&card.id),
            &json!({"updatedProperties": {STATUS: "done"}}),
        )
        .await
        .ok_json();
    let next_id = completed["recurredTo"]
        .as_str()
        .expect("the completed card names the next")
        .to_owned();
    assert_eq!(completed.get("recurrence"), None, "{completed}");
    socket.expect("blockChanged", "/block/id", &card.id).await;
    let told = socket.expect("blockChanged", "/block/id", &next_id).await;
    assert_eq!(told["block"]["title"], "water", "{told}");

    let next: Value = th.client.get(&card_path(&next_id)).await.ok_json();
    assert_eq!(next["recurrence"], weekly_from_the_15th(), "{next}");
    assert_eq!(
        next["properties"],
        json!({STATUS: "todo", DUE: {"from": "2099-01-22"}}),
        "{next}"
    );
    // Undone, it repeats again; the next card is the client's to take away.
    let undone: Value = th
        .client
        .patch(
            &card_path(&card.id),
            &json!({"updatedProperties": {STATUS: "todo"}, "recurrence": weekly()}),
        )
        .await
        .ok_json();
    assert_eq!(undone.get("recurredTo"), None, "{undone}");
    assert_eq!(undone["recurrence"], weekly(), "{undone}");
    th.teardown().await;
}

#[tokio::test]
async fn completing_cards_that_repeat_at_once_tells_of_each_next_after_them() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = chores(&th.client).await;
    let mut cards = Vec::new();
    for title in ["water", "feed"] {
        let card: Card = th
            .client
            .post(
                &cards_path(&board_id),
                &json!({"title": title, "recurrence": weekly(),
                        "properties": {STATUS: "todo", DUE: {"from": "2099-01-15"}}}),
            )
            .await
            .created_json();
        cards.push(card.id);
    }
    let me = th.client.me().await.id;
    let mut socket = WorkspaceSocket::subscribe(&th, &th.client, TEST_WORKSPACE_ID, &me).await;

    let completed: Vec<Value> = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{board_id}/cards/batch-patch"),
            &json!({"cardIds": cards, "updatedProperties": {STATUS: "done"}}),
        )
        .await
        .ok_json();
    let next: Vec<String> = completed
        .iter()
        .map(|card| {
            assert_eq!(card.get("recurrence"), None, "{card}");
            card["recurredTo"]
                .as_str()
                .expect("each completed card names its next")
                .to_owned()
        })
        .collect();
    // The completed cards, then their next cards, in the order of the batch.
    for id in cards.iter().chain(&next) {
        socket.expect("blockChanged", "/block/id", id).await;
    }
    for id in &next {
        let made: Value = th.client.get(&card_path(id)).await.ok_json();
        assert_eq!(made["recurrence"], weekly_from_the_15th(), "{made}");
        assert_eq!(
            made["properties"][DUE],
            json!({"from": "2099-01-22"}),
            "{made}"
        );
    }
    th.teardown().await;
}

async fn assigned_recurring_board(client: &Client) -> String {
    let board: Value = client
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({
                "workspaceId": TEST_WORKSPACE_ID,
                "visibility": "private",
                "title": "Recurring Ops",
                "dueDatePropertyId": DUE,
                "doneWhen": {"propertyId": STATUS, "optionIds": ["done"]},
                "cardProperties": [
                    {"id": STATUS, "name": "Status", "type": "select", "options": [
                        {"id": "todo", "label": "Todo"},
                        {"id": "done", "label": "Done"}
                    ]},
                    {"id": DUE, "name": "Due", "type": "date", "options": []},
                    {"id": "owner", "name": "Owner", "type": "person", "options": []}
                ]
            }),
        )
        .await
        .created_json();
    board["id"].as_str().expect("board id").to_owned()
}

#[tokio::test]
async fn recurrence_validation_and_advance_due_and_today_integration() {
    let th = Setup::native().start().await.init_basic().await;
    let me = th.client.me().await.id;
    let board_id = assigned_recurring_board(&th.client).await;

    // Invalid rules rejected with 400.
    for bad in [
        json!({"every": 1, "unit": "month", "anchor": "due", "byWeekday": ["mon"]}),
        json!({"every": 1, "unit": "week", "anchor": "due", "byWeekday": ["mon", "mon"]}),
        json!({"every": 1, "unit": "day", "anchor": "due", "until": "2026-02-30"}),
        json!({"every": 1, "unit": "day", "anchor": "due", "from": "2026-05-10", "until": "2026-05-09"}),
    ] {
        th.client
            .post(
                &cards_path(&board_id),
                &json!({"title": "bad", "recurrence": bad}),
            )
            .await
            .check_status(StatusCode::BAD_REQUEST);
    }

    let today_utc = fvoci_model::day_at(
        fvoci_server::auth::now_millis(),
        &fvoci_model::TimeZone::default(),
    )
    .expect("today");
    let rule = json!({
        "every": 2,
        "unit": "week",
        "anchor": "due",
        "byWeekday": ["mon", "fri"],
        "mode": "advance_due"
    });
    let card: Value = th
        .client
        .post(
            &cards_path(&board_id),
            &json!({
                "title": "biweekly sync",
                "recurrence": rule,
                "properties": {STATUS: "todo", DUE: {"from": today_utc}, "owner": me}
            }),
        )
        .await
        .created_json();
    let card_id = card["id"].as_str().expect("card id").to_owned();

    let today_resp: Value = th.client.get("/users/me/today").await.ok_json();
    let today_card = today_resp["cards"]
        .as_array()
        .expect("cards array")
        .iter()
        .find(|item| item["cardId"] == card_id)
        .expect("recurring card present in Today");
    assert_eq!(today_card["recurrence"]["every"], 2);
    assert_eq!(today_card["recurrence"]["byWeekday"], json!(["mon", "fri"]));
    assert_eq!(today_card["recurrence"]["mode"], "advance_due");

    let updated: Value = th
        .client
        .patch(
            &card_path(&card_id),
            &json!({"updatedProperties": {STATUS: "done"}}),
        )
        .await
        .ok_json();
    assert_eq!(updated["id"], card_id);
    assert_eq!(updated["properties"][STATUS], "todo");
    assert_eq!(updated.get("recurredTo"), None);
    let next_from = updated["properties"][DUE]["from"]
        .as_str()
        .expect("advanced due date");
    assert!(next_from > today_utc.as_str(), "got {next_from}");
    let all_cards: Value = th
        .client
        .get(&format!("{TEST_WS}/boards/{board_id}/cards"))
        .await
        .ok_json();
    assert_eq!(all_cards.as_array().expect("cards").len(), 1);
    th.teardown().await;
}

/// A card due today that advances itself, with a checked task in its body.
async fn advancing_card(client: &Client, board_id: &str, due: &str) -> Card {
    client
        .post(
            &cards_path(board_id),
            &json!({
                "title": "monthly closing",
                "body": {"type": "doc", "content": [
                    {"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": true},
                        "content": [{"type": "paragraph", "content": [{"type": "text", "text": "reconcile"}]}]}]}
                ]},
                "recurrence": {"every": 1, "unit": "month", "anchor": "due", "mode": "advance_due"},
                "properties": {STATUS: "todo", DUE: {"from": due}}
            }),
        )
        .await
        .created_json()
}

/// Two clients complete the same occurrence of a card that advances itself, each with
/// the `readAt` it read: one advances it, the other is refused, and the card is advanced
/// by one step.
#[tokio::test]
async fn completing_one_occurrence_twice_at_once_advances_the_card_once() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let path = card_path(&card.id);
    let completion = json!({"updatedProperties": {STATUS: "done"}, "readAt": card.updated_at});
    let (first, second) = tokio::join!(
        th.client.patch(&path, &completion),
        th.client.patch(&path, &completion)
    );
    let mut statuses = [first.status.as_u16(), second.status.as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let read: Value = th.client.get(&path).await.ok_json();
    assert_eq!(
        read["properties"][DUE],
        json!({"from": "2099-02-28"}),
        "one step"
    );
    assert_eq!(read["properties"][STATUS], "todo");
    th.teardown().await;
}

/// A rule whose optional members are sent as `null`, as the input schema of the agents'
/// `save_card` lets them, is read as one that leaves them out, through the routes and
/// through the agents' tool.
#[tokio::test]
async fn a_rule_with_null_members_is_one_without_them() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let rule = json!({
        "every": 1, "unit": "week", "anchor": "due",
        "byWeekday": null, "until": null, "mode": null
    });
    let made: Value = th
        .client
        .post(
            &cards_path(&board_id),
            &json!({"title": "nulls", "recurrence": rule, "properties": {DUE: {"from": "2026-01-15"}}}),
        )
        .await
        .created_json();
    assert_eq!(made["recurrence"], weekly());
    let card_id = made["id"].as_str().expect("an id");
    let changed: Value = th
        .client
        .patch(&card_path(card_id), &json!({"recurrence": rule}))
        .await
        .ok_json();
    assert_eq!(changed["recurrence"], weekly());

    let agent = crate::mcp::agent_of(&th, &th.client, "write", &[TEST_WORKSPACE_ID]).await;
    let saved = crate::mcp::called(
        &agent,
        "save_card",
        &json!({
            "workspaceId": TEST_WORKSPACE_ID, "boardId": board_id, "title": "agent nulls",
            "properties": {DUE: {"from": "2026-01-15"}}, "recurrence": rule
        }),
    )
    .await;
    assert_eq!(saved["recurrence"], weekly(), "{saved}");
    th.teardown().await;
}

/// `readAt` of a batch or a move: the card's `updatedAt`, by its identifier.
fn read_at_of(card: &Card) -> Value {
    json!({ card.id.clone(): card.updated_at })
}

/// Two clients complete the same occurrence of a card that advances itself in batches
/// of cards, each with the `readAt` it read: one advances it, the other is refused, and
/// the card is advanced by one step. A `readAt` of a card the batch does not name is
/// refused.
#[tokio::test]
async fn completing_one_occurrence_twice_at_once_in_batches_advances_the_card_once() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let batch = format!("{TEST_WS}/boards/{board_id}/cards/batch-patch");
    let completion = json!({
        "cardIds": [card.id], "updatedProperties": {STATUS: "done"}, "readAt": read_at_of(&card)
    });
    let (first, second) = tokio::join!(
        th.client.post(&batch, &completion),
        th.client.post(&batch, &completion)
    );
    let mut statuses = [first.status.as_u16(), second.status.as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let read: Card = th.client.get(&card_path(&card.id)).await.ok_json();
    assert_eq!(
        read.properties[DUE],
        json!({"from": "2099-02-28"}),
        "one step"
    );
    assert_eq!(read.properties[STATUS], "todo");

    let other = advancing_card(&th.client, &board_id, "2099-01-31").await;
    th.client
        .post(
            &batch,
            &json!({
                "cardIds": [card.id], "updatedProperties": {STATUS: "done"},
                "readAt": read_at_of(&other)
            }),
        )
        .await
        .check_status(StatusCode::BAD_REQUEST);
    th.teardown().await;
}

/// Two clients move the same occurrence of a card that advances itself to the column
/// of done, each with the `readAt` it read: one advances it, the other is refused. A
/// `readAt` of a card the move does not name is refused.
#[tokio::test]
async fn moving_one_occurrence_to_done_twice_at_once_advances_the_card_once() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let view_id = crate::card_moves::view_of(&th.client, &board_id).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let moves = format!("{TEST_WS}/boards/{board_id}/views/{view_id}/card-moves");
    let to_done = |read_at: Value| {
        json!({
            "cardIds": [card.id], "groupPropertyId": STATUS, "groupValue": "done",
            "readAt": read_at
        })
    };
    let completion = to_done(read_at_of(&card));
    let (first, second) = tokio::join!(
        th.client.post(&moves, &completion),
        th.client.post(&moves, &completion)
    );
    let mut statuses = [first.status.as_u16(), second.status.as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let read: Card = th.client.get(&card_path(&card.id)).await.ok_json();
    assert_eq!(
        read.properties[DUE],
        json!({"from": "2099-02-28"}),
        "one step"
    );

    let other = advancing_card(&th.client, &board_id, "2099-01-31").await;
    th.client
        .post(&moves, &to_done(read_at_of(&other)))
        .await
        .check_status(StatusCode::BAD_REQUEST);
    th.teardown().await;
}

/// A value of a card that advances itself changed while its body is open, which does
/// not complete it: the card is written around its document all the same, which keeps
/// its body; its room is not told to load it again, and its editors go on.
#[tokio::test]
async fn a_value_changed_under_the_open_body_of_a_card_that_advances_itself_leaves_its_editors_be()
{
    use fvoci_server::collab::DocChange;

    use crate::collab::{editing_app, joined, told};

    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let e = editing_app(&th).await;
    let collab = e.app.collab();
    let mut events = collab.subscribe();
    let (editor, epoch) = joined(collab, &e.app, &card.id, 101).await;
    collab
        .take(
            &e.app,
            &card.id,
            epoch,
            &e.user1,
            &editor.append_paragraph("typed"),
        )
        .await
        .expect("taken");

    let owned: Card = th
        .client
        .patch(
            &card_path(&card.id),
            &json!({"updatedProperties": {"owner": e.user1}}),
        )
        .await
        .ok_json();
    assert_eq!(owned.properties[DUE], json!({"from": "2099-01-31"}));
    assert!(
        !told(&mut events, &card.id, DocChange::Replaced),
        "the room is not told to load its body again"
    );
    collab
        .take(
            &e.app,
            &card.id,
            epoch,
            &e.user1,
            &editor.append_paragraph("more"),
        )
        .await
        .expect("the editor is still in step");
    th.teardown().await;
}

/// How a test completes a card that advances itself.
#[derive(Clone, Copy)]
enum Completion {
    /// `patchCard`.
    Patch,
    /// A batch of cards (`batch-patch`).
    Batch,
    /// A move to the column of done of a view (`card-moves`).
    Move,
}

/// A completion that advances a card in place while its body is open, sent `how` with
/// the `readAt` read before its editors typed: what they typed is written to the card
/// first, and is not taken for a change since the writer read it; the body is then
/// written whole with its tasks unchecked, the room is told to load it again, and an
/// editor that does finds both.
async fn completes_around_its_open_document(how: Completion) {
    use fvoci_server::collab::DocChange;

    use crate::collab::{body_of, editing_app, joined, told};

    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let e = editing_app(&th).await;
    let collab = e.app.collab();
    let mut events = collab.subscribe();
    let (editor, epoch) = joined(collab, &e.app, &card.id, 101).await;
    collab
        .take(
            &e.app,
            &card.id,
            epoch,
            &e.user1,
            &editor.append_paragraph("typed"),
        )
        .await
        .expect("taken");

    let answer = match how {
        Completion::Patch => {
            th.client
                .patch(
                    &card_path(&card.id),
                    &json!({"updatedProperties": {STATUS: "done"}, "readAt": card.updated_at}),
                )
                .await
        }
        Completion::Batch => {
            th.client
                .post(
                    &format!("{TEST_WS}/boards/{board_id}/cards/batch-patch"),
                    &json!({
                        "cardIds": [card.id], "updatedProperties": {STATUS: "done"},
                        "readAt": read_at_of(&card)
                    }),
                )
                .await
        }
        Completion::Move => {
            let view_id = crate::card_moves::view_of(&th.client, &board_id).await;
            th.client
                .post(
                    &format!("{TEST_WS}/boards/{board_id}/views/{view_id}/card-moves"),
                    &json!({
                        "cardIds": [card.id], "groupPropertyId": STATUS, "groupValue": "done",
                        "readAt": read_at_of(&card)
                    }),
                )
                .await
        }
    };
    answer.check_status(StatusCode::OK);
    assert!(
        told(&mut events, &card.id, DocChange::Replaced),
        "the room is told"
    );
    let done: Card = th.client.get(&card_path(&card.id)).await.ok_json();
    assert_eq!(
        done.properties[DUE],
        json!({"from": "2099-02-28"}),
        "advanced one step"
    );
    let body = body_of(&done).expect("a body");
    let text = body.to_string();
    assert!(text.contains("typed"), "what was typed is kept: {text}");
    assert!(
        text.contains(r#""checked":false"#) && !text.contains(r#""checked":true"#),
        "the tasks are unchecked: {text}"
    );
    let (again, _) = joined(collab, &e.app, &card.id, 102).await;
    assert_eq!(
        again.body().map(|body| body.document().clone()),
        Some(body),
        "an editor that loads it again finds the body written"
    );
    th.teardown().await;
}

#[tokio::test]
async fn completing_a_card_that_advances_itself_writes_around_its_open_document() {
    completes_around_its_open_document(Completion::Patch).await;
}

#[tokio::test]
async fn completing_a_card_that_advances_itself_in_a_batch_writes_around_its_open_document() {
    completes_around_its_open_document(Completion::Batch).await;
}

#[tokio::test]
async fn moving_a_card_that_advances_itself_to_done_writes_around_its_open_document() {
    completes_around_its_open_document(Completion::Move).await;
}

/// The path of the board's set back of cards (`revertCards`).
fn revert_path(board_id: &str) -> String {
    format!("{TEST_WS}/boards/{board_id}/cards/batch-revert")
}

/// The undo of a completion that advanced a card in place, sent as the web app sends it:
/// its values and due date before, and its task items asked back.
fn undoing_the_completion(card: &Card) -> Value {
    json!({"cards": [{
        "cardId": card.id,
        "updatedProperties": {STATUS: "todo", DUE: card.properties[DUE]},
        "restoreTasks": true,
    }]})
}

/// The undo of a completion that advanced a card in place while its body is open gives
/// its task items back, written whole around the room: the room is told to load it
/// again, and an editor that does finds them checked.
#[tokio::test]
async fn undoing_a_completion_checks_its_tasks_again_around_its_open_document() {
    use fvoci_server::collab::DocChange;

    use crate::collab::{body_of, editing_app, joined, told};

    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let e = editing_app(&th).await;
    let collab = e.app.collab();
    let mut events = collab.subscribe();
    let _ = joined(collab, &e.app, &card.id, 101).await;
    let complete = json!({"updatedProperties": {STATUS: "done"}, "readAt": card.updated_at});
    th.client
        .patch(&card_path(&card.id), &complete)
        .await
        .check_status(StatusCode::OK);
    assert!(told(&mut events, &card.id, DocChange::Replaced));

    let reverted: Value = th
        .client
        .post(&revert_path(&board_id), &undoing_the_completion(&card))
        .await
        .ok_json();
    assert_eq!(reverted["tasksNotRestored"], json!([]), "{reverted}");
    assert!(
        told(&mut events, &card.id, DocChange::Replaced),
        "the room is told"
    );
    assert_eq!(reverted["cards"][0]["tasksDone"], json!(1), "{reverted}");
    let undone: Card = th.client.get(&card_path(&card.id)).await.ok_json();
    assert_eq!(undone.properties[DUE], json!({"from": "2099-01-31"}));
    assert_eq!(
        body_of(&undone),
        body_of(&card),
        "the tasks are checked again"
    );
    let (again, _) = joined(collab, &e.app, &card.id, 102).await;
    assert_eq!(
        again.body().map(|body| body.document().clone()),
        body_of(&card),
        "an editor that loads it again finds them"
    );
    th.teardown().await;
}

/// What was typed in the body of a card after a completion advanced it stays when the
/// completion is undone: its task items are not given back, the card is named among
/// those whose were not, and its values come back all the same.
#[tokio::test]
async fn undoing_a_completion_keeps_what_was_typed_since() {
    use crate::collab::{body_of, editing_app, joined};

    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
    let complete = json!({"updatedProperties": {STATUS: "done"}, "readAt": card.updated_at});
    th.client
        .patch(&card_path(&card.id), &complete)
        .await
        .check_status(StatusCode::OK);
    let e = editing_app(&th).await;
    let collab = e.app.collab();
    let (editor, epoch) = joined(collab, &e.app, &card.id, 103).await;
    collab
        .take(
            &e.app,
            &card.id,
            epoch,
            &e.user1,
            &editor.append_paragraph("since"),
        )
        .await
        .expect("taken");

    let reverted: Value = th
        .client
        .post(&revert_path(&board_id), &undoing_the_completion(&card))
        .await
        .ok_json();
    assert_eq!(reverted["tasksNotRestored"], json!([card.id]), "{reverted}");
    let undone: Card = th.client.get(&card_path(&card.id)).await.ok_json();
    assert_eq!(undone.properties[STATUS], json!("todo"));
    assert_eq!(undone.properties[DUE], json!({"from": "2099-01-31"}));
    let text = body_of(&undone).expect("a body").to_string();
    assert!(text.contains("since"), "what was typed stays: {text}");
    assert!(
        !text.contains(r#""checked":true"#),
        "the tasks stay unchecked: {text}"
    );
    th.teardown().await;
}

/// The undo of the completion of a card's last occurrence, which took its rule away,
/// gives the rule back, the first date of its chain with it (the card was advanced
/// before, so it is not its due date); a rule given back comes alone, not with a next
/// card to take back; completing the card again ends the series again.
#[tokio::test]
async fn undoing_the_completion_of_the_last_occurrence_gives_the_rule_back() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let card: Card = th
        .client
        .post(
            &cards_path(&board_id),
            &json!({
                "title": "closing",
                "recurrence": {
                    "every": 1, "unit": "month", "anchor": "due",
                    "until": "2099-03-15", "mode": "advance_due",
                },
                "properties": {STATUS: "todo", DUE: {"from": "2099-01-31"}}
            }),
        )
        .await
        .created_json();
    let complete = |read_at: i64| json!({"updatedProperties": {STATUS: "done"}, "readAt": read_at});
    let advanced: Value = th
        .client
        .patch(&card_path(&card.id), &complete(card.updated_at))
        .await
        .ok_json();
    assert_eq!(advanced["properties"][DUE], json!({"from": "2099-02-28"}));
    let rule = advanced["recurrence"].clone();
    assert_eq!(rule["from"], json!("2099-01-31"), "{advanced}");
    let updated_at = advanced["updatedAt"].as_i64().expect("a time");
    let done: Value = th
        .client
        .patch(&card_path(&card.id), &complete(updated_at))
        .await
        .ok_json();
    assert_eq!(done["recurrence"], Value::Null, "the series ends: {done}");

    let both = json!({"cards": [{
        "cardId": card.id, "recurrence": rule,
        "takeBackNext": {"nextId": card.id, "recurrence": rule},
    }]});
    th.client
        .post(&revert_path(&board_id), &both)
        .await
        .check_bad_request();
    let undo = json!({"cards": [{
        "cardId": card.id, "updatedProperties": {STATUS: "todo"}, "recurrence": rule,
    }]});
    let reverted: Value = th
        .client
        .post(&revert_path(&board_id), &undo)
        .await
        .ok_json();
    assert_eq!(reverted["cards"][0]["recurrence"], rule, "{reverted}");
    let undone: Card = th.client.get(&card_path(&card.id)).await.ok_json();
    assert_eq!(undone.properties[STATUS], json!("todo"));
    assert_eq!(undone.properties[DUE], json!({"from": "2099-02-28"}));

    let redone: Value = th
        .client
        .patch(&card_path(&card.id), &complete(undone.updated_at))
        .await
        .ok_json();
    assert_eq!(redone["properties"][STATUS], json!("done"), "{redone}");
    assert_eq!(
        redone["recurrence"],
        Value::Null,
        "the series ends again: {redone}"
    );
    th.teardown().await;
}

/// The undo of reopening a done card that advances its own due date sets it back to
/// done as it was: no completion of it, so its due date stays, its rule with its chain,
/// and its body's task items stay checked (the body is not written at all, so nothing
/// is written past the documents its editors may have open).
#[tokio::test]
async fn undoing_the_reopening_of_a_done_card_that_advances_itself_sets_it_back_as_it_was() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let task = |checked: bool| {
        json!({"type": "doc", "content": [
            {"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": checked},
                "content": [{"type": "paragraph", "content": [{"type": "text", "text": "reconcile"}]}]}]}
        ]})
    };
    let done: Card = th
        .client
        .post(
            &cards_path(&board_id),
            &json!({
                "title": "closed books",
                "body": task(true),
                "recurrence": {"every": 1, "unit": "month", "anchor": "due", "mode": "advance_due"},
                "properties": {STATUS: "done", DUE: {"from": "2099-01-31"}}
            }),
        )
        .await
        .created_json();
    let rule = done.recurrence.clone();
    assert!(rule.is_some(), "a done card keeps its rule: {done:?}");
    let reopened: Card = th
        .client
        .patch(
            &card_path(&done.id),
            &json!({"updatedProperties": {STATUS: "todo"}}),
        )
        .await
        .ok_json();
    assert_eq!(reopened.properties[STATUS], json!("todo"));
    assert_eq!(reopened.properties[DUE], json!({"from": "2099-01-31"}));

    let undo = json!({"cards": [{"cardId": done.id, "updatedProperties": {STATUS: "done"}}]});
    let reverted: Value = th
        .client
        .post(&revert_path(&board_id), &undo)
        .await
        .ok_json();
    assert_eq!(
        reverted["cards"][0]["properties"][STATUS],
        json!("done"),
        "{reverted}"
    );
    let undone: Card = th.client.get(&card_path(&done.id)).await.ok_json();
    assert_eq!(
        undone.properties[STATUS],
        json!("done"),
        "done again, not advanced"
    );
    assert_eq!(
        undone.properties[DUE],
        json!({"from": "2099-01-31"}),
        "the due date stays"
    );
    assert_eq!(undone.recurrence, rule, "the rule stays, its chain with it");
    let body = crate::collab::body_of(&undone).expect("a body").to_string();
    assert!(
        body.contains(r#""checked":true"#),
        "the task items stay checked: {body}"
    );
    assert_eq!(
        crate::collab::body_of(&undone),
        crate::collab::body_of(&done),
        "the body is not written"
    );
    th.teardown().await;
}

/// A revert that sets a card that advances its own due date back to done and moves its
/// due date settles its chain as one write of both would: a date off the chain the card
/// repeats on starts the chain anew from it, a date on the chain keeps it. Its next
/// completion counts from the chain so settled.
#[tokio::test]
async fn setting_a_card_back_to_done_on_another_due_date_settles_its_chain() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = assigned_recurring_board(&th.client).await;
    let status = |value: &str| json!({"updatedProperties": {STATUS: value}});
    for (due, from, next) in [
        ("2099-02-10", None, "2099-03-10"),
        ("2099-03-31", Some("2099-01-31"), "2099-04-30"),
    ] {
        let card = advancing_card(&th.client, &board_id, "2099-01-31").await;
        let advanced: Value = th
            .client
            .patch(&card_path(&card.id), &status("done"))
            .await
            .ok_json();
        assert_eq!(advanced["properties"][DUE], json!({"from": "2099-02-28"}));
        assert_eq!(
            advanced["recurrence"]["from"],
            json!("2099-01-31"),
            "{advanced}"
        );

        let revert = json!({"cards": [{"cardId": card.id,
            "updatedProperties": {STATUS: "done", DUE: {"from": due}}}]});
        let reverted: Value = th
            .client
            .post(&revert_path(&board_id), &revert)
            .await
            .ok_json();
        let set_back = &reverted["cards"][0];
        assert_eq!(set_back["properties"][STATUS], json!("done"), "{reverted}");
        assert_eq!(
            set_back["properties"][DUE],
            json!({"from": due}),
            "done, not advanced: {reverted}"
        );
        assert_eq!(
            set_back["recurrence"].get("from").and_then(Value::as_str),
            from,
            "the chain settled for {due}: {reverted}"
        );

        let _: Value = th
            .client
            .patch(&card_path(&card.id), &status("todo"))
            .await
            .ok_json();
        let completed: Value = th
            .client
            .patch(&card_path(&card.id), &status("done"))
            .await
            .ok_json();
        assert_eq!(
            completed["properties"][DUE],
            json!({"from": next}),
            "{completed}"
        );
    }
    th.teardown().await;
}

/// Setting back to done a card that makes its next card (`spawn_next`) completes it, and
/// the revert tells of the next card made after the cards, as a write that completes it
/// does: in a batch with a card that advances itself, placed again (`order`) or not.
#[tokio::test]
async fn setting_cards_back_to_done_tells_of_the_next_cards_they_make() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = chores(&th.client).await;
    let me = th.client.me().await.id;
    let advancing = json!({"every": 1, "unit": "month", "anchor": "due", "mode": "advance_due"});
    for placed in [false, true] {
        // A done card holds a rule where it was given one done: made so, then reopened.
        let mut cards = Vec::new();
        for (title, rule) in [("water", weekly()), ("close", advancing.clone())] {
            let card: Card = th
                .client
                .post(
                    &cards_path(&board_id),
                    &json!({"title": title, "recurrence": rule,
                            "properties": {STATUS: "done", DUE: {"from": "2099-01-15"}}}),
                )
                .await
                .created_json();
            let reopened: Value = th
                .client
                .patch(
                    &card_path(&card.id),
                    &json!({"updatedProperties": {STATUS: "todo"}}),
                )
                .await
                .ok_json();
            assert_eq!(reopened.get("recurredTo"), None, "{reopened}");
            cards.push(reopened);
        }
        let mut socket = WorkspaceSocket::subscribe(&th, &th.client, TEST_WORKSPACE_ID, &me).await;

        let items: Vec<Value> = cards
            .iter()
            .map(|card| {
                let mut item = json!({"cardId": card["id"], "updatedProperties": {STATUS: "done"}});
                if placed {
                    item["order"] = card["order"].clone();
                }
                item
            })
            .collect();
        let reverted: Value = th
            .client
            .post(&revert_path(&board_id), &json!({"cards": items}))
            .await
            .ok_json();
        let next_id = reverted["cards"][0]["recurredTo"]
            .as_str()
            .expect("the card that makes its next names it")
            .to_owned();
        assert_eq!(
            reverted["cards"][1].get("recurredTo"),
            None,
            "the card that advances itself makes none: {reverted}"
        );
        // The cards set back, then the next card made.
        for card in &cards {
            let id = card["id"].as_str().expect("an identifier");
            socket.expect("blockChanged", "/block/id", id).await;
        }
        let told = socket.expect("blockChanged", "/block/id", &next_id).await;
        assert_eq!(told["block"]["title"], "water", "{told}");
        let made: Value = th.client.get(&card_path(&next_id)).await.ok_json();
        assert_eq!(
            made["properties"][DUE],
            json!({"from": "2099-01-22"}),
            "{made}"
        );
    }
    th.teardown().await;
}
