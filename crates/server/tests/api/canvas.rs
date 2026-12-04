//! The canvas view of a board through the API: who may write where its cards lie and where
//! it is looked at from (the board's editors, nobody else, and the view is as it was after
//! every refusal), what such a write may hold (a malformed one is 400 and stores nothing),
//! two editors moving cards from one reading of the view (`readAt` tells the second, who
//! reads again and loses no move), and a copied board, whose canvas places the copies of
//! its cards where the cards stood.

use fvoci_model::{ContainerMember, ContainerRole, new_id};
use reqwest::{Method, StatusCode};
use serde_json::{Map, Value, json};

use crate::common::{Client, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer, UNKNOWN_ID};
use crate::references_to::card_of;

fn id(value: &Value) -> String {
    value["id"]
        .as_str()
        .unwrap_or_else(|| panic!("an id in {value}"))
        .to_owned()
}

fn view_path(board: &str, view: &str) -> String {
    format!("{TEST_WS}/boards/{board}/views/{view}")
}

/// A board of the first user with two cards and a canvas view: the board, the view and the
/// two cards.
async fn canvas_board(th: &TestServer, visibility: &str) -> (String, String, String, String) {
    let owner = &th.client;
    let board = owner
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({"visibility": visibility, "title": "Canvas"}),
        )
        .await;
    board.check_created();
    let board = id(&board.value());
    let first = card_of(owner, TEST_WS, &board, "first").await;
    let second = card_of(owner, TEST_WS, &board, "second").await;
    let view = owner
        .post(
            &format!("{TEST_WS}/boards/{board}/views"),
            &json!({"title": "Plane", "viewType": "canvas"}),
        )
        .await;
    view.check_created();
    let view = id(&view.value()["view"]);
    (board, view, first, second)
}

/// The view as its owner reads it.
async fn stored_view(th: &TestServer, board: &str, view: &str) -> Value {
    let read = th.client.get(&view_path(board, view)).await;
    read.check_ok();
    read.value()
}

/// Every way a canvas is written, as `client`: what each was answered.
async fn canvas_writes(
    client: &Client,
    board: &str,
    view: &str,
    card: &str,
) -> Vec<(String, StatusCode)> {
    let path = view_path(board, view);
    let mut answered = Vec::new();
    let writes = [
        (
            "places",
            json!({"updatedFields": {"canvasPositions": {card: {"x": 7, "y": 7}}}}),
        ),
        (
            "viewport",
            json!({"updatedFields": {"canvasViewport": {"x": 1, "y": 2, "zoom": 2}}}),
        ),
        (
            "cleared",
            json!({"deletedFields": ["canvasPositions", "canvasViewport"]}),
        ),
    ];
    for (what, body) in &writes {
        answered.push(((*what).to_owned(), client.patch(&path, body).await.status));
    }
    let made = client
        .post(
            &format!("{TEST_WS}/boards/{board}/views"),
            &json!({"title": "Mine", "viewType": "canvas",
                "fields": {"canvasPositions": {card: {"x": 9, "y": 9}}}}),
        )
        .await;
    answered.push(("made".to_owned(), made.status));
    let copied = client.post_empty(&format!("{path}/duplicate")).await;
    answered.push(("copied".to_owned(), copied.status));
    answered
}

/// Every write of `client` was answered `status`.
fn all_answered(answered: &[(String, StatusCode)], status: StatusCode, who: &str) {
    assert!(
        answered.iter().all(|(_, got)| *got == status),
        "{who}: {answered:?}, not all {status}"
    );
}

