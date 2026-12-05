//! The operator's endpoints of the suppression list: behind the step-up, with a
//! reason, recorded in `operator_audit_log` with the address's digest and never the
//! address; and what lifting an address does to the queue.

use std::time::Duration;

use fvoci_model::{MailSuppression, MailSuppressionLookup, MailSuppressionPage};
use fvoci_server::config::Configuration;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::common::{Client, PASSWORD, Setup, TestServer};
use crate::fake_smtp::FakeSmtp;
use crate::oidc::secret_key;

async fn confirmed(ts: &TestServer, client: &Client) -> Client {
    let confirmed = client
        .post("/users/me/password/confirm", &json!({"password": PASSWORD}))
        .await;
    confirmed.check_no_content();
    ts.client_with_token(&confirmed.session_cookie().expect("a rotated cookie"))
}

fn with_key(config: &mut Configuration) {
    config.secret_key = Some(secret_key());
}

/// The audit entries of the list's actions, oldest first: `(action, outcome, detail)`.
async fn audited(operator: &Client) -> Vec<(String, String, Value)> {
    let page: Value = operator
        .get("/operator/registers/audit?limit=200")
        .await
        .ok_json();
    let mut entries: Vec<(String, String, Value)> = page["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter(|entry| {
            entry["action"]
                .as_str()
                .is_some_and(|action| action.contains("mail"))
        })
        .map(|entry| {
            (
                entry["action"].as_str().unwrap_or_default().to_owned(),
                entry["outcome"].as_str().unwrap_or_default().to_owned(),
                entry["detail"].clone(),
            )
        })
        .collect();
    entries.reverse();
    entries
}

#[tokio::test]
async fn the_operator_looks_up_suppresses_and_lifts_with_a_reason_and_a_record() {
    let smtp = FakeSmtp::start_on(0).await;
    let ts = Setup::native()
        .smtp(smtp.settings())
        .configure(with_key)
        .start()
        .await
        .init_basic()
        .await;
    let request = json!({"address": "User2@Sample.com", "reason": "a complaint by phone"});
    let no_step_up = ts
        .client
        .post("/operator/mail-suppressions", &request)
        .await;
    no_step_up.check_forbidden();
    assert_eq!(no_step_up.error_reason(), "password_confirmation_required");
    let not_admin = confirmed(&ts, &ts.client2).await;
    not_admin
        .get("/operator/mail-suppressions")
        .await
        .check_forbidden();

    let operator = confirmed(&ts, &ts.client).await;
    refuse_without_reason_or_address(&operator).await;

    let suppression: MailSuppression = operator
        .post("/operator/mail-suppressions", &request)
        .await
        .ok_json();
    assert_eq!(suppression.reason.as_str(), "manual");
    assert!(suppression.address_ref.starts_with("hmac-sha256:"));
    let again: MailSuppression = operator
        .post("/operator/mail-suppressions", &request)
        .await
        .ok_json();
    assert_eq!(again.id, suppression.id, "one suppression of an address");
    let lookup = json!({"address": "user2@sample.com ", "reason": "a ticket"});
    let found: MailSuppressionLookup = operator
        .post("/operator/mail-suppressions/lookup", &lookup)
        .await
        .ok_json();
    assert_eq!(found.address_ref, suppression.address_ref);
    assert_eq!(
        found.suppression.as_ref().map(|s| &s.id),
        Some(&suppression.id)
    );
    let page: MailSuppressionPage = operator
        .get("/operator/mail-suppressions?limit=1")
        .await
        .ok_json();
    assert_eq!(page.entries, std::slice::from_ref(&suppression));
    assert_eq!(page.next_before, None);

    ts.anonymous()
        .post(
            "/password-reset/request",
            &json!({"email": "user2@sample.com"}),
        )
        .await
        .check_no_content();
    assert!(ts.app.finish_background(Duration::from_secs(5)).await);
    assert!(
        smtp.messages().await.is_empty(),
        "nothing to a suppressed address"
    );

    let lift = format!("/operator/mail-suppressions/{}/lift", suppression.id);
    let lifted: MailSuppression = operator
        .post(&lift, &json!({"reason": "the person asked"}))
        .await
        .ok_json();
    assert_eq!(lifted.id, suppression.id);
    let gone = operator.post(&lift, &json!({"reason": "twice"})).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    // An address typed where the identifier goes is not recorded either.
    let none = operator
        .post(
            "/operator/mail-suppressions/user2@sample.com/lift",
            &json!({"reason": "x"}),
        )
        .await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);
    ts.anonymous()
        .post(
            "/password-reset/request",
            &json!({"email": "user2@sample.com"}),
        )
        .await
        .check_no_content();
    assert_eq!(smtp.received(1).await[0].recipient, "user2@sample.com");
    check_the_record(&operator).await;
}

