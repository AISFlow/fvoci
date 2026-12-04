//! What an agent writes through the MCP server: as the routes write it, kept as the
//! agent's version after the body before, added to a body people type in without
//! taking what they typed, and refused where the routes refuse it.

use serde_json::{Value, json};

use crate::api_tokens::agent_writing;
use crate::body_versions::versions;
use crate::card_recurrence::{DUE, STATUS, chores, weekly};
use crate::common::{
    Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WORKSPACE_ID, TEST_WS, UNKNOWN_ID,
};
use crate::mcp::{agent_of, call, called, refused, request, send};
use crate::rooms::{QUIET, paragraphs, two_in_a_room};

/// Whether `text` says each of `words`.
#[track_caller]
fn check_says(text: &Value, words: &[&str]) {
    let text = text
        .as_str()
        .map_or_else(|| text.to_string(), str::to_owned);
    for word in words {
        assert!(text.contains(word), "{word} in {text}");
    }
}

/// Whether one of `kept` is the agent's, named by its token.
#[track_caller]
fn check_an_agents_version(kept: &[Value]) {
    assert!(
        kept.iter()
            .any(|version| version["cause"] == "agent" && version["agentTokenName"] == "agent"),
        "{kept:?}"
    );
}

#[tokio::test]
async fn markdown_added_to_a_card_people_type_in_keeps_what_they_typed_and_is_the_agents() {
    let th = Setup::native().start().await.init_basic().await;
    let (table, mut one, mut two) = two_in_a_room(&th, &paragraphs(&["before"])).await;
    let epochs = (one.epoch, two.epoch);
    let unsent = one.editor().append_paragraph("typed by one");
    let agent = agent_writing(&th, &th.client).await;
    let card = |more: Value| {
        let mut arguments = json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": table.card_id});
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(more.as_object().expect("an object").clone());
        arguments
    };

    // Written whole, the body would lose what they typed.
    let read: Value = th
        .client
        .get(&format!("{TEST_WS}/cards/{}", table.card_id))
        .await
        .ok_json();
    let problem = refused(
        &agent,
        "save_card",
        &card(json!({"bodyMarkdown": "whole", "readAt": read["updatedAt"]})),
    )
    .await;
    assert_eq!(problem["reason"], "room_has_active_editors", "{problem}");

    let added = called(
        &agent,
        "save_card",
        &card(json!({"appendMarkdown": "From the **agent**"})),
    )
    .await;
    check_says(&added["bodyMarkdown"], &["before", "agent"]);
    while one.step(QUIET).await {}
    while two.step(QUIET).await {}
    assert_eq!(
        (one.epoch, two.epoch),
        epochs,
        "nobody loads the document anew"
    );
    assert!(one.editor.is_some() && two.editor.is_some(), "no docReset");
    one.send_update(&unsent).await;
    one.text("docAck").await;
    while two.step(QUIET).await {}
    assert_eq!(one.body(), two.body(), "the editors hold one document");
    th.app
        .collab()
        .close(&th.app, &table.card_id)
        .await
        .expect("closed");
    let stored = called(
        &agent,
        "get_item",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "card", "id": table.card_id}),
    )
    .await;
    check_says(
        &stored["item"]["bodyMarkdown"],
        &["before", "typed by one", "agent"],
    );
    check_an_agents_version(&versions(&th.client, &table.card_id).await);

    // The fields first, then what is added; and never both bodies at once.
    let renamed = called(
        &agent,
        "save_card",
        &card(json!({"title": "renamed", "appendMarkdown": "and more"})),
    )
    .await;
    assert_eq!(renamed["title"], "renamed", "{renamed}");
    check_says(&renamed["bodyMarkdown"], &["agent", "and more"]);
    let params = json!({"name": "save_card", "arguments":
        card(json!({"bodyMarkdown": "a", "appendMarkdown": "b", "readAt": 1}))});
    let answer: Value = agent
        .post(
            "/mcp",
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params}),
        )
        .await
        .ok_json();
    assert_eq!(answer["error"]["code"], -32_602, "{answer}");

    th.teardown().await;
}

/// Makes a wiki or course of `kind` in the test workspace as `client`.
async fn container(client: &Client, kind: &str, visibility: &str) -> String {
    let made: Value = client
        .post(
            &format!("{TEST_WS}/{kind}"),
            &json!({"visibility": visibility, "title": kind}),
        )
        .await
        .created_json();
    made["id"].as_str().expect("an id").to_owned()
}

