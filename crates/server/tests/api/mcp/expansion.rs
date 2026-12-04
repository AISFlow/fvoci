//! Integration tests for Wave 11E MCP tools (`list_time_entries`, `save_time_entry`,
//! `delete_time_entry`, `list_unit_reviews`, `record_unit_review`, `get_file_text`),
//! covering organization isolation, attachment search, UTF-8 boundary
//! truncation, and 0% personal diary exposure.

use fvoci_model::{
    ContainerMember, ContainerRole, ContainerVisibility, IssuedApiToken, MAX_TIME_MILLIS, OrgKind,
    OrgRole, Unit, UserWorkspace, WorkspaceRole,
};
use fvoci_server::config::search::SearchSettings;
use fvoci_server::file_text::fixtures::{build_docx, build_simple_hwpx};
use serde_json::{Value, json};

use super::{agent_of, call, called, refused, request, send};
use crate::common::{
    Client, PASSWORD, ROOT_WORKSPACE_ID, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer, UNKNOWN_ID,
};
use crate::files::{upload, upload_in, uploaded_id};
use crate::search_pages::{new_page, new_wiki};
use crate::workspaces::another_organization;

fn body_with_file(text: &str, file_id: &str) -> Value {
    json!({
        "type": "doc",
        "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": text}]},
            {"type": "file", "attrs": {"fileId": file_id}},
        ]
    })
}

async fn rpc_code(client: &Client, tool: &str, arguments: &Value) -> i64 {
    let params = json!({"name": tool, "arguments": arguments});
    let answer: Value = send(client, &request("tools/call", &params))
        .await
        .ok_json();
    answer["error"]["code"]
        .as_i64()
        .unwrap_or_else(|| panic!("expected JSON-RPC error for {tool} {arguments}: {answer}"))
}

async fn add_member_role(owner: &Client, container_id: &str, user_id: &str, role: ContainerRole) {
    let member = ContainerMember {
        container_id: container_id.to_owned(),
        user_id: user_id.to_owned(),
        role,
        synthetic: false,
        inherited_role: None,
    };
    owner
        .add_member_in(TEST_WORKSPACE_ID, &member)
        .await
        .check_ok();
}

async fn create_course(client: &Client, visibility: &str, title: &str) -> String {
    let made: Value = client
        .post(
            &format!("{TEST_WS}/courses"),
            &json!({"visibility": visibility, "title": title}),
        )
        .await
        .created_json();
    made["id"].as_str().expect("course id").to_owned()
}

async fn create_unit(client: &Client, course_id: &str, kind: &str, title: &str) -> Unit {
    client
        .post(
            &format!("{TEST_WS}/courses/{course_id}/units"),
            &json!({"kind": kind, "title": title}),
        )
        .await
        .created_json()
}

async fn join_another_org(th: &TestServer) -> String {
    let (store, their_workspace, _) = another_organization(th).await;
    let user = th.client.me().await.id;
    store
        .add_organization_member(&user, OrgRole::Member)
        .await
        .expect("join other organization");
    store
        .add_workspace_member(&their_workspace, &user, WorkspaceRole::Member)
        .await
        .expect("join other workspace");
    their_workspace
}

async fn upload_ok(client: &Client, container_id: &str, filename: &str, bytes: &[u8]) -> String {
    let response = upload(client, container_id, filename, bytes).await;
    response.check_created();
    uploaded_id(&response)
}

struct TimeScene {
    board: String,
    card: String,
    course: String,
    unit: String,
    chapter: String,
    wiki: String,
    priv_board: String,
    root_entry: String,
    targetless: String,
}

async fn seed_time_scene(th: &TestServer) -> TimeScene {
    let board = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "Sprint Task"}),
        )
        .await
        .created_json();
    let course = create_course(&th.client, "private", "Rust 101").await;
    let unit = create_unit(&th.client, &course, "unit", "Ownership").await;
    let chapter = create_unit(&th.client, &course, "chapter", "Part 1").await;
    let wiki = new_wiki(&th.client).await;

    let user2 = th.client2.me().await.id;
    add_member_role(&th.client, &board.id, &user2, ContainerRole::Admin).await;
    add_member_role(&th.client, &course, &user2, ContainerRole::Admin).await;

    let root_entry: Value = th
        .client
        .post(
            "/users/me/time/entries",
            &json!({"workspaceId": ROOT_WORKSPACE_ID, "kind": "work",
                    "startedAt": 100_000, "endedAt": 160_000, "note": "root only"}),
        )
        .await
        .created_json();
    let targetless: Value = th
        .client
        .post(
            "/users/me/time/entries",
            &json!({"kind": "other", "startedAt": 100_000, "endedAt": 130_000, "note": "own"}),
        )
        .await
        .created_json();
    let priv_board: Value = th
        .client2
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({"title": "Secret", "visibility": "private"}),
        )
        .await
        .created_json();

    TimeScene {
        board: board.id,
        card: card["id"].as_str().expect("card id").to_owned(),
        course,
        unit: unit.id,
        chapter: chapter.id,
        wiki,
        priv_board: priv_board["id"].as_str().expect("private board").to_owned(),
        root_entry: root_entry["id"].as_str().expect("root entry").to_owned(),
        targetless: targetless["id"].as_str().expect("targetless").to_owned(),
    }
}

