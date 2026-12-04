//! HTTP API integration tests for personal `.ics` calendar subscription feeds:
//! management CRUD, token rotation & revocation, SHA-256-only DB storage, RFC 5545
//! format/folding/CRLF-injection safety, permission revocation, and 0% personal diary
//! exposure.

use std::fmt::Write as _;

use fvoci_model::{CalendarFeedStatus, IssuedApiToken, IssuedCalendarFeed};
use fvoci_store::testing::time_sql;
use reqwest::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::common::{Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WS};
use crate::diaries::{a_diary, write_body, written};
use crate::fake_oidc::FakeProvider;
use crate::oidc::{org_of, server_for, set_provider};
use crate::own_space::own_workspace;
use crate::sso::admin_through_provider;

const DIARY_SENTINEL: &str = "PRIVATE-DIARY-SECRET-0x9f8e7d";
const SCORE_SENTINEL: &str = "PRIVATE-EXAM-SCORE-NOTE-0x4b2a";

fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn extract_feed_path(https_url: &str) -> &str {
    let idx = https_url
        .find("/api/v1/calendar/")
        .expect("httpsUrl contains /api/v1/calendar/");
    &https_url[idx..]
}

fn extract_raw_token(https_url: &str) -> &str {
    let path = extract_feed_path(https_url);
    path.strip_prefix("/api/v1/calendar/")
        .and_then(|rest| rest.strip_suffix(".ics"))
        .expect("calendar URL ends with .ics")
}

fn unfold_ics(ics: &str) -> Vec<String> {
    assert!(ics.ends_with("\r\n"), "ICS must terminate with CRLF");
    let stripped = ics.replace("\r\n", "");
    assert!(
        !stripped.contains('\r') && !stripped.contains('\n'),
        "ICS must never contain bare CR or LF"
    );
    for line in ics.split("\r\n") {
        assert!(
            line.len() <= 75,
            "RFC 5545 line exceeds 75 octets ({} bytes): {line:?}",
            line.len()
        );
    }
    ics.replace("\r\n ", "")
        .split("\r\n")
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

async fn fetch_ics(base_url: &str, path: &str) -> (StatusCode, reqwest::header::HeaderMap, String) {
    let http = reqwest::Client::new();
    let resp = http
        .get(format!("{base_url}{path}"))
        .send()
        .await
        .expect("fetch .ics");
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp.text().await.expect("read .ics body");
    (status, headers, body)
}

async fn create_due_board(client: &Client, ws: &str, visibility: &str, title: &str) -> String {
    let resp = client
        .post(
            &format!("{ws}/boards"),
            &json!({
                "visibility": visibility,
                "title": title,
                "dueDatePropertyId": "due",
                "cardProperties": [
                    {"id": "assignee", "name": "Assignee", "type": "person", "options": []},
                    {"id": "due", "name": "Due", "type": "date", "options": []},
                    {"id": "status", "name": "Status", "type": "select", "options": [
                        {"id": "todo", "label": "Todo", "color": "default"},
                        {"id": "done", "label": "Done", "color": "green"}
                    ]}
                ],
                "doneWhen": {"propertyId": "status", "optionIds": ["done"]}
            }),
        )
        .await;
    resp.check_created();
    resp.value()["id"].as_str().expect("board id").to_owned()
}

async fn create_card(
    client: &Client,
    ws: &str,
    board_id: &str,
    title: &str,
    assignee_id: &str,
    due_value: Value,
    status_id: &str,
) -> String {
    let resp = client
        .post(
            &format!("{ws}/boards/{board_id}/cards"),
            &json!({
                "title": title,
                "properties": {
                    "assignee": assignee_id,
                    "due": due_value,
                    "status": status_id
                }
            }),
        )
        .await;
    resp.check_created();
    resp.value()["id"].as_str().expect("card id").to_owned()
}

async fn seed_course_with_events(client: &Client, ws: &str, today_str: &str) {
    let course_resp = client
        .post(
            &format!("{ws}/courses"),
            &json!({"visibility": "private", "title": "Algorithms"}),
        )
        .await;
    course_resp.check_created();
    let course_id = course_resp.value()["id"]
        .as_str()
        .expect("course id")
        .to_owned();
    let unit_resp = client
        .post(
            &format!("{ws}/courses/{course_id}/units"),
            &json!({"kind": "unit", "title": "Dynamic Programming"}),
        )
        .await;
    unit_resp.check_created();
    let unit_id = unit_resp.value()["id"]
        .as_str()
        .expect("unit id")
        .to_owned();
    client
        .post(
            &format!("{ws}/courses/{course_id}/meetings"),
            &json!({
                "title": "Weekly Study",
                "startsAt": fvoci_server::auth::now_millis() + 2 * 86_400_000,
                "location": "Room 301; Wing B, Floor 3\\West",
                "notes": "Agenda; item 1, item 2\nATTACH:https://evil.example"
            }),
        )
        .await
        .check_created();
    let exam_day = fvoci_model::add_days(today_str, 7).expect("exam_day");
    let exam_resp = client
        .post(
            &format!("{ws}/courses/{course_id}/exams"),
            &json!({
                "title": "Final Exam",
                "examDate": exam_day,
                "maxScore": 100.0,
                "description": "Comprehensive exam"
            }),
        )
        .await;
    exam_resp.check_created();
    let exam_id = exam_resp.value()["id"]
        .as_str()
        .expect("exam id")
        .to_owned();
    client
        .put(
            &format!("{ws}/courses/{course_id}/exams/{exam_id}/my-score"),
            &json!({"score": 95.0, "note": SCORE_SENTINEL}),
        )
        .await
        .check_ok();
    let review_day = fvoci_model::add_days(today_str, 4).expect("review_day");
    client
        .post(
            &format!("{ws}/courses/{course_id}/units/{unit_id}/reviews"),
            &json!({"scheduledDate": review_day, "intervalDays": 7}),
        )
        .await
        .check_created();
}

fn assert_issued_urls<'a>(issued: &'a IssuedCalendarFeed, server_url: &str) -> &'a str {
    assert!(issued.active, "newly issued feed must be active");
    assert!(
        issued.https_url.starts_with(server_url),
        "httpsUrl must use configured server_url"
    );
    assert!(
        issued.webcal_url.starts_with("webcal://"),
        "webcalUrl must use webcal:// scheme"
    );
    let feed_path = extract_feed_path(&issued.https_url);
    assert!(
        issued.webcal_url.ends_with(feed_path),
        "webcalUrl must share feed path with httpsUrl"
    );
    let token = extract_raw_token(&issued.https_url);
    assert_eq!(token.len(), 43, "256-bit base64url token");
    token
}

