//! Revocations seen at once by the reads that come after them, with readers under way:
//! every request that starts after a revocation has returned is refused as it should
//! be, none is answered from what was kept before, and none is answered with anything
//! else (a 429 of the link limiter included).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use fvoci_model::{ContainerVisibility, IssuedApiToken};
use fvoci_store::testing::time_sql;
use fvoci_store::{SuspensionAction, SuspensionOutcome, Tenant};
use reqwest::StatusCode;
use serde_json::json;
use tokio::sync::Barrier;

use crate::common::{
    Client, PASSWORD, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer,
    USER1_USERNAME,
};
use crate::fake_oidc::FakeProvider;
use crate::oidc::{org_of, server_for, set_provider};
use crate::request_wall_perf::install_counter;
use crate::sso::{Passwords, admin_through_provider, require_sso};

/// What a revocation should answer the requests that start after it.
#[derive(Debug, Clone, Copy)]
struct Refusal<'a> {
    status: StatusCode,
    reason: Option<&'a str>,
}

impl Refusal<'_> {
    /// What `response` is, as this revocation sees it.
    fn sorts(&self, response: &crate::common::ApiResponse) -> Answer {
        if response.status == StatusCode::OK {
            Answer::Answered
        } else if response.status == self.status
            && self
                .reason
                .is_none_or(|reason| response.error_reason() == reason)
        {
            Answer::Refused
        } else {
            Answer::Other
        }
    }
}

/// What a request was answered, as a revocation sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// As before the revocation.
    Answered,
    /// As the revocation refuses.
    Refused,
    /// Anything else: another status, another reason, a 429 of the link limiter.
    Other,
}

/// When a request started, against the revocation's return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Started {
    Before,
    After,
}

/// How many requests a probe makes: `workers` readers under way while the revocation
/// runs, each of which makes up to [`BEFORE`] requests before it returns, one after it,
/// and stops; and a wave of `workers` that each make `rounds` requests at once after
/// it.
#[derive(Debug, Clone, Copy)]
struct Load {
    workers: usize,
    rounds: usize,
}

/// The requests a reader makes at most before the revocation returns, a few
/// milliseconds apart. A personal API token may send
/// [`fvoci_server::auth::api_token::TOKEN_REQUESTS_PER_MINUTE`] (120) a minute: a probe
/// of one sends 2 + 8 × 3 + 8 + 8 × 4 = 66, none of them refused for it.
const BEFORE: usize = 3;

/// The load of most probes.
const LOAD: Load = Load {
    workers: 8,
    rounds: 4,
};

/// The load of a probe of a shared link: every refused read counts against the address
/// ([`fvoci_server::app::shared_reads::MAX_SHARED_READ_FAILURES`], 30 a minute), and
/// none of the reads after the revocation may be held back by the limiter before the
/// link is looked up.
const SHARED_LOAD: Load = Load {
    workers: 4,
    rounds: 1,
};

/// What the requests of a probe saw.
#[derive(Debug, Default)]
struct Seen {
    /// Requests that started before the revocation returned and were neither answered
    /// nor refused as the revocation refuses.
    before_wrong: AtomicUsize,
    /// Requests that started after it and were refused as they should be.
    after_refused: AtomicUsize,
    /// Requests that started after it and were answered: stale.
    after_answered: AtomicUsize,
    /// Requests that started after it and got anything else.
    after_other: AtomicUsize,
}

