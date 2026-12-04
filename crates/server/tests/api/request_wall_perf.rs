//! What the caches of who a request is and what it is let into save, counted in calls
//! of the store (`fvoci_server::app::stamped`), and what they keep as they did before:
//! nobody waits for anybody's write, another organization's writes leave ours cached,
//! a board that is not there for a user costs what one that does not exist costs, and
//! a request that changes something asks the store.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use fvoci_model::{ContainerVisibility, IssuedApiToken};
use fvoci_server::app::Reuse;
use fvoci_store::testing::{share_a_count_of_accounts, share_a_count_of_boards, time_sql};
use fvoci_store::{Access, Call, Observer, Store, Tenant};
use reqwest::multipart::{Form, Part};
use reqwest::{Method, StatusCode};
use serde_json::json;
use tokio::sync::Barrier;

use crate::common::{Client, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer, UNKNOWN_ID};
use crate::own_space::own_workspace;

/// Counts the calls of the store ([`fvoci_store::Store::observe`]).
#[derive(Debug, Clone, Default)]
pub(crate) struct CallCounter {
    reads: Arc<AtomicU64>,
    writes: Arc<AtomicU64>,
}

impl CallCounter {
    pub(crate) fn reset(&self) {
        self.reads.store(0, Ordering::SeqCst);
        self.writes.store(0, Ordering::SeqCst);
    }

    pub(crate) fn reads(&self) -> u64 {
        self.reads.load(Ordering::SeqCst)
    }

    pub(crate) fn writes(&self) -> u64 {
        self.writes.load(Ordering::SeqCst)
    }

    pub(crate) fn total(&self) -> u64 {
        self.reads() + self.writes()
    }
}

impl Observer for CallCounter {
    fn called(&self, call: Call) {
        match call.access {
            Access::Read => self.reads.fetch_add(1, Ordering::SeqCst),
            Access::Write => self.writes.fetch_add(1, Ordering::SeqCst),
        };
    }

    fn waited_for_connection(&self, _waited: Duration) {}
}

/// Counts the calls of `ts`'s store from here on. What its caches keep is kept for an
/// hour from here on, not [`fvoci_server::app::CACHED_READS_MAX_AGE`]: the counts of a
/// test do not change with how slow the machine is.
pub(crate) fn install_counter(ts: &TestServer) -> CallCounter {
    ts.app.set_cached_reads_max_age(Duration::from_secs(3600));
    let counter = CallCounter::default();
    assert!(
        ts.app.store().observe(Box::new(counter.clone())),
        "store observer installed once"
    );
    counter
}

/// Waits for what the fixtures left to do in the background.
pub(crate) async fn settle(ts: &TestServer) {
    assert!(
        ts.app.finish_background(Duration::from_secs(5)).await,
        "the background work finishes"
    );
}

fn percentile_us(sorted: &[u128], pct: usize) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[(sorted.len().saturating_sub(1) * pct) / 100]
}

async fn run_concurrent_burst(
    client: &Client,
    path: &str,
    concurrency: usize,
    per_task: usize,
) -> (Duration, Vec<u128>) {
    let barrier = Arc::new(Barrier::new(concurrency));
    let mut handles = Vec::with_capacity(concurrency);
    let started = Instant::now();
    for _ in 0..concurrency {
        let client = client.clone();
        let path = path.to_owned();
        let barrier = Arc::clone(&barrier);
        handles.push(tokio::spawn(async move {
            let mut lats = Vec::with_capacity(per_task);
            barrier.wait().await;
            for _ in 0..per_task {
                let req_start = Instant::now();
                let resp = client.get(&path).await;
                lats.push(req_start.elapsed().as_micros());
                resp.check_ok();
            }
            lats
        }));
    }
    let mut all_lats = Vec::with_capacity(concurrency * per_task);
    for handle in handles {
        all_lats.extend(handle.await.expect("worker task joined"));
    }
    let wall = started.elapsed();
    all_lats.sort_unstable();
    (wall, all_lats)
}

async fn upload_test_file(ts: &TestServer, container_id: &str) -> String {
    let part = Part::bytes(b"hello-world".to_vec()).file_name("note.txt");
    let request = ts
        .client
        .request(
            Method::POST,
            &format!("{TEST_WS}/containers/{container_id}/files"),
        )
        .multipart(Form::new().part("file", part));
    let uploaded = Client::send(request).await;
    uploaded.check_created();
    uploaded.value()["fileId"]
        .as_str()
        .expect("uploaded file id")
        .to_owned()
}

