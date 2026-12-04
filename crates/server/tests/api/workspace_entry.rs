//! A workspace as its member enters it (`getWorkspaceEntry`): one answer that is what the
//! lists of the workspace answer one by one, for an administrator, a member, a guest and
//! the owner of their own space; nothing of a workspace that is not theirs; and nothing
//! for a personal API token.

use fvoci_model::{Container, ContainerKind, ContainerVisibility, Team, WorkspaceRole};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::api_tokens_diaries::a_space_with_a_diary;
use crate::boards::{board_with_admin, editor, new_board};
use crate::common::{
    ApiResponse, Client, HIDDEN_WORKSPACE_ID, PASSWORD, ROOT_WORKSPACE_ID, ROOT_WS, Setup,
    TestServer, UNKNOWN_ID,
};
use crate::diaries::{a_diary, in_a_space};

/// Whose a workspace is: the diaries are listed in the user's own space alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Space {
    /// The workspace of the user's own space.
    Own,
    /// A workspace people share.
    Shared,
}

/// What the lists of a workspace answer one by one, as the web read them before the
/// entry: the people, the sidebar, and the containers of each kind one after the other;
/// the diaries only of the user's own space, which alone has them.
async fn read_one_by_one(client: &Client, ws: &str, space: Space) -> Value {
    let users: Value = client.get(&format!("{ws}/users")).await.ok_json();
    let categories: Value = client.get(&format!("{ws}/categories")).await.ok_json();
    let mut containers = Vec::new();
    for list in ["boards", "wikis", "diaries", "courses", "trips"] {
        if list == "diaries" && space == Space::Shared {
            continue;
        }
        let listed: Vec<Value> = client.get(&format!("{ws}/{list}")).await.ok_json();
        containers.extend(listed);
    }
    json!({"users": users, "categories": categories, "containers": containers})
}

/// The entry of the workspace as `client` reads it.
async fn entry(client: &Client, ws: &str) -> Value {
    client.get(&format!("{ws}/entry")).await.ok_json()
}

/// Checks that the entry is what the lists answer, and returns it.
async fn entry_as_listed(client: &Client, ws: &str, space: Space, who: &str) -> Value {
    let entered = entry(client, ws).await;
    let listed = read_one_by_one(client, ws, space).await;
    assert_eq!(entered, listed, "{who}: the entry is what the lists answer");
    entered
}

/// The identifiers of the containers of an entry, in its order.
fn container_ids(entered: &Value) -> Vec<String> {
    entered["containers"]
        .as_array()
        .expect("containers")
        .iter()
        .map(|container| container["id"].as_str().expect("an identifier").to_owned())
        .collect()
}

/// The containers of an entry.
fn containers_of(entered: &Value) -> Vec<Container> {
    serde_json::from_value(entered["containers"].clone()).expect("containers")
}

/// A container of `kind` in the root workspace, made by `admin`, who administers it.
async fn made(
    th: &TestServer,
    kind: ContainerKind,
    visibility: ContainerVisibility,
    title: &str,
    admin: &str,
) -> String {
    let container = Container {
        kind,
        ..new_board(ROOT_WORKSPACE_ID, visibility, title)
    };
    board_with_admin(th, container, admin).await.id
}

/// A team of the root workspace with `user` in it, on the container `container_id` as
/// its editors.
async fn team_on(th: &TestServer, container_id: &str, user: &str) {
    let team: Team = th
        .client
        .post(&format!("{ROOT_WS}/teams"), &json!({"name": "Team"}))
        .await
        .ok_json();
    th.client
        .put(
            &format!("{ROOT_WS}/teams/{}/members/{user}", team.id),
            &json!({}),
        )
        .await
        .check_no_content();
    th.client
        .put(
            &format!("{ROOT_WS}/containers/{container_id}/teams/{}", team.id),
            &json!({"role": "editor"}),
        )
        .await
        .check_no_content();
}

/// Makes `user_id` a guest of the root workspace.
async fn guest_of_the_root(th: &TestServer, user_id: &str) {
    th.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE workspace_members SET role = '{}' WHERE user_id = '{user_id}' \
             AND workspace_id = '{ROOT_WORKSPACE_ID}'",
            WorkspaceRole::Guest.as_str()
        ))
        .await
        .expect("the user becomes a guest of the root workspace");
}

/// The containers of the root workspace the people of a test reach in their ways.
struct EveryKind {
    mine: String,
    open: String,
    hidden: String,
    shared: String,
    open_wiki: String,
    team_wiki: String,
    course: String,
    old_trip: String,
    new_trip: String,
    others_trip: String,
}

