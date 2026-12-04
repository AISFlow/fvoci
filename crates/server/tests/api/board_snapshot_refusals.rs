//! Who is not let into a board by its snapshot (`getBoardSnapshot`) is told what
//! `getBoardViews` and `getCards` tell them: that it is not there (404) where its content
//! is not there for them; whoever reads those reads the snapshot; and a personal API
//! token is refused the snapshot, which is a session's alone, as `getMembers` is.

use fvoci_model::{ContainerKind, ContainerVisibility};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::board_snapshot::make_guest;
use crate::boards::{board_with_admin, new_board, stored_user};
use crate::common::{
    ApiResponse, Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WORKSPACE_ID, TestServer,
    UNKNOWN_ID,
};

/// The answer of a refusal without what identifies the request.
fn answer(response: &ApiResponse) -> (StatusCode, Value) {
    let mut body = response.value();
    if let Some(object) = body.as_object_mut() {
        object.remove("instance");
        object.remove("requestId");
    }
    (response.status, body)
}

/// Checks that `client` is told of the board `board` under the workspace path `ws`, by
/// its snapshot, what `getBoardViews` and `getCards` tell them, and that it is `status`.
async fn refused_as_its_reads(client: &Client, ws: &str, board: &str, status: StatusCode) {
    let snapshot = client.get(&format!("{ws}/boards/{board}/snapshot")).await;
    assert_eq!(snapshot.status, status, "{board}: {}", snapshot.text());
    for read in ["views", "cards"] {
        let refused = client.get(&format!("{ws}/boards/{board}/{read}")).await;
        assert_eq!(answer(&snapshot), answer(&refused), "{board}: {read}");
    }
}

/// Checks that `client` reads the board `board` of the root workspace by its snapshot,
/// as they read its views and cards.
async fn let_in_as_its_reads(client: &Client, board: &str) {
    let snapshot = client
        .get(&format!("{ROOT_WS}/boards/{board}/snapshot"))
        .await;
    assert_eq!(
        snapshot.value()["board"]["id"],
        json!(board),
        "{}",
        snapshot.text()
    );
    for read in ["views", "cards"] {
        let path = format!("{ROOT_WS}/boards/{board}/{read}");
        client.get(&path).await.check_ok();
    }
}

/// A container of `kind` and `visibility` in the workspace `workspace_id`, made by
/// `admin`, who administers it.
async fn made(
    th: &TestServer,
    workspace_id: &str,
    kind: ContainerKind,
    visibility: ContainerVisibility,
    admin: &str,
) -> String {
    let container = fvoci_model::Container {
        kind,
        ..new_board(workspace_id, visibility, "Made")
    };
    board_with_admin(th, container, admin).await.id
}

/// A board that is not there for the reader is not there by its snapshot either: none
/// by that identifier, a board of another workspace, a container of another kind, one
/// in the trash, a private board they are not on, and one they only manage as an
/// administrator of the workspace. An open board they have not joined whoever works in
/// the workspace reads, by its snapshot too; a guest does not see it.
#[tokio::test]
async fn a_board_not_there_for_the_reader_is_refused_as_its_reads_refuse() {
    let th = Setup::native().start().await.init_basic().await;
    let (admin, member) = (&th.client, &th.client2);
    let member_id = member.me().await.id;
    let other = stored_user(&th, "other").await;
    let (open, private) = (ContainerVisibility::Open, ContainerVisibility::Private);
    let board = ContainerKind::Board;
    let not_joined = made(&th, ROOT_WORKSPACE_ID, board, open, &other).await;
    let hidden = made(&th, ROOT_WORKSPACE_ID, board, private, &other).await;
    let elsewhere = made(&th, TEST_WORKSPACE_ID, board, private, &member_id).await;
    let trashed = made(&th, ROOT_WORKSPACE_ID, board, private, &member_id).await;
    admin
        .delete(&format!("{ROOT_WS}/containers/{trashed}"))
        .await
        .check_no_content();
    let not_found = StatusCode::NOT_FOUND;
    for kind in [
        ContainerKind::Wiki,
        ContainerKind::Course,
        ContainerKind::Trip,
    ] {
        let own = made(&th, ROOT_WORKSPACE_ID, kind, private, &member_id).await;
        refused_as_its_reads(member, ROOT_WS, &own, not_found).await;
    }
    for board in [UNKNOWN_ID, "no-identifier", &elsewhere, &trashed, &hidden] {
        refused_as_its_reads(member, ROOT_WS, board, not_found).await;
    }
    let_in_as_its_reads(member, &not_joined).await;
    // The administrator of the workspace manages the private board and reads none of it:
    // the board is there for them (`getContainer`), and what is on it is not.
    admin
        .get(&format!("{ROOT_WS}/containers/{hidden}"))
        .await
        .check_ok();
    refused_as_its_reads(admin, ROOT_WS, &hidden, not_found).await;
    // A workspace of another organization, the administrator's own space, is not there.
    let other_space = format!("/w/{}", crate::own_space::own_workspace(admin).await.id);
    let theirs: Value = admin
        .post(
            &format!("{other_space}/boards"),
            &json!({"title": "Own", "visibility": "private"}),
        )
        .await
        .created_json();
    let theirs = theirs["id"].as_str().expect("a board");
    refused_as_its_reads(member, &other_space, theirs, not_found).await;
    // A guest of the workspace does not see an open board they are not on.
    make_guest(&th, &member_id).await;
    refused_as_its_reads(member, ROOT_WS, &not_joined, not_found).await;
    th.teardown().await;
}

/// The owner of a diary reads no diary as a board: their own space's diary is not there
/// by a board's snapshot.
#[tokio::test]
async fn a_diary_is_no_board_to_open() {
    let (th, ws) = crate::diaries::in_a_space().await;
    let diary = crate::diaries::a_diary(&th.client, &ws).await;
    let diary_id = crate::diaries::last_of(&diary).to_owned();
    // The diary is there for its owner: its days are read.
    let days = format!("{diary}/days?from=2024-02-01&to=2024-02-29");
    th.client.get(&days).await.check_ok();
    refused_as_its_reads(&th.client, &ws, &diary_id, StatusCode::NOT_FOUND).await;
    th.teardown().await;
}

/// A personal API token that reads the workspace reads a board's views and cards, and is
/// refused its snapshot (403, `token_forbidden_endpoint`): the snapshot holds its members,
/// which only a session lists.
#[tokio::test]
async fn a_token_is_refused_the_snapshot() {
    let th = Setup::native().start().await.init_basic().await;
    let admin = th.client.me().await.id;
    let board = new_board(ROOT_WORKSPACE_ID, ContainerVisibility::Private, "Plan");
    let board = board_with_admin(&th, board, &admin).await.id;
    let agent = crate::api_tokens::agent_reading(&th, &th.client).await;
    for read in ["views", "cards"] {
        agent
            .get(&format!("{ROOT_WS}/boards/{board}/{read}"))
            .await
            .check_ok();
    }
    for path in [
        format!("{ROOT_WS}/boards/{board}/snapshot"),
        format!("{ROOT_WS}/containers/{board}/members"),
    ] {
        let refused = agent.get(&path).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(refused.error_reason(), "token_forbidden_endpoint", "{path}");
    }
    let session = th
        .client
        .get(&format!("{ROOT_WS}/boards/{board}/snapshot"))
        .await;
    assert_eq!(session.value()["board"]["id"], json!(board));
    th.teardown().await;
}
