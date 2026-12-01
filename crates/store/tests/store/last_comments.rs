//! When the last comment on each of many cards was posted, read at once
//! ([`fvoci_store::Store::get_last_comment_at_map`]), as it is read of one card.

use std::collections::HashMap;

use fvoci_model::{Block, BlockType, new_id};

use crate::common::{self, TestStore};

async fn stored(test: &TestStore, block: Block, alice: &str) -> Block {
    let mut block = block;
    test.insert_blocks(std::slice::from_mut(&mut block), alice)
        .await
        .expect("the block is stored");
    block
}

/// The map has the time each card's own read gives, for the cards with a comment, and
/// nothing for a card without one, for an identifier of no block, and for a card whose
/// only comment went to the trash; no blocks are asked of no store.
#[tokio::test]
async fn the_last_comments_of_many_cards_are_those_of_each() {
    let test = common::setup().await;
    let alice = common::user(&test, "alice").await;
    let boards = common::create_test_boards(&test, &test.workspace_id, &alice, 1).await;
    let board_id = boards[0].id.clone();
    let block = |block_type, parent_id: &str| Block {
        id: new_id(),
        container_id: board_id.clone(),
        parent_id: parent_id.to_owned(),
        block_type,
        ..Block::default()
    };
    let talked = stored(&test, block(BlockType::Card, ""), &alice).await;
    let quiet = stored(&test, block(BlockType::Card, ""), &alice).await;
    let gone_quiet = stored(&test, block(BlockType::Card, ""), &alice).await;
    for _ in 0..3 {
        stored(&test, block(BlockType::Comment, &talked.id), &alice).await;
    }
    // An attachment is no comment.
    stored(&test, block(BlockType::Attachment, &quiet.id), &alice).await;
    let comment = stored(&test, block(BlockType::Comment, &gone_quiet.id), &alice).await;
    test.delete_block(&comment.id, &alice)
        .await
        .expect("the comment is deleted");

    assert!(
        test.get_last_comment_at_map(&[])
            .await
            .expect("read")
            .is_empty()
    );
    let ids = [
        talked.id.clone(),
        quiet.id.clone(),
        gone_quiet.id.clone(),
        new_id(),
    ];
    let map = test.get_last_comment_at_map(&ids).await.expect("read");
    let one = test
        .get_last_comment_at(&talked.id)
        .await
        .expect("read one");
    assert!(one > 0, "the card was commented on");
    assert_eq!(map, HashMap::from([(talked.id.clone(), one)]));
    for id in &ids[1..] {
        assert_eq!(
            test.get_last_comment_at(id).await.expect("read one"),
            0,
            "{id}"
        );
    }
    test.teardown().await;
}