#[tokio::test]
async fn a_page_is_made_written_and_added_to_as_the_agents_and_commented_on() {
    let th = Setup::native().start().await.init_basic().await;
    let wiki = container(&th.client, "wikis", "private").await;
    let agent = agent_writing(&th, &th.client).await;
    let page = |more: Value| {
        let mut arguments =
            json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "page", "containerId": wiki});
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(more.as_object().expect("an object").clone());
        arguments
    };

    let made = called(
        &agent,
        "save_page_or_unit",
        &page(json!({"title": "Notes", "bodyMarkdown": "# Notes\n\nfirst"})),
    )
    .await;
    assert_eq!(made["title"], "Notes", "{made}");
    check_says(&made["bodyMarkdown"], &["Notes", "first"]);
    let page_id = made["id"].as_str().expect("an id").to_owned();
    let added = called(
        &agent,
        "save_page_or_unit",
        &page(json!({"id": page_id, "appendMarkdown": "second"})),
    )
    .await;
    check_says(&added["bodyMarkdown"], &["first", "second"]);
    let kept: Vec<Value> = th
        .client
        .get(&format!(
            "{TEST_WS}/wikis/{wiki}/pages/{page_id}/body-versions"
        ))
        .await
        .ok_json();
    check_an_agents_version(&kept);
    // Written whole as it was read: refused once it changed since.
    let problem = refused(
        &agent,
        "save_page_or_unit",
        &page(json!({"id": page_id, "bodyMarkdown": "over", "readAt": made["updatedAt"]})),
    )
    .await;
    assert_eq!(problem["status"], 409, "{problem}");
    // What is added to it takes none: it keeps what changed since. Nothing is added.
    let alone = json!({"name": "save_page_or_unit",
                       "arguments": page(json!({"id": page_id, "appendMarkdown": "late",
                                                "readAt": made["updatedAt"]}))});
    let answer: Value = send(&agent, &request("tools/call", &alone)).await.ok_json();
    assert_eq!(answer["error"]["code"], -32602, "{answer}");
    let read = called(
        &agent,
        "get_item",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "page", "containerId": wiki,
                "id": page_id}),
    )
    .await;
    assert!(
        !read["item"]["bodyMarkdown"].to_string().contains("late"),
        "{read}"
    );

    let comment = json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "page",
                         "containerId": wiki, "itemId": page_id});
    let mut posted = comment.clone();
    posted["markdown"] = json!("Read it, **twice**.");
    let written = called(&agent, "post_comment", &posted).await;
    assert_eq!(written["agentTokenName"], "agent", "{written}");
    check_says(&written["markdown"], &["twice"]);
    let listed = called(&agent, "list_comments", &comment).await;
    assert_eq!(listed["comments"][0]["id"], written["id"], "{listed}");
    let by_route: Vec<Value> = th
        .client
        .get(&format!("{TEST_WS}/wikis/{wiki}/pages/{page_id}/comments"))
        .await
        .ok_json();
    assert_eq!(by_route[0]["fields"]["agentTokenName"], "agent");
    let mut empty = comment.clone();
    empty["markdown"] = json!("   ");
    let problem = refused(&agent, "post_comment", &empty).await;
    assert_eq!(problem["status"], 400, "{problem}");

    th.teardown().await;
}

