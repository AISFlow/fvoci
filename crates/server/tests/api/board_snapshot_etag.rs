//! A board's snapshot asked about again (`If-None-Match`): answered 304 with no body
//! while it reads the same for whoever asks, and with the whole of it, under another
//! tag, once anything it tells them changed: a card, a member's name, what they may do
//! there, whom they see. Each reader has tags of their own, kept by them alone.

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::board_snapshot::{Populated, populated, snapshot_path};
use crate::common::{ApiResponse, Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup};

/// The snapshot of `board` as `client` asks for it, naming `tag` as the one it keeps.
async fn asked(client: &Client, board: &str, tag: Option<&str>) -> ApiResponse {
    let mut request = client.request(Method::GET, &snapshot_path(board));
    if let Some(tag) = tag {
        request = request.header("If-None-Match", tag);
    }
    Client::send(request).await
}

/// The tag of the snapshot of `board` as `client` reads it now.
async fn tag_of(client: &Client, board: &str) -> String {
    let answer = asked(client, board, None).await;
    answer.check_ok();
    answer.header("etag")
}

#[track_caller]
fn check_kept_by_the_reader_alone(answer: &ApiResponse) {
    assert_eq!(
        answer.header("cache-control"),
        "private, no-cache",
        "kept by the reader alone, asked about each time"
    );
    assert_eq!(
        answer.header("vary"),
        "Cookie, Authorization",
        "of whoever the session is"
    );
}

#[tokio::test]
async fn a_snapshot_asked_about_again_unchanged_is_answered_without_its_body() {
    let th = Setup::native().start().await.init_basic().await;
    let Populated { board, admin, .. } = populated(&th).await;
    let first = asked(&admin, &board, None).await;
    first.check_ok();
    check_kept_by_the_reader_alone(&first);
    let tag = first.header("etag");
    assert!(
        tag.len() == 66 && tag.starts_with('"') && tag.ends_with('"'),
        "a strong tag: {tag}"
    );
    let told: Value = first.ok_json();
    assert_eq!(told["usersComplete"], json!(true));

    for asking in [tag.clone(), format!("W/{tag}"), format!("\"other\", {tag}")] {
        let again = asked(&admin, &board, Some(&asking)).await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED, "{asking}");
        assert!(again.body.is_empty(), "no body: {}", again.text());
        assert_eq!(again.header("etag"), tag);
        check_kept_by_the_reader_alone(&again);
    }
    let other = asked(&admin, &board, Some("\"other\"")).await;
    other.check_ok();
    assert_eq!(other.body, first.body, "the whole of it, as it was");
    th.teardown().await;
}

#[tokio::test]
async fn the_tag_changes_with_whatever_the_snapshot_tells_its_reader() {
    let th = Setup::native().start().await.init_basic().await;
    let opened = populated(&th).await;
    let board = opened.board.as_str();
    let (admin, editor, guest) = (&opened.admin, &opened.editor, &opened.guest);
    let tags = [
        tag_of(admin, board).await,
        tag_of(editor, board).await,
        tag_of(guest, board).await,
    ];
    assert!(
        tags[0] != tags[1] && tags[1] != tags[2] && tags[0] != tags[2],
        "each reader has a tag of their own: {tags:?}"
    );
    // A tag is of its reader: another's is no tag of theirs.
    asked(editor, board, Some(&tags[0])).await.check_ok();

    let changed = async |client: &Client, before: &str, what: &str| {
        let answer = asked(client, board, Some(before)).await;
        assert_eq!(answer.status, StatusCode::OK, "{what}: {}", answer.text());
        let after = answer.header("etag");
        assert_ne!(after, before, "{what}");
        after
    };

    let snapshot: Value = admin.get(&snapshot_path(board)).await.ok_json();
    let card = snapshot["cards"][0]["id"].as_str().expect("a card");
    admin
        .post(
            &format!("{ROOT_WS}/boards/{board}/cards/batch-delete"),
            &json!({"cardIds": [card]}),
        )
        .await
        .check_no_content();
    let admin_tag = changed(admin, &tags[0], "a card went").await;

    let editor_id = editor.me().await.id;
    editor
        .patch("/users/me", &json!({"username": "renamed-editor"}))
        .await
        .check_ok();
    changed(admin, &admin_tag, "a member's name").await;

    admin
        .put(
            &format!("{ROOT_WS}/containers/{board}/members/{editor_id}"),
            &json!({"role": "viewer"}),
        )
        .await
        .check_ok();
    let editor_tag = tag_of(editor, board).await;
    let editor_before = asked(editor, board, Some(&tags[1])).await;
    editor_before.check_ok();
    let permissions: Value = editor_before.ok_json();
    assert_eq!(
        permissions["permissions"]["canEdit"],
        json!(false),
        "a viewer"
    );
    assert_ne!(editor_tag, tags[1], "what the editor may do");

    let guest_id = guest.me().await.id;
    let guest_tag = tag_of(guest, board).await;
    th.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE workspace_members SET role = 'member' WHERE user_id = '{guest_id}' \
             AND workspace_id = '{ROOT_WORKSPACE_ID}'"
        ))
        .await
        .expect("the guest becomes a member of the workspace");
    let seen: Value = asked(guest, board, Some(&guest_tag)).await.ok_json();
    let users = seen["users"].as_array().expect("users");
    assert!(
        users
            .iter()
            .any(|user| user["id"] == json!(opened.assignee)),
        "a member sees the assignee"
    );
    changed(guest, &guest_tag, "whom the reader sees").await;
    th.teardown().await;
}
