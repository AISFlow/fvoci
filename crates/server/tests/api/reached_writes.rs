//! The writes of what a request reached (`App::reach`) refuse by themselves, whoever
//! calls them: one who may not make the write is refused, and a block of another
//! container than the one reached is not there to it. A route asks before it writes
//! and hands over what it found, so these call the writes with no route in front. Nor
//! is anything of the document of a card of another board written before it is
//! refused: what its editors typed is written when they are done, not when somebody
//! names the card through a board of their own.

use fvoci_collab::testing::Editor;
use fvoci_model::{
    BlockPatch, BlockType, Card, CardBatchPatch, CardMovesRequest, CardPatch, Container,
    ContainerVisibility, DuplicateAs, NewPage, Session,
};
use fvoci_server::app::ChangeNotification;
use fvoci_server::error::{AppError, ErrorKind};
use serde_json::{Value, json};

use crate::board_views::add_view;
use crate::collab::{body_of, card, paragraphs};
use crate::common::{Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer};
use crate::notifications::{card_with, comment_on, give, plain};
use crate::search_pages::{new_page, new_wiki};

const SEND: ChangeNotification = ChangeNotification::Send;

/// A board of the test workspace with a view and a card with a comment, made by the
/// first client's user: the blocks of it, as the app reads them.
struct Board {
    id: String,
    view: fvoci_model::Block,
    card: fvoci_model::Block,
    comment: fvoci_model::Block,
}

async fn a_board(th: &TestServer) -> Board {
    let board = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let view = add_view(&th.client, &board.id, "View").await;
    let card = card_with(&th.client, &board.id, &Value::Null).await;
    let comment = comment_on(&th.client, &card, &plain("A word")).await;
    let card = th
        .app
        .block_of_board(&board.id, &card.id, BlockType::Card)
        .await
        .expect("the card is read");
    Board {
        id: board.id,
        view,
        card,
        comment,
    }
}

#[tokio::test]
async fn a_write_refuses_who_may_not_make_it_however_it_is_called() {
    let th = Setup::native().start().await.init_basic().await;
    let viewer = th.client2.me().await.id;
    let board = a_board(&th).await;
    let wiki_id = new_wiki(&th.client).await;
    let page = new_page(&th.client, &wiki_id, "", "Page", "text").await;
    for container in [&board.id, &wiki_id] {
        give(&th, container, &viewer, "viewer").await;
    }

    let on = th.app.reach(&viewer, &board.id).await.expect("reached");
    let refused = [
        th.app
            .patch_view(&on, &board.view, &BlockPatch::default(), SEND)
            .await
            .expect_err("a viewer changes no view"),
        th.app
            .patch_card_on(&on, &board.card, CardPatch::default(), SEND, None)
            .await
            .expect_err("a viewer changes no card"),
    ];
    let on = th.app.reach(&viewer, &wiki_id).await.expect("reached");
    let page = th.app.page_of(&wiki_id, &page.id).await.expect("the page");
    let refused = refused.into_iter().chain([
        th.app
            .create_page(&on, &NewPage::default())
            .await
            .expect_err("a viewer makes no page"),
        th.app
            .delete_page(&on, &page)
            .await
            .expect_err("a viewer deletes no page"),
    ]);
    for error in refused {
        assert_eq!(error.kind(), ErrorKind::Forbidden, "{error:?}");
    }
    th.app
        .page_of(&wiki_id, &page.id)
        .await
        .expect("the page is still there");

    th.teardown().await;
}