#[tokio::test]
async fn progress_is_recorded_in_a_course_the_caller_joined_and_refused_in_one_they_did_not() {
    let th = Setup::native().start().await.init_basic().await;
    let mine = container(&th.client, "courses", "private").await;
    let theirs = container(&th.client2, "courses", "open").await;
    let their_unit: Value = th
        .client2
        .post(
            &format!("{TEST_WS}/courses/{theirs}/units"),
            &json!({"kind": "unit", "title": "Theirs"}),
        )
        .await
        .created_json();
    let their_unit = their_unit["id"].as_str().expect("an id");
    let agent = agent_writing(&th, &th.client).await;
    let reader = agent_of(&th, &th.client, "read", &[TEST_WORKSPACE_ID]).await;

    let made = called(
        &agent,
        "save_page_or_unit",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "unit", "containerId": mine,
                "title": "Week 1", "bodyMarkdown": "Read chapter one.",
                "progress": {"completed": true}}),
    )
    .await;
    check_says(&made["bodyMarkdown"], &["chapter one"]);
    assert!(made["myProgress"]["completedAt"].is_i64(), "{made}");
    let outline = called(
        &reader,
        "get_outline",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": mine}),
    )
    .await;
    assert_eq!(outline["kind"], "course", "{outline}");
    assert!(outline["units"][0]["updatedAt"].is_i64(), "{outline}");
    assert_eq!(outline["myProgress"].as_array().map(Vec::len), Some(1));

    // Open to them, and not joined: read, with no progress of theirs, and none recorded.
    let open = called(
        &reader,
        "get_outline",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": theirs}),
    )
    .await;
    assert_eq!(open["myProgress"], json!([]), "{open}");
    let problem = refused(
        &agent,
        "save_page_or_unit",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "unit", "containerId": theirs,
                "id": their_unit, "progress": {"completed": true}}),
    )
    .await;
    assert_eq!(problem["status"], 403, "{problem}");
    let result = call(
        &reader,
        "get_item",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "unit", "containerId": theirs,
                "id": their_unit}),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");

    th.teardown().await;
}

#[tokio::test]
async fn what_a_tool_refuses_it_writes_nothing_of() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let course = container(&th.client, "courses", "private").await;
    let agent = agent_writing(&th, &th.client).await;

    // A page whose body names a file its wiki does not have is not made.
    let wiki = container(&th.client, "wikis", "private").await;
    let problem = refused(
        &agent,
        "save_page_or_unit",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "page", "containerId": wiki,
                "title": "half", "bodyMarkdown": format!("[gone](fvoci-file://{UNKNOWN_ID})")}),
    )
    .await;
    assert_eq!(problem["status"], 400, "{problem}");
    let outline = called(
        &agent,
        "get_outline",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": wiki}),
    )
    .await;
    assert_eq!(outline["pages"], json!([]), "no page was made: {outline}");
    // A card made with what is added is made with it as its body; one that is there is
    // not renamed when what it would add is refused.
    let made = called(
        &agent,
        "save_card",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board.id, "title": "kept",
                "appendMarkdown": "made with it"}),
    )
    .await;
    check_says(&made["bodyMarkdown"], &["made with it"]);
    let problem = refused(
        &agent,
        "save_card",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": made["id"], "title": "renamed",
                "appendMarkdown": "   "}),
    )
    .await;
    assert_eq!(problem["status"], 400, "{problem}");
    let card: Value = th
        .client
        .get(&format!(
            "{TEST_WS}/cards/{}",
            made["id"].as_str().expect("an id")
        ))
        .await
        .ok_json();
    assert_eq!(card["title"], "kept", "{card}");

    // A chapter has no body: one is not made with one.
    for body in [json!({"bodyMarkdown": "x"}), json!({"appendMarkdown": "x"})] {
        let mut arguments = json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "unit",
                                   "containerId": course, "unitKind": "chapter",
                                   "title": "Part one"});
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(body.as_object().expect("an object").clone());
        let problem = refused(&agent, "save_page_or_unit", &arguments).await;
        assert_eq!(problem["status"], 400, "{body}: {problem}");
    }
    // Nor is one with progress: a chapter has none.
    let problem = refused(
        &agent,
        "save_page_or_unit",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "unit", "containerId": course,
                "unitKind": "chapter", "title": "Part two", "progress": {"completed": true}}),
    )
    .await;
    assert_eq!(problem["status"], 400, "{problem}");
    let outline = called(
        &agent,
        "get_outline",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": course}),
    )
    .await;
    assert_eq!(
        outline["units"],
        json!([]),
        "no chapter was made: {outline}"
    );

    th.teardown().await;
}

#[tokio::test]
async fn a_card_made_with_its_body_keeps_the_body_as_the_agents() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let agent = agent_writing(&th, &th.client).await;
    for body in [
        json!({"bodyMarkdown": "Made **whole**."}),
        json!({"appendMarkdown": "Made by adding."}),
    ] {
        let mut arguments =
            json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board.id, "title": "new"});
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(body.as_object().expect("an object").clone());
        let made = called(&agent, "save_card", &arguments).await;
        check_says(&made["bodyMarkdown"], &["Made"]);
        let card_id = made["id"].as_str().expect("an id");
        check_an_agents_version(&versions(&th.client, card_id).await);
    }

    th.teardown().await;
}