/// Who writes a canvas: no member of a private board, a worker who has not joined an open
/// board, a viewer, a commenter, a personal API token, a guest, an administrator of the
/// workspace who is not on the board and nobody signed in do not, and the view is as it was
/// after each.
#[tokio::test]
async fn only_the_boards_editors_write_its_canvas() {
    let th = Setup::native().start().await.init_basic().await;
    let user2 = th.client2.me().await.id;
    let (board, view, first, _) = canvas_board(&th, "private").await;
    let (open_board, open_view, open_first, _) = canvas_board(&th, "open").await;
    let seed = json!({"updatedFields": {
        "canvasPositions": {first.clone(): {"x": 1, "y": 1}},
        "canvasViewport": {"x": 0, "y": 0, "zoom": 1},
    }});
    th.client
        .patch(&view_path(&board, &view), &seed)
        .await
        .check_ok();
    let was = stored_view(&th, &board, &view).await["fields"].clone();
    let open_was = stored_view(&th, &open_board, &open_view).await["fields"].clone();
    let unchanged = async |why: &str| {
        assert_eq!(
            stored_view(&th, &board, &view).await["fields"],
            was,
            "{why}"
        );
        assert_eq!(
            stored_view(&th, &open_board, &open_view).await["fields"],
            open_was,
            "{why}"
        );
    };

    let answered = canvas_writes(&th.client2, &board, &view, &first).await;
    all_answered(
        &answered,
        StatusCode::NOT_FOUND,
        "no member of the private board",
    );
    let answered = canvas_writes(&th.client2, &open_board, &open_view, &open_first).await;
    all_answered(
        &answered,
        StatusCode::FORBIDDEN,
        "a worker who has not joined",
    );
    unchanged("refused before joining").await;

    let member_path = format!("{TEST_WS}/containers/{board}/members/{user2}");
    th.client
        .add_member(&ContainerMember::new(&board, &user2, ContainerRole::Viewer))
        .await
        .check_ok();
    for role in [ContainerRole::Viewer, ContainerRole::Commenter] {
        let member = ContainerMember::new(&board, &user2, role);
        th.client.put(&member_path, &member).await.check_ok();
        let answered = canvas_writes(&th.client2, &board, &view, &first).await;
        all_answered(&answered, StatusCode::FORBIDDEN, &format!("{role:?}"));
        unchanged(&format!("{role:?}")).await;
    }

    // A personal API token of the board's owner, of either scope: a view takes a session.
    for scope in ["read", "write"] {
        let issued = th
            .client
            .post(
                "/users/me/api-tokens",
                &json!({"name": "agent", "scope": scope, "workspaceIds": [TEST_WORKSPACE_ID]}),
            )
            .await;
        issued.check_created();
        let agent = th.client_with_token(issued.value()["token"].as_str().expect("a token"));
        let answered = canvas_writes(&agent, &board, &view, &first).await;
        all_answered(
            &answered,
            StatusCode::FORBIDDEN,
            &format!("a {scope} token"),
        );
        unchanged(&format!("a {scope} token")).await;
    }

    crate::guests::guest_of_the_workspace(&th).await;
    for role in [ContainerRole::Viewer, ContainerRole::Commenter] {
        let member = ContainerMember::new(&board, &user2, role);
        th.client.put(&member_path, &member).await.check_ok();
        let answered = canvas_writes(&th.client2, &board, &view, &first).await;
        all_answered(
            &answered,
            StatusCode::FORBIDDEN,
            &format!("a guest {role:?}"),
        );
        unchanged(&format!("a guest {role:?}")).await;
    }
    let answered = canvas_writes(&th.client2, &open_board, &open_view, &open_first).await;
    all_answered(&answered, StatusCode::NOT_FOUND, "a guest on an open board");
    unchanged("a guest on an open board").await;

    an_administrator_not_on_the_board_is_refused(&th).await;

    let answered = canvas_writes(&th.anonymous(), &board, &view, &first).await;
    all_answered(&answered, StatusCode::UNAUTHORIZED, "nobody signed in");
    unchanged("nobody signed in").await;
    th.teardown().await;
}

/// The second user, made an administrator of the workspace, writes nothing to the canvas
/// of a private board they are not on: it is not found to them, and stays as it was.
async fn an_administrator_not_on_the_board_is_refused(th: &TestServer) {
    let (board, view, first, _) = canvas_board(th, "private").await;
    let was = stored_view(th, &board, &view).await["fields"].clone();
    crate::workspace_admin::workspace_admin(th).await;
    let answered = canvas_writes(&th.client2, &board, &view, &first).await;
    all_answered(
        &answered,
        StatusCode::NOT_FOUND,
        "an administrator not on the board",
    );
    assert_eq!(
        stored_view(th, &board, &view).await["fields"],
        was,
        "the canvas an administrator not on the board wrote to"
    );
}