async fn assert_time_isolation(
    th: &TestServer,
    scene: &TimeScene,
    writer: &Client,
    other_agent: &Client,
    card_entry_id: &str,
) {
    let other_list = called(
        other_agent,
        "list_time_entries",
        &json!({"workspaceId": TEST_WORKSPACE_ID}),
    )
    .await;
    assert_eq!(other_list["entries"], json!([]), "{other_list}");

    for (agent, entry_id) in [
        (other_agent, card_entry_id),
        (writer, scene.root_entry.as_str()),
        (writer, scene.targetless.as_str()),
    ] {
        let edit_err = refused(
            agent,
            "save_time_entry",
            &json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": entry_id, "note": "nope"}),
        )
        .await;
        assert_eq!(edit_err["status"], 404, "{entry_id}: {edit_err}");
        let del_err = refused(
            agent,
            "delete_time_entry",
            &json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": entry_id}),
        )
        .await;
        assert_eq!(del_err["status"], 404, "{entry_id}: {del_err}");
    }
    for bad_target in [
        json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.priv_board,
               "kind": "work", "startedAt": 1000, "endedAt": 2000}),
        json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.wiki,
               "kind": "study", "startedAt": 1000, "endedAt": 2000}),
        json!({"workspaceId": TEST_WORKSPACE_ID, "blockId": scene.chapter,
               "kind": "study", "startedAt": 1000, "endedAt": 2000}),
        json!({"workspaceId": ROOT_WORKSPACE_ID, "kind": "work",
               "startedAt": 1000, "endedAt": 2000}),
    ] {
        let p = refused(writer, "save_time_entry", &bad_target).await;
        assert_eq!(p["status"], 404, "{bad_target}: {p}");
    }

    let other_org_ws = join_another_org(th).await;
    for (tool, args) in [
        ("list_time_entries", json!({"workspaceId": other_org_ws})),
        (
            "save_time_entry",
            json!({"workspaceId": other_org_ws, "kind": "work",
                   "startedAt": 1000, "endedAt": 2000}),
        ),
        (
            "delete_time_entry",
            json!({"workspaceId": other_org_ws, "entryId": UNKNOWN_ID}),
        ),
    ] {
        let p = refused(writer, tool, &args).await;
        assert_eq!(p["status"], 404, "{tool}: {p}");
    }
}

async fn assert_time_validation_edges(
    scene: &TimeScene,
    writer: &Client,
    reader: &Client,
    card_entry_id: &str,
) {
    for (client, tool, args) in [
        (
            reader,
            "list_time_entries",
            json!({"workspaceId": TEST_WORKSPACE_ID, "page": 0}),
        ),
        (
            writer,
            "save_time_entry",
            json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": card_entry_id}),
        ),
        (
            writer,
            "save_time_entry",
            json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": card_entry_id,
                   "containerId": scene.board, "note": "x"}),
        ),
        (
            writer,
            "save_time_entry",
            json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "work"}),
        ),
    ] {
        assert_eq!(
            rpc_code(client, tool, &args).await,
            -32_602,
            "{tool} {args}"
        );
    }
    for edge in [i64::MIN, -1, MAX_TIME_MILLIS + 1, i64::MAX] {
        let p = refused(
            reader,
            "list_time_entries",
            &json!({"workspaceId": TEST_WORKSPACE_ID, "from": edge}),
        )
        .await;
        assert_eq!(p["status"], 400, "from={edge}: {p}");
        let p = refused(
            writer,
            "save_time_entry",
            &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "work",
                    "startedAt": edge, "endedAt": 1000}),
        )
        .await;
        assert_eq!(p["status"], 400, "startedAt={edge}: {p}");
    }
    let nul_note = refused(
        writer,
        "save_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "work",
                "startedAt": 1000, "endedAt": 2000, "note": "bad\u{0}note"}),
    )
    .await;
    assert_eq!(nul_note["status"], 400, "{nul_note}");
    let nul_list = called(
        reader,
        "list_time_entries",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "blockId": "a\u{0}b"}),
    )
    .await;
    assert_eq!(nul_list["entries"], json!([]), "{nul_list}");
}