#[tokio::test]
async fn a_comment_that_names_nobody_or_someone_unseen_is_kept_and_read_without_their_name() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "talked of"}),
        )
        .await
        .created_json();
    let agent = agent_writing(&th, &th.client).await;
    let mut named = vec![(UNKNOWN_ID.to_owned(), "ghost".to_owned())];
    // An account of another organization is somebody, whom the reader does not see.
    let (theirs, _, _) = crate::workspaces::another_organization(&th).await;
    let mut stranger = fvoci_model::User {
        id: fvoci_model::new_id(),
        username: "stranger.elsewhere".to_owned(),
        email: "stranger.elsewhere@sample.com".to_owned(),
        ..fvoci_model::User::default()
    };
    theirs
        .create_user(&mut stranger)
        .await
        .expect("their user is stored");
    named.push((stranger.id, stranger.username));

    let on_the_card = json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "card",
                             "containerId": board.id, "itemId": card["id"]});
    for (id, name) in &named {
        let mut posted = on_the_card.clone();
        posted["markdown"] = json!(format!("ask @[{name}](fvoci-user://{id})"));
        let comment = called(&agent, "post_comment", &posted).await;
        let said = comment["markdown"].as_str().expect("Markdown");
        assert!(said.contains(&format!("fvoci-user://{id}")), "{comment}");
        assert!(!said.contains(name.as_str()), "{comment}");
    }
    let listed = called(&agent, "list_comments", &on_the_card).await;
    let comments = listed["comments"].as_array().expect("comments");
    assert_eq!(comments.len(), named.len(), "{listed}");
    for (_, name) in &named {
        assert!(!listed.to_string().contains(name.as_str()), "{listed}");
    }

    th.teardown().await;
}

#[tokio::test]
async fn an_agent_makes_a_card_repeat_completes_cards_alike_and_reads_what_was_done() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = chores(&th.client).await;
    let agent = agent_writing(&th, &th.client).await;
    let made = called(
        &agent,
        "save_card",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board_id, "title": "water",
                "recurrence": weekly(), "properties": {DUE: {"from": "2099-01-15"}}}),
    )
    .await;
    assert_eq!(made["recurrence"], weekly(), "{made}");
    let id = made["id"].as_str().expect("an identifier").to_owned();
    let other = called(
        &agent,
        "save_card",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board_id, "title": "sweep"}),
    )
    .await;
    let stopped = called(
        &agent,
        "save_card",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": other["id"], "recurrence": null}),
    )
    .await;
    assert_eq!(stopped.get("recurrence"), None, "{stopped}");

    let cards = |ids: Value| {
        json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board_id, "cardIds": ids,
               "properties": {STATUS: "done"}})
    };
    let done = called(&agent, "save_cards", &cards(json!([id, other["id"]]))).await;
    assert_eq!(done["cards"].as_array().map(Vec::len), Some(2), "{done}");
    let listed: Value = th
        .client
        .get(&format!("{TEST_WS}/boards/{board_id}/cards"))
        .await
        .ok_json();
    assert_eq!(listed.as_array().map(Vec::len), Some(3), "one next card");
    let problem = refused(&agent, "save_cards", &cards(json!([]))).await;
    assert_eq!(problem["status"], 400, "{problem}");

    let activity = called(
        &agent,
        "list_activity",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": id, "perPage": 1}),
    )
    .await;
    let lines = activity["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), 1, "{activity}");
    assert_eq!(
        (
            &lines[0]["kind"],
            &lines[0]["after"],
            &lines[0]["actorTokenName"]
        ),
        (&json!("property"), &json!("done"), &json!("agent")),
        "{activity}"
    );
    let second = called(
        &agent,
        "list_activity",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": id, "page": 2, "perPage": 1}),
    )
    .await;
    assert_eq!(second["lines"][0]["kind"], "created", "{second}");
    th.teardown().await;
}

