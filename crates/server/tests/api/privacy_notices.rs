//! What the Personal Information Protection Act asks the server to tell a person: where
//! their account's data came from, in their export (Article 20), and the yearly notice
//! of how it was used (Article 20-2), sent by the server itself where the operator turns
//! it on, or by the operator's command on the administration socket.

use std::time::Duration;

use fvoci_server::config::Configuration;
use serde_json::{Value, json};

use crate::common::{ORG_NAME, PASSWORD, Setup, TestServer};
use crate::fake_smtp::FakeSmtp;

/// The operator's command that sends the yearly notice now.
#[cfg(unix)]
const ROUTE: &str = "/api/v1/admin/privacy-notices/send";

/// The notice says no personal data was given to a third party.
fn no_provision(config: &mut Configuration) {
    config.legal.privacy_notice_provision = Some("none".to_owned());
}

/// Makes every account a year and a month old: owed the notice of the year.
async fn age_the_accounts(th: &TestServer) {
    th.app
        .store()
        .execute_unchecked("UPDATE users SET created_at = created_at - INTERVAL '400 days'")
        .await
        .expect("the accounts are made older");
}

/// Waits for the server to open its administration socket at `socket`: it opens it as
/// it starts serving, after it was started.
#[cfg(unix)]
async fn socket_opened(socket: &std::path::Path) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !socket.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the administration socket opens");
}

/// The notices recorded, as `user|year`, in order.
async fn notices_recorded(th: &TestServer) -> Vec<String> {
    th.app
        .store()
        .texts_unchecked(
            "SELECT u.username || '|' || l.notice_year FROM user_privacy_notice_log AS l \
             JOIN users AS u ON u.id = l.user_id ORDER BY u.username",
        )
        .await
        .expect("the notices are read")
}

/// The export names where the account's data came from: the founder signed up, and the
/// member joined through a link for anyone, giving their address themselves. Where to
/// ask for the processing to stop is the privacy policy, as an absolute URL.
#[tokio::test]
async fn the_export_says_where_the_accounts_data_came_from() {
    let th = Setup::native()
        .configure(|config| config.legal.privacy_url = Some("/privacy".to_owned()))
        .start()
        .await;
    // With a privacy policy every account agrees to it as it is made.
    let founding = json!({
        "username": "founder", "email": "founder@sample.com", "password": PASSWORD,
        "organizationName": ORG_NAME, "acceptedPrivacy": true, "confirmedAge": true,
    });
    th.anonymous()
        .post("/register", &founding)
        .await
        .check_created();
    let founder = th.login("founder@sample.com", PASSWORD).await;
    let joining = json!({
        "token": th.member_link().await,
        "account": {
            "username": "member", "email": "member@sample.com", "password": PASSWORD,
            "acceptedPrivacy": true, "confirmedAge": true,
        },
    });
    th.anonymous()
        .post("/invitations/accept", &joining)
        .await
        .check_ok();
    let member = th.login("member@sample.com", PASSWORD).await;

    let founder: Value = founder.get("/users/me/personal-data").await.ok_json();
    let notice = &founder["collectionNotice"];
    assert_eq!(
        notice["sources"].as_array().map(Vec::len),
        Some(1),
        "{notice}"
    );
    assert_eq!(notice["sources"][0]["kind"], json!("direct"));
    assert!(notice["sources"][0]["firstAt"].is_i64());
    let right = &notice["suspensionRight"];
    assert_eq!(right["law"], json!("pipa_article_37"));
    assert_eq!(right["suspendedAt"], Value::Null);
    let policy = right["privacyUrl"].as_str().expect("the policy's address");
    assert!(
        policy.starts_with("http") && policy.ends_with("/privacy"),
        "{policy}"
    );

    let member: Value = member.get("/users/me/personal-data").await.ok_json();
    let sources = &member["collectionNotice"]["sources"];
    assert_eq!(sources.as_array().map(Vec::len), Some(1), "{sources}");
    assert_eq!(sources[0]["kind"], json!("direct"));
    th.teardown().await;
}