/// Runs readers while `revoke` runs; once it has returned, every request that starts is
/// refused as `refusal` says, and each reached what refuses it (none held back by the
/// link limiter, none answered from what was kept).
async fn assert_zero_stale_after_revocation<F, Fut>(
    client: &Client,
    path: &str,
    refusal: Refusal<'_>,
    label: &str,
    revoke: F,
) where
    F: FnOnce() -> Fut,
    Fut: Future<Output = ()>,
{
    let load = if path.starts_with("/shared/") {
        SHARED_LOAD
    } else {
        LOAD
    };
    client.get(path).await.check_ok();
    client.get(path).await.check_ok();

    let revoked = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Seen::default());
    let owned = (refusal.status, refusal.reason.map(str::to_owned));
    let mut readers = Vec::with_capacity(load.workers);
    for _ in 0..load.workers {
        let (client, path, revoked, seen) = (
            client.clone(),
            path.to_owned(),
            Arc::clone(&revoked),
            Arc::clone(&seen),
        );
        let owned = owned.clone();
        readers.push(tokio::spawn(async move {
            let refusal = Refusal {
                status: owned.0,
                reason: owned.1.as_deref(),
            };
            let mut before = 0;
            loop {
                let started = if revoked.load(Ordering::Acquire) {
                    Started::After
                } else if before < BEFORE {
                    before += 1;
                    Started::Before
                } else {
                    // As many as it may: it waits for the revocation to return.
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    continue;
                };
                let response = client.get(&path).await;
                seen.count(started, refusal.sorts(&response));
                if started == Started::After {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
        }));
    }

    tokio::time::sleep(Duration::from_millis(5)).await;
    revoke().await;
    revoked.store(true, Ordering::Release);

    let barrier = Arc::new(Barrier::new(load.workers));
    let mut wave = Vec::with_capacity(load.workers);
    for _ in 0..load.workers {
        let (client, path, barrier, seen) = (
            client.clone(),
            path.to_owned(),
            Arc::clone(&barrier),
            Arc::clone(&seen),
        );
        let owned = owned.clone();
        wave.push(tokio::spawn(async move {
            let refusal = Refusal {
                status: owned.0,
                reason: owned.1.as_deref(),
            };
            barrier.wait().await;
            for _ in 0..load.rounds {
                let response = client.get(&path).await;
                seen.count(Started::After, refusal.sorts(&response));
            }
        }));
    }
    for handle in wave.into_iter().chain(readers) {
        handle.await.expect("a reader joined");
    }

    let after = load.workers * (load.rounds + 1);
    assert_eq!(
        seen.after_answered.load(Ordering::SeqCst),
        0,
        "{label}: answered after the revocation, from what was kept"
    );
    assert_eq!(
        seen.after_other.load(Ordering::SeqCst),
        0,
        "{label}: answered after the revocation with another status or reason (a 429 of \
         the link limiter included)"
    );
    assert_eq!(
        seen.after_refused.load(Ordering::SeqCst),
        after,
        "{label}: every request after the revocation reached what refuses it and was \
         refused with {} {:?}",
        refusal.status,
        refusal.reason
    );
    assert_eq!(
        seen.before_wrong.load(Ordering::SeqCst),
        0,
        "{label}: a request before the revocation returned was neither answered nor refused \
         as it refuses"
    );
}

impl Seen {
    fn count(&self, started: Started, answer: Answer) {
        let counter = match (started, answer) {
            (Started::Before, Answer::Other) => &self.before_wrong,
            (Started::Before, _) => return,
            (Started::After, Answer::Answered) => &self.after_answered,
            (Started::After, Answer::Refused) => &self.after_refused,
            (Started::After, Answer::Other) => &self.after_other,
        };
        counter.fetch_add(1, Ordering::SeqCst);
    }
}

const NOT_FOUND: Refusal<'static> = Refusal {
    status: StatusCode::NOT_FOUND,
    reason: None,
};

const UNAUTHORIZED: Refusal<'static> = Refusal {
    status: StatusCode::UNAUTHORIZED,
    reason: None,
};

const SUSPENDED: Refusal<'static> = Refusal {
    status: StatusCode::FORBIDDEN,
    reason: Some("processing_suspended"),
};

/// A client of a new session of `username`, and its token.
pub(crate) async fn login_client(
    ts: &TestServer,
    username: &str,
    password: &str,
) -> (String, Client) {
    let response = ts
        .anonymous()
        .post(
            "/login",
            &json!({"email": ts.email_of(username).await, "password": password}),
        )
        .await;
    response.check_no_content();
    let token = response
        .session_cookie()
        .expect("login sets session cookie");
    let client = ts.client_with_token(&token);
    (token, client)
}

/// Assertion C (iv), (vii): Adversarial 0ms revocation probes for board privacy flip,
/// board member removal, board trashing, and public read-token revocation.
#[tokio::test]
async fn assertion_c_board_and_share_revocations() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let user2 = ts.client2.me().await;

    let open_board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let open_views = format!("{TEST_WS}/boards/{}/views", open_board.id);

    let member_board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    ts.client
        .post(
            &format!("{TEST_WS}/containers/{}/members", member_board.id),
            &json!({"userId": user2.id, "role": "viewer"}),
        )
        .await
        .check_ok();
    let member_views = format!("{TEST_WS}/boards/{}/views", member_board.id);

    let trash_board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let trash_views = format!("{TEST_WS}/boards/{}/views", trash_board.id);

    // (iv-a) Board flips open -> private: immediate 404 for non-member user2.
    assert_zero_stale_after_revocation(
        &ts.client2,
        &open_views,
        NOT_FOUND,
        "iv-a open->private",
        || async {
            ts.client
                .patch(
                    &format!("{TEST_WS}/containers/{}", open_board.id),
                    &json!({"visibility": "private"}),
                )
                .await
                .check_ok();
        },
    )
    .await;

    // (iv-b) Member removed from private board: immediate 404 for user2.
    assert_zero_stale_after_revocation(
        &ts.client2,
        &member_views,
        NOT_FOUND,
        "iv-b board member removed",
        || async {
            ts.client
                .delete(&format!(
                    "{TEST_WS}/containers/{}/members/{}",
                    member_board.id, user2.id
                ))
                .await
                .check_no_content();
        },
    )
    .await;

    // (iv-c) Board trashed: immediate 404.
    assert_zero_stale_after_revocation(
        &ts.client2,
        &trash_views,
        NOT_FOUND,
        "iv-c board trashed",
        || async {
            ts.client
                .delete(&format!("{TEST_WS}/containers/{}", trash_board.id))
                .await
                .check_no_content();
        },
    )
    .await;

    // (vii) Public read token revoked: immediate 404.
    let shared_board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let read_token = ts.share(&shared_board.id).await;
    let shared_path = format!(
        "/shared/{}/blocks?type=view&readToken={read_token}",
        shared_board.id
    );
    assert_zero_stale_after_revocation(
        &ts.anonymous(),
        &shared_path,
        NOT_FOUND,
        "vii public read token revoked",
        || async {
            ts.client
                .post(
                    &format!("{TEST_WS}/containers/{}/public-link", shared_board.id),
                    &json!({"enabled": false}),
                )
                .await
                .check_ok();
        },
    )
    .await;

    ts.teardown().await;
}

