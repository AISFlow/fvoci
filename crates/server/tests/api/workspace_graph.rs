//! The knowledge graph of a workspace (`getWorkspaceGraph`): what the reader reads of
//! it and nothing else. What links from or to what the reader does not read changes no
//! byte of the answer, whoever reads: a member who is on none of it, a guest who was not
//! invited to it, an administrator who only manages it. A diary is in no graph, and the
//! workspace of a user's own space has none. Centred on a wiki, a board a page of it
//! shows a view of is in the graph, as it is centred on the board.

use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::blocks::trash_card;
use crate::board_views::add_view;
use crate::common::{ApiResponse, Client, Setup, TEST_WORKSPACE_ID, TEST_WS, UNKNOWN_ID};
use crate::references::{HIDDEN, Made, let_read, made};
use crate::references_to::{card_names, card_of, comment_naming, page_names};

/// The graph of the test workspace as `client` reads it, with the query (empty, or from
/// `?`).
async fn graph(client: &Client, query: &str) -> ApiResponse {
    client.get(&format!("{TEST_WS}/graph{query}")).await
}

/// The identifiers of the nodes of a graph.
fn node_ids(graph: &Value) -> Vec<&str> {
    graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|node| node["id"].as_str())
        .collect()
}

/// The edges of a graph as (source, target, kind).
fn edges(graph: &Value) -> Vec<(&str, &str, &str)> {
    graph["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|edge| {
            (
                edge["sourceId"].as_str().expect("a source"),
                edge["targetId"].as_str().expect("a target"),
                edge["kind"].as_str().expect("a kind"),
            )
        })
        .collect()
}

/// The node of `id`.
fn node<'g>(graph: &'g Value, id: &str) -> &'g Value {
    graph["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("no node {id} in {graph}"))
}

/// A refusal without what differs from one request to another.
fn comparable(response: &ApiResponse) -> (StatusCode, Value) {
    let mut body = response.value();
    if let Value::Object(members) = &mut body {
        members.remove("requestId");
        members.remove("instance");
    }
    (response.status, body)
}

/// Checks that nothing of the answer tells of what the reader does not read.
#[track_caller]
fn check_tells_nothing_of(response: &ApiResponse, hidden: &[&str]) {
    response.check_ok();
    let text = response.text();
    assert!(!text.contains(HIDDEN), "the title is told: {text}");
    for id in hidden {
        assert!(!text.contains(id), "{id} is told: {text}");
    }
}

/// Links what the reader reads with what they do not, both ways and by a comment, and
/// checks that the reader's graph is the same, to the byte, before and after; and that
/// it does show what the reader reads.
async fn check_hidden_links_change_nothing(owner: &Client, reader: &Client) {
    let open = made(owner, TEST_WS, "open", "read by all").await;
    let before = graph(reader, "").await;
    before.check_ok();
    let shown = node_ids(&before.value()).join(" ");
    for id in [&open.board, &open.card, &open.wiki, &open.page] {
        assert!(shown.contains(id.as_str()), "{id} is shown: {shown}");
    }

    let private = made(owner, TEST_WS, "private", HIDDEN).await;
    let hidden = [
        private.board.as_str(),
        &private.card,
        &private.wiki,
        &private.page,
    ];
    card_names(owner, TEST_WS, &open.card, &[&private.card, &private.page]).await;
    card_names(owner, TEST_WS, &private.card, &[&open.card, &open.page]).await;
    page_names(owner, TEST_WS, &private, &[&open.page]).await;
    comment_naming(owner, &private.board, &private.card, &[&open.card]).await;
    comment_naming(owner, &open.board, &open.card, &[&private.page]).await;

    let after = graph(reader, "").await;
    check_tells_nothing_of(&after, &hidden);
    assert_eq!(after.text(), before.text(), "the graph is the same");
    for center in [private.board.as_str(), &private.wiki] {
        let asked = graph(reader, &format!("?containerId={center}")).await;
        let nothing = graph(reader, &format!("?containerId={UNKNOWN_ID}")).await;
        assert_eq!(asked.status, StatusCode::NOT_FOUND, "{center}");
        assert_eq!(comparable(&asked), comparable(&nothing), "{center}");
    }
}

#[tokio::test]
async fn a_member_on_none_of_it_is_told_nothing_of_a_private_container() {
    let th = Setup::native().start().await.init_basic().await;
    check_hidden_links_change_nothing(&th.client, &th.client2).await;
    th.teardown().await;
}