/// The store calls of one `GET` of `path`, and how long it took.
async fn calls_of(counter: &CallCounter, client: &Client, path: &str) -> (u64, Duration) {
    counter.reset();
    let started = Instant::now();
    client.get(path).await.check_ok();
    (counter.total(), started.elapsed())
}

/// Steady-state reads of a board's views and a file's details make one call of the
/// store where they made four; a card keeps them cached, a new title is read at once,
/// and a session whose use is due is written down once and then left alone.
#[tokio::test]
async fn assertion_a_db_round_trip_collapse_views_files_and_card_warmth() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let file_id = upload_test_file(&ts, &board.id).await;
    settle(&ts).await;

    // What the fixtures read is let go: the first read below is made cold.
    let user1_id = ts.client.me().await.id;
    ts.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE sessions SET expires_at = expires_at WHERE user_id = '{user1_id}'"
        ))
        .await
        .expect("every account's cached reads are let go");
    ts.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE containers SET visibility = visibility WHERE id = '{}'",
            board.id
        ))
        .await
        .expect("the board's cached reads are let go");

    let counter = install_counter(&ts);
    let views_path = format!("{TEST_WS}/boards/{}/views", board.id);
    let file_info_path = format!("{TEST_WS}/containers/{}/files/{file_id}/info", board.id);
    let (cold, _) = calls_of(&counter, &ts.client, &views_path).await;
    assert_eq!(cold, 4, "session, workspace, board and views, cold");
    let (warm, _) = calls_of(&counter, &ts.client, &views_path).await;
    assert_eq!(warm, 1, "the views alone, warm");
    let (file, _) = calls_of(&counter, &ts.client, &file_info_path).await;
    assert_eq!(file, 1, "the file alone, warm");

    ts.client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "Card 1"}),
        )
        .await
        .check_created();
    settle(&ts).await;
    let (after_card, _) = calls_of(&counter, &ts.client, &views_path).await;
    assert_eq!(
        after_card, 1,
        "a card, and the number it takes, keep it warm"
    );

    let container_path = format!("{TEST_WS}/containers/{}", board.id);
    ts.client
        .patch(&container_path, &json!({"title": "Renamed Board"}))
        .await
        .check_ok();
    let after: fvoci_model::Container = ts.client.get(&container_path).await.ok_json();
    assert_eq!(after.title, "Renamed Board", "a new title is read at once");

    // A session whose last use is older than the interval of its records.
    let session = ts
        .app
        .authenticator()
        .find_session(&ts.client.token)
        .await
        .expect("the session");
    let eleven_minutes_ago = fvoci_server::auth::now_millis() - 11 * 60 * 1000;
    ts.app
        .store()
        .set_session_last_used(&session.id, eleven_minutes_ago)
        .await
        .expect("the session is aged");
    counter.reset();
    ts.client.get(&views_path).await.check_ok();
    assert_eq!(counter.writes(), 1, "the use is written down once");
    let (again, _) = calls_of(&counter, &ts.client, &views_path).await;
    assert_eq!(
        (again, counter.writes()),
        (1, 0),
        "and the next read finds it written down in what was kept"
    );
    ts.teardown().await;
}

/// A personal API token and a shared link are kept as sessions are, and a board that
/// is not there for a user takes the reads one that does not exist takes.
#[tokio::test]
async fn assertion_a_api_token_shared_link_and_anti_enumeration() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let read_token = ts.share(&board.id).await;
    let issued: IssuedApiToken = ts
        .client
        .post(
            "/users/me/api-tokens",
            &json!({
                "name": "wall-bench-token",
                "scope": "read",
                "workspaceIds": [TEST_WORKSPACE_ID],
            }),
        )
        .await
        .created_json();
    let api_client = ts.client_with_token(&issued.token);
    settle(&ts).await;
    let counter = install_counter(&ts);
    let views_path = format!("{TEST_WS}/boards/{}/views", board.id);

    // The first use is written down, in what was kept of the token too.
    api_client.get(&views_path).await.check_ok();
    let (warm, _) = calls_of(&counter, &api_client, &views_path).await;
    assert_eq!(
        (warm, counter.writes()),
        (1, 0),
        "a token's read, warm, is the views alone"
    );

    let shared_path = format!(
        "/shared/{}/blocks?type=view&readToken={read_token}",
        board.id
    );
    let (shared_cold, _) = calls_of(&counter, &ts.anonymous(), &shared_path).await;
    let (shared_warm, _) = calls_of(&counter, &ts.anonymous(), &shared_path).await;
    assert_eq!(
        shared_warm + 1,
        shared_cold,
        "a link, warm, is not looked up (cold {shared_cold}, warm {shared_warm})"
    );

    let hidden = format!("{TEST_WS}/boards/{}/views", board.id);
    let absent = format!("{TEST_WS}/boards/{UNKNOWN_ID}/views");
    let (hidden_reads, absent_reads) = probe_reads(&ts, &counter, &hidden, &absent).await;
    assert_eq!(
        (hidden_reads, absent_reads),
        (1, 1),
        "a board that is not there for the user and one that does not exist: one read each"
    );
    ts.teardown().await;
}

