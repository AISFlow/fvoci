//! How long a board of the size a team works on ([`crate::board_snapshot::populated`]:
//! 100 cards, 20 members, 5 views) takes to open: by its snapshot, one request, against
//! the way the web opened it before, five reads together and then the names they carry.
//! A measurement, not a check: it is run alone, by name, with `--ignored --nocapture`.
//! So is the opening of a board an organization's worth of people are on
//! ([`LARGE_MEMBERS`]), whose snapshot names more people than it tells.

use std::time::{Duration, Instant};

use futures_util::{StreamExt as _, stream};
use fvoci_model::{Block, BlockType, ContainerRole, ContainerVisibility, new_id};
use serde_json::{Value, json};

use crate::board_snapshot::{named_by, populated, save_member, snapshot_path};
use crate::boards::{board_with_admin, insert_block, new_board, stored_user};
use crate::common::{Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TestServer};

/// Rounds measured, after [`WARM_UP`] that are not.
const ROUNDS: usize = 200;
const WARM_UP: usize = 20;

/// Opens the board as the web did before the snapshot: its five reads at once, and then
/// the names they carry (`POST /users`). The time until the reads answered, and until
/// the names did.
async fn as_the_web_did(client: &Client, board: &str) -> (Duration, Duration) {
    let container = format!("{ROOT_WS}/containers/{board}");
    let (views, cards) = (
        format!("{ROOT_WS}/boards/{board}/views"),
        format!("{ROOT_WS}/boards/{board}/cards?page=0&perPage=1000"),
    );
    let (members, permissions) = (
        format!("{container}/members"),
        format!("{container}/my-permissions"),
    );
    let started = Instant::now();
    let (board_value, views, cards, members, permissions) = tokio::join!(
        client.get(&container),
        client.get(&views),
        client.get(&cards),
        client.get(&members),
        client.get(&permissions),
    );
    views.check_ok();
    permissions.check_ok();
    let (board_value, cards, members): (Value, Value, Value) =
        (board_value.ok_json(), cards.ok_json(), members.ok_json());
    let read = started.elapsed();
    let named = named_by(
        &board_value,
        cards.as_array().expect("cards"),
        members.as_array().expect("members"),
    );
    client
        .post(&format!("{ROOT_WS}/users"), &named)
        .await
        .check_ok();
    (read, started.elapsed())
}

/// The `percent` percentile of `times` (the nearest rank below), in milliseconds.
fn percentile(times: &mut [Duration], percent: usize) -> f64 {
    times.sort_unstable();
    let at = (times.len() - 1) * percent / 100;
    times[at].as_secs_f64() * 1000.0
}

/// Prints the median and the 95th percentile of opening the board each way, the ways
/// taking turns round by round.
#[tokio::test]
#[ignore = "a measurement: run alone with --ignored --nocapture"]
async fn opening_a_board_by_its_snapshot_against_its_reads() {
    let th = Setup::native().start().await.init_basic().await;
    let opened = populated(&th).await;
    let path = snapshot_path(&opened.board);
    let (mut snapshot, mut reads, mut named) = (Vec::new(), Vec::new(), Vec::new());
    for round in 0..WARM_UP + ROUNDS {
        let started = Instant::now();
        opened.admin.get(&path).await.check_ok();
        let by_snapshot = started.elapsed();
        let (read, with_names) = as_the_web_did(&opened.admin, &opened.board).await;
        if round >= WARM_UP {
            snapshot.push(by_snapshot);
            reads.push(read);
            named.push(with_names);
        }
    }
    for (way, times) in [
        ("snapshot (1 request)", &mut snapshot),
        ("five reads together (5 requests)", &mut reads),
        ("five reads, then the names (6 requests)", &mut named),
    ] {
        println!(
            "BOARD_OPEN_LATENCY {way}: p50 {:.2} ms, p95 {:.2} ms over {ROUNDS}",
            percentile(times, 50),
            percentile(times, 95)
        );
    }
    th.teardown().await;
}

/// The members of the large board, each a person of the workspace.
const LARGE_MEMBERS: usize = 3000;

/// The cards of the large board, each given to one of its members.
const LARGE_CARDS: usize = 100;

/// Rounds measured of the large board, after [`WARM_UP`] that are not.
const LARGE_ROUNDS: usize = 50;

/// How many people are stored at once while the large board is made.
const AT_ONCE: usize = 16;

/// A private board of the root workspace with [`LARGE_MEMBERS`] members and
/// [`LARGE_CARDS`] cards, each given to one of them in a property of a person.
async fn a_large_board(th: &TestServer) -> String {
    let admin_id = th.client.me().await.id;
    let board = new_board(ROOT_WORKSPACE_ID, ContainerVisibility::Private, "Everyone");
    let board = board_with_admin(th, board, &admin_id).await.id;
    th.client
        .patch(
            &format!("{ROOT_WS}/containers/{board}"),
            &json!({"updatedCardProperties": [
                {"id": "owner", "name": "Owner", "type": "person", "options": []},
            ]}),
        )
        .await
        .check_ok();
    let members: Vec<String> = stream::iter(0..LARGE_MEMBERS)
        .map(|at| {
            let board = board.clone();
            async move {
                let user = stored_user(th, &format!("everyone{at}")).await;
                save_member(th, &board, &user, ContainerRole::Commenter).await;
                user
            }
        })
        .buffered(AT_ONCE)
        .collect()
        .await;
    for (at, owner) in members.iter().take(LARGE_CARDS).enumerate() {
        let card = Block {
            id: new_id(),
            container_id: board.clone(),
            block_type: BlockType::Card,
            title: format!("Card {at}"),
            fields: serde_json::from_value(json!({"properties": {"owner": owner}}))
                .expect("fields"),
            ..Block::default()
        };
        insert_block(th, card, &admin_id).await;
    }
    board
}

/// Prints the median and the 95th percentile of opening a board [`LARGE_MEMBERS`]
/// people are on by its snapshot, with the size of the answer and how many people it
/// tells of.
#[tokio::test]
#[ignore = "a measurement: run alone with --ignored --nocapture"]
async fn opening_a_board_of_many_members_by_its_snapshot() {
    let th = Setup::native().start().await.init_basic().await;
    let board = a_large_board(&th).await;
    let path = snapshot_path(&board);
    let mut times = Vec::new();
    let mut last = Vec::new();
    for round in 0..WARM_UP + LARGE_ROUNDS {
        let started = Instant::now();
        let answer = th.client.get(&path).await;
        let took = started.elapsed();
        answer.check_ok();
        if round >= WARM_UP {
            times.push(took);
        }
        last = answer.body;
    }
    let told: Value = serde_json::from_slice(&last).expect("the snapshot");
    let users = told["users"].as_array().map_or(0, Vec::len);
    let members = told["members"].as_array().map_or(0, Vec::len);
    println!(
        "BOARD_OPEN_LARGE members {members}, users told {users}, usersComplete {}, \
         {} bytes: p50 {:.2} ms, p95 {:.2} ms over {LARGE_ROUNDS}",
        told["usersComplete"],
        last.len(),
        percentile(&mut times, 50),
        percentile(&mut times, 95)
    );
    th.teardown().await;
}