/// More cards than a batch takes are refused, and nothing of them is written; the
/// activity of a card the agent's person may not read, or of another workspace, is
/// not found, as that of no card is.
#[tokio::test]
async fn too_many_cards_and_a_card_out_of_reach_are_refused_to_an_agent() {
    let th = Setup::native().start().await.init_basic().await;
    let board_id = chores(&th.client).await;
    let agent = agent_writing(&th, &th.client).await;
    let ids: Vec<String> = (0..201).map(|_| fvoci_model::new_id()).collect();
    let problem = refused(
        &agent,
        "save_cards",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board_id, "cardIds": ids,
                "properties": {STATUS: "done"}}),
    )
    .await;
    assert_eq!(problem["status"], 400, "{problem}");

    let theirs = chores(&th.client2).await;
    let card = |client: &Client, path: String| {
        let client = client.clone();
        async move {
            let made: Value = client
                .post(&path, &json!({"title": "theirs"}))
                .await
                .created_json();
            made["id"].as_str().expect("an identifier").to_owned()
        }
    };
    let private = card(&th.client2, format!("{TEST_WS}/boards/{theirs}/cards")).await;
    let elsewhere: Value = th
        .client
        .post(
            &format!("{ROOT_WS}/boards"),
            &json!({"workspaceId": ROOT_WORKSPACE_ID, "visibility": "open", "title": "root"}),
        )
        .await
        .created_json();
    let elsewhere_id = elsewhere["id"].as_str().expect("an identifier");
    let root_card = card(&th.client, format!("{ROOT_WS}/boards/{elsewhere_id}/cards")).await;
    let activity = |card_id: &str| json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": card_id});
    let unknown = refused(&agent, "list_activity", &activity(UNKNOWN_ID)).await;
    assert_eq!(unknown["status"], 404, "{unknown}");
    for card_id in [&private, &root_card] {
        let problem = refused(&agent, "list_activity", &activity(card_id)).await;
        assert_eq!(problem["status"], 404, "{card_id}: {problem}");
        assert_eq!(problem["detail"], unknown["detail"], "{problem} {unknown}");
    }
    th.teardown().await;
}

/// A time an agent sends is a number like any other: at either end of `i64`, past the
/// last time a JavaScript `Date` holds or before the epoch, `updatedSince` of a listing
/// and `readAt` of a card's or a page's write are answered or refused as the tool's own
/// outcome, never as a failure of the server.
#[tokio::test]
async fn times_at_and_past_the_ends_are_the_tools_outcome_and_no_failure() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "dated"}),
        )
        .await
        .created_json();
    let agent = agent_writing(&th, &th.client).await;
    for value in [i64::MAX, i64::MIN, fvoci_model::MAX_TIME_MILLIS + 1, -1] {
        let listing = json!({"workspaceId": TEST_WORKSPACE_ID, "boardId": board.id,
                             "updatedSince": value});
        let listed = call(&agent, "list_cards", &listing).await;
        assert_not_internal_error(&listed, "list_cards", value);
        let write = json!({"workspaceId": TEST_WORKSPACE_ID, "cardId": card["id"],
                           "bodyMarkdown": "whole", "readAt": value});
        let written = call(&agent, "save_card", &write).await;
        assert_not_internal_error(&written, "save_card", value);
    }
    th.teardown().await;
}

/// Rejects MCP tool error payloads that hide an HTTP 5xx / internal-error problem.
#[track_caller]
fn assert_not_internal_error(result: &Value, tool: &str, value: i64) {
    assert!(result["isError"].is_boolean(), "{tool} {value}: {result}");
    if result["isError"] == true {
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool} {value}: missing error text: {result}"));
        let problem: Value = serde_json::from_str(text)
            .unwrap_or_else(|_| panic!("{tool} {value}: error text is not JSON: {text}"));
        let status = problem["status"].as_u64().unwrap_or(500);
        assert!(
            status < 500,
            "{tool} {value}: returned internal server error ({status}): {problem}"
        );
        assert_ne!(
            problem["type"], "/problems/internal-error",
            "{tool} {value}: returned internal-error: {problem}"
        );
    }
}