#[tokio::test]
async fn a_guest_is_told_nothing_but_what_they_were_invited_to() {
    let th = Setup::native().start().await.init_basic().await;
    let guest = crate::guests::guest_of_the_workspace(&th).await;
    let invited = made(&th.client, TEST_WS, "private", "invited").await;
    let_read(&th.client, &invited.board, &guest).await;
    let open = made(&th.client, TEST_WS, "open", HIDDEN).await;
    let private = made(&th.client, TEST_WS, "private", HIDDEN).await;
    card_names(
        &th.client,
        TEST_WS,
        &invited.card,
        &[&open.card, &private.page],
    )
    .await;

    let told = graph(&th.client2, "").await;
    let hidden = [
        open.board.as_str(),
        &open.card,
        &open.wiki,
        &open.page,
        &private.board,
        &private.card,
        &private.wiki,
        &private.page,
    ];
    check_tells_nothing_of(&told, &hidden);
    let value = told.value();
    let shown = node_ids(&value);
    for id in [&invited.board, &invited.card] {
        assert!(shown.contains(&id.as_str()), "{id} in {value}");
    }
    assert!(!shown.contains(&invited.wiki.as_str()), "{value}");
    assert!(edges(&value).is_empty(), "{value}");
    th.teardown().await;
}

#[tokio::test]
async fn an_administrator_who_only_manages_a_private_board_reads_nothing_on_it() {
    let th = Setup::native().start().await.init_basic().await;
    crate::workspace_admin::workspace_admin(&th).await;
    let private = made(&th.client, TEST_WS, "private", HIDDEN).await;
    let told = graph(&th.client2, "").await;
    check_tells_nothing_of(
        &told,
        &[&private.board, &private.card, &private.wiki, &private.page],
    );
    th.teardown().await;
}

#[tokio::test]
async fn links_between_what_the_reader_reads_are_edges_and_the_trash_is_not_there() {
    let th = Setup::native().start().await.init_basic().await;
    let owner = &th.client;
    let open = made(owner, TEST_WS, "open", "open").await;
    let other = card_of(owner, TEST_WS, &open.board, "other").await;
    card_names(owner, TEST_WS, &open.card, &[&open.page, &other]).await;
    comment_naming(owner, &open.board, &other, &[&open.page, &other]).await;

    let value = graph(&th.client2, &format!("?containerId={}", open.board)).await;
    value.check_ok();
    let value = value.value();
    let found = edges(&value);
    for edge in [
        (open.card.as_str(), open.page.as_str(), "body_link"),
        (&open.card, &other, "body_link"),
        (&other, &open.page, "body_link"),
    ] {
        assert!(found.contains(&edge), "{edge:?} in {found:?}");
    }
    assert_eq!(found.len(), 3, "no link of a card to itself: {found:?}");
    assert_eq!(node(&value, &open.page)["degree"], 2);
    assert_eq!(node(&value, &open.page)["containerId"], open.wiki.as_str());
    assert_eq!(node(&value, &open.page)["containerKind"], "wiki");
    assert_eq!(value["truncated"], false);

    trash_card(owner, &open.board, &other)
        .await
        .check_no_content();
    let value = graph(&th.client2, "").await.value();
    assert!(!node_ids(&value).contains(&other.as_str()), "{value}");
    assert_eq!(
        edges(&value),
        [(open.card.as_str(), open.page.as_str(), "body_link")]
    );
    th.teardown().await;
}

/// Makes the page of `made` show the views (`boardView`), below a line of text.
async fn page_shows(client: &Client, made: &Made, views: &[&str]) {
    let path = format!("{TEST_WS}/wikis/{}/pages/{}", made.wiki, made.page);
    let mut content =
        vec![json!({"type": "paragraph", "content": [{"type": "text", "text": "see"}]})];
    content.extend(
        views
            .iter()
            .map(|view| json!({"type": "boardView", "attrs": {"viewId": view}})),
    );
    let read_at = client.get(&path).await.value()["updatedAt"].clone();
    client
        .patch(
            &path,
            &json!({"readAt": read_at, "body": {"type": "doc", "content": content}}),
        )
        .await
        .check_ok();
}