async fn assert_time_filtering_and_timer_stop(
    th: &TestServer,
    scene: &TimeScene,
    writer: &Client,
    reader: &Client,
    unit_entry_id: &str,
) {
    let all = called(
        reader,
        "list_time_entries",
        &json!({"workspaceId": TEST_WORKSPACE_ID}),
    )
    .await;
    assert_eq!(all["summary"]["count"], 3, "{all}");
    assert_eq!(all["summary"]["totalMs"], 130_000, "{all}");
    assert_eq!(all["summary"]["byKind"]["work"], 40_000, "{all}");
    assert_eq!(all["summary"]["byKind"]["study"], 60_000, "{all}");
    assert_eq!(all["summary"]["byKind"]["lecture"], 30_000, "{all}");

    let clipped = called(
        reader,
        "list_time_entries",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "from": 30_000, "to": 69_999}),
    )
    .await;
    assert_eq!(clipped["summary"]["count"], 2, "{clipped}");
    assert_eq!(clipped["summary"]["totalMs"], 40_000, "{clipped}");

    let by_block = called(
        reader,
        "list_time_entries",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "blockId": scene.unit, "kind": "study",
                "page": 1, "perPage": 1}),
    )
    .await;
    assert_eq!(
        by_block["entries"].as_array().map(Vec::len),
        Some(1),
        "{by_block}"
    );
    assert_eq!(by_block["entries"][0]["id"], unit_entry_id, "{by_block}");

    let started: Value = th
        .client
        .post(
            "/users/me/time/start",
            &json!({"workspaceId": TEST_WORKSPACE_ID, "blockId": scene.card, "kind": "work"}),
        )
        .await
        .created_json();
    let active_id = started["entry"]["id"]
        .as_str()
        .expect("active id")
        .to_owned();
    let active_started = started["entry"]["startedAt"].as_i64().expect("startedAt");
    let stopped = called(
        writer,
        "save_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": active_id,
                "endedAt": active_started + 5_000}),
    )
    .await;
    assert_eq!(stopped["endedAt"], active_started + 5_000, "{stopped}");

    let deleted = called(
        writer,
        "delete_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": active_id}),
    )
    .await;
    assert_eq!(
        deleted,
        json!({"deleted": true, "id": active_id}),
        "delete_time_entry must acknowledge deletion"
    );
    let gone = refused(
        writer,
        "delete_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": active_id}),
    )
    .await;
    assert_eq!(gone["status"], 404, "{gone}");
}

#[tokio::test]
async fn time_entries_mcp_crud_filters_summary_and_isolation() {
    let th = Setup::native().start().await.init_basic().await;
    let scene = seed_time_scene(&th).await;
    let writer = agent_of(&th, &th.client, "write", &[TEST_WORKSPACE_ID]).await;
    let reader = agent_of(&th, &th.client, "read", &[TEST_WORKSPACE_ID]).await;
    let other_agent = agent_of(&th, &th.client2, "write", &[TEST_WORKSPACE_ID]).await;

    let card_entry = called(
        &writer,
        "save_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.board,
                "blockId": scene.card, "kind": "work",
                "startedAt": 10_000, "endedAt": 40_000, "note": "deep work"}),
    )
    .await;
    assert_eq!(card_entry["targetKind"], "card", "{card_entry}");
    assert_eq!(card_entry["targetTitle"], "Sprint Task", "{card_entry}");
    let card_entry_id = card_entry["id"].as_str().expect("entry id").to_owned();

    let unit_entry = called(
        &writer,
        "save_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "blockId": scene.unit,
                "kind": "study", "startedAt": 50_000, "endedAt": 110_000, "note": "borrowing"}),
    )
    .await;
    assert_eq!(unit_entry["targetKind"], "unit", "{unit_entry}");
    assert_eq!(unit_entry["containerId"], scene.course, "{unit_entry}");
    let unit_entry_id = unit_entry["id"].as_str().expect("unit entry id").to_owned();

    let ws_entry = called(
        &writer,
        "save_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "kind": "lecture",
                "startedAt": 120_000, "endedAt": 150_000}),
    )
    .await;
    assert!(ws_entry["targetKind"].is_null(), "{ws_entry}");

    let edited = called(
        &writer,
        "save_time_entry",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "entryId": card_entry_id,
                "kind": "work", "endedAt": 50_000, "note": "updated note"}),
    )
    .await;
    assert_eq!(edited["endedAt"], 50_000, "{edited}");
    assert_eq!(edited["note"], "updated note", "{edited}");

    assert_time_filtering_and_timer_stop(&th, &scene, &writer, &reader, &unit_entry_id).await;
    assert_time_isolation(&th, &scene, &writer, &other_agent, &card_entry_id).await;
    assert_time_validation_edges(&scene, &writer, &reader, &card_entry_id).await;
    th.teardown().await;
}

