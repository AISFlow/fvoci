//! A board as its reader opens it (`getBoardSnapshot`): one answer that is what the
//! five reads of a board and the people they name answer one by one, for its admin, an
//! editor and a guest of the workspace, who is told only the people they see; and one
//! read of the database where those take one each.

use std::collections::BTreeSet;

use fvoci_model::{Block, BlockType, ContainerRole, ContainerVisibility, WorkspaceRole, new_id};
use serde_json::{Value, json};

use crate::boards::{board_with_admin, insert_block, member, new_board, stored_user};
use crate::common::{Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TestServer};

/// The cards, the members and the views of the board the tests open: a board of the
/// size a team works on. Of the members, the admin, an editor, a guest, the crew
/// ([`CREW`]) and one who is on it by a team alone.
const CARDS: usize = 100;
const MEMBERS: usize = 20;
const VIEWS: usize = 5;

/// The members of the board by a role of their own besides the admin, the editor and
/// the guest.
const CREW: usize = MEMBERS - 4;

/// A board of the root workspace with its people: who administers it, an editor and a
/// guest of the workspace on it, a writer who left the organization, and a member of the workspace
/// whom cards are given to without their being on it or writing there.
pub(crate) struct Populated {
    pub(crate) board: String,
    pub(crate) admin: Client,
    pub(crate) editor: Client,
    pub(crate) guest: Client,
    /// Wrote cards on the board, and left the organization since.
    pub(crate) writer: String,
    /// Cards are given to them; they are on no board with the guest and wrote nothing.
    pub(crate) assignee: String,
}

/// The path of the snapshot of `board` in the root workspace.
pub(crate) fn snapshot_path(board: &str) -> String {
    format!("{ROOT_WS}/boards/{board}/snapshot")
}

/// A private board of the root workspace with [`VIEWS`] views, [`CARDS`] cards and
/// [`MEMBERS`] members, one of them by a team alone and one of the crew by a team too;
/// some cards written by `writer` and some given to people, among them `assignee`, who
/// is neither on it nor wrote there.
pub(crate) async fn populated(th: &TestServer) -> Populated {
    let admin_id = th.client.me().await.id;
    let editor = th.add_user("editor").await;
    let editor_id = editor.me().await.id;
    let guest_id = th.client2.me().await.id;
    make_guest(th, &guest_id).await;
    let board = new_board(ROOT_WORKSPACE_ID, ContainerVisibility::Private, "Plan");
    let board = board_with_admin(th, board, &admin_id).await.id;
    let path = format!("{ROOT_WS}/containers/{board}");
    th.client
        .patch(
            &path,
            &json!({"updatedCardProperties": [
                {"id": "owner", "name": "Owner", "type": "person", "options": []},
                {"id": "crew", "name": "Crew", "type": "multiPerson", "options": []},
            ]}),
        )
        .await
        .check_ok();
    let on_board = [
        (editor_id.as_str(), ContainerRole::Editor),
        (guest_id.as_str(), ContainerRole::Viewer),
    ];
    for (user, role) in on_board {
        save_member(th, &board, user, role).await;
    }
    let mut crew = Vec::new();
    for at in 0..CREW {
        let user = worker(th, &format!("crew{at}")).await;
        save_member(th, &board, &user, ContainerRole::Commenter).await;
        crew.push(user);
    }
    let by_team = worker(th, "by-team").await;
    team_on(th, &board, &[&by_team, &crew[0]]).await;
    let writer = worker(th, "writer").await;
    let assignee = worker(th, "assignee").await;
    for at in 0..VIEWS {
        let view = json!({"title": format!("View {at}"), "viewType": "board"});
        let made = th
            .client
            .post(&format!("{ROOT_WS}/boards/{board}/views"), &view)
            .await;
        made.check_created();
    }
    for at in 0..CARDS {
        let owner = if at % 10 == 0 {
            &assignee
        } else {
            &crew[at % CREW]
        };
        let by = if at % 7 == 0 { &writer } else { &admin_id };
        let properties = json!({"owner": owner, "crew": [crew[(at + 1) % CREW], editor_id]});
        let card = Block {
            id: new_id(),
            container_id: board.clone(),
            block_type: BlockType::Card,
            title: format!("Card {at}"),
            fields: serde_json::from_value(json!({"properties": properties})).expect("fields"),
            ..Block::default()
        };
        insert_block(th, card, by).await;
    }
    // The writer leaves the organization: whoever reads the board is told of them by
    // what they wrote there alone, which the organization's rows still hold.
    th.app
        .store()
        .leave_organization(&writer)
        .await
        .expect("the writer leaves the organization");
    Populated {
        board,
        admin: th.client.clone(),
        editor,
        guest: th.client2.clone(),
        writer,
        assignee,
    }
}

/// Puts `user_id` on `board` as `role`, past the routes.
pub(crate) async fn save_member(th: &TestServer, board: &str, user_id: &str, role: ContainerRole) {
    th.app
        .store()
        .save_member(&member(board, user_id, role))
        .await
        .expect("the user is put on the board");
}