#[tokio::test]
async fn calendar_feed_token_lifecycle_sha256_storage_rotation_and_revocation() {
    let th = Setup::local_mode().start().await.init_basic().await;

    // Unauthenticated callers are rejected with 401.
    let anon = th.anonymous();
    anon.get("/users/me/calendar-feed")
        .await
        .check_status(StatusCode::UNAUTHORIZED);
    anon.post("/users/me/calendar-feed", &json!({}))
        .await
        .check_status(StatusCode::UNAUTHORIZED);
    anon.delete("/users/me/calendar-feed")
        .await
        .check_status(StatusCode::UNAUTHORIZED);

    let status: CalendarFeedStatus = th.client.get("/users/me/calendar-feed").await.ok_json();
    assert_eq!(status, CalendarFeedStatus::default());

    let issued: IssuedCalendarFeed = th
        .client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let token1 = assert_issued_urls(&issued, th.app.settings().server_url().as_str());

    // DB stores ONLY the SHA-256 hex digest, never the plaintext token.
    let stored_hashes = th
        .app
        .store()
        .texts_unchecked("SELECT token_hash FROM calendar_feed_tokens")
        .await
        .expect("read token_hash");
    assert_eq!(stored_hashes, vec![sha256_hex(token1)]);

    // GET never re-exposes the plaintext token or subscription URLs.
    let raw_status = th.client.get("/users/me/calendar-feed").await;
    raw_status.check_ok();
    assert!(!raw_status.text().contains(token1));
    assert!(!raw_status.text().contains("webcal://"));
    let status_after_issue: CalendarFeedStatus = raw_status.ok_json();
    assert_eq!(status_after_issue.created_at, Some(issued.created_at));
    assert_eq!(status_after_issue.last_used_at, None);

    // Fetch live .ics feed without any session cookie (missing .ics suffix returns 404).
    let (no_ext, _, _) = fetch_ics(&th.base_url, &format!("/api/v1/calendar/{token1}")).await;
    assert_eq!(no_ext, StatusCode::NOT_FOUND);
    let (code, headers, body) = fetch_ics(&th.base_url, extract_feed_path(&issued.https_url)).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("text/calendar; charset=utf-8")
    );
    assert_eq!(
        headers.get("cache-control").and_then(|v| v.to_str().ok()),
        Some("private, no-store")
    );
    let lines = unfold_ics(&body);
    assert_eq!(lines.first().map(String::as_str), Some("BEGIN:VCALENDAR"));
    assert_eq!(lines.last().map(String::as_str), Some("END:VCALENDAR"));

    let status_used: CalendarFeedStatus = th.client.get("/users/me/calendar-feed").await.ok_json();
    assert!(status_used.last_used_at.is_some());

    // Rotate -> old URL 404, new URL 200; revoke -> new URL 404.
    let rotated: IssuedCalendarFeed = th
        .client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    assert_ne!(rotated.https_url, issued.https_url);
    assert_eq!(
        fetch_ics(&th.base_url, extract_feed_path(&issued.https_url))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        fetch_ics(&th.base_url, extract_feed_path(&rotated.https_url))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        fetch_ics(&th.base_url, "/api/v1/calendar/not-a-valid-token.ics")
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    th.client
        .delete("/users/me/calendar-feed")
        .await
        .check_no_content();
    assert_eq!(
        fetch_ics(&th.base_url, extract_feed_path(&rotated.https_url))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let status_revoked: CalendarFeedStatus =
        th.client.get("/users/me/calendar-feed").await.ok_json();
    assert_eq!(status_revoked, CalendarFeedStatus::default());
}

#[tokio::test]
async fn calendar_feed_includes_cards_courses_reviews_blocks_crlf_and_excludes_diaries() {
    let th = Setup::local_mode().start().await.init_basic().await;
    let me = th.client.me().await;

    let board_id = create_due_board(&th.client, TEST_WS, "open", "Project;Alpha,Beta\\2026").await;
    let today_str = fvoci_model::utc_date(fvoci_server::auth::now_millis()).expect("today");
    let due_day = fvoci_model::add_days(&today_str, 3).expect("due_day");
    let due_ts = fvoci_server::auth::now_millis() + 5 * 86_400_000;
    create_card(
        &th.client,
        TEST_WS,
        &board_id,
        "Ship v1\r\nBEGIN:VEVENT\r\nSUMMARY:Injected;card,hack\\x",
        &me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;
    create_card(
        &th.client,
        TEST_WS,
        &board_id,
        "Timed Deadline 한글테스트🎉",
        &me.id,
        json!({"from": due_ts}),
        "todo",
    )
    .await;
    create_card(
        &th.client,
        TEST_WS,
        &board_id,
        "Completed Card Should Hide",
        &me.id,
        json!({"from": due_day}),
        "done",
    )
    .await;

    seed_course_with_events(&th.client, TEST_WS, &today_str).await;

    // Personal Diary with today's entry — MUST have 0% exposure!
    let own_ws = format!("/w/{}", own_workspace(&th.client).await.id);
    let diary_path = a_diary(&th.client, &own_ws).await;
    let entry = written(
        &th.client,
        &diary_path,
        &json!({
            "date": today_str,
            "place": DIARY_SENTINEL
        }),
    )
    .await;
    let entry_id = entry["id"].as_str().expect("entry id");
    write_body(
        &th.client,
        &format!("{diary_path}/entries/{entry_id}"),
        &entry,
        DIARY_SENTINEL,
    )
    .await;

    let issued: IssuedCalendarFeed = th
        .client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let (status, _, ics) = fetch_ics(&th.base_url, extract_feed_path(&issued.https_url)).await;
    assert_eq!(status, StatusCode::OK);

    let lines = unfold_ics(&ics);
    let event_count = lines
        .iter()
        .filter(|l| l.as_str() == "BEGIN:VEVENT")
        .count();
    assert_eq!(event_count, 5, "expected 5 events:\n{ics}");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Timed Deadline 한글테스트🎉"))
    );
    assert!(lines.iter().any(|l| l.contains("Weekly Study")));
    assert!(lines.iter().any(|l| l.contains("Final Exam")));
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Review: Dynamic Programming"))
    );
    assert!(!ics.contains("Completed Card Should Hide"));
    assert!(
        lines
            .iter()
            .any(|l| l == r"LOCATION:Room 301\; Wing B\, Floor 3\\West")
    );
    assert!(
        lines
            .iter()
            .any(|l| { l == r"SUMMARY:Ship v1\nBEGIN:VEVENT\nSUMMARY:Injected\;card\,hack\\x" })
    );
    assert!(!lines.iter().any(|l| l.starts_with("ATTACH:")));
    assert!(!ics.contains(DIARY_SENTINEL), "diary must never leak");
    assert!(!ics.contains(SCORE_SENTINEL), "exam score must never leak");
}