struct ReviewScene {
    course: String,
    unit: String,
    chapter: String,
    review: String,
}

async fn assert_review_isolation(
    th: &TestServer,
    scene: &ReviewScene,
    writer: &Client,
    reader: &Client,
    other_agent: &Client,
) {
    let open_theirs = create_course(&th.client2, "open", "Open Physics").await;
    let open_unit = create_unit(&th.client2, &open_theirs, "unit", "Mechanics").await;
    let priv_theirs = create_course(&th.client2, "private", "Secret Seminar").await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;

    let unjoined = called(
        reader,
        "list_unit_reviews",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": open_theirs}),
    )
    .await;
    assert_eq!(unjoined["reviews"], json!([]), "{unjoined}");
    let unjoined_write = refused(
        writer,
        "record_unit_review",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": open_theirs,
                "unitId": open_unit.id, "intervalDays": 1}),
    )
    .await;
    assert_eq!(unjoined_write["status"], 403, "{unjoined_write}");

    let other_reviews = called(
        other_agent,
        "list_unit_reviews",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course}),
    )
    .await;
    assert_eq!(other_reviews["reviews"], json!([]), "{other_reviews}");
    let other_complete = refused(
        other_agent,
        "record_unit_review",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course,
                "reviewId": scene.review}),
    )
    .await;
    assert_eq!(other_complete["status"], 404, "{other_complete}");

    for (tool, args) in [
        (
            "list_unit_reviews",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": priv_theirs}),
        ),
        (
            "list_unit_reviews",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": board.id}),
        ),
        (
            "record_unit_review",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": priv_theirs,
                   "unitId": UNKNOWN_ID, "intervalDays": 1}),
        ),
        (
            "record_unit_review",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course,
                   "unitId": scene.chapter, "intervalDays": 1}),
        ),
    ] {
        let p = refused(writer, tool, &args).await;
        assert_eq!(p["status"], 404, "{tool} {args}: {p}");
    }

    let other_org_ws = join_another_org(th).await;
    let p = refused(
        reader,
        "list_unit_reviews",
        &json!({"workspaceId": other_org_ws}),
    )
    .await;
    assert_eq!(p["status"], 404, "{p}");
}

async fn assert_review_validation_edges(scene: &ReviewScene, writer: &Client, reader: &Client) {
    for (tool, args) in [
        (
            "list_unit_reviews",
            json!({"workspaceId": TEST_WORKSPACE_ID, "status": "pending"}),
        ),
        (
            "record_unit_review",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course}),
        ),
        (
            "record_unit_review",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course,
                   "reviewId": scene.review, "unitId": scene.unit}),
        ),
        (
            "record_unit_review",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course,
                   "reviewId": scene.review, "intervalDays": 3}),
        ),
        (
            "record_unit_review",
            json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course,
                   "unitId": scene.unit, "scheduleNextIntervalDays": 3}),
        ),
    ] {
        assert_eq!(
            rpc_code(writer, tool, &args).await,
            -32_602,
            "{tool} {args}"
        );
    }
    let bad_interval = refused(
        writer,
        "record_unit_review",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course,
                "unitId": scene.unit, "intervalDays": 0}),
    )
    .await;
    assert_eq!(bad_interval["status"], 400, "{bad_interval}");
    let nul_unit = called(
        reader,
        "list_unit_reviews",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": scene.course, "unitId": "a\u{0}b"}),
    )
    .await;
    assert_eq!(nul_unit["reviews"], json!([]), "{nul_unit}");
}