/// The reads user2 makes of `hidden` and of `absent`, warmed first.
async fn probe_reads(
    ts: &TestServer,
    counter: &CallCounter,
    hidden: &str,
    absent: &str,
) -> (u64, u64) {
    ts.client2.get(hidden).await.check_not_found();
    ts.client2.get(absent).await.check_not_found();
    counter.reset();
    ts.client2.get(hidden).await.check_not_found();
    let hidden_reads = counter.reads();
    counter.reset();
    ts.client2.get(absent).await.check_not_found();
    (hidden_reads, counter.reads())
}

/// 640 reads by 64 tasks against a pool of 8 connections: one call of the store a read
/// with the caches, four with writes of everything under way. The rates are printed
/// for whoever compares them; they are not asserted, as they vary from run to run.
#[tokio::test]
async fn assertion_b_concurrency_throughput_and_p99_against_8_conn_pool() {
    const CONCURRENCY: usize = 64;
    const PER_TASK: usize = 10;
    const TOTAL_REQUESTS: u64 = 640;

    let ts = Setup::native()
        .configure(|config| config.database_max_connections = 8)
        .start()
        .await
        .init_basic()
        .await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let views_path = format!("{TEST_WS}/boards/{}/views", board.id);
    settle(&ts).await;
    for _ in 0..8 {
        ts.client.get(&views_path).await.check_ok();
    }
    let counter = install_counter(&ts);

    counter.reset();
    let (cached_wall, cached_lats) =
        run_concurrent_burst(&ts.client, &views_path, CONCURRENCY, PER_TASK).await;
    let cached_calls = counter.total();
    assert_eq!(cached_calls, TOTAL_REQUESTS, "one call a read, cached");

    // Writes of every account, of who may see what and of every board, under way: no
    // read is kept, and none waits for them.
    let held = ts
        .app
        .store()
        .scoped(Tenant::Unset)
        .hold_write_for_test(&[
            "UPDATE users SET username = username WHERE 1 = 0",
            "UPDATE organizations SET name = name WHERE 1 = 0",
            "UPDATE containers SET title = title WHERE 1 = 0",
        ])
        .await;
    counter.reset();
    let (uncached_wall, uncached_lats) =
        run_concurrent_burst(&ts.client, &views_path, CONCURRENCY, PER_TASK).await;
    let uncached_calls = counter.total();
    held.release().await.expect("the held writes commit");
    assert_eq!(
        uncached_calls,
        TOTAL_REQUESTS * 4,
        "four calls a read, uncached"
    );

    let total = f64::from(u32::try_from(TOTAL_REQUESTS).expect("fits u32"));
    let cached_rps = total / cached_wall.as_secs_f64();
    let uncached_rps = total / uncached_wall.as_secs_f64();
    println!(
        "REQUEST_WALL_BENCH pool=8 concurrency={CONCURRENCY} total={TOTAL_REQUESTS} \
         uncached_calls={uncached_calls} cached_calls={cached_calls} \
         uncached_rps={uncached_rps:.1} cached_rps={cached_rps:.1} speedup={:.2}x \
         uncached_p50_us={} uncached_p95_us={} uncached_p99_us={} \
         cached_p50_us={} cached_p95_us={} cached_p99_us={}",
        cached_rps / uncached_rps,
        percentile_us(&uncached_lats, 50),
        percentile_us(&uncached_lats, 95),
        percentile_us(&uncached_lats, 99),
        percentile_us(&cached_lats, 50),
        percentile_us(&cached_lats, 95),
        percentile_us(&cached_lats, 99),
    );
    ts.teardown().await;
}

