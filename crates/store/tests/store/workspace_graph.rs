//! What the knowledge graph of a workspace is read from: every statement is held to the
//! containers it is given and to what a graph shows of them.

use fvoci_model::{
    Block, BlockType, Body, Container, ContainerKind, ContainerVisibility, DiaryMaking, JsonMap,
    new_id,
};
use fvoci_store::Store;
use serde_json::json;

use crate::boards::new_board;
use crate::body_links::body_naming;
use crate::common;

/// A container of `kind` in the workspace, made by the user.
async fn container(
    store: &Store,
    workspace_id: &str,
    user_id: &str,
    kind: ContainerKind,
) -> String {
    let mut made = Container {
        kind,
        ..new_board(&new_id(), workspace_id, ContainerVisibility::Private)
    };
    store
        .insert_container_with_admin(&mut made, user_id)
        .await
        .expect("the container is stored");
    made.id
}

/// A block of the container below `parent_id`, with the body and the fields.
async fn block(
    store: &Store,
    on: &str,
    parent_id: &str,
    block_type: BlockType,
    body: Option<Body>,
    fields: JsonMap,
    user_id: &str,
) -> String {
    let mut made = Block {
        id: new_id(),
        container_id: on.to_owned(),
        parent_id: parent_id.to_owned(),
        block_type,
        title: format!("{block_type} title"),
        body,
        fields,
        ..Block::default()
    };
    common::insert_blocks(store, std::slice::from_mut(&mut made), user_id).await;
    made.id
}

/// A body that shows the view of a board.
fn body_showing(view_id: &str) -> Option<Body> {
    Body::parse(json!({"type": "doc", "content": [
        {"type": "boardView", "attrs": {"viewId": view_id}},
    ]}))
    .expect("the body may be stored")
}

fn template() -> JsonMap {
    serde_json::from_value(json!({"isTemplate": true})).expect("fields")
}

/// The links read, as `(source, target, target type)`: the card's to the page, a link to
/// the view a page shows, the comment's folded into its card's, and none to what is `left_out`.
fn check_folded(
    pairs: &[(&str, &str, BlockType)],
    card: &str,
    page: &str,
    view: &str,
    left_out: &[&str],
) {
    assert!(pairs.contains(&(card, page, BlockType::Page)), "{pairs:?}");
    assert!(
        pairs
            .iter()
            .any(|(_, target, kind)| *target == view && *kind == BlockType::View),
        "a view shown: {pairs:?}"
    );
    for absent in left_out {
        assert!(
            !pairs.iter().any(|(_, target, _)| target == absent),
            "{absent}: {pairs:?}"
        );
    }
    // The comment's link is its card's; the template's is none.
    assert_eq!(
        pairs.iter().filter(|(source, ..)| *source == card).count(),
        2,
        "{pairs:?}"
    );
    assert_eq!(pairs.len(), 3, "{pairs:?}");
}

#[tokio::test]
async fn links_are_folded_held_to_their_containers_and_cut_at_the_limit() {
    let test = common::setup().await;
    let store = &test.store;
    let user = common::user(store, "kevin.malone").await;
    let workspace_id = common::workspace_of(store, &[&user]).await;
    let board = container(store, &workspace_id, &user, ContainerKind::Board).await;
    let wiki = container(store, &workspace_id, &user, ContainerKind::Wiki).await;
    let elsewhere = container(store, &workspace_id, &user, ContainerKind::Board).await;
    let none = JsonMap::new;
    let page = block(store, &wiki, "", BlockType::Page, None, none(), &user).await;
    let hidden = block(store, &elsewhere, "", BlockType::Card, None, none(), &user).await;
    let view = block(store, &board, "", BlockType::View, None, none(), &user).await;
    let model = block(store, &board, "", BlockType::Card, None, template(), &user).await;
    let card = block(
        store,
        &board,
        "",
        BlockType::Card,
        body_naming("see", &[&page, &hidden, &model]),
        none(),
        &user,
    )
    .await;
    block(
        store,
        &board,
        &card,
        BlockType::Comment,
        body_naming("said", &[&page]),
        none(),
        &user,
    )
    .await;
    block(
        store,
        &wiki,
        &page,
        BlockType::Page,
        body_showing(&view),
        none(),
        &user,
    )
    .await;
    block(
        store,
        &board,
        "",
        BlockType::Card,
        body_naming("a template names", &[&page]),
        template(),
        &user,
    )
    .await;

    let shown = [board.as_str(), &wiki];
    let read = store.graph_links(&shown, None, 10).await.expect("read");
    assert!(!read.more);
    let pairs: Vec<(&str, &str, BlockType)> = read
        .links
        .iter()
        .map(|link| {
            (
                link.source_id.as_str(),
                link.target_id.as_str(),
                link.target_type,
            )
        })
        .collect();
    check_folded(&pairs, &card, &page, &view, &[&hidden, &model]);

    let cut = store.graph_links(&shown, None, 2).await.expect("read");
    assert_eq!(cut.links.len(), 2);
    assert!(cut.more);
    let centered = store
        .graph_links(&shown, Some(&wiki), 10)
        .await
        .expect("read");
    assert_eq!(centered.links.len(), 3, "every link touches the wiki");
    let on_board_alone = store.graph_links(&[&board], None, 10).await.expect("read");
    assert!(on_board_alone.links.is_empty(), "{on_board_alone:?}");
    test.teardown().await;
}