#[tokio::test]
async fn a_board_a_page_shows_is_in_the_graph_centred_on_the_wiki() {
    let th = Setup::native().start().await.init_basic().await;
    let owner = &th.client;
    let open = made(owner, TEST_WS, "open", "open").await;
    let unrelated = made(owner, TEST_WS, "open", "unrelated").await;
    let private = made(owner, TEST_WS, "private", HIDDEN).await;
    let plan = add_view(owner, &open.board, "Plan").await;
    let hidden_view = add_view(owner, &private.board, HIDDEN).await;
    page_shows(owner, &open, &[&plan.id]).await;
    let on_the_wiki = format!("?containerId={}", open.wiki);

    let centred = graph(&th.client2, &on_the_wiki).await;
    centred.check_ok();
    let value = centred.value();
    let mut shown = node_ids(&value);
    shown.sort_unstable();
    let mut wanted = [open.board.as_str(), &open.wiki, &open.page];
    wanted.sort_unstable();
    assert_eq!(shown, wanted, "{value}");
    for id in [&unrelated.board, &unrelated.wiki] {
        assert!(!shown.contains(&id.as_str()), "{id} is left out: {value}");
    }
    assert_eq!(
        edges(&value),
        [(open.page.as_str(), open.board.as_str(), "body_link")]
    );
    assert_eq!(node(&value, &open.board)["degree"], 1);
    assert_eq!(value["truncated"], false);
    // Centred on the board, the same link.
    let on_the_board = graph(&th.client2, &format!("?containerId={}", open.board)).await;
    assert!(
        edges(&on_the_board.value()).contains(&(
            open.page.as_str(),
            open.board.as_str(),
            "body_link"
        )),
        "{}",
        on_the_board.text()
    );

    // A view of a board the reader does not read, shown too, changes no byte.
    page_shows(owner, &open, &[&plan.id, &hidden_view.id]).await;
    let after = graph(&th.client2, &on_the_wiki).await;
    check_tells_nothing_of(&after, &[&private.board, &hidden_view.id]);
    assert_eq!(after.text(), centred.text(), "the graph is the same");

    // One node short, the board is what is left out, and the graph says it is cut.
    let cut = graph(&th.client2, &format!("{on_the_wiki}&limit=2"))
        .await
        .value();
    let mut shown = node_ids(&cut);
    shown.sort_unstable();
    let mut wanted = [open.wiki.as_str(), &open.page];
    wanted.sort_unstable();
    assert_eq!(shown, wanted, "{cut}");
    assert_eq!(edges(&cut), Vec::<(&str, &str, &str)>::new(), "{cut}");
    assert_eq!(cut["truncated"], true);
    th.teardown().await;
}

#[tokio::test]
async fn a_card_relation_is_an_edge_with_its_kind() {
    let th = Setup::native().start().await.init_basic().await;
    let owner = &th.client;
    let board: Value = owner
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({
                "workspaceId": TEST_WORKSPACE_ID, "visibility": "open", "title": "Related",
                "cardProperties": [
                    {"id": "rel", "name": "After", "type": "relation", "options": []},
                ],
            }),
        )
        .await
        .created_json();
    let board = board["id"].as_str().expect("an id");
    let first = card_of(owner, TEST_WS, board, "first").await;
    let second = card_of(owner, TEST_WS, board, "second").await;
    owner
        .patch(
            &format!("{TEST_WS}/cards/{second}"),
            &json!({"updatedProperties": {"rel": [{"card": first, "kind": "ss"}]}}),
        )
        .await
        .check_ok();
    let value = graph(&th.client2, "?kinds=card").await.value();
    let relation = value["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .find(|edge| edge["kind"] == "card_relation")
        .unwrap_or_else(|| panic!("a relation in {value}"));
    assert_eq!(relation["sourceId"], second.as_str());
    assert_eq!(relation["targetId"], first.as_str());
    assert_eq!(relation["relationKind"], "ss");
    assert!(
        value["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .all(|node| node["kind"] == "card"),
        "{value}"
    );
    th.teardown().await;
}

#[tokio::test]
async fn the_limit_cuts_the_graph_and_says_so() {
    let th = Setup::native().start().await.init_basic().await;
    let open = made(&th.client, TEST_WS, "open", "open").await;
    card_of(&th.client, TEST_WS, &open.board, "more").await;
    let value = graph(&th.client2, "?limit=1").await.value();
    assert_eq!(node_ids(&value).len(), 1, "{value}");
    assert_eq!(value["truncated"], true);
    for query in [
        "?limit=0",
        "?limit=501",
        "?limit=x",
        "?kinds=diary",
        "?kinds=board,entry",
        "?other=1",
    ] {
        assert_eq!(
            graph(&th.client2, query).await.status,
            StatusCode::BAD_REQUEST,
            "{query}"
        );
    }
    for query in ["?limit=500", "?kinds=", "?kinds=wiki,page"] {
        graph(&th.client2, query).await.check_ok();
    }
    let not_an_id = graph(&th.client2, "?containerId=not-an-id").await;
    let nothing = graph(&th.client2, &format!("?containerId={UNKNOWN_ID}")).await;
    assert_eq!(not_an_id.status, StatusCode::NOT_FOUND);
    assert_eq!(comparable(&not_an_id), comparable(&nothing));
    // A wiki asked for with the kinds of a board is no center of that graph.
    let wiki = graph(
        &th.client2,
        &format!("?kinds=board,card&containerId={}", open.wiki),
    )
    .await;
    assert_eq!(comparable(&wiki), comparable(&nothing));
    th.teardown().await;
}

#[tokio::test]
async fn the_own_space_has_no_graph() {
    let th = Setup::native().start().await.init_basic().await;
    let own = crate::own_space::own_workspace(&th.client).await.id;
    let asked = th.client.get(&format!("/w/{own}/graph")).await;
    let nothing = th.client.get(&format!("/w/{UNKNOWN_ID}/graph")).await;
    assert_eq!(asked.status, StatusCode::NOT_FOUND);
    assert_eq!(comparable(&asked), comparable(&nothing));
    th.teardown().await;
}