/// Assertion C (iii), (vi): Adversarial 0ms revocation probes for personal API token
/// revocation, workspace member demotion to guest, and workspace member removal.
#[tokio::test]
async fn assertion_c_api_token_and_workspace_revocations() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let user2 = ts.client2.me().await;

    // (vi) Personal API token revoked: immediate 401.
    let token_board = ts
        .create_board(ROOT_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let token_views = format!("{ROOT_WS}/boards/{}/views", token_board.id);
    let issued: IssuedApiToken = ts
        .client
        .post(
            "/users/me/api-tokens",
            &json!({
                "name": "revoke-me",
                "scope": "read",
                "workspaceIds": [ROOT_WORKSPACE_ID],
            }),
        )
        .await
        .created_json();
    let pat_client = ts.client_with_token(&issued.token);
    assert_zero_stale_after_revocation(
        &pat_client,
        &token_views,
        UNAUTHORIZED,
        "vi api token revoked",
        || async {
            ts.client
                .delete(&format!("/users/me/api-tokens/{}", issued.api_token.id))
                .await
                .check_no_content();
        },
    )
    .await;

    // (iii-a) Workspace member demoted to guest: immediate 404 on open board.
    assert_zero_stale_after_revocation(
        &ts.client2,
        &token_views,
        NOT_FOUND,
        "iii-a workspace member demoted to guest",
        || async {
            ts.client
                .put(
                    &format!("{ROOT_WS}/members/{}", user2.id),
                    &json!({"role": "guest"}),
                )
                .await
                .check_ok();
        },
    )
    .await;

    // (iii-b) User removed from workspace: immediate 404 on board they were a member of.
    let kept_board = ts
        .create_board(ROOT_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    ts.client
        .post(
            &format!("{ROOT_WS}/containers/{}/members", kept_board.id),
            &json!({"userId": user2.id, "role": "viewer"}),
        )
        .await
        .check_ok();
    let kept_views = format!("{ROOT_WS}/boards/{}/views", kept_board.id);
    assert_zero_stale_after_revocation(
        &ts.client2,
        &kept_views,
        NOT_FOUND,
        "iii-b user removed from workspace",
        || async {
            ts.client
                .delete(&format!("{ROOT_WS}/members/{}", user2.id))
                .await
                .check_no_content();
        },
    )
    .await;

    ts.teardown().await;
}

/// Assertion C (i), (ii): Adversarial 0ms revocation probes for logout and
/// `users.processing_suspended_at`.
#[tokio::test]
async fn assertion_c_session_logout_and_suspension_revocations() {
    let ts = Setup::native().start().await.init_basic().await;
    let user2 = ts.client2.me().await;
    let root_board = ts
        .create_board(ROOT_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let root_views = format!("{ROOT_WS}/boards/{}/views", root_board.id);

    // (ii) users.processing_suspended_at set: immediate 403 processing_suspended on API token
    //      and immediate 401 on invalidated session.
    let user2_pat: IssuedApiToken = ts
        .client2
        .post(
            "/users/me/api-tokens",
            &json!({
                "name": "suspend-check",
                "scope": "read",
                "workspaceIds": [ROOT_WORKSPACE_ID],
            }),
        )
        .await
        .created_json();
    let user2_pat_client = ts.client_with_token(&user2_pat.token);
    user2_pat_client.get(&root_views).await.check_ok();
    assert_zero_stale_after_revocation(
        &user2_pat_client,
        &root_views,
        SUSPENDED,
        "ii processing_suspended_at on api token",
        || async {
            let outcome = ts
                .app
                .store()
                .operator_set_processing_suspended(
                    &user2.id,
                    SuspensionAction::Suspend { reason: "review" },
                    fvoci_server::auth::now_millis(),
                    None,
                )
                .await
                .expect("user2 suspended");
            assert!(
                matches!(outcome, SuspensionOutcome::Applied(_)),
                "user2 suspension must apply, got {outcome:?}"
            );
        },
    )
    .await;
    ts.client2.get(&root_views).await.check_unauthorized();

    // (i) Session logs out: immediate 401.
    let (_, logout_client) = login_client(&ts, USER1_USERNAME, PASSWORD).await;
    assert_zero_stale_after_revocation(
        &logout_client,
        &root_views,
        UNAUTHORIZED,
        "i session logout",
        || async {
            logout_client.post_empty("/logout").await.check_no_content();
        },
    )
    .await;

    ts.teardown().await;
}

/// Assertion C (viii), (ix): Adversarial 0ms revocation probes for raw `execute_unchecked`
/// updates to `sessions` and `users`, and an abandoned write of accounts.
#[tokio::test]
async fn assertion_c_raw_sql_and_abandoned_write_revocations() {
    let ts = Setup::native().start().await.init_basic().await;
    let user1_id = ts.client.me().await.id;
    let root_board = ts
        .create_board(ROOT_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let root_views = format!("{ROOT_WS}/boards/{}/views", root_board.id);

    // (viii-a) Raw execute_unchecked deletes session directly: immediate 401.
    let (raw_token, raw_client) = login_client(&ts, USER1_USERNAME, PASSWORD).await;
    let raw_digest = fvoci_server::auth::secret::token_digest(&raw_token);
    assert_zero_stale_after_revocation(
        &raw_client,
        &root_views,
        UNAUTHORIZED,
        "viii-a raw execute_unchecked on sessions",
        || async {
            ts.app
                .store()
                .execute_unchecked(&format!(
                    "DELETE FROM sessions WHERE token_hash = '{raw_digest}'"
                ))
                .await
                .expect("raw session delete");
        },
    )
    .await;

    // (viii-b) Raw execute_unchecked sets users.processing_suspended_at: immediate 403.
    let now_sql = time_sql(fvoci_server::auth::now_millis());
    assert_zero_stale_after_revocation(
        &ts.client,
        &root_views,
        SUSPENDED,
        "viii-b raw execute_unchecked on users",
        || async {
            ts.app
                .store()
                .execute_unchecked(&format!(
                    "UPDATE users SET processing_suspended_at = {now_sql}, \
                     processing_suspended_reason = 'raw-sql-check' WHERE id = '{user1_id}'"
                ))
                .await
                .expect("raw user suspend");
        },
    )
    .await;
    ts.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE users SET processing_suspended_at = NULL, \
             processing_suspended_reason = NULL WHERE id = '{user1_id}'"
        ))
        .await
        .expect("raw user resume");

    // (ix) An abandoned write of accounts leaves every account's reads uncached.
    ts.client.get(&root_views).await.check_ok();
    let counter = install_counter(&ts);
    counter.reset();
    ts.client.get(&root_views).await.check_ok();
    assert_eq!(counter.reads(), 1, "warm request hits cache before abandon");
    ts.app
        .store()
        .scoped(Tenant::Unset)
        .hold_write_for_test(&["UPDATE users SET username = username WHERE 1 = 0"])
        .await
        .abandon()
        .await;
    counter.reset();
    ts.client.get(&root_views).await.check_ok();
    assert_eq!(
        counter.reads(),
        3,
        "the session and the workspace are read again, the board's access is not"
    );

    ts.teardown().await;
}

/// Assertion C (v): Organization flips `sso_required = true` -> warm password session
/// receives immediate 401 `sso_required` with 0 stale authorized responses.
#[tokio::test]
async fn assertion_c_v_org_flips_sso_required_zero_ms_revocation() {
    let fake = FakeProvider::start().await;
    let ts = server_for(&fake).await;
    let org_id = org_of(&ts).await;
    set_provider(&ts, &org_id, &fake).await;
    let admin_sso = admin_through_provider(&ts, &fake, &org_id).await;
    let board = ts
        .create_board(ROOT_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    let views_path = format!("{ROOT_WS}/boards/{}/views", board.id);

    // Warm password session (ts.client) on the board before requiring SSO.
    assert_zero_stale_after_revocation(
        &ts.client,
        &views_path,
        Refusal {
            status: StatusCode::UNAUTHORIZED,
            reason: Some("sso_required"),
        },
        "v org flips sso_required",
        || async {
            require_sso(&admin_sso, &org_id, &fake, Passwords::Refused)
                .await
                .check_ok();
        },
    )
    .await;

    // Sanity check: the SSO-authenticated admin session still enters with 200 OK.
    admin_sso.get(&views_path).await.check_ok();

    ts.teardown().await;
    fake.stop();
}