#[tokio::test]
async fn a_write_finds_no_block_of_another_container_than_the_one_reached() {
    let th = Setup::native().start().await.init_basic().await;
    let owner = th.client.me().await.id;
    let (a, b) = (a_board(&th).await, a_board(&th).await);
    let (wiki_a, wiki_b) = (new_wiki(&th.client).await, new_wiki(&th.client).await);
    let page_b = new_page(&th.client, &wiki_b, "", "Page", "text").await;
    let page_b = th.app.page_of(&wiki_b, &page_b.id).await.expect("the page");

    let on = th.app.reach(&owner, &a.id).await.expect("reached");
    let title = BlockPatch {
        title: Some("Moved".to_owned()),
        ..BlockPatch::default()
    };
    let missing = [
        th.app
            .patch_view(&on, &b.view, &title, SEND)
            .await
            .expect_err("a view of B is none of A"),
        th.app
            .patch_card_on(&on, &b.card, CardPatch::default(), SEND, None)
            .await
            .expect_err("a card of B is none of A"),
        th.app
            .delete_comment(&on, &b.comment, "denied", SEND)
            .await
            .expect_err("a comment of B is none of A"),
    ];
    let on = th.app.reach(&owner, &wiki_a).await.expect("reached");
    let missing = missing.into_iter().chain([th
        .app
        .delete_page(&on, &page_b)
        .await
        .expect_err("a page of B is none of A")]);
    for error in missing {
        assert!(error.is_not_found(), "{error:?}");
    }
    for block in [&b.view, &b.card, &b.comment] {
        let read = th
            .app
            .block_of_board(&b.id, &block.id, block.block_type)
            .await
            .expect("the block of B is still there");
        assert_eq!(read.title, block.title, "nothing of it is written");
    }
    th.app
        .page_of(&wiki_b, &page_b.id)
        .await
        .expect("the page of B is still there");

    th.teardown().await;
}

/// The writes of cards of a board in a batch, a card's copy and the views of a board
/// ask what the board reached lets the caller do: a viewer makes none of them.
#[tokio::test]
async fn the_writes_of_a_boards_cards_and_views_refuse_a_viewer_however_they_are_called() {
    let th = Setup::native().start().await.init_basic().await;
    let viewer = th.client2.me().await.id;
    let board = a_board(&th).await;
    give(&th, &board.id, &viewer, "viewer").await;
    let card_ids = vec![board.card.id.clone()];
    let before = th.app.blocks(&board.id, None, None).await.expect("read");

    let on = th.app.reach(&viewer, &board.id).await.expect("reached");
    let refused: Vec<AppError> = vec![
        th.app
            .duplicate_card(&on, &board.card.id, DuplicateAs::Copy)
            .await
            .expect_err("a viewer copies no card"),
        th.app
            .move_cards_in_view(&on, &board.view.id, &moves(&card_ids), SEND)
            .await
            .expect_err("a viewer moves no card"),
        th.app
            .patch_cards(&on, &batch_patch(&card_ids), SEND)
            .await
            .expect_err("a viewer changes no card"),
        th.app
            .batch_delete_cards(&on, &card_ids, SEND)
            .await
            .expect_err("a viewer deletes no card"),
        th.app
            .batch_restore_cards(&on, &card_ids)
            .await
            .expect_err("a viewer brings back no card"),
        th.app
            .create_board_view(&on, &fvoci_model::NewBoardView::default())
            .await
            .expect_err("a viewer makes no view"),
        th.app
            .move_board_view(&on, &board.view.id, &fvoci_model::BoardViewMove::default())
            .await
            .expect_err("a viewer moves no view"),
        th.app
            .duplicate_board_view(
                &on,
                &board.view.id,
                &fvoci_model::BoardViewDuplicate::default(),
                None,
            )
            .await
            .expect_err("a viewer copies no view"),
    ];
    for error in refused {
        assert_eq!(error.kind(), ErrorKind::Forbidden, "{error:?}");
    }
    let after = th.app.blocks(&board.id, None, None).await.expect("read");
    assert_eq!(after, before, "nothing of the board is written");

    th.teardown().await;
}

/// A card of another board named through the board reached is not there to the writes
/// of cards in a batch and to a card's copy, as to every write.
#[tokio::test]
async fn the_writes_of_a_boards_cards_find_no_card_of_another_board() {
    let th = Setup::native().start().await.init_basic().await;
    let owner = th.client.me().await.id;
    let (a, b) = (a_board(&th).await, a_board(&th).await);
    let of_b = vec![b.card.id.clone()];

    let on = th.app.reach(&owner, &a.id).await.expect("reached");
    // A move names its cards in the body, and refuses any that is not a card of the
    // board alike, there or not (400 at `/cardIds`).
    let moved = th
        .app
        .move_cards_in_view(&on, &a.view.id, &moves(&of_b), SEND)
        .await
        .expect_err("a card of B is none of A to move");
    assert_eq!(moved.kind(), ErrorKind::BadRequest, "{moved:?}");
    let missing = [
        th.app
            .duplicate_card(&on, &b.card.id, DuplicateAs::Copy)
            .await
            .expect_err("a card of B is none of A to copy"),
        th.app
            .patch_cards(&on, &batch_patch(&of_b), SEND)
            .await
            .expect_err("a card of B is none of A to change"),
        th.app
            .batch_delete_cards(&on, &of_b, SEND)
            .await
            .expect_err("a card of B is none of A to delete"),
    ];
    for error in missing {
        assert!(error.is_not_found(), "{error:?}");
    }
    let read = th
        .app
        .block_of_board(&b.id, &b.card.id, BlockType::Card)
        .await
        .expect("the card of B is still there");
    assert_eq!(read, b.card, "nothing of it is written");
    for board in [&a, &b] {
        let cards = th
            .app
            .blocks(&board.id, None, Some(&BlockType::Card))
            .await
            .expect("read");
        assert_eq!(cards.len(), 1, "no card is copied onto either board");
    }

    th.teardown().await;
}