/// Another account that works in the test's organization, whose cached reads share no
/// count with user1's, and whose own space shares none of the test organization's.
async fn another_tenant(ts: &TestServer) -> (Client, String, String) {
    let user1 = ts.client.me().await.id;
    let firm = crate::oidc::org_of(ts).await;
    for n in 0.. {
        let client = ts.add_user(&format!("tenant{n}")).await;
        let id = client.me().await.id;
        let own = own_workspace(&client).await;
        if !share_a_count_of_accounts(&user1, &id) && !share_a_count_of_boards(&firm, &own.org_id) {
            return (client, own.id, own.org_id);
        }
    }
    unreachable!("an account of other counts is found")
}

/// A write of another organization under way, or of our own, keeps no read waiting:
/// the reads go on as fast as without it, those of another organization from what was
/// kept and those of ours from the store.
#[tokio::test]
async fn a_reader_never_waits_for_a_write_under_way() {
    const READS: usize = 8;
    let ts = Setup::native().start().await.init_basic().await;
    let (_, _, other_org) = another_tenant(&ts).await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let views = format!("{TEST_WS}/boards/{}/views", board.id);
    settle(&ts).await;
    ts.client.get(&views).await.check_ok();
    let counter = install_counter(&ts);
    let firm = crate::oidc::org_of(&ts).await;
    for (org, calls, whose) in [
        (other_org, 1, "another organization's"),
        (firm, 3, "our own"),
    ] {
        let store = ts
            .app
            .store()
            .scoped(Tenant::org(&org).expect("an organization"));
        let held = store
            .hold_write_for_test(&["UPDATE containers SET title = title WHERE 1 = 0"])
            .await;
        let mut fastest = Duration::MAX;
        let mut most = 0;
        for _ in 0..READS {
            let (made, took) = calls_of(&counter, &ts.client, &views).await;
            fastest = fastest.min(took);
            most = most.max(made);
        }
        held.release().await.expect("the held write commits");
        assert!(
            fastest < Duration::from_millis(125),
            "with {whose} write under way a read waited: the fastest of {READS} took {fastest:?}"
        );
        assert!(
            most <= calls,
            "with {whose} write under way a read made {most} calls"
        );
        ts.client.get(&views).await.check_ok();
    }
    ts.teardown().await;
}

/// What another organization does (a board made and renamed, a session used, a
/// sign-in and a sign-out) leaves our reads at one call of the store each.
#[tokio::test]
async fn another_organizations_writes_leave_our_reads_cached() {
    let ts = Setup::native().start().await.init_basic().await;
    let (other, other_ws, _) = another_tenant(&ts).await;
    let other_id = other.me().await.id;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let views = format!("{TEST_WS}/boards/{}/views", board.id);
    settle(&ts).await;
    ts.client.get(&views).await.check_ok();
    let counter = install_counter(&ts);
    let mut reads = 0;
    let mut calls = 0;
    let mut read = async |what: &str| {
        settle(&ts).await;
        let (made, _) = calls_of(&counter, &ts.client, &views).await;
        assert_eq!(made, 1, "after {what}, our read made {made} calls");
        reads += 1;
        calls += made;
    };

    let theirs = fvoci_model::Container {
        workspace_id: other_ws.clone(),
        visibility: ContainerVisibility::Private,
        title: "Theirs".to_owned(),
        ..fvoci_model::Container::default()
    };
    let made: fvoci_model::Container = other.create_board(&theirs).await.created_json();
    read("their new board").await;
    other
        .patch(
            &format!("/w/{other_ws}/containers/{}", made.id),
            &json!({"title": "Renamed"}),
        )
        .await
        .check_ok();
    read("their rename").await;
    let session = ts
        .app
        .authenticator()
        .find_session(&other.token)
        .await
        .expect("their session");
    ts.app
        .store()
        .set_session_last_used(
            &session.id,
            fvoci_server::auth::now_millis() - 11 * 60 * 1000,
        )
        .await
        .expect("their session is aged");
    ts.client.get(&views).await.check_ok();
    other
        .get(&format!("/w/{other_ws}/containers"))
        .await
        .check_ok();
    read("their recorded use").await;
    let (_, signed_in) = crate::request_wall_revocations::login_client(
        &ts,
        &other.me().await.username,
        crate::common::PASSWORD,
    )
    .await;
    read("their sign-in").await;
    signed_in.post_empty("/logout").await.check_no_content();
    read("their sign-out").await;
    assert_eq!(
        (calls, reads),
        (5, 5),
        "1.00 calls a read, whatever {other_id} did"
    );
    ts.teardown().await;
}

