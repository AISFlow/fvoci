//! Who may add Markdown to a card's body (`appendCardMarkdown`) is asked before its
//! request is read: who may not is told so (403), or that the card is not there (404),
//! whatever they send; what an editor sends that is no request is 400.

use fvoci_model::ContainerVisibility;
use reqwest::Method;
use serde_json::json;

use crate::common::{ApiResponse, Client, Setup, TEST_WORKSPACE_ID, TEST_WS};
use crate::notifications::{card_with, give};

/// Sends `body` as the request of `appendCardMarkdown` on the card.
async fn append(client: &Client, card_id: &str, body: &'static str) -> ApiResponse {
    let request = client
        .request(
            Method::POST,
            &format!("{TEST_WS}/cards/{card_id}/body/markdown"),
        )
        .header("content-type", "application/json")
        .body(body);
    Client::send(request).await
}

/// No `markdown`, a member it does not have, and no JSON at all.
const NO_REQUEST: [&str; 3] = ["{}", r#"{"markdown": "x", "more": 1}"#, "not json"];

#[tokio::test]
async fn who_may_not_add_to_a_card_is_refused_before_what_they_send_is_read() {
    let th = Setup::native().start().await.init_basic().await;
    let board = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let card = card_with(&th.client, &board.id, &json!(null)).await;
    let other = th.client2.me().await.id;

    for body in NO_REQUEST {
        // Not on the board: the card is not there for them.
        append(&th.client2, &card.id, body).await.check_not_found();
    }
    for role in ["viewer", "commenter"] {
        give(&th, &board.id, &other, role).await;
        for body in NO_REQUEST {
            let refused = append(&th.client2, &card.id, body).await;
            refused.check_forbidden();
            assert!(
                refused.text().contains("access denied to change card"),
                "{role} with {body}: {}",
                refused.text()
            );
        }
    }
    give(&th, &board.id, &other, "editor").await;
    for body in NO_REQUEST {
        append(&th.client2, &card.id, body)
            .await
            .check_bad_request();
    }
    let unchanged = crate::collab::card(&th.client, &card.id).await;
    assert_eq!(unchanged.body, card.body, "nothing is added to the body");

    th.teardown().await;
}