/// A reason and an address are needed, and their refusals are recorded.
async fn refuse_without_reason_or_address(operator: &Client) {
    let no_reason = json!({"address": "user2@sample.com", "reason": " "});
    let refused = operator
        .post("/operator/mail-suppressions", &no_reason)
        .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "a reason is needed"
    );
    let no_address = json!({"address": "nobody", "reason": "check"});
    let refused = operator
        .post("/operator/mail-suppressions/lookup", &no_address)
        .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "an address is needed"
    );
}

/// What the operator did is recorded, in order, without the address.
async fn check_the_record(operator: &Client) {
    let entries = audited(operator).await;
    let outcomes: Vec<(&str, &str)> = entries
        .iter()
        .map(|(action, outcome, _)| (action.as_str(), outcome.as_str()))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("suppress_mail_address", "refused"),
            ("lookup_mail_suppression", "refused"),
            ("suppress_mail_address", "succeeded"),
            ("suppress_mail_address", "succeeded"),
            ("lookup_mail_suppression", "succeeded"),
            ("list_mail_suppressions", "succeeded"),
            ("lift_mail_suppression", "succeeded"),
            ("lift_mail_suppression", "refused"),
            ("lift_mail_suppression", "refused"),
        ],
        "each action, refused or not, is recorded"
    );
    let written = serde_json::to_string(&entries)
        .expect("json")
        .to_lowercase();
    assert!(
        !written.contains("user2@sample.com"),
        "no address is recorded: {written}"
    );
    assert_eq!(entries[2].2["added"], json!(true), "the first adds");
    assert_eq!(entries[3].2["added"], json!(false), "the second finds it");
    assert_eq!(
        entries[7].2["suppressionId"], entries[6].2["suppressionId"],
        "a lift of an identifier no more on the list names it"
    );
    assert_eq!(
        entries[8].2,
        json!({"status": 404}),
        "a lift of what is no identifier names nothing"
    );
}

/// The list's cursor reads on after the suppression it was taken from is lifted, and
/// anything but a cursor the list answered is refused.
#[tokio::test]
async fn the_next_page_reads_on_after_the_last_entry_is_lifted() {
    let ts = Setup::native()
        .configure(with_key)
        .start()
        .await
        .init_basic()
        .await;
    let operator = confirmed(&ts, &ts.client).await;
    let mut made = Vec::new();
    for address in ["a@sample.com", "b@sample.com", "c@sample.com"] {
        let request = json!({"address": address, "reason": "bulk check"});
        let made_one: MailSuppression = operator
            .post("/operator/mail-suppressions", &request)
            .await
            .ok_json();
        made.push(made_one.id);
    }
    let first: MailSuppressionPage = operator
        .get("/operator/mail-suppressions?limit=1")
        .await
        .ok_json();
    let before = first.next_before.expect("more to come");
    let last_read = &first.entries[0].id;
    operator
        .post(
            &format!("/operator/mail-suppressions/{last_read}/lift"),
            &json!({"reason": "the person asked"}),
        )
        .await
        .check_ok();
    let rest: MailSuppressionPage = operator
        .get(&format!(
            "/operator/mail-suppressions?limit=5&before={before}"
        ))
        .await
        .ok_json();
    let mut read: Vec<String> = rest.entries.into_iter().map(|entry| entry.id).collect();
    read.push(last_read.clone());
    read.sort();
    made.sort();
    assert_eq!(read, made, "every other suppression is on the next page");

    for refused in [last_read.as_str(), "1800000000000", "x.y"] {
        let answer = operator
            .get(&format!("/operator/mail-suppressions?before={refused}"))
            .await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{refused}");
        assert_eq!(answer.refused_at(), "parameter before", "{refused}");
    }
}

#[tokio::test]
async fn without_a_secret_key_there_is_no_list_to_look_at() {
    let ts = Setup::native().start().await.init_basic().await;
    let operator = confirmed(&ts, &ts.client).await;
    let request = json!({"address": "user2@sample.com", "reason": "check"});
    let answer = operator
        .post("/operator/mail-suppressions/lookup", &request)
        .await;
    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.error_reason(), "secret_key_required");
    let page: MailSuppressionPage = operator.get("/operator/mail-suppressions").await.ok_json();
    assert!(page.entries.is_empty(), "{page:?}");
}