/// A board that is not there for a user and one that does not exist take the same
/// reads, and about as long, whether nothing is under way, a write of who may see what
/// is, or one was abandoned.
#[tokio::test]
async fn a_hidden_board_and_an_absent_one_cost_the_same_in_every_state() {
    /// Writes of who may see what in the test's organization and of every account.
    const ACCESS: &[&str] = &[
        "UPDATE organizations SET name = name WHERE 1 = 0",
        "UPDATE users SET username = username WHERE 1 = 0",
    ];
    let ts = Setup::native().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    settle(&ts).await;
    let counter = install_counter(&ts);
    let hidden = format!("{TEST_WS}/boards/{}/views", board.id);
    let absent = format!("{TEST_WS}/boards/{UNKNOWN_ID}/views");
    let firm = ts
        .app
        .store()
        .scoped(Tenant::org(&crate::oidc::org_of(&ts).await).expect("an organization"));
    let settled = probe_timed(&ts, &counter, &hidden, &absent).await;
    let held = firm.hold_write_for_test(ACCESS).await;
    let in_flight = probe_timed(&ts, &counter, &hidden, &absent).await;
    held.release().await.expect("the held write commits");
    firm.hold_write_for_test(ACCESS).await.abandon().await;
    let unsettled = probe_timed(&ts, &counter, &hidden, &absent).await;
    for (state, ((hidden_reads, hidden_took), (absent_reads, absent_took))) in [
        ("settled", settled),
        ("a writer in flight", in_flight),
        ("an abandoned write", unsettled),
    ] {
        assert_eq!(
            hidden_reads, absent_reads,
            "{state}: hidden {hidden_reads} reads, absent {absent_reads}"
        );
        assert!(
            hidden_took.abs_diff(absent_took) < Duration::from_millis(100),
            "{state}: hidden took {hidden_took:?}, absent {absent_took:?}"
        );
    }
    ts.teardown().await;
}

/// The reads of user2's `GET` of `hidden` and of `absent`, and the fastest of three of
/// each.
async fn probe_timed(
    ts: &TestServer,
    counter: &CallCounter,
    hidden: &str,
    absent: &str,
) -> ((u64, Duration), (u64, Duration)) {
    let probe = async |path: &str| {
        let mut fastest = Duration::MAX;
        let mut reads = 0;
        for _ in 0..3 {
            counter.reset();
            let started = Instant::now();
            ts.client2.get(path).await.check_not_found();
            fastest = fastest.min(started.elapsed());
            reads = counter.reads();
        }
        (reads, fastest)
    };
    (probe(hidden).await, probe(absent).await)
}

/// Only a request that changes nothing is answered from what was kept: a session ended
/// past this server (by another process of the same database) is refused at once to a
/// request that changes something, and to any request once what was kept is as old as
/// it may be.
#[tokio::test]
async fn a_request_that_changes_something_asks_the_store() {
    let ts = Setup::native().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let views = format!("{TEST_WS}/boards/{}/views", board.id);
    let container = format!("{TEST_WS}/containers/{}", board.id);
    settle(&ts).await;
    ts.app.set_cached_reads_max_age(Duration::from_secs(3600));
    ts.client.get(&views).await.check_ok();
    assert_eq!(
        ts.app.reuse_where(Reuse::WhileCurrent),
        Reuse::WhileCurrent,
        "a server that holds its lock reuses"
    );

    let elsewhere = Store::open(&ts.config.database_connection)
        .await
        .expect("another process opens the database");
    let user1 = ts.client.me().await.id;
    elsewhere
        .execute_unchecked(&format!(
            "UPDATE sessions SET expires_at = {} WHERE user_id = '{user1}'",
            time_sql(1)
        ))
        .await
        .expect("the session is ended past this server");
    elsewhere.close().await;

    ts.client.get(&views).await.check_ok();
    ts.client
        .patch(&container, &json!({"title": "Never"}))
        .await
        .check_unauthorized();
    ts.app.set_cached_reads_max_age(Duration::from_millis(200));
    tokio::time::sleep(Duration::from_millis(250)).await;
    let late = ts.client.get(&views).await;
    assert_eq!(
        late.status,
        StatusCode::UNAUTHORIZED,
        "what was kept is let go at its greatest age"
    );
    ts.teardown().await;
}