#[tokio::test]
async fn blocks_are_cards_pages_and_units_of_the_containers_and_no_template() {
    let test = common::setup().await;
    let store = &test.store;
    let user = common::user(store, "oscar.martinez").await;
    let workspace_id = common::workspace_of(store, &[&user]).await;
    let board = container(store, &workspace_id, &user, ContainerKind::Board).await;
    let elsewhere = container(store, &workspace_id, &user, ContainerKind::Board).await;
    let none = JsonMap::new;
    let first = block(store, &board, "", BlockType::Card, None, none(), &user).await;
    let second = block(store, &board, "", BlockType::Card, None, none(), &user).await;
    let model = block(store, &board, "", BlockType::Card, None, template(), &user).await;
    let view = block(store, &board, "", BlockType::View, None, none(), &user).await;
    let hidden = block(store, &elsewhere, "", BlockType::Card, None, none(), &user).await;

    let asked = [first.as_str(), &second, &model, &view, &hidden];
    let mut found: Vec<String> = store
        .graph_blocks(&[&board], &[BlockType::Card, BlockType::View], &asked)
        .await
        .expect("read")
        .into_iter()
        .map(|block| block.id)
        .collect();
    found.sort_unstable();
    let mut expected = vec![first.clone(), second.clone()];
    expected.sort_unstable();
    assert_eq!(found, expected);
    let pages = store
        .graph_blocks(&[&board], &[BlockType::Page], &asked)
        .await
        .expect("read");
    assert!(pages.is_empty(), "{pages:?}");

    let recent = store
        .graph_recent_blocks(&[&board], &[BlockType::Card], 1)
        .await
        .expect("read");
    assert_eq!(recent.len(), 1);
    assert!(recent[0].id == first || recent[0].id == second);
    let all = store
        .graph_recent_blocks(&[&board, &elsewhere], &[BlockType::Card], 10)
        .await
        .expect("read");
    assert_eq!(all.len(), 3, "{all:?}");
    test.teardown().await;
}

#[tokio::test]
async fn a_diary_a_template_and_another_workspace_are_no_container_of_a_graph() {
    let test = common::setup().await;
    let user = common::user(&test.store, "angela.martin").await;
    let (own, own_workspace) = common::in_own_space(&test, &user).await;
    let made = own
        .create_diary(
            crate::diaries::new_diary(&own_workspace),
            &user,
            DiaryMaking::Another,
        )
        .await
        .expect("a diary");
    let board = container(&own, &own_workspace, &user, ContainerKind::Board).await;
    let mut model = Container {
        is_template: true,
        ..new_board(&new_id(), &own_workspace, ContainerVisibility::Private)
    };
    own.insert_container_with_admin(&mut model, &user)
        .await
        .expect("a template");
    let asked = [made.diary.id.as_str(), &board, &model.id, &new_id()];
    let shown = own
        .graph_containers(&own_workspace, &asked)
        .await
        .expect("read");
    assert_eq!(
        shown.into_iter().collect::<Vec<_>>(),
        std::slice::from_ref(&board)
    );
    let elsewhere = own.graph_containers(&new_id(), &asked).await.expect("read");
    assert!(elsewhere.is_empty(), "{elsewhere:?}");
    test.teardown().await;
}