#[tokio::test]
async fn calendar_feed_enforces_live_permission_revocation_and_user_isolation() {
    let th = Setup::local_mode().start().await.init_basic().await;
    let bob_me = th.client2.me().await;
    let today_str = fvoci_model::utc_date(fvoci_server::auth::now_millis()).expect("today");
    let due_day = fvoci_model::add_days(&today_str, 2).expect("due_day");

    let board_id = create_due_board(&th.client, TEST_WS, "private", "Private Roadmap").await;
    th.client
        .post(
            &format!("{TEST_WS}/containers/{board_id}/members"),
            &json!({"containerId": board_id, "userId": bob_me.id, "role": "editor"}),
        )
        .await
        .check_ok();
    create_card(
        &th.client,
        TEST_WS,
        &board_id,
        "Bob Secret Task",
        &bob_me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;

    let course_resp = th
        .client
        .post(
            &format!("{TEST_WS}/courses"),
            &json!({"visibility": "private", "title": "Private Seminar"}),
        )
        .await;
    course_resp.check_created();
    let course_id = course_resp.value()["id"]
        .as_str()
        .expect("course id")
        .to_owned();
    th.client
        .post(
            &format!("{TEST_WS}/containers/{course_id}/members"),
            &json!({"containerId": course_id, "userId": bob_me.id, "role": "viewer"}),
        )
        .await
        .check_ok();
    th.client
        .post(
            &format!("{TEST_WS}/courses/{course_id}/meetings"),
            &json!({
                "title": "Seminar Kickoff",
                "startsAt": fvoci_server::auth::now_millis() + 86_400_000,
                "location": "",
                "notes": ""
            }),
        )
        .await
        .check_created();

    let bob_feed: IssuedCalendarFeed = th
        .client2
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let feed_path = extract_feed_path(&bob_feed.https_url);

    let (status, _, ics_before) = fetch_ics(&th.base_url, feed_path).await;
    assert_eq!(status, StatusCode::OK);
    assert!(ics_before.contains("Bob Secret Task"));
    assert!(ics_before.contains("Seminar Kickoff"));

    // Revoke Bob's access to both private containers -> items disappear on next poll.
    th.client
        .delete(&format!(
            "{TEST_WS}/containers/{board_id}/members/{}",
            bob_me.id
        ))
        .await
        .check_no_content();
    th.client
        .delete(&format!(
            "{TEST_WS}/containers/{course_id}/members/{}",
            bob_me.id
        ))
        .await
        .check_no_content();

    let (status_after, _, ics_after) = fetch_ics(&th.base_url, feed_path).await;
    assert_eq!(status_after, StatusCode::OK);
    assert!(!ics_after.contains("Bob Secret Task"));
    assert!(!ics_after.contains("Seminar Kickoff"));
}

#[tokio::test]
async fn calendar_feed_excludes_personal_space_including_under_sso_only_session() {
    let fake = FakeProvider::start().await;
    let th = server_for(&fake).await;
    let org_id = org_of(&th).await;
    set_provider(&th, &org_id, &fake).await;

    let me = th.client.me().await;
    let today_str = fvoci_model::utc_date(fvoci_server::auth::now_millis()).expect("today");
    let due_day = fvoci_model::add_days(&today_str, 3).expect("due_day");

    // Seed shared workspace card + personal space board card & course meeting.
    let shared_ws = format!("/w/{ROOT_WORKSPACE_ID}");
    let shared_board = create_due_board(&th.client, &shared_ws, "open", "Shared Board").await;
    create_card(
        &th.client,
        &shared_ws,
        &shared_board,
        "Shared Visible Card",
        &me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;

    let own_ws = format!("/w/{}", own_workspace(&th.client).await.id);
    let own_board = create_due_board(&th.client, &own_ws, "private", "Personal Board").await;
    create_card(
        &th.client,
        &own_ws,
        &own_board,
        "Personal Secret Card",
        &me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;
    let own_course = th
        .client
        .post(
            &format!("{own_ws}/courses"),
            &json!({"visibility": "private", "title": "Personal Course"}),
        )
        .await;
    own_course.check_created();
    let own_course_id = own_course.value()["id"]
        .as_str()
        .expect("course id")
        .to_owned();
    th.client
        .post(
            &format!("{own_ws}/courses/{own_course_id}/meetings"),
            &json!({
                "title": "Personal Secret Meeting",
                "startsAt": fvoci_server::auth::now_millis() + 86_400_000,
                "location": "",
                "notes": ""
            }),
        )
        .await
        .check_created();

    // SSO-only session is blocked from personal space (401 password_sign_in_required),
    // yet can still mint a calendar feed — which MUST exclude all personal-space items.
    let sso_client = admin_through_provider(&th, &fake, &org_id).await;
    let own_blocked = sso_client.get(&format!("{own_ws}/boards")).await;
    own_blocked.check_status(StatusCode::UNAUTHORIZED);
    assert_eq!(own_blocked.error_reason(), "password_sign_in_required");

    let issued: IssuedCalendarFeed = sso_client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let (status, _, ics) = fetch_ics(&th.base_url, extract_feed_path(&issued.https_url)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(ics.contains("Shared Visible Card"));
    assert!(!ics.contains("Personal Secret Card"));
    assert!(!ics.contains("Personal Secret Meeting"));

    th.teardown().await;
    fake.stop();
}

#[tokio::test]
async fn calendar_feed_returns_404_on_invalid_utf8_and_enforces_account_and_pat_guards() {
    let th = Setup::local_mode().start().await.init_basic().await;
    let me = th.client.me().await;

    // Invalid UTF-8 path parameter answers uniform 404 Not Found (never 400).
    let (bad_utf8, _, _) = fetch_ics(&th.base_url, "/api/v1/calendar/%FF.ics").await;
    assert_eq!(bad_utf8, StatusCode::NOT_FOUND);

    // Personal API tokens are forbidden on account-level calendar feed management routes.
    let pat: IssuedApiToken = th
        .client
        .post(
            "/users/me/api-tokens",
            &json!({"name": "agent", "scope": "write", "workspaceIds": [ROOT_WORKSPACE_ID]}),
        )
        .await
        .created_json();
    let agent = th.client_with_token(&pat.token);
    for resp in [
        agent.get("/users/me/calendar-feed").await,
        agent.post("/users/me/calendar-feed", &json!({})).await,
        agent.delete("/users/me/calendar-feed").await,
    ] {
        resp.check_status(StatusCode::FORBIDDEN);
        assert_eq!(resp.error_reason(), "token_forbidden_endpoint");
    }

    let issued: IssuedCalendarFeed = th
        .client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let feed_path = extract_feed_path(&issued.https_url);
    assert_eq!(fetch_ics(&th.base_url, feed_path).await.0, StatusCode::OK);

    // processing_suspended_at blocks both management API (403) and live .ics feed (404).
    let now_sql = time_sql(fvoci_server::auth::now_millis());
    th.app
        .store()
        .system()
        .execute_unchecked(&format!(
            "UPDATE users SET processing_suspended_at = {now_sql}, processing_suspended_reason = 'audit' WHERE id = '{}'",
            me.id
        ))
        .await
        .expect("suspend user");
    for resp in [
        th.client.get("/users/me/calendar-feed").await,
        th.client.post("/users/me/calendar-feed", &json!({})).await,
        th.client.delete("/users/me/calendar-feed").await,
    ] {
        resp.check_status(StatusCode::FORBIDDEN);
        assert_eq!(resp.error_reason(), "processing_suspended");
    }
    assert_eq!(
        fetch_ics(&th.base_url, feed_path).await.0,
        StatusCode::NOT_FOUND
    );

    // Soft-deleted and erased accounts also return 404 on live .ics fetches.
    th.app
        .store()
        .system()
        .execute_unchecked(&format!(
            "UPDATE users SET processing_suspended_at = NULL, processing_suspended_reason = NULL, deleted_at = {now_sql} WHERE id = '{}'",
            me.id
        ))
        .await
        .expect("soft delete user");
    assert_eq!(
        fetch_ics(&th.base_url, feed_path).await.0,
        StatusCode::NOT_FOUND
    );
    th.app
        .store()
        .system()
        .execute_unchecked(&format!(
            "UPDATE users SET erase_started_at = {now_sql}, erased_at = {now_sql} WHERE id = '{}'",
            me.id
        ))
        .await
        .expect("mark erased");
    assert_eq!(
        fetch_ics(&th.base_url, feed_path).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn calendar_feed_excludes_trashed_cards_trashed_containers_and_removed_members() {
    let th = Setup::local_mode().start().await.init_basic().await;
    let bob_me = th.client2.me().await;
    let org_id = org_of(&th).await;
    let today_str = fvoci_model::utc_date(fvoci_server::auth::now_millis()).expect("today");
    let due_day = fvoci_model::add_days(&today_str, 2).expect("due_day");

    let board1 = create_due_board(&th.client, ROOT_WS, "open", "Board One").await;
    let board2 = create_due_board(&th.client, ROOT_WS, "open", "Board Two").await;
    let board3 = create_due_board(&th.client, TEST_WS, "open", "Board Three").await;
    let card_trash_id = create_card(
        &th.client,
        ROOT_WS,
        &board1,
        "Card To Trash",
        &bob_me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;
    create_card(
        &th.client,
        ROOT_WS,
        &board2,
        "Card On Trashed Board",
        &bob_me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;
    create_card(
        &th.client,
        ROOT_WS,
        &board1,
        "Card Before Workspace Removal",
        &bob_me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;
    create_card(
        &th.client,
        TEST_WS,
        &board3,
        "Card Before Org Removal",
        &bob_me.id,
        json!({"from": due_day}),
        "todo",
    )
    .await;

    let bob_feed: IssuedCalendarFeed = th
        .client2
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let feed_path = extract_feed_path(&bob_feed.https_url);

    let (status, _, ics0) = fetch_ics(&th.base_url, feed_path).await;
    assert_eq!(status, StatusCode::OK);
    assert!(ics0.contains("Card To Trash"));
    assert!(ics0.contains("Card On Trashed Board"));
    assert!(ics0.contains("Card Before Workspace Removal"));
    assert!(ics0.contains("Card Before Org Removal"));

    // Trash card -> excluded immediately.
    th.client
        .post(
            &format!("{ROOT_WS}/boards/{board1}/cards/batch-delete"),
            &json!({"cardIds": [card_trash_id]}),
        )
        .await
        .check_no_content();
    assert!(
        !fetch_ics(&th.base_url, feed_path)
            .await
            .2
            .contains("Card To Trash")
    );

    // Trash board -> excluded immediately.
    th.client
        .delete(&format!("{ROOT_WS}/containers/{board2}"))
        .await
        .check_no_content();
    assert!(
        !fetch_ics(&th.base_url, feed_path)
            .await
            .2
            .contains("Card On Trashed Board")
    );

    // Remove Bob from ROOT_WS -> ROOT_WS card excluded while TEST_WS card remains.
    th.client
        .delete(&format!("{ROOT_WS}/members/{}", bob_me.id))
        .await
        .check_no_content();
    let (_, _, ics_ws) = fetch_ics(&th.base_url, feed_path).await;
    assert!(!ics_ws.contains("Card Before Workspace Removal"));
    assert!(ics_ws.contains("Card Before Org Removal"));

    // Remove Bob from the organization -> TEST_WS card excluded immediately.
    th.client
        .delete(&format!("/org/{org_id}/members/{}", bob_me.id))
        .await
        .check_no_content();
    assert!(
        !fetch_ics(&th.base_url, feed_path)
            .await
            .2
            .contains("Card Before Org Removal")
    );
}

/// The first Monday after the day `day` (`YYYY-MM-DD`), as a day of the same form.
fn monday_after(day: &str) -> String {
    day.parse::<jiff::civil::Date>()
        .expect("a date")
        .nth_weekday(1, jiff::civil::Weekday::Monday)
        .expect("a Monday")
        .to_string()
}

#[tokio::test]
async fn calendar_feed_emits_rrule_for_due_anchored_recurring_cards_due_on_a_date_only() {
    let th = Setup::local_mode().start().await.init_basic().await;
    let me = th.client.me().await;
    let board_id = create_due_board(&th.client, ROOT_WS, "private", "Recurring Feed").await;
    let today_str = fvoci_model::day_at(
        fvoci_server::auth::now_millis(),
        &fvoci_model::TimeZone::default(),
    )
    .expect("today");
    // On one of its weekdays: a rule on weekdays from any other day is left out.
    let due_day = monday_after(&fvoci_model::add_days(&today_str, 3).expect("due_day"));
    let until_day = fvoci_model::add_days(&today_str, 30).expect("until_day");
    let expected_until = until_day.replace('-', "");

    th.client
        .post(
            &format!("{ROOT_WS}/boards/{board_id}/cards"),
            &json!({
                "title": "Standup Due Anchored",
                "properties": {
                    "assignee": me.id,
                    "due": {"from": due_day},
                    "status": "todo"
                },
                "recurrence": {
                    "every": 2,
                    "unit": "week",
                    "anchor": "due",
                    "byWeekday": ["mon", "wed"],
                    "until": until_day
                }
            }),
        )
        .await
        .check_created();

    th.client
        .post(
            &format!("{ROOT_WS}/boards/{board_id}/cards"),
            &json!({
                "title": "Chore Done Anchored",
                "properties": {
                    "assignee": me.id,
                    "due": {"from": due_day},
                    "status": "todo"
                },
                "recurrence": {
                    "every": 1,
                    "unit": "week",
                    "anchor": "done"
                }
            }),
        )
        .await
        .check_created();

    // Due at a time, it keeps its wall-clock time and weekday where it is completed,
    // which no rule from its UTC `DTSTART` keeps: its event is its next due point alone.
    th.client
        .post(
            &format!("{ROOT_WS}/boards/{board_id}/cards"),
            &json!({
                "title": "Timed Weekly",
                "properties": {
                    "assignee": me.id,
                    "due": {"from": fvoci_server::auth::now_millis() + 3 * 86_400_000},
                    "status": "todo"
                },
                "recurrence": {
                    "every": 1,
                    "unit": "week",
                    "anchor": "due",
                    "byWeekday": ["mon"]
                }
            }),
        )
        .await
        .check_created();

    let issued: IssuedCalendarFeed = th
        .client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let feed_path = extract_feed_path(&issued.https_url);
    let (status, _, ics) = fetch_ics(&th.base_url, feed_path).await;
    assert_eq!(status, StatusCode::OK);
    let lines = unfold_ics(&ics);
    assert!(
        lines.iter().any(|line| line == "SUMMARY:Timed Weekly"),
        "the timed card is in the feed: {lines:?}"
    );
    let expected_rrule =
        format!("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST=MO;UNTIL={expected_until}");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("RRULE:"))
            .count(),
        1,
        "only the due-anchored card due on a date should emit RRULE: {lines:?}"
    );
    assert!(
        lines.contains(&expected_rrule),
        "expected {expected_rrule} in {lines:?}"
    );
    th.teardown().await;
}

/// The `RRULE` of each card of the feed by its title, `None` for an event without one.
fn rules_by_summary(lines: &[String]) -> std::collections::BTreeMap<String, Option<String>> {
    let mut rules = std::collections::BTreeMap::new();
    let (mut summary, mut rule) = (None, None);
    for line in lines {
        if line == "BEGIN:VEVENT" {
            (summary, rule) = (None, None);
        } else if let Some(title) = line.strip_prefix("SUMMARY:") {
            summary = Some(title.to_owned());
        } else if let Some(value) = line.strip_prefix("RRULE:") {
            rule = Some(value.to_owned());
        } else if line == "END:VEVENT"
            && let Some(title) = summary.take()
        {
            rules.insert(title, rule.take());
        }
    }
    rules
}

/// A card titled `title` assigned to `assignee`, due from `first` to `last` (on `first`
/// where the two are one day) and repeating by `recurrence`.
fn ranged_card(
    title: &str,
    recurrence: &Value,
    first: jiff::civil::Date,
    last: jiff::civil::Date,
    assignee: &str,
) -> Value {
    let due = if first == last {
        json!({"from": first.to_string()})
    } else {
        json!({"from": first.to_string(), "to": last.to_string()})
    };
    json!({
        "title": title,
        "properties": {"assignee": assignee, "due": due, "status": "todo"},
        "recurrence": recurrence,
    })
}

/// A card due on a range of dates repeats in the feed by the rule of its deadlines (the
/// range's last days), or by none where no rule counted from its last day gives them: a
/// rule of Mondays for a card whose deadlines are Wednesdays would put every one of them
/// on the wrong day.
#[tokio::test]
async fn calendar_feed_gives_a_ranged_card_the_rule_of_its_deadlines_or_none() {
    use jiff::civil::{Date, Weekday};

    let th = Setup::local_mode().start().await.init_basic().await;
    let me = th.client.me().await;
    let board_id = create_due_board(&th.client, ROOT_WS, "private", "Ranged Feed").await;
    let today: Date = fvoci_model::day_at(
        fvoci_server::auth::now_millis(),
        &fvoci_model::TimeZone::default(),
    )
    .expect("today")
    .parse()
    .expect("a date");
    let after = |days: i64| {
        today
            .checked_add(jiff::Span::new().days(days))
            .expect("a day")
    };
    let on = |weekday: Weekday| after(7).nth_weekday(1, weekday).expect("a weekday");
    let monday = on(Weekday::Monday);
    let friday = on(Weekday::Friday);
    let month = after(40).first_of_month();
    let day = |date: Date, days: i64| {
        date.checked_add(jiff::Span::new().days(days))
            .expect("a day")
    };
    let cases = [
        (
            "Monday rule Mon-Wed",
            json!({"every": 1, "unit": "week", "anchor": "due", "byWeekday": ["mon"]}),
            monday,
            day(monday, 2),
            None,
        ),
        (
            "Friday fortnight Fri-Mon",
            json!({"every": 2, "unit": "week", "anchor": "due", "byWeekday": ["fri"]}),
            friday,
            day(friday, 3),
            None,
        ),
        (
            "Monthly across a month's end",
            json!({"every": 1, "unit": "month", "anchor": "due"}),
            day(month, 24),
            day(month, 33),
            None,
        ),
        (
            "Monthly within a month",
            json!({"every": 1, "unit": "month", "anchor": "due"}),
            day(month, 9),
            day(month, 11),
            Some("FREQ=MONTHLY"),
        ),
        (
            "Weekly Mon-Wed",
            json!({"every": 1, "unit": "week", "anchor": "due"}),
            monday,
            day(monday, 2),
            Some("FREQ=WEEKLY"),
        ),
        (
            "Monday rule one Monday",
            json!({"every": 1, "unit": "week", "anchor": "due", "byWeekday": ["mon"]}),
            monday,
            monday,
            Some("FREQ=WEEKLY;BYDAY=MO"),
        ),
    ];
    for (title, recurrence, first, last, _) in &cases {
        let card = ranged_card(title, recurrence, *first, *last, &me.id);
        th.client
            .post(&format!("{ROOT_WS}/boards/{board_id}/cards"), &card)
            .await
            .check_created();
    }

    let issued: IssuedCalendarFeed = th
        .client
        .post("/users/me/calendar-feed", &json!({}))
        .await
        .created_json();
    let (status, _, ics) = fetch_ics(&th.base_url, extract_feed_path(&issued.https_url)).await;
    assert_eq!(status, StatusCode::OK);
    let lines = unfold_ics(&ics);
    let rules = rules_by_summary(&lines);
    for (title, _, _, last, expected) in &cases {
        assert_eq!(
            rules.get(*title),
            Some(&expected.map(str::to_owned)),
            "{title} (due until {last}): {lines:?}"
        );
        let start = format!("DTSTART;VALUE=DATE:{}", last.strftime("%Y%m%d"));
        assert!(
            lines.contains(&start),
            "{title} starts on its deadline {last}: {lines:?}"
        );
    }
    th.teardown().await;
}
