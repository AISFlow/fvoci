//! A board that names more people than its snapshot tells of: the snapshot tells of
//! [`SNAPSHOT_USERS_MAX`], those its cards name first, says it told of fewer than it
//! names, and the rest are read by name.

use futures_util::{StreamExt as _, stream};
use fvoci_model::{
    Block, BlockType, ContainerRole, ContainerVisibility, SNAPSHOT_USERS_MAX, new_id,
};
use serde_json::{Value, json};

use crate::board_snapshot::{save_member, snapshot_path};
use crate::boards::{board_with_admin, insert_block, new_board, stored_user};
use crate::common::{ROOT_WORKSPACE_ID, ROOT_WS, Setup};

/// The members past the most the snapshot tells of.
const PAST_THE_MOST: usize = 20;

/// The cards, each given to one of the members the last of their order.
const CARDS: usize = 3;

#[tokio::test]
async fn a_board_naming_more_people_than_it_tells_of_says_so() {
    let th = Setup::native().start().await.init_basic().await;
    let admin_id = th.client.me().await.id;
    let board = new_board(ROOT_WORKSPACE_ID, ContainerVisibility::Private, "Everyone");
    let board = board_with_admin(&th, board, &admin_id).await.id;
    th.client
        .patch(
            &format!("{ROOT_WS}/containers/{board}"),
            &json!({"updatedCardProperties": [
                {"id": "owner", "name": "Owner", "type": "person", "options": []},
            ]}),
        )
        .await
        .check_ok();
    let server = &th;
    let mut members: Vec<String> = stream::iter(0..SNAPSHOT_USERS_MAX + PAST_THE_MOST)
        .map(|at| {
            let board = board.clone();
            async move {
                let user = stored_user(server, &format!("everyone{at}")).await;
                save_member(server, &board, &user, ContainerRole::Commenter).await;
                user
            }
        })
        .buffered(16)
        .collect()
        .await;
    members.sort_unstable();
    // The members the order of identifiers puts last: told of all the same, as the
    // cards name them.
    let given: Vec<String> = members.iter().rev().take(CARDS).cloned().collect();
    for owner in &given {
        let card = Block {
            id: new_id(),
            container_id: board.clone(),
            block_type: BlockType::Card,
            title: "Theirs".to_owned(),
            fields: serde_json::from_value(json!({"properties": {"owner": owner}}))
                .expect("fields"),
            ..Block::default()
        };
        insert_block(&th, card, &admin_id).await;
    }

    let snapshot: Value = th.client.get(&snapshot_path(&board)).await.ok_json();
    assert_eq!(snapshot["usersComplete"], json!(false));
    let told: Vec<&str> = snapshot["users"]
        .as_array()
        .expect("users")
        .iter()
        .filter_map(|user| user["id"].as_str())
        .collect();
    assert_eq!(told.len(), SNAPSHOT_USERS_MAX);
    assert_eq!(
        snapshot["members"].as_array().map(Vec::len),
        Some(SNAPSHOT_USERS_MAX + PAST_THE_MOST + 1),
        "every member, the admin too"
    );
    assert!(told.contains(&admin_id.as_str()), "who made the board");
    for owner in &given {
        assert!(told.contains(&owner.as_str()), "named by a card: {owner}");
    }
    let untold: Vec<&String> = members
        .iter()
        .filter(|member| !told.contains(&member.as_str()))
        .collect();
    assert_eq!(untold.len(), PAST_THE_MOST + 1, "{untold:?}");
    let read: Vec<Value> = th
        .client
        .post(&format!("{ROOT_WS}/users"), &untold)
        .await
        .ok_json();
    assert_eq!(read.len(), untold.len(), "the rest, read by name");
    th.teardown().await;
}