#[tokio::test]
async fn unit_reviews_mcp_schedule_list_complete_and_isolation() {
    let th = Setup::native().start().await.init_basic().await;
    let mine = create_course(&th.client, "private", "Algorithms").await;
    let unit = create_unit(&th.client, &mine, "unit", "Graphs").await;
    let chapter = create_unit(&th.client, &mine, "chapter", "Ch 1").await;

    let user2 = th.client2.me().await.id;
    add_member_role(&th.client, &mine, &user2, ContainerRole::Admin).await;

    let writer = agent_of(&th, &th.client, "write", &[TEST_WORKSPACE_ID]).await;
    let reader = agent_of(&th, &th.client, "read", &[TEST_WORKSPACE_ID]).await;
    let other_agent = agent_of(&th, &th.client2, "write", &[TEST_WORKSPACE_ID]).await;

    let scheduled = called(
        &writer,
        "record_unit_review",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": mine, "unitId": unit.id,
                "scheduledDate": "2020-01-01", "intervalDays": 1}),
    )
    .await;
    let review_id = scheduled["review"]["id"]
        .as_str()
        .expect("review id")
        .to_owned();
    assert_eq!(scheduled["review"]["intervalDays"], 1, "{scheduled}");
    assert!(scheduled["review"]["completedAt"].is_null(), "{scheduled}");

    let course_pending = called(
        &reader,
        "list_unit_reviews",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": mine, "unitId": unit.id,
                "status": "pending"}),
    )
    .await;
    assert_eq!(
        course_pending["reviews"].as_array().map(Vec::len),
        Some(1),
        "{course_pending}"
    );

    let due_today = called(
        &reader,
        "list_unit_reviews",
        &json!({"workspaceId": TEST_WORKSPACE_ID}),
    )
    .await;
    assert!(due_today["today"].is_string(), "{due_today}");
    assert_eq!(due_today["reviews"][0]["id"], review_id, "{due_today}");
    assert_eq!(
        due_today["reviews"][0]["suggestedNextIntervalDays"], 3,
        "{due_today}"
    );

    let completed = called(
        &writer,
        "record_unit_review",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": mine, "reviewId": review_id,
                "scheduleNextIntervalDays": 3}),
    )
    .await;
    assert!(completed["review"]["completedAt"].is_i64(), "{completed}");
    assert_eq!(completed["suggestedNextIntervalDays"], 3, "{completed}");
    assert_eq!(completed["nextReview"]["intervalDays"], 3, "{completed}");

    let replay = called(
        &writer,
        "record_unit_review",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": mine, "reviewId": review_id,
                "scheduleNextIntervalDays": 7}),
    )
    .await;
    assert!(
        replay["nextReview"].is_null(),
        "idempotent replay: {replay}"
    );

    for status in ["completed", "pending"] {
        let listed = called(
            &reader,
            "list_unit_reviews",
            &json!({"workspaceId": TEST_WORKSPACE_ID, "courseId": mine, "status": status}),
        )
        .await;
        assert_eq!(
            listed["reviews"].as_array().map(Vec::len),
            Some(1),
            "{status}: {listed}"
        );
    }

    let scene = ReviewScene {
        course: mine,
        unit: unit.id,
        chapter: chapter.id,
        review: review_id,
    };
    assert_review_isolation(&th, &scene, &writer, &reader, &other_agent).await;
    assert_review_validation_edges(&scene, &writer, &reader).await;
    th.teardown().await;
}

struct AttachmentScene {
    board_id: String,
    card_id: String,
    hwpx_id: String,
    pdf_id: String,
    wiki_id: String,
    page_id: String,
    docx_id: String,
    course_id: String,
    long_id: String,
    priv_board_id: String,
    priv_file_id: String,
    own_ws: String,
    diary_id: String,
    diary_file_id: String,
}

async fn seed_diary_attachment(th: &TestServer) -> (String, String, String) {
    let workspaces: Vec<UserWorkspace> = th.client.get("/users/me/workspaces").await.ok_json();
    let own_ws = workspaces
        .iter()
        .find(|w| w.kind == OrgKind::Personal)
        .expect("personal workspace")
        .id
        .clone();
    let diary: Value = th
        .client
        .post(
            &format!("/w/{own_ws}/diaries"),
            &json!({"title": "내 일기"}),
        )
        .await
        .created_json();
    let diary_id = diary["id"].as_str().expect("diary id").to_owned();
    let diary_file_res = upload_in(
        &th.client,
        &own_ws,
        &diary_id,
        "일기비밀첨부.hwpx",
        &build_simple_hwpx(&["개인일기첨부기밀MCP"]),
    )
    .await;
    diary_file_res.check_created();
    let diary_file_id = uploaded_id(&diary_file_res);
    let entry: Value = th
        .client
        .post(
            &format!("/w/{own_ws}/diaries/{diary_id}/entries"),
            &json!({"date": "2026-12-01", "place": "집"}),
        )
        .await
        .created_json();
    let entry_id = entry["id"].as_str().expect("entry id").to_owned();
    th.client
        .patch(
            &format!("/w/{own_ws}/diaries/{diary_id}/entries/{entry_id}"),
            &json!({"readAt": entry["updatedAt"], "body": body_with_file("오늘 일기", &diary_file_id)}),
        )
        .await
        .check_ok();
    (own_ws, diary_id, diary_file_id)
}