/// Makes in the root workspace a container of every kind but the diary, open and
/// private, the administrator's (`admin`) and another's (`other`), the member (`member`)
/// put on one by a role of their own and on another through a team; and a template and
/// a board in the trash, which nobody lists.
async fn every_kind(th: &TestServer, admin: &str, member: &str, other: &str) -> EveryKind {
    let (board, wiki, trip) = (
        ContainerKind::Board,
        ContainerKind::Wiki,
        ContainerKind::Trip,
    );
    let (open, private) = (ContainerVisibility::Open, ContainerVisibility::Private);
    let every = EveryKind {
        mine: made(th, board, private, "Mine", admin).await,
        open: made(th, board, open, "Open", other).await,
        hidden: made(th, board, private, "Hidden", other).await,
        shared: made(th, board, private, "Shared", other).await,
        open_wiki: made(th, wiki, open, "Open wiki", other).await,
        team_wiki: made(th, wiki, private, "Team wiki", other).await,
        course: made(th, ContainerKind::Course, open, "Course", admin).await,
        old_trip: made(th, trip, private, "Old trip", admin).await,
        new_trip: made(th, trip, open, "New trip", admin).await,
        others_trip: made(th, trip, private, "Not ours", other).await,
    };
    th.app
        .store()
        .save_member(&editor(&every.shared, member))
        .await
        .expect("the member is on the shared board");
    team_on(th, &every.team_wiki, member).await;
    let template = Container {
        is_template: true,
        ..new_board(ROOT_WORKSPACE_ID, open, "Template")
    };
    board_with_admin(th, template, admin).await;
    let trashed = made(th, board, open, "Trashed", admin).await;
    th.client
        .delete(&format!("{ROOT_WS}/containers/{trashed}"))
        .await
        .check_no_content();
    every
}

/// In a workspace people share, with a container of every kind but the diary, open and
/// private, the user's and another's, reached through a role of their own and through
/// a team: the administrator of the workspace, a member and a guest of it each enter it
/// as the lists answer, the people, the sidebar and the containers, in their order.
/// The administrator lists the private boards and wikis they only manage, and not the
/// trip they are not on; a member no private container they are not on; a guest the
/// containers they are on by a role of their own alone, no open one and none of a team.
/// Nobody lists a diary there, a template or a container in the trash.
#[tokio::test]
async fn whoever_enters_a_workspace_reads_what_its_lists_answer() {
    let th = Setup::native().start().await.init_basic().await;
    let admin = th.client.me().await.id;
    let member = th.client2.me().await.id;
    let other = th.stranger().await;
    let made = every_kind(&th, &admin, &member, &other).await;

    let entered = entry_as_listed(&th.client, ROOT_WS, Space::Shared, "the administrator").await;
    assert_eq!(
        container_ids(&entered),
        [
            &made.mine,
            &made.open,
            &made.hidden,
            &made.shared,
            &made.open_wiki,
            &made.team_wiki,
            &made.course,
            &made.new_trip,
            &made.old_trip,
        ]
        .map(String::as_str),
        "every board and wiki, then the course, then the trips they read, the newest first"
    );
    assert!(
        !container_ids(&entered).contains(&made.others_trip),
        "no trip they are not on, though they administer the workspace"
    );

    let entered = entry_as_listed(&th.client2, ROOT_WS, Space::Shared, "a member").await;
    assert_eq!(
        container_ids(&entered),
        [
            &made.open,
            &made.shared,
            &made.open_wiki,
            &made.team_wiki,
            &made.course,
            &made.new_trip,
        ]
        .map(String::as_str),
        "theirs and the open ones"
    );
    assert!(
        entered["users"]
            .as_array()
            .expect("users")
            .iter()
            .any(|user| user["id"] == other.as_str()),
        "who works there with them"
    );

    guest_of_the_root(&th, &member).await;
    let entered = entry_as_listed(&th.client2, ROOT_WS, Space::Shared, "a guest").await;
    assert_eq!(
        container_ids(&entered),
        [made.shared.as_str()],
        "the board they were put on alone: no open container, and no container of a team, \
         which a guest is in no more"
    );
    let on = container_ids(&entered);
    let filed: Vec<&Value> = entered["categories"]
        .as_array()
        .expect("categories")
        .iter()
        .flat_map(|category| category["containerMetadata"].as_array().expect("metadata"))
        .collect();
    assert!(
        filed
            .iter()
            .all(|entry| on.iter().any(|id| entry["containerId"] == id.as_str())),
        "the sidebar of a guest files what they are on alone: {filed:?}"
    );
    th.teardown().await;
}

