//! The cards a batch of cards answers with carry when their last comment was posted, as
//! each card's own read gives it, read for all of them at once.

use std::collections::HashMap;

use fvoci_model::{Card, ContainerVisibility};
use serde_json::json;

use crate::common::{Setup, TEST_WORKSPACE_ID, TEST_WS};

/// Two comments on one card, one on another and none on a third: the batch patch and
/// the batch restore answer each with the time of its last comment, as `getCard` does,
/// and zero for the card without one.
#[tokio::test]
async fn a_batch_answers_with_the_last_comment_of_each_card() {
    let th = Setup::native().start().await.init_basic().await;
    let client = &th.client;
    let board = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let cards = format!("{TEST_WS}/boards/{}/cards", board.id);
    let mut ids = Vec::new();
    for title in ["talked about", "once", "quiet"] {
        let card: Card = client
            .post(&cards, &json!({"title": title}))
            .await
            .created_json();
        ids.push(card.id);
    }
    let comment = json!({"body": {"type": "doc", "content": [
        {"type": "paragraph", "content": [{"type": "text", "text": "a word"}]},
    ]}});
    for card_id in [&ids[0], &ids[0], &ids[1]] {
        client
            .post(&format!("{cards}/{card_id}/comments"), &comment)
            .await
            .check_created();
    }
    let mut each = HashMap::new();
    for id in &ids {
        let card: Card = client.get(&format!("{TEST_WS}/cards/{id}")).await.ok_json();
        each.insert(id.clone(), card.last_comment_at);
    }
    assert!(
        each[&ids[0]] > 0 && each[&ids[1]] > 0 && each[&ids[2]] == 0,
        "{each:?}"
    );
    let of = |answered: &[Card]| -> HashMap<String, i64> {
        answered
            .iter()
            .map(|card| (card.id.clone(), card.last_comment_at))
            .collect()
    };

    let patched: Vec<Card> = client
        .post(
            &format!("{cards}/batch-patch"),
            &json!({"cardIds": ids, "updatedProperties": {}, "deletedProperties": []}),
        )
        .await
        .ok_json();
    assert_eq!(of(&patched), each, "batchPatchCards");
    client
        .post(&format!("{cards}/batch-delete"), &json!({"cardIds": ids}))
        .await
        .check_no_content();
    let restored: serde_json::Value = client
        .post(&format!("{cards}/batch-restore"), &json!({"cardIds": ids}))
        .await
        .ok_json();
    let restored: Vec<Card> =
        serde_json::from_value(restored["cards"].clone()).expect("the cards restored");
    assert_eq!(of(&restored), each, "batchRestoreCards");
    th.teardown().await;
}