/// What the editors of a card on a private board typed is not written to it, nor its
/// room closed, when somebody names the card through a board of their own: the
/// batch deletion and the copy that refuse it (404) leave its document as it was.
#[tokio::test]
async fn naming_the_card_of_another_board_writes_nothing_of_its_document() {
    let th = Setup::native().start().await.init_basic().await;
    let owner = th.client.me().await.id;
    let theirs = th
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let typed_in: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", theirs.id),
            &json!({"title": "Typed in", "body": paragraphs(&["first"])}),
        )
        .await
        .created_json();
    let own: Container = th
        .client2
        .create_board(&Container {
            workspace_id: TEST_WORKSPACE_ID.to_owned(),
            visibility: ContainerVisibility::Private,
            ..Container::default()
        })
        .await
        .created_json();
    let entered = th
        .app
        .enter_workspace(
            &Session {
                user_id: owner.clone(),
                ..Session::default()
            },
            TEST_WORKSPACE_ID,
        )
        .await
        .expect("the membership is read")
        .expect("a member");
    let (app, collab) = (&entered.app, entered.app.collab());
    let loaded = collab.open(app, &typed_in.id).await.expect("opened");
    let editor = Editor::join(101, &loaded.state);
    let batch_delete = format!("{TEST_WS}/boards/{}/cards/batch-delete", own.id);
    let duplicate = format!(
        "{TEST_WS}/boards/{}/cards/{}/duplicate",
        own.id, typed_in.id
    );

    for (line, attack) in [("one", "batch-delete"), ("two", "duplicate")] {
        let before = card(&th.client, &typed_in.id).await;
        // Typed just before: written only once its editors are quiet for two seconds.
        collab
            .take(
                app,
                &typed_in.id,
                loaded.epoch,
                &owner,
                &editor.append_paragraph(line),
            )
            .await
            .expect("taken");
        let answer = if attack == "batch-delete" {
            th.client2
                .post(&batch_delete, &json!({"cardIds": [typed_in.id]}))
                .await
        } else {
            th.client2.post_empty(&duplicate).await
        };
        answer.check_not_found();
        let after = card(&th.client, &typed_in.id).await;
        assert_eq!(
            (body_of(&after), after.updated_at),
            (body_of(&before), before.updated_at),
            "{attack}: what was typed is not written by it"
        );
    }
    // What was typed is there to write, and the room still takes it: nothing closed it.
    collab
        .take(
            app,
            &typed_in.id,
            loaded.epoch,
            &owner,
            &editor.append_paragraph("three"),
        )
        .await
        .expect("the room still takes what is typed");
    collab.write_body(app, &typed_in.id).await.expect("written");
    assert_eq!(
        body_of(&card(&th.client, &typed_in.id).await),
        editor.body().map(|body| body.document().clone()),
        "written once its editors write it"
    );
    let own_cards = th
        .app
        .blocks(&own.id, None, Some(&BlockType::Card))
        .await
        .expect("read");
    assert!(own_cards.is_empty(), "nothing is copied: {own_cards:?}");

    th.teardown().await;
}

/// A move of `card_ids` in a view, to nowhere in particular.
fn moves(card_ids: &[String]) -> CardMovesRequest {
    CardMovesRequest {
        card_ids: card_ids.to_vec(),
        ..CardMovesRequest::default()
    }
}

/// A change of `card_ids` alike that sets one value.
fn batch_patch(card_ids: &[String]) -> CardBatchPatch {
    let mut updated_properties = fvoci_model::JsonMap::new();
    updated_properties.insert("note".to_owned(), json!("changed"));
    CardBatchPatch {
        card_ids: card_ids.to_vec(),
        updated_properties,
        ..CardBatchPatch::default()
    }
}
