//! The request log through the whole server: the addresses that carry a credential,
//! as it writes them (an encoded invitation page, and a form's public address, whose
//! line names the form's organization), and the request named by the work it leaves
//! behind.

#[path = "api/common.rs"]
mod common;
#[path = "api/fake_provider.rs"]
mod fake_provider;

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fvoci_model::{Container, Invitation, UserWorkspace};
use reqwest::Method;
use serde_json::{Value, json};
use tracing::subscriber::DefaultGuard;

use common::{Client, ROOT_WORKSPACE_ID, Setup, TEST_WORKSPACE_ID, TEST_WS};
use fake_provider::{FakeProvider, Provider};

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("the capture lock is not poisoned")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Captured {
    /// Catches every line this thread logs until the guard is dropped.
    fn on_this_thread(&self) -> DefaultGuard {
        let writer = self.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::set_default(subscriber)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the capture lock is not poisoned"))
            .into_owned()
    }
}

#[tokio::test]
async fn encoded_invitation_page_paths_do_not_log_the_live_token() {
    let captured = Captured::default();
    let _logging = captured.on_this_thread();
    let th = Setup::native()
        .base_path("/app")
        .start()
        .await
        .init_basic()
        .await;
    let link: Invitation = th
        .client
        .post(
            &format!("/w/{ROOT_WORKSPACE_ID}/invitations"),
            &json!({"role": "member"}),
        )
        .await
        .created_json();
    let token = link.token.expect("the link has its token once");

    // parseRoute decodes each path segment before matching "invite". These are
    // invitation pages just like the canonical spelling, including under a base path.
    for segment in ["invite", "%69nvite", "inv%69te"] {
        let response = Client::send(
            th.anonymous()
                .raw_request(Method::GET, &format!("/{segment}/{token}")),
        )
        .await;
        response.check_ok();
        assert!(
            String::from_utf8_lossy(&response.body).contains("test web app"),
            "the invitation page serves the application"
        );
    }
    th.teardown().await;

    let log = captured.text();
    assert!(
        log.contains("/app/invite/<token>"),
        "requests were captured"
    );
    assert!(
        !log.contains(&token),
        "a live invitation token was written to the request log for an encoded page path"
    );
}

#[tokio::test]
async fn reading_a_form_by_its_address_is_logged_with_its_organization_and_not_its_token() {
    let captured = Captured::default();
    let _logging = captured.on_this_thread();
    let ts = Setup::local_mode().start().await.init_basic().await;
    let workspaces: Vec<UserWorkspace> = ts.client.get("/users/me/workspaces").await.ok_json();
    let org_id = workspaces
        .first()
        .expect("user1 is in a workspace")
        .org_id
        .clone();
    let board: Container = ts
        .client
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({"workspaceId": TEST_WORKSPACE_ID, "visibility": "open", "title": "Board"}),
        )
        .await
        .created_json();
    let form: Value = ts
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/forms", board.id),
            &json!({"title": "Ask"}),
        )
        .await
        .created_json();
    let token = form["token"].as_str().expect("a token").to_owned();
    ts.anonymous()
        .get(&format!("/forms/{token}"))
        .await
        .check_ok();
    ts.teardown().await;

    let log = captured.text();
    let read = log
        .lines()
        .find(|line| line.contains("GET") && line.contains("/api/v1/forms/<token>"))
        .unwrap_or_else(|| panic!("the read of the form is logged: {log}"));
    assert!(read.contains(&format!("org_id={org_id}")), "{read}");
    // As every request that enters its organization: the handlers run as tasks of
    // their own (`run_to_completion`), in the request's span.
    let board_made = format!("method=POST path=\"/api/v1{TEST_WS}/boards\" status=201");
    let made = log
        .lines()
        .find(|line| line.contains(&board_made))
        .unwrap_or_else(|| panic!("the board's making is logged: {log}"));
    assert!(made.contains(&format!("org_id={org_id}")), "{made}");
    assert!(!log.contains(&token), "the token of the form is in no line");
}

/// Mailing a link is left to the background after the answer; the provider's 404
/// closes the way of sending, at `ERROR`, in that work, whose line names the request.
#[tokio::test]
async fn an_error_of_the_work_a_request_leaves_behind_names_the_request() {
    let captured = Captured::default();
    let _logging = captured.on_this_thread();
    let fake = FakeProvider::start().await;
    let ts = Setup::native()
        .mail(fake.settings(Provider::Cloudflare))
        .start()
        .await
        .init_basic()
        .await;
    let links = format!("/w/{ROOT_WORKSPACE_ID}/invitations");
    let link: Invitation = ts
        .client
        .post(&links, &json!({"role": "member"}))
        .await
        .created_json();
    fake.answer_next(&[404]).await;
    let token = link.token.expect("the link has its token once");
    let mailed = ts
        .client
        .post(
            &format!("{links}/mail"),
            &json!({"token": token, "recipients": ["someone@example.test"]}),
        )
        .await;
    mailed.check_no_content();
    let request_id = mailed
        .headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .expect("the answer names its request")
        .to_owned();
    // The message held after the way closes waits for the minute's attempt, so the work
    // is not waited for: its line is.
    let closing = |log: &str| {
        log.lines()
            .find(|line| line.contains("ERROR") && line.contains("the way of sending is closed"))
            .map(str::to_owned)
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while closing(&captured.text()).is_none() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    ts.teardown().await;
    fake.stop();

    let log = captured.text();
    let closed = closing(&log).unwrap_or_else(|| panic!("the way closes: {log}"));
    assert!(
        closed.contains(&format!("request_id={request_id}")),
        "{closed}"
    );
}
