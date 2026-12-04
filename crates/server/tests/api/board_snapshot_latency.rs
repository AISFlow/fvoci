//! How long a board of the size a team works on ([`crate::board_snapshot::populated`]:
//! 100 cards, 20 members, 5 views) takes to open: by its snapshot, one request, against
//! the way the web opened it before, five reads together and then the names they carry.
//! A measurement, not a check: it is run alone, by name, with `--ignored --nocapture`.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::board_snapshot::{named_by, populated, snapshot_path};
use crate::common::{Client, ROOT_WS, Setup};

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