/// With `annual_privacy_notice` off the server sends no notice by itself; the
/// operator's command sends each account owed it the notice of the year, in both
/// languages for one who chose none, with what was given to third parties, and a second
/// command sends nothing more.
#[cfg(unix)]
#[tokio::test]
async fn the_operator_sends_the_yearly_notice_once() {
    use crate::admin::socket::{socket_path, socket_request};

    let smtp = FakeSmtp::start_on(0).await;
    let socket = socket_path();
    let th = Setup::native()
        .smtp(smtp.settings())
        .configure(no_provision)
        .admin_socket(&socket)
        .start()
        .await
        .init_basic()
        .await;
    age_the_accounts(&th).await;
    let th = th.killed_and_started_again(async |_| {}).await;
    socket_opened(&socket).await;

    let sent = socket_request(&socket, "POST", ROUTE, "").await;
    assert_eq!(sent.status, 200, "{}", sent.body);
    let sent: Value = serde_json::from_str(&sent.body).expect("JSON");
    assert_eq!(sent["queued"], json!(2), "none was sent before: {sent}");
    assert_eq!(sent["complete"], json!(true));
    let year = sent["year"].as_i64().expect("the year");
    assert_eq!(
        notices_recorded(&th).await,
        [format!("user1|{year}"), format!("user2|{year}")]
    );
    let messages = smtp.received(2).await;
    for message in &messages {
        for said in [
            format!("{year}년 안내입니다"),
            format!("This is your {year} notice"),
            "/?settings=privacy".to_owned(),
            "제37조".to_owned(),
            "Article 37".to_owned(),
            "제3자에게 제공한 개인정보가 없습니다".to_owned(),
            "we provided your personal data to no third party".to_owned(),
        ] {
            assert!(
                message.decoded.contains(&said),
                "{said}: {}",
                message.decoded
            );
        }
    }
    let to_member = messages
        .iter()
        .find(|message| message.recipient == "user2@sample.com")
        .expect("the member's notice");
    assert!(
        to_member.decoded.contains("You gave it yourself")
            && !to_member.decoded.contains("invited you"),
        "a link for anyone: {}",
        to_member.decoded
    );

    let again = socket_request(&socket, "POST", ROUTE, r#"{"after": null}"#).await;
    assert_eq!(again.status, 200, "{}", again.body);
    let again: Value = serde_json::from_str(&again.body).expect("JSON");
    assert_eq!(again["queued"], json!(0), "{again}");
    assert!(th.app.finish_background(Duration::from_secs(5)).await);
    assert_eq!(smtp.messages().await.len(), 2);

    for body in [r#"{"after": 7}"#, r#"{"after": "nobody"}"#] {
        let refused = socket_request(&socket, "POST", ROUTE, body).await;
        assert_eq!(refused.status, 400, "{body}: {}", refused.body);
    }
    th.teardown().await;
    smtp.stop().await;
}

/// A queue with no room left stops the sweep where it is, which says so: it read not
/// every account, and the next goes on from there once the queue has room again.
#[cfg(unix)]
#[tokio::test]
async fn a_full_queue_stops_the_sweep_where_it_is() {
    use crate::admin::socket::{socket_path, socket_request};

    async fn send(socket: &std::path::Path, after: &Value) -> Value {
        let body = json!({ "after": after }).to_string();
        let answer = socket_request(socket, "POST", ROUTE, &body).await;
        assert_eq!(answer.status, 200, "{}", answer.body);
        serde_json::from_str(&answer.body).expect("JSON")
    }

    let smtp = FakeSmtp::start_on(0).await;
    let socket = socket_path();
    let th = Setup::native()
        .smtp(smtp.settings())
        .configure(no_provision)
        // Two places: the notices take what is beyond half of them, one at a time.
        .configure(|config| {
            config.smtp.mail_invitation_queue = 2;
            config.smtp.invitation_mail_recipients = 1;
        })
        .admin_socket(&socket)
        .start()
        .await
        .init_basic()
        .await;
    age_the_accounts(&th).await;
    smtp.hold("sample.com");
    socket_opened(&socket).await;

    let first = send(&socket, &Value::Null).await;
    assert_eq!(
        (&first["queued"], &first["complete"]),
        (&json!(1), &json!(false)),
        "{first}"
    );
    let stopped_at = first["nextAfter"].clone();
    assert!(stopped_at.is_string(), "{first}");
    let full = send(&socket, &stopped_at).await;
    assert_eq!(
        (&full["queued"], &full["complete"]),
        (&json!(0), &json!(false)),
        "{full}"
    );
    assert_eq!(full["nextAfter"], stopped_at, "it stays where it stopped");

    smtp.release();
    smtp.received(1).await;
    let last = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let answer = send(&socket, &stopped_at).await;
            if answer["queued"] == json!(1) {
                return answer;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the queue has room again");
    assert_eq!(last["complete"], json!(true), "{last}");
    smtp.received(2).await;
    assert_eq!(notices_recorded(&th).await.len(), 2);
    th.teardown().await;
    smtp.stop().await;
}

/// A notice the mail server deferred is tried again only while the account has the
/// address the message was written to: one whose address changed meanwhile is sent
/// nothing, neither at the old address nor at the new one, and the other is sent.
#[cfg(unix)]
#[tokio::test]
async fn a_deferred_notice_goes_to_no_address_but_the_one_it_was_written_to() {
    use crate::admin::socket::{socket_path, socket_request};

    let smtp = FakeSmtp::start_on(0).await;
    let socket = socket_path();
    let th = Setup::native()
        .smtp(smtp.settings())
        .configure(no_provision)
        .admin_socket(&socket)
        .start()
        .await
        .init_basic()
        .await;
    age_the_accounts(&th).await;
    smtp.fail_next(2);
    socket_opened(&socket).await;

    let sent = socket_request(&socket, "POST", ROUTE, "").await;
    assert_eq!(sent.status, 200, "{}", sent.body);
    let sent: Value = serde_json::from_str(&sent.body).expect("JSON");
    assert_eq!(sent["queued"], json!(2), "{sent}");
    // Both first attempts are deferred; the next waits a second.
    smtp.attempted(2).await;
    th.app
        .store()
        .execute_unchecked("UPDATE users SET email = 'moved@sample.com' WHERE username = 'user1'")
        .await
        .expect("the address changes");

    smtp.received(1).await;
    assert!(th.app.finish_background(Duration::from_secs(10)).await);
    let recipients: Vec<String> = smtp
        .messages()
        .await
        .into_iter()
        .map(|message| message.recipient)
        .collect();
    assert_eq!(recipients, ["user2@sample.com"]);
    assert_eq!(
        smtp.attempts(),
        3,
        "the moved account's notice is not tried again"
    );
    th.teardown().await;
    smtp.stop().await;
}

/// Without outgoing mail there is nothing to send the notice by: the command is a route
/// that is not there.
#[cfg(unix)]
#[tokio::test]
async fn without_mail_the_command_is_not_there() {
    use crate::admin::socket::{socket_path, socket_request};

    let socket = socket_path();
    let th = Setup::native().admin_socket(&socket).start().await;
    socket_opened(&socket).await;
    let answer = socket_request(&socket, "POST", ROUTE, "").await;
    assert_eq!(answer.status, 404, "{}", answer.body);
    th.teardown().await;
}

/// With `annual_privacy_notice` on, the server sends the notice by itself as it starts,
/// to the accounts a year old alone: one made since is not owed it yet.
#[tokio::test]
async fn the_server_sends_the_yearly_notice_by_itself_where_it_is_on() {
    let smtp = FakeSmtp::start_on(0).await;
    let th = Setup::native()
        .smtp(smtp.settings())
        .configure(|config| config.legal.annual_privacy_notice = true)
        .configure(no_provision)
        .start()
        .await
        .init_basic()
        .await;
    age_the_accounts(&th).await;
    th.add_user("young").await;
    let th = th.killed_and_started_again(async |_| {}).await;
    let messages = smtp.received(2).await;
    let mut recipients: Vec<&str> = messages
        .iter()
        .map(|message| message.recipient.as_str())
        .collect();
    recipients.sort_unstable();
    assert_eq!(recipients, ["user1@sample.com", "user2@sample.com"]);
    // The sweep recorded what it claimed before it queued the first message.
    let recorded = notices_recorded(&th).await;
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    assert!(th.app.finish_background(Duration::from_secs(5)).await);
    assert_eq!(smtp.messages().await.len(), 2);
    th.teardown().await;
    smtp.stop().await;
}