/// U+0000, which PostgreSQL keeps in no text, in what an agent sends: a tool that writes
/// refuses it as the routes do (400, naming what holds it), and one that reads finds
/// nothing by it; none fails the server.
#[tokio::test]
async fn u0000_is_refused_by_a_tool_that_writes_and_finds_nothing_for_one_that_reads() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "plain"}),
        )
        .await
        .created_json();
    let agent = agent_writing(&th, &th.client).await;
    let (ws, nul) = (TEST_WORKSPACE_ID, "a\u{0}b");
    let on_board = |more: Value| {
        let mut arguments = json!({"workspaceId": ws, "boardId": board.id});
        arguments
            .as_object_mut()
            .expect("an object")
            .extend(more.as_object().expect("an object").clone());
        arguments
    };
    for (tool, arguments) in [
        ("find_people", json!({"workspaceId": ws, "q": nul})),
        ("search_workspace", json!({"workspaceId": ws, "q": nul})),
        ("list_cards", on_board(json!({"q": nul}))),
        (
            "list_cards",
            on_board(json!({"propertyId": nul, "propertyValue": nul, "assigneeId": nul})),
        ),
    ] {
        let found = called(&agent, tool, &arguments).await;
        let listed = found
            .as_object()
            .and_then(|members| members.values().find_map(Value::as_array))
            .unwrap_or_else(|| panic!("{tool}: {found}"));
        assert!(listed.is_empty(), "{tool}: {found}");
    }
    for (tool, arguments) in [
        ("list_cards", json!({"workspaceId": ws, "boardId": nul})),
        (
            "list_comments",
            json!({"workspaceId": ws, "kind": "card", "containerId": board.id, "itemId": nul}),
        ),
        ("get_workspace_overview", json!({"workspaceId": nul})),
    ] {
        let problem = refused(&agent, tool, &arguments).await;
        assert_eq!(problem["status"], 404, "{tool}: {problem}");
    }
    let id = &card["id"];
    for (tool, arguments, pointer) in [
        ("save_card", on_board(json!({"title": nul})), "/title"),
        (
            "save_card",
            json!({"workspaceId": ws, "cardId": id, "appendMarkdown": nul}),
            "/markdown",
        ),
        (
            "save_card",
            json!({"workspaceId": ws, "cardId": id, "bodyMarkdown": nul}),
            "/bodyMarkdown",
        ),
        (
            "save_card",
            json!({"workspaceId": ws, "cardId": id, "properties": {nul: nul}}),
            "/updatedProperties",
        ),
        (
            "post_comment",
            json!({"workspaceId": ws, "kind": "card", "containerId": board.id,
                   "itemId": id, "markdown": nul}),
            "/markdown",
        ),
    ] {
        let problem = refused(&agent, tool, &arguments).await;
        assert_eq!(
            (&problem["status"], &problem["errors"][0]["pointer"]),
            (&json!(400), &json!(pointer)),
            "{tool}: {problem}"
        );
    }
    let kept: Value = th
        .client
        .get(&format!("{TEST_WS}/boards/{}/cards", board.id))
        .await
        .ok_json();
    assert_eq!(kept[0]["title"], "plain", "{kept}");
    assert_eq!(kept.as_array().map(Vec::len), Some(1), "{kept}");
    th.teardown().await;
}