async fn seed_attachment_scene(th: &TestServer) -> AttachmentScene {
    let board = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let hwpx_bytes = build_simple_hwpx(&["제1조 계약 핵심 내용", "특약키워드MCP검증"]);
    let hwpx_id = upload_ok(&th.client, &board.id, "계약서.hwpx", &hwpx_bytes).await;
    let pdf_id = upload_ok(&th.client, &board.id, "예산안.pdf", b"%PDF-1.7\nbinary").await;
    let card: Value = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "계약 검토", "body": body_with_file("카드 본문", &hwpx_id)}),
        )
        .await
        .created_json();

    let wiki_id = new_wiki(&th.client).await;
    let docx_bytes = build_docx(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>회의 본문</w:t></w:r></w:p></w:body></w:document>"#,
        &[(
            "word/footnotes.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote><w:p><w:r><w:t>워드각주MCP고유키워드</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
        )],
    );
    let docx_id = upload_ok(&th.client, &wiki_id, "회의록.docx", &docx_bytes).await;
    let page = new_page(&th.client, &wiki_id, "", "위키 회의록", "초기").await;
    th.client
        .patch(
            &format!("{TEST_WS}/wikis/{wiki_id}/pages/{}", page.id),
            &json!({"readAt": page.updated_at, "body": body_with_file("위키 본문", &docx_id)}),
        )
        .await
        .check_ok();

    let course_id = create_course(&th.client, "open", "문서 강의").await;
    let long_korean = "가나다라마바사아자차카타파하 ".repeat(1500);
    assert!(
        long_korean.len() > 32 * 1024,
        "fixture must exceed 32 KiB: {}",
        long_korean.len()
    );
    let long_id = upload_ok(
        &th.client,
        &course_id,
        "장문교재.hwpx",
        &build_simple_hwpx(&[&long_korean]),
    )
    .await;

    let priv_board: Value = th
        .client2
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({"title": "Secret", "visibility": "private"}),
        )
        .await
        .created_json();
    let priv_board_id = priv_board["id"]
        .as_str()
        .expect("private board id")
        .to_owned();
    let priv_file_id = upload_ok(
        &th.client2,
        &priv_board_id,
        "비공개.hwpx",
        &build_simple_hwpx(&["비공개첨부비밀문구"]),
    )
    .await;
    let _: Value = th
        .client2
        .post(
            &format!("{TEST_WS}/boards/{priv_board_id}/cards"),
            &json!({"title": "비밀카드", "body": body_with_file("비밀", &priv_file_id)}),
        )
        .await
        .created_json();

    let (own_ws, diary_id, diary_file_id) = seed_diary_attachment(th).await;
    AttachmentScene {
        board_id: board.id,
        card_id: card["id"].as_str().expect("card id").to_owned(),
        hwpx_id,
        pdf_id,
        wiki_id,
        page_id: page.id,
        docx_id,
        course_id,
        long_id,
        priv_board_id,
        priv_file_id,
        own_ws,
        diary_id,
        diary_file_id,
    }
}

async fn assert_attachment_reads_and_search(scene: &AttachmentScene, reader: &Client) {
    let hwpx_text = called(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.board_id,
                "fileId": scene.hwpx_id}),
    )
    .await;
    assert_eq!(hwpx_text["fileId"], scene.hwpx_id, "{hwpx_text}");
    assert_eq!(hwpx_text["name"], "계약서.hwpx", "{hwpx_text}");
    assert_eq!(hwpx_text["extension"], ".hwpx", "{hwpx_text}");
    assert_eq!(hwpx_text["truncated"], false, "{hwpx_text}");
    assert!(
        hwpx_text["searchText"]
            .as_str()
            .expect("searchText")
            .contains("특약키워드MCP검증"),
        "{hwpx_text}"
    );

    let docx_text = called(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.wiki_id,
                "fileId": scene.docx_id}),
    )
    .await;
    assert_eq!(docx_text["name"], "회의록.docx", "{docx_text}");
    assert_eq!(docx_text["truncated"], false, "{docx_text}");
    assert!(
        docx_text["searchText"]
            .as_str()
            .expect("searchText")
            .contains("워드각주MCP고유키워드"),
        "{docx_text}"
    );

    let long_text = called(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.course_id,
                "fileId": scene.long_id}),
    )
    .await;
    assert_eq!(long_text["name"], "장문교재.hwpx", "{long_text}");
    assert_eq!(long_text["truncated"], true, "{long_text}");
    let excerpt = long_text["searchText"].as_str().expect("searchText");
    assert!(
        excerpt.len() <= 32 * 1024 && !excerpt.is_empty(),
        "truncated length out of bounds: {}",
        excerpt.len()
    );

    let pdf_text = called(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.board_id,
                "fileId": scene.pdf_id}),
    )
    .await;
    assert_eq!(pdf_text["name"], "예산안.pdf", "{pdf_text}");
    assert_eq!(pdf_text["searchText"], "", "{pdf_text}");
    assert_eq!(pdf_text["truncated"], false, "{pdf_text}");

    let hwpx_hits = called(
        reader,
        "search_workspace",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "q": "특약키워드MCP검증"}),
    )
    .await;
    assert_eq!(hwpx_hits["hits"][0]["id"], scene.card_id, "{hwpx_hits}");
    assert!(
        hwpx_hits["hits"][0]["snippet"]
            .to_string()
            .contains("계약서.hwpx"),
        "{hwpx_hits}"
    );
    let docx_hits = called(
        reader,
        "search_workspace",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "q": "워드각주MCP고유키워드"}),
    )
    .await;
    assert_eq!(docx_hits["hits"][0]["id"], scene.page_id, "{docx_hits}");
    assert!(
        docx_hits["hits"][0]["snippet"]
            .to_string()
            .contains("회의록.docx"),
        "{docx_hits}"
    );
}