/// In their own space a user lists their diaries besides the rest, in the order of the
/// kinds; a workspace people share lists none.
#[tokio::test]
async fn the_own_space_alone_lists_diaries() {
    let (th, ws) = in_a_space().await;
    let client = &th.client;
    let diary = a_diary(client, &ws).await;
    let made_in = async |list: &str, body: Value| -> String {
        let made: Value = client
            .post(&format!("{ws}/{list}"), &body)
            .await
            .created_json();
        made["id"].as_str().expect("an identifier").to_owned()
    };
    let board = made_in("boards", json!({"title": "Board", "visibility": "private"})).await;
    let wiki = made_in("wikis", json!({"visibility": "private"})).await;
    let trip = made_in("trips", json!({"visibility": "private", "title": "Away"})).await;

    let entered = entry_as_listed(client, &ws, Space::Own, "the owner").await;
    let diary_id = diary.rsplit('/').next().expect("an identifier").to_owned();
    assert_eq!(
        container_ids(&entered),
        [
            board.as_str(),
            wiki.as_str(),
            diary_id.as_str(),
            trip.as_str()
        ]
    );

    let shared = entry_as_listed(client, ROOT_WS, Space::Shared, "the owner elsewhere").await;
    assert!(
        containers_of(&shared)
            .iter()
            .all(|container| container.kind != ContainerKind::Diary),
        "no diary where people share"
    );
    th.teardown().await;
}

/// The answer of a refusal without what identifies the request.
fn answer(response: &ApiResponse) -> (StatusCode, Value) {
    let mut body = response.value();
    if let Some(object) = body.as_object_mut() {
        object.remove("instance");
        object.remove("requestId");
    }
    (response.status, body)
}

/// The entry of a workspace of another organization, the own space of another user, is
/// not there, as that of a workspace that does not exist is not; nor is that of a
/// workspace of the same organization the user is no member of.
#[tokio::test]
async fn the_entry_of_a_workspace_not_ones_own_is_not_there() {
    let th = Setup::native().start().await.init_basic().await;
    let elsewhere = crate::own_space::own_workspace(&th.client).await.id;
    let space = format!("/w/{elsewhere}");
    th.client
        .post(
            &format!("{space}/boards"),
            &json!({"title": "Private", "visibility": "open"}),
        )
        .await
        .check_created();
    let absent = th.client2.get(&format!("/w/{UNKNOWN_ID}/entry")).await;
    assert_eq!(absent.status, StatusCode::NOT_FOUND);
    for ws in [elsewhere.as_str(), HIDDEN_WORKSPACE_ID] {
        let refused = th.client2.get(&format!("/w/{ws}/entry")).await;
        assert_eq!(answer(&refused), answer(&absent), "{ws}");
    }
    th.teardown().await;
}

/// A personal API token enters no workspace by its entry: it is a session's alone, as
/// the diaries and the trips it holds are.
#[tokio::test]
async fn a_token_is_refused_the_entry() {
    let space = a_space_with_a_diary().await;
    for path in [
        format!("{}/entry", space.ws),
        format!("{}/diaries", space.ws),
    ] {
        let refused = space.agent.get(&path).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(refused.error_reason(), "token_forbidden_endpoint", "{path}");
    }
    space.th.teardown().await;
}

/// A user who enters a workspace for the first time by its entry, before any list of
/// it, is given their default category there, as `getCategories` gives it.
#[tokio::test]
async fn a_first_entry_makes_the_default_category() {
    let th = Setup::native().start().await.init_basic().await;
    let newcomer = th
        .register_and_login("newcomer", "newcomer@sample.com", PASSWORD)
        .await;
    let newcomer_id = newcomer.me().await.id;
    let categories_of_newcomer = format!(
        "SELECT CAST(id AS TEXT) FROM categories WHERE CAST(user_id AS TEXT) = '{newcomer_id}' \
         AND CAST(workspace_id AS TEXT) = '{ROOT_WORKSPACE_ID}'"
    );
    let before = th
        .app
        .store()
        .texts_unchecked(&categories_of_newcomer)
        .await
        .expect("the categories are read");
    assert_eq!(
        before,
        Vec::<String>::new(),
        "no category before the first entry"
    );
    let entered = entry(&newcomer, ROOT_WS).await;
    let categories = entered["categories"].as_array().expect("categories");
    assert_eq!(categories.len(), 1, "{categories:?}");
    assert_eq!(categories[0]["type"], "system", "the default category");
    entry_as_listed(&newcomer, ROOT_WS, Space::Shared, "the newcomer").await;
    th.teardown().await;
}