/// A team of the root workspace with `people` in it, on `board` as its editors.
async fn team_on(th: &TestServer, board: &str, people: &[&str]) {
    let team: Value = th
        .client
        .post(&format!("{ROOT_WS}/teams"), &json!({"name": "Crew"}))
        .await
        .ok_json();
    let team = team["id"].as_str().expect("a team");
    for user in people {
        th.client
            .put(
                &format!("{ROOT_WS}/teams/{team}/members/{user}"),
                &json!({}),
            )
            .await
            .check_no_content();
    }
    th.client
        .put(
            &format!("{ROOT_WS}/containers/{board}/teams/{team}"),
            &json!({"role": "editor"}),
        )
        .await
        .check_no_content();
}

/// A user who works in the root workspace, the default one, as everyone stored there
/// does, and never signs in.
async fn worker(th: &TestServer, username: &str) -> String {
    stored_user(th, username).await
}

/// Makes `user_id` a guest of the root workspace.
pub(crate) async fn make_guest(th: &TestServer, user_id: &str) {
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

/// Whom the web asked the names of after reading a board: who made it, who made and last
/// changed each card, whom the cards are given to in its properties of people, and its
/// members.
pub(crate) fn named_by(board: &Value, cards: &[Value], members: &[Value]) -> Vec<String> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let people: Vec<String> = board["cardProperties"]
        .as_array()
        .expect("card properties")
        .iter()
        .filter(|property| matches!(property["type"].as_str(), Some("person" | "multiPerson")))
        .map(|property| text(&property["id"]))
        .collect();
    let mut named = BTreeSet::from([text(&board["createdBy"])]);
    for card in cards {
        named.extend([text(&card["createdBy"]), text(&card["modifiedBy"])]);
        for property in &people {
            match &card["properties"][property] {
                Value::Array(users) => named.extend(users.iter().map(text)),
                user => {
                    named.insert(text(user));
                }
            }
        }
    }
    named.extend(members.iter().map(|member| text(&member["userId"])));
    named.remove("");
    named.into_iter().collect()
}

/// What `client` read of the board one read after the other before the snapshot: the
/// board, its views, the first page of its cards as the web asks for them, its members,
/// what the reader may do there, and the people these name.
pub(crate) async fn read_one_by_one(client: &Client, board: &str) -> Value {
    let read = async |path: String| -> Value { client.get(&path).await.ok_json() };
    let board_value = read(format!("{ROOT_WS}/containers/{board}")).await;
    let views = read(format!("{ROOT_WS}/boards/{board}/views")).await;
    let cards = read(format!(
        "{ROOT_WS}/boards/{board}/cards?page=0&perPage=1000"
    ))
    .await;
    let members = read(format!("{ROOT_WS}/containers/{board}/members")).await;
    let permissions = read(format!("{ROOT_WS}/containers/{board}/my-permissions")).await;
    let named = named_by(
        &board_value,
        cards.as_array().expect("cards"),
        members.as_array().expect("members"),
    );
    // Nobody is asked of nobody: the list of users takes at least one identifier.
    let users: Value = if named.is_empty() {
        json!([])
    } else {
        client
            .post(&format!("{ROOT_WS}/users"), &named)
            .await
            .ok_json()
    };
    json!({
        "board": board_value,
        "views": views,
        "cards": cards,
        "members": members,
        "permissions": permissions,
        "users": users,
        "usersComplete": true,
    })
}

/// Checks that `snapshot` holds `one_by_one`'s parts, and nothing else, as `who` reads
/// them: a list item by item, so that what differs is named.
fn assert_same_parts(snapshot: &Value, one_by_one: &Value, who: &str) {
    let parts = |value: &Value| -> BTreeSet<String> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    };
    assert_eq!(parts(snapshot), parts(one_by_one), "{who}: the parts");
    for (part, read) in one_by_one.as_object().expect("an object") {
        let (Value::Array(told), Value::Array(read)) = (&snapshot[part], read) else {
            assert_eq!(&snapshot[part], read, "{who}: {part}");
            continue;
        };
        for (at, (told, read)) in told.iter().zip(read).enumerate() {
            assert_eq!(told, read, "{who}: {part}[{at}]");
        }
        assert_eq!(told.len(), read.len(), "{who}: how many {part}");
    }
}

/// The identifiers of the users of a snapshot.
fn user_ids(snapshot: &Value) -> BTreeSet<String> {
    snapshot["users"]
        .as_array()
        .expect("users")
        .iter()
        .map(|user| user["id"].as_str().expect("an identifier").to_owned())
        .collect()
}