async fn assert_attachment_isolation(
    th: &TestServer,
    scene: &AttachmentScene,
    reader: &Client,
    own_reader: &Client,
) {
    let cross_container = refused(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.board_id,
                "fileId": scene.docx_id}),
    )
    .await;
    assert_eq!(cross_container["status"], 404, "{cross_container}");

    let private_err = refused(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.priv_board_id,
                "fileId": scene.priv_file_id}),
    )
    .await;
    let unknown_err = refused(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": UNKNOWN_ID,
                "fileId": UNKNOWN_ID}),
    )
    .await;
    assert_eq!(private_err["status"], 404, "{private_err}");
    assert_eq!(
        private_err["detail"], unknown_err["detail"],
        "private board must not leak existence"
    );
    let priv_search = called(
        reader,
        "search_workspace",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "q": "비공개첨부비밀문구"}),
    )
    .await;
    assert_eq!(priv_search["hits"], json!([]), "{priv_search}");

    let nul_file = refused(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": scene.board_id,
                "fileId": "a\u{0}b"}),
    )
    .await;
    assert_eq!(nul_file["status"], 404, "{nul_file}");

    // Personal diary attachment: 0% exposure even when allowPersonalSpace is true.
    let diary_err = refused(
        own_reader,
        "get_file_text",
        &json!({"workspaceId": scene.own_ws, "containerId": scene.diary_id,
                "fileId": scene.diary_file_id}),
    )
    .await;
    assert_eq!(diary_err["status"], 404, "{diary_err}");
    assert_eq!(
        diary_err["detail"], unknown_err["detail"],
        "diary must answer identically to unknown container"
    );
    let diary_search = called(
        own_reader,
        "search_workspace",
        &json!({"workspaceId": scene.own_ws, "q": "개인일기첨부기밀MCP"}),
    )
    .await;
    assert_eq!(diary_search["hits"], json!([]), "{diary_search}");

    let no_own = refused(
        reader,
        "get_file_text",
        &json!({"workspaceId": scene.own_ws, "containerId": scene.diary_id,
                "fileId": scene.diary_file_id}),
    )
    .await;
    assert_eq!(no_own["status"], 404, "{no_own}");

    let other_org_ws = join_another_org(th).await;
    let p = refused(
        reader,
        "get_file_text",
        &json!({"workspaceId": other_org_ws, "containerId": UNKNOWN_ID,
                "fileId": UNKNOWN_ID}),
    )
    .await;
    assert_eq!(p["status"], 404, "{p}");

    let nul_container = call(
        reader,
        "get_file_text",
        &json!({"workspaceId": TEST_WORKSPACE_ID, "containerId": "a\u{0}b",
                "fileId": scene.hwpx_id}),
    )
    .await;
    assert_eq!(nul_container["isError"], true, "{nul_container}");
}

#[tokio::test]
async fn get_file_text_and_search_workspace_attachments_and_diary_zero_exposure() {
    let th = Setup::native()
        .search(SearchSettings {
            search_requests_per_second: 0,
            ..SearchSettings::default()
        })
        .start()
        .await
        .init_basic()
        .await;
    let scene = seed_attachment_scene(&th).await;

    // Confirm owner's HTTP session finds the diary attachment (proving it is indexed).
    let session_diary_hits: Vec<Value> = th
        .client
        .get(&format!("/w/{}/search?q=개인일기첨부기밀MCP", scene.own_ws))
        .await
        .ok_json();
    assert_eq!(
        session_diary_hits.len(),
        1,
        "owner session must see diary attachment hit"
    );

    let reader = agent_of(&th, &th.client, "read", &[TEST_WORKSPACE_ID]).await;
    let own_token: IssuedApiToken = th
        .client
        .post(
            "/users/me/api-tokens",
            &json!({"name": "own-agent", "scope": "read",
                    "workspaceIds": [TEST_WORKSPACE_ID],
                    "allowPersonalSpace": true, "password": PASSWORD}),
        )
        .await
        .created_json();
    let own_reader = th.client_with_token(&own_token.token);

    assert_attachment_reads_and_search(&scene, &reader).await;
    assert_attachment_isolation(&th, &scene, &reader, &own_reader).await;
    th.teardown().await;
}