/// Raw bodies of canvas writes the server refuses (400), each with what is wrong with it:
/// places out of bounds or not numbers, members missing or too many, keys that are no card
/// identifier, more places than a view keeps, zooms out of bounds, an unknown member.
fn malformed_canvas_bodies(first: &str) -> Vec<(&'static str, String)> {
    let place = |x: &str, y: &str| {
        format!(r#"{{"updatedFields":{{"canvasPositions":{{"{first}":{{"x":{x},"y":{y}}}}}}}}}"#)
    };
    let placed_as =
        |value: &str| format!(r#"{{"updatedFields":{{"canvasPositions":{{"{first}":{value}}}}}}}"#);
    let positions = |value: &str| format!(r#"{{"updatedFields":{{"canvasPositions":{value}}}}}"#);
    let viewport = |value: &str| format!(r#"{{"updatedFields":{{"canvasViewport":{value}}}}}"#);
    let zoom = |zoom: &str| viewport(&format!(r#"{{"x":0,"y":0,"zoom":{zoom}}}"#));
    let too_many: Map<String, Value> = (0..5001)
        .map(|_| (new_id(), json!({"x": 0, "y": 0})))
        .collect();
    vec![
        ("x 1e999", place("1e999", "0")),
        ("x -1e999", place("-1e999", "0")),
        ("x NaN", place("NaN", "0")),
        ("x Infinity", place("Infinity", "0")),
        ("x just over", place("1000000.0000001", "0")),
        ("y just under", place("0", "-1000000.0000001")),
        ("x text", place(r#""1""#, "0")),
        ("x null", place("null", "0")),
        ("x a list", place("[1]", "0")),
        (
            "x a huge integer",
            place("123456789012345678901234567890", "0"),
        ),
        ("no y", placed_as(r#"{"x":0}"#)),
        ("a third member", placed_as(r#"{"x":0,"y":0,"z":0}"#)),
        ("a list of two", placed_as("[0,0]")),
        (
            "a key that is no id",
            positions(r#"{"../../etc":{"x":0,"y":0}}"#),
        ),
        ("an empty key", positions(r#"{"":{"x":0,"y":0}}"#)),
        (
            "an upper-case id",
            positions(&format!(
                r#"{{"{}":{{"x":0,"y":0}}}}"#,
                first.to_uppercase()
            )),
        ),
        ("places a list", positions("[]")),
        ("places text", positions(r#""{}""#)),
        (
            "5001 places",
            json!({"updatedFields": {"canvasPositions": too_many}}).to_string(),
        ),
        ("zoom under", zoom("0.0999")),
        ("zoom over", zoom("4.0001")),
        ("zoom negative", zoom("-1")),
        ("zoom NaN", zoom("NaN")),
        ("zoom text", zoom(r#""1""#)),
        ("zoom null", zoom("null")),
        (
            "viewport x over",
            viewport(r#"{"x":1000001,"y":0,"zoom":1}"#),
        ),
        ("viewport without zoom", viewport(r#"{"x":0,"y":0}"#)),
        (
            "viewport a fourth member",
            viewport(r#"{"x":0,"y":0,"zoom":1,"w":1}"#),
        ),
        ("viewport a list", viewport("[0,0,1]")),
        (
            "an unknown member",
            r#"{"updatedFields":{"canvasNodes":{}}}"#.to_owned(),
        ),
    ]
}

/// Canvas writes within bounds, each with what it tries: the bounds themselves, fractions, a
/// card not on the board, as many places as a view keeps, clearing and removing.
fn canvas_bodies_within_bounds(first: &str, second: &str) -> Vec<(&'static str, Value)> {
    let most: Map<String, Value> = (0..5000)
        .map(|_| (new_id(), json!({"x": -999_999.5, "y": 999_999.25})))
        .collect();
    vec![
        (
            "the bounds",
            json!({"updatedFields": {"canvasPositions": {
                first: {"x": -1_000_000, "y": 1_000_000},
                second: {"x": 1e6, "y": -1e6},
            }}}),
        ),
        (
            "fractions",
            json!({"updatedFields": {"canvasPositions": {first: {"x": 0.1, "y": -0.5}}}}),
        ),
        (
            "a card that is not there",
            json!({"updatedFields": {"canvasPositions": {UNKNOWN_ID: {"x": 3, "y": 4}}}}),
        ),
        (
            "5000 places",
            json!({"updatedFields": {"canvasPositions": most}}),
        ),
        (
            "null clears",
            json!({"updatedFields": {"canvasPositions": null}}),
        ),
        (
            "the zoom bounds",
            json!({"updatedFields": {"canvasViewport": {"x": -1e6, "y": 1e6, "zoom": 0.1}}}),
        ),
        (
            "the other zoom bound",
            json!({"updatedFields": {"canvasViewport": {"x": 0, "y": 0, "zoom": 4}}}),
        ),
        (
            "removed",
            json!({"deletedFields": ["canvasPositions", "canvasViewport"]}),
        ),
    ]
}

/// What a canvas write may hold: every malformed place, viewport or member is 400 and
/// changes nothing, never 500; what is within bounds is stored, as is a view made with it.
#[tokio::test]
async fn a_canvas_holds_only_places_and_a_viewport_within_bounds() {
    let th = Setup::native().start().await.init_basic().await;
    let (board, view, first, second) = canvas_board(&th, "open").await;
    let path = view_path(&board, &view);
    let seed = json!({"updatedFields": {"canvasPositions": {first.clone(): {"x": 1, "y": 1}}}});
    th.client.patch(&path, &seed).await.check_ok();
    let was = stored_view(&th, &board, &view).await["fields"].clone();

    let refused = malformed_canvas_bodies(&first);
    for (what, body) in &refused {
        let answered = th.client.send_raw_body(Method::PATCH, &path, body).await;
        assert_eq!(
            answered.status,
            StatusCode::BAD_REQUEST,
            "{what}: {}",
            answered.text()
        );
        assert_eq!(
            stored_view(&th, &board, &view).await["fields"],
            was,
            "{what}"
        );
    }
    let made_bad = th
        .client
        .send_raw_body(
            Method::POST,
            &format!("{TEST_WS}/boards/{board}/views"),
            &format!(
                r#"{{"title":"Bad","viewType":"canvas","fields":{{"canvasPositions":{{"{first}":{{"x":1e7,"y":0}}}}}}}}"#
            ),
        )
        .await;
    assert_eq!(
        made_bad.status,
        StatusCode::BAD_REQUEST,
        "{}",
        made_bad.text()
    );

    let taken = canvas_bodies_within_bounds(&first, &second);
    for (what, body) in &taken {
        let answered = th.client.patch(&path, body).await;
        assert_eq!(
            answered.status,
            StatusCode::OK,
            "{what}: {}",
            answered.text()
        );
    }
    let fields = &stored_view(&th, &board, &view).await["fields"];
    assert!(fields.get("canvasPositions").is_none(), "{fields}");
    assert!(fields.get("canvasViewport").is_none(), "{fields}");
    th.teardown().await;
}

/// Two editors move different cards from one reading of the view, at once. With `readAt`,
/// one is stored and the other is told the view changed (409), and stores nothing; read
/// again, its move written over what is stored now keeps both.
#[tokio::test]
async fn two_moves_from_one_reading_lose_neither() {
    let th = Setup::native().start().await.init_basic().await;
    let user2 = th.client2.me().await.id;
    let (board, view, first, second) = canvas_board(&th, "open").await;
    th.client
        .add_member(&ContainerMember::new(&board, &user2, ContainerRole::Editor))
        .await
        .check_ok();
    let path = view_path(&board, &view);
    let read_at = stored_view(&th, &board, &view).await["updatedAt"].clone();
    let mine = json!({"x": 100, "y": 100});
    let theirs = json!({"x": 200, "y": 200});
    let a = json!({"readAt": read_at, "updatedFields": {"canvasPositions": {first.clone(): mine}}});
    let b =
        json!({"readAt": read_at, "updatedFields": {"canvasPositions": {second.clone(): theirs}}});
    let (wrote_a, wrote_b) = tokio::join!(th.client.patch(&path, &a), th.client2.patch(&path, &b));
    let mut statuses = [wrote_a.status, wrote_b.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CONFLICT],
        "{} / {}",
        wrote_a.text(),
        wrote_b.text()
    );
    let (lost, client, card, place) = if wrote_a.status == StatusCode::CONFLICT {
        (&wrote_a, &th.client, &first, &mine)
    } else {
        (&wrote_b, &th.client2, &second, &theirs)
    };
    assert_eq!(lost.status, StatusCode::CONFLICT);
    let stored = stored_view(&th, &board, &view).await;
    assert_eq!(
        stored["fields"]["canvasPositions"]
            .as_object()
            .map(Map::len),
        Some(1),
        "the refused move stored nothing: {stored}"
    );

    // Read again, the move written over what is stored now.
    let read = client.get(&path).await.value();
    let mut places = read["fields"]["canvasPositions"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    places.insert(card.clone(), place.clone());
    let again = json!({"readAt": read["updatedAt"], "updatedFields": {"canvasPositions": places}});
    client.patch(&path, &again).await.check_ok();
    assert_eq!(
        stored_view(&th, &board, &view).await["fields"]["canvasPositions"],
        json!({first.clone(): mine, second.clone(): theirs})
    );
    th.teardown().await;
}

/// The places of the canvas view of a board's copy, and the identifiers of the copy's cards.
async fn copied_canvas(client: &Client, board: &str) -> (Value, Vec<String>) {
    let copy = crate::boards::duplicate_board(client, board, "").await;
    assert!(copy.status.is_success(), "{}", copy.text());
    let copied = id(&copy.value()["containers"][0]);
    let views = client
        .get(&format!("{TEST_WS}/boards/{copied}/views"))
        .await
        .value();
    let canvas = views
        .as_array()
        .expect("views")
        .iter()
        .find(|view| view["fields"]["viewType"] == "canvas")
        .unwrap_or_else(|| panic!("a canvas view in {views}"))
        .clone();
    let cards = client
        .get(&format!("{TEST_WS}/boards/{copied}/cards"))
        .await
        .value();
    let cards = cards
        .as_array()
        .or_else(|| cards["cards"].as_array())
        .unwrap_or_else(|| panic!("cards in {cards}"))
        .iter()
        .map(|card| {
            (
                card["title"].as_str().unwrap_or_default().to_owned(),
                id(card),
            )
        })
        .collect::<Vec<_>>();
    let mut ids = Vec::new();
    for title in ["first", "second", "one", "two", "three"] {
        if let Some((_, card)) = cards.iter().find(|(named, _)| named == title) {
            ids.push(card.clone());
        }
    }
    (canvas["fields"].clone(), ids)
}

/// A copied board's canvas places the copies of its cards where the cards stood, though
/// nothing else names them, with the same viewport, and keeps no place of a card that was
/// not copied; a view copied on its own board keeps its places.
#[tokio::test]
async fn a_copied_board_keeps_its_canvas() {
    let th = Setup::native().start().await.init_basic().await;
    let (board, view, first, second) = canvas_board(&th, "open").await;
    let path = view_path(&board, &view);
    let places = json!({"updatedFields": {
        "canvasPositions": {
            first.clone(): {"x": 11, "y": 12},
            second.clone(): {"x": 21, "y": 22},
            UNKNOWN_ID: {"x": 31, "y": 32},
        },
        "canvasViewport": {"x": 5, "y": 6, "zoom": 2},
    }});
    th.client.patch(&path, &places).await.check_ok();
    let (fields, cards) = copied_canvas(&th.client, &board).await;
    let [copy_first, copy_second] = cards.as_slice() else {
        panic!("two cards in the copy: {cards:?}");
    };
    assert_eq!(
        fields["canvasPositions"],
        json!({copy_first.clone(): {"x": 11, "y": 12}, copy_second.clone(): {"x": 21, "y": 22}})
    );
    assert_eq!(fields["canvasViewport"], json!({"x": 5, "y": 6, "zoom": 2}));

    // One of three cards named by a relation, the others by nothing.
    let related = th
        .client
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({
                "visibility": "open", "title": "Related",
                "cardProperties": [{"id": "rel", "name": "After", "type": "relation", "options": []}],
            }),
        )
        .await;
    related.check_created();
    let related = id(&related.value());
    let one = card_of(&th.client, TEST_WS, &related, "one").await;
    let two = card_of(&th.client, TEST_WS, &related, "two").await;
    let three = card_of(&th.client, TEST_WS, &related, "three").await;
    th.client
        .patch(
            &format!("{TEST_WS}/cards/{two}"),
            &json!({"updatedProperties": {"rel": [{"card": one, "kind": "fs"}]}}),
        )
        .await
        .check_ok();
    th.client
        .post(
            &format!("{TEST_WS}/boards/{related}/views"),
            &json!({"title": "Plane", "viewType": "canvas", "fields": {"canvasPositions": {
                one.clone(): {"x": 1, "y": 1},
                two.clone(): {"x": 2, "y": 2},
                three.clone(): {"x": 3, "y": 3},
            }}}),
        )
        .await
        .check_created();
    let (fields, cards) = copied_canvas(&th.client, &related).await;
    let [copy_one, copy_two, copy_three] = cards.as_slice() else {
        panic!("three cards in the copy: {cards:?}");
    };
    assert_eq!(
        fields["canvasPositions"],
        json!({
            copy_one.clone(): {"x": 1, "y": 1},
            copy_two.clone(): {"x": 2, "y": 2},
            copy_three.clone(): {"x": 3, "y": 3},
        })
    );

    // A view copied on its own board places the same cards.
    let twin = th
        .client
        .post(&format!("{path}/duplicate"), &json!({"title": "Twin"}))
        .await;
    assert!(twin.status.is_success(), "{}", twin.text());
    assert_eq!(
        twin.value()["view"]["fields"]["canvasPositions"],
        json!({
            first.clone(): {"x": 11, "y": 12},
            second.clone(): {"x": 21, "y": 22},
            UNKNOWN_ID: {"x": 31, "y": 32},
        })
    );
    th.teardown().await;
}