/// Whoever reads a board, its admin, an editor and a guest of its workspace, opens it
/// by its snapshot as the five reads and the names they ask for answer one by one: the
/// same board, views, cards, members and permissions, and the people those name whom
/// the reader sees. Each is told everyone the board names but the guest, who is not
/// told of whom a card is given to while they are on no board with them and wrote
/// nothing there; the writer who left the organization they are told of, as of whoever
/// wrote on a board they read: the snapshot finds them behind the organization's wall,
/// where `getWorkspaceUsersById` looks past it.
#[tokio::test]
async fn whoever_opens_a_board_reads_what_its_reads_answer() {
    let th = Setup::native().start().await.init_basic().await;
    let opened = populated(&th).await;
    let path = snapshot_path(&opened.board);
    for (who, client) in [
        ("the admin", &opened.admin),
        ("an editor", &opened.editor),
        ("a guest", &opened.guest),
    ] {
        let snapshot: Value = client.get(&path).await.ok_json();
        let one_by_one = read_one_by_one(client, &opened.board).await;
        assert_same_parts(&snapshot, &one_by_one, who);
        assert_eq!(snapshot["views"].as_array().map(Vec::len), Some(VIEWS));
        assert_eq!(snapshot["cards"].as_array().map(Vec::len), Some(CARDS));
        assert_eq!(
            snapshot["members"].as_array().map(Vec::len),
            Some(MEMBERS),
            "{who}"
        );
        let users = user_ids(&snapshot);
        assert!(users.contains(&opened.writer), "{who}: the writer");
        let told_of_assignee = users.contains(&opened.assignee);
        assert_eq!(told_of_assignee, who != "a guest", "{who}: the assignee");
    }
    // The cards are what they are: the guest is not told who the assignee is, and the
    // card still names them.
    let snapshot: Value = opened.guest.get(&path).await.ok_json();
    assert!(snapshot["cards"].to_string().contains(&opened.assignee));
    th.teardown().await;
}

/// A guest of the workspace is told the members of the board as `getMembers` tells
/// them: by each one's effective role, of no team; whoever works there is told who is on
/// it by a team.
#[tokio::test]
async fn a_guest_is_told_the_members_without_their_teams() {
    let th = Setup::native().start().await.init_basic().await;
    let opened = populated(&th).await;
    let path = snapshot_path(&opened.board);
    let of_teams = |client: &Client| {
        let path = path.clone();
        let client = client.clone();
        async move {
            let snapshot: Value = client.get(&path).await.ok_json();
            let members = snapshot["members"].as_array().expect("members").clone();
            let inherited = members.iter().filter(|m| m.get("inheritedRole").is_some());
            let synthetic = members.iter().filter(|m| m.get("synthetic").is_some());
            (inherited.count(), synthetic.count())
        }
    };
    assert_eq!(of_teams(&opened.admin).await, (2, 1), "the admin");
    assert_eq!(of_teams(&opened.guest).await, (0, 0), "the guest");
    th.teardown().await;
}

/// Opening a board by its snapshot takes one read of the database, whether the board is
/// there for the reader or not, where reading it one read after the other took one for
/// each of the reads that are not kept and for the names.
#[tokio::test]
async fn a_board_is_opened_in_one_read_of_the_database() {
    let th = Setup::native()
        .metrics_at("127.0.0.1:0")
        .start()
        .await
        .init_basic()
        .await;
    let opened = populated(&th).await;
    let reads = async |client: &Client, board: &str| {
        let path = snapshot_path(board);
        crate::references::fewest_reads(&th, async || {
            client.get(&path).await;
        })
        .await
    };
    for client in [&opened.admin, &opened.guest] {
        assert_eq!(reads(client, &opened.board).await, 1, "the snapshot");
        assert_eq!(
            reads(client, &new_id()).await,
            1,
            "a board that is not there"
        );
    }
    let one_by_one = crate::references::fewest_reads(&th, async || {
        read_one_by_one(&opened.admin, &opened.board).await;
    })
    .await;
    println!("BOARD_OPEN_READS one_by_one={one_by_one} snapshot=1");
    assert!(one_by_one >= 6, "the reads one by one: {one_by_one}");
    th.teardown().await;
}

/// A template the server ships with opens by its snapshot as its reads answer it, for
/// whoever works in the workspace; a guest of the workspace does not see it there.
#[tokio::test]
async fn a_built_in_template_opens_as_its_reads_answer() {
    let th = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    let templates: Vec<Value> = th
        .client
        .get(&format!("{ROOT_WS}/templates"))
        .await
        .ok_json();
    let template = templates
        .iter()
        .find(|board| board["isBuiltin"] == json!(true) && board["kind"] == json!("board"))
        .and_then(|board| board["id"].as_str())
        .expect("a built-in board template")
        .to_owned();
    let path = snapshot_path(&template);
    let snapshot: Value = th.client.get(&path).await.ok_json();
    let one_by_one = read_one_by_one(&th.client, &template).await;
    assert_same_parts(&snapshot, &one_by_one, "a member");
    assert_ne!(snapshot["cards"], json!([]), "the template has cards");
    make_guest(&th, &th.client2.me().await.id).await;
    let refused = th.client2.get(&path).await;
    assert_eq!(
        refused.status,
        reqwest::StatusCode::NOT_FOUND,
        "{}",
        refused.text()
    );
    th.client2
        .get(&format!("{ROOT_WS}/boards/{template}/views"))
        .await
        .check_not_found();
    th.teardown().await;
}