async fn assert_out_of_reach_time_mutations(
    handle: &fvoci_server::app::App,
    user_id: &str,
    workspace_id: &str,
    entry_id: &str,
) {
    use fvoci_server::app::{DEFAULT_PER_PAGE, ListPage, TimeEntryQuery};
    use fvoci_server::error::ErrorKind;

    let page = ListPage {
        page: 0,
        per_page: DEFAULT_PER_PAGE,
    };
    assert_eq!(
        handle
            .list_workspace_time_entries(user_id, workspace_id, &TimeEntryQuery::default(), page)
            .await
            .expect_err("out-of-reach list must fail")
            .kind(),
        ErrorKind::NotFound,
        "out-of-reach list must return NotFound"
    );
    let patch = fvoci_model::TimeEntryPatch {
        note: Some("nope".to_owned()),
        ..fvoci_model::TimeEntryPatch::default()
    };
    assert_eq!(
        handle
            .patch_workspace_time_entry(user_id, workspace_id, entry_id, &patch)
            .await
            .expect_err("out-of-reach patch must fail")
            .kind(),
        ErrorKind::NotFound,
        "out-of-reach patch must return NotFound"
    );
    assert_eq!(
        handle
            .delete_workspace_time_entry(user_id, workspace_id, entry_id)
            .await
            .expect_err("out-of-reach delete must fail")
            .kind(),
        ErrorKind::NotFound,
        "out-of-reach delete must return NotFound"
    );
}

#[tokio::test]
async fn create_workspace_time_entry_enforces_workspace_reach_defense_in_depth() {
    use fvoci_model::{ContainerKinds, CreateTimeEntryRequest, TimeEntryKind};
    use fvoci_server::error::ErrorKind;

    let th = Setup::native().start().await.init_basic().await;
    let scene = seed_time_scene(&th).await;
    let user_id = th.client.me().await.id;
    let org_handle = th.app.clone().capped_to(ContainerKinds::SHARED);
    let test_ws_handle = org_handle.in_workspace(TEST_WORKSPACE_ID);
    let root_ws_handle = org_handle.in_workspace(ROOT_WORKSPACE_ID);

    // 1. Handle scoped to `TEST_WORKSPACE_ID` refuses `ROOT_WORKSPACE_ID` even for targetless entries.
    let cross_ws_req = CreateTimeEntryRequest {
        workspace_id: None,
        container_id: None,
        block_id: None,
        kind: TimeEntryKind::Work,
        started_at: 10_000,
        ended_at: 20_000,
        note: "cross-workspace attempt".to_owned(),
    };
    let err = test_ws_handle
        .create_workspace_time_entry(
            &user_id,
            ROOT_WORKSPACE_ID,
            WorkspaceRole::Admin,
            &cross_ws_req,
        )
        .await
        .expect_err("workspace-scoped handle must refuse sibling workspace");
    assert_eq!(err.kind(), ErrorKind::NotFound, "{err:?}");

    // 2. Unscoped org handle (`reach.workspace == None`) passed `ROOT_WORKSPACE_ID` refuses a
    //    `container_id` or `block_id` belonging to `TEST_WORKSPACE_ID`.
    for (cid, bid) in [
        (Some(scene.board.clone()), None),
        (None, Some(scene.card.clone())),
    ] {
        let foreign_target_req = CreateTimeEntryRequest {
            workspace_id: None,
            container_id: cid,
            block_id: bid,
            kind: TimeEntryKind::Work,
            started_at: 10_000,
            ended_at: 20_000,
            note: "foreign target".to_owned(),
        };
        let err = org_handle
            .create_workspace_time_entry(
                &user_id,
                ROOT_WORKSPACE_ID,
                WorkspaceRole::Admin,
                &foreign_target_req,
            )
            .await
            .expect_err("org handle must scope target lookup to workspace_id");
        assert_eq!(err.kind(), ErrorKind::NotFound, "{err:?}");
    }

    // 3. Valid in-reach creation succeeds, while list/patch/delete from an out-of-reach handle fail.
    let valid_req = CreateTimeEntryRequest {
        workspace_id: Some(TEST_WORKSPACE_ID.to_owned()),
        container_id: Some(scene.board.clone()),
        block_id: Some(scene.card.clone()),
        kind: TimeEntryKind::Work,
        started_at: 30_000,
        ended_at: 60_000,
        note: "in-reach".to_owned(),
    };
    let created = test_ws_handle
        .create_workspace_time_entry(
            &user_id,
            TEST_WORKSPACE_ID,
            WorkspaceRole::Admin,
            &valid_req,
        )
        .await
        .expect("in-reach create succeeds");
    assert_eq!(
        created.workspace_id.as_deref(),
        Some(TEST_WORKSPACE_ID),
        "created time entry must record target workspace_id"
    );

    assert_out_of_reach_time_mutations(&root_ws_handle, &user_id, TEST_WORKSPACE_ID, &created.id)
        .await;
    th.teardown().await;
}