/// What a write token lets an agent write is what its person may write: a viewer of a
/// board and a wiki, through every tool that writes, makes and changes nothing there;
/// a commenter comments and changes nothing else.
#[tokio::test]
async fn a_write_token_writes_no_more_than_its_persons_role_on_the_board() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "kept"}),
        )
        .await
        .created_json();
    let (wiki, page) = crate::wiki_isolation::wiki_of(&th.client, "private").await;
    let user2 = th.client2.me().await.id;
    let agent = agent_writing(&th, &th.client2).await;
    let (ws, id) = (TEST_WORKSPACE_ID, &card["id"]);
    for role in [
        fvoci_model::ContainerRole::Viewer,
        fvoci_model::ContainerRole::Commenter,
    ] {
        for container in [&board.id, &wiki] {
            let member = crate::boards::member(container, &user2, role);
            crate::boards::add_member(&th, &member).await;
            // A member already stays as they are: the role is changed as an update.
            th.app
                .update_container_member(&member)
                .await
                .expect("the role is changed")
                .expect("the member is there");
        }
        for (tool, arguments) in [
            (
                "save_card",
                json!({"workspaceId": ws, "boardId": board.id, "title": "made"}),
            ),
            (
                "save_card",
                json!({"workspaceId": ws, "boardId": board.id, "bodyMarkdown": "made"}),
            ),
            (
                "save_card",
                json!({"workspaceId": ws, "cardId": id, "title": "changed"}),
            ),
            (
                "save_card",
                json!({"workspaceId": ws, "cardId": id, "appendMarkdown": "added"}),
            ),
            (
                "save_cards",
                json!({"workspaceId": ws, "boardId": board.id, "cardIds": [id],
                       "properties": {"p": "v"}}),
            ),
            (
                "save_page_or_unit",
                json!({"workspaceId": ws, "kind": "page", "containerId": wiki, "title": "made"}),
            ),
            (
                "save_page_or_unit",
                json!({"workspaceId": ws, "kind": "page", "containerId": wiki, "id": page,
                       "title": "changed"}),
            ),
        ] {
            let problem = refused(&agent, tool, &arguments).await;
            assert_eq!(
                problem["status"], 403,
                "{role:?} {tool} {arguments}: {problem}"
            );
        }
        let comment = json!({"workspaceId": ws, "kind": "card", "containerId": board.id,
                             "itemId": id, "markdown": "said"});
        let commented = call(&agent, "post_comment", &comment).await;
        assert_eq!(
            commented["isError"],
            role == fvoci_model::ContainerRole::Viewer,
            "{role:?}: {commented}"
        );
    }
    let cards: Value = th
        .client
        .get(&format!("{TEST_WS}/boards/{}/cards", board.id))
        .await
        .ok_json();
    assert_eq!(cards.as_array().map(Vec::len), Some(1), "{cards}");
    assert_eq!(
        (&cards[0]["title"], &cards[0]["properties"]),
        (&json!("kept"), &json!({})),
        "{cards}"
    );
    let pages: Value = th
        .client
        .get(&format!("{TEST_WS}/wikis/{wiki}/pages"))
        .await
        .ok_json();
    assert!(
        !pages.to_string().contains("made") && !pages.to_string().contains("changed"),
        "{pages}"
    );
    th.teardown().await;
}

/// The bounds an agent is told of its arguments are kept, not only told: one past each,
/// and none where one is needed, is refused at the argument, by the same reading of it
/// as the routes', and nothing is written.
#[tokio::test]
async fn an_argument_past_its_bound_is_refused_where_it_is() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "kept"}),
        )
        .await
        .created_json();
    let agent = agent_writing(&th, &th.client).await;
    let (ws, id) = (TEST_WORKSPACE_ID, &card["id"]);
    let too_many: Vec<Value> = (0..201).map(|_| id.clone()).collect();
    let mut every_366 = weekly();
    every_366["every"] = json!(366);
    for (tool, arguments, at) in [
        (
            "search_workspace",
            json!({"workspaceId": ws, "q": "kept", "limit": 51}),
            ("parameter", "limit"),
        ),
        (
            "search_workspace",
            json!({"workspaceId": ws, "q": "kept", "limit": 0}),
            ("parameter", "limit"),
        ),
        (
            "list_cards",
            json!({"workspaceId": ws, "boardId": board.id, "perPage": 1001}),
            ("parameter", "perPage"),
        ),
        (
            "list_activity",
            json!({"workspaceId": ws, "cardId": id, "perPage": 1001}),
            ("parameter", "perPage"),
        ),
        (
            "save_cards",
            json!({"workspaceId": ws, "boardId": board.id, "cardIds": too_many,
                   "properties": {}}),
            ("pointer", "/cardIds"),
        ),
        (
            "save_cards",
            json!({"workspaceId": ws, "boardId": board.id, "cardIds": [], "properties": {}}),
            ("pointer", "/cardIds"),
        ),
    ] {
        let problem = refused(&agent, tool, &arguments).await;
        assert_eq!(problem["status"], 400, "{tool} {arguments}: {problem}");
        assert_eq!(
            problem["errors"][0][at.0], at.1,
            "{tool} {arguments}: {problem}"
        );
    }
    // A repetition is read as its arguments are: past 365 it is no argument of the tool.
    let params = json!({"name": "save_card", "arguments":
        {"workspaceId": ws, "cardId": id, "recurrence": every_366}});
    let answer: Value = send(&agent, &request("tools/call", &params))
        .await
        .ok_json();
    assert_eq!(answer["error"]["code"], -32602, "{answer}");
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("1 to 365")),
        "{answer}"
    );
    let read: Value = th
        .client
        .get(&format!("{TEST_WS}/cards/{}", id.as_str().expect("an id")))
        .await
        .ok_json();
    assert_eq!(
        (&read["title"], &read["recurrence"]),
        (&json!("kept"), &Value::Null),
        "{read}"
    );
    th.teardown().await;
}
