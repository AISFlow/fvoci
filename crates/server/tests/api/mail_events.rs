//! The endpoints of the mail providers' events, end to end: SNS's signed notifications
//! of SES and the events a relay signs put their recipients on the suppression list,
//! once each, and the queue then sends nothing to them while it sends to everyone
//! else; whatever is not signed right is refused alike, and an address that keeps
//! trying is stopped.

use std::time::Duration;

use fvoci_model::{MailEventSource, MailSuppressionReason};
use fvoci_server::config::Configuration;
use fvoci_server::config::mail_events::MailEventSettings;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::common::{ApiResponse, Setup, TestServer};
use crate::fake_smtp::FakeSmtp;
use crate::fake_sns::{
    BrokenSesJson, FakeSns, MISSING_CERTIFICATE_PATH, TOPIC, UNAVAILABLE_CERTIFICATE_PATH, bounce,
    complaint, delivery, relay_signature,
};
use crate::metrics::{sample, scrape_until};
use crate::oidc::secret_key;

/// The relay's secret.
const RELAY_SECRET: &str = "the-relay-secret-of-the-api-tests-0123";

fn with_key(config: &mut Configuration) {
    config.secret_key = Some(secret_key());
}

/// A server that takes the fake's topic and the relay's events, and mails through
/// `smtp` if given.
async fn server(sns: &FakeSns, smtp: Option<&FakeSmtp>) -> TestServer {
    let settings = MailEventSettings {
        mail_events_secret: RELAY_SECRET.to_owned(),
        ..sns.settings()
    };
    let mut setup = Setup::native()
        .mail_events(settings)
        .configure(with_key)
        .metrics_at("127.0.0.1:0");
    if let Some(smtp) = smtp {
        setup = setup.smtp(smtp.settings());
    }
    setup.start().await.init_basic().await
}

pub(crate) async fn post_sns(ts: &TestServer, body: &str) -> ApiResponse {
    // SNS names the message's type in a header too.
    let kind = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|message| message["Type"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "Notification".to_owned());
    post_sns_named(ts, body, Some(&kind)).await
}

/// Posts `body` to SNS's endpoint with `kind` in its `x-amz-sns-message-type` header,
/// or without that header.
async fn post_sns_named(ts: &TestServer, body: &str, kind: Option<&str>) -> ApiResponse {
    let mut request = ts
        .anonymous()
        .raw_request(Method::POST, "/api/v1/mail-events/sns")
        .header("content-type", "text/plain; charset=UTF-8");
    if let Some(kind) = kind {
        request = request.header("x-amz-sns-message-type", kind);
    }
    crate::common::Client::send(request.body(body.to_owned())).await
}

/// What a refusal says, without what names the one request (`instance`, `requestId`).
pub(crate) fn refusal(answer: &ApiResponse) -> Value {
    let mut problem: Value = serde_json::from_slice(&answer.body).expect("a problem");
    if let Some(members) = problem.as_object_mut() {
        members.remove("instance");
        members.remove("requestId");
    }
    problem
}

/// Posts `event` to the relay's endpoint, signed with `secret` at `at` (Unix seconds).
pub(crate) async fn post_signed(
    ts: &TestServer,
    event: &Value,
    secret: &str,
    at: i64,
) -> ApiResponse {
    post_signed_body(ts, event.to_string(), secret, at).await
}

/// Posts `body` as it is to the relay's endpoint, signed with `secret` at `at`.
async fn post_signed_body(ts: &TestServer, body: String, secret: &str, at: i64) -> ApiResponse {
    let signature = relay_signature(secret, at, &body);
    let request = ts
        .anonymous()
        .raw_request(Method::POST, "/api/v1/mail-events/signed")
        .header("content-type", "application/json")
        .header("Fvoci-Mail-Event-Timestamp", at.to_string())
        .header("Fvoci-Mail-Event-Signature", signature)
        .body(body);
    crate::common::Client::send(request).await
}

pub(crate) fn now_seconds() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// The suppression list, newest first: `(reason, source, event count)`.
async fn listed(ts: &TestServer) -> Vec<(MailSuppressionReason, MailEventSource, i64)> {
    let page = ts
        .app
        .store()
        .list_mail_suppressions(50, None)
        .await
        .expect("the list");
    page.entries
        .into_iter()
        .map(|entry| (entry.reason, entry.source, entry.event_count))
        .collect()
}

#[tokio::test]
async fn a_signed_bounce_suppresses_its_recipient_once_and_the_queue_sends_it_nothing() {
    let sns = FakeSns::start().await;
    let smtp = FakeSmtp::start_on(0).await;
    let ts = server(&sns, Some(&smtp)).await;
    let hard = sns.notification("m-1", &bounce("Permanent", "User1@Sample.com", "f-1"));
    post_sns(&ts, &hard.to_string()).await.check_no_content();
    let suppressed = vec![(MailSuppressionReason::HardBounce, MailEventSource::Ses, 1)];
    assert_eq!(listed(&ts).await, suppressed);
    // SNS delivers again; the same feedback comes through another message too.
    post_sns(&ts, &hard.to_string()).await.check_no_content();
    let again = sns.notification("m-2", &bounce("Permanent", "user1@sample.com", "f-1"));
    post_sns(&ts, &again.to_string()).await.check_no_content();
    assert_eq!(listed(&ts).await, suppressed, "taken once");
    assert_eq!(sns.certificate_fetches(), 1, "the certificate is kept");

    for email in ["user1@sample.com", "user2@sample.com"] {
        ts.anonymous()
            .post("/password-reset/request", &json!({ "email": email }))
            .await
            .check_no_content();
    }
    let received = smtp.received(1).await;
    assert!(ts.app.finish_background(Duration::from_secs(5)).await);
    let recipients: Vec<String> = smtp
        .messages()
        .await
        .into_iter()
        .map(|m| m.recipient)
        .collect();
    assert_eq!(recipients, ["user2@sample.com"], "{received:?}");
    let metrics = scrape_until(&ts, |body| {
        sample(
            body,
            "fvoci_mail_suppressed_total",
            &[("reason", "hard_bounce")],
        ) == Some(1.0)
    })
    .await;
    let taken = |result| {
        sample(
            &metrics,
            "fvoci_mail_events_total",
            &[("endpoint", "sns"), ("result", result)],
        )
    };
    assert_eq!(taken("taken"), Some(1.0));
    assert_eq!(taken("duplicate"), Some(2.0));
}

#[tokio::test]
async fn bounces_for_a_while_suppress_at_the_threshold_and_complaints_at_once() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    for n in 1..=2 {
        let soft = sns.notification(
            &format!("s-{n}"),
            &bounce("Transient", "a@example.test", &format!("t-{n}")),
        );
        post_sns(&ts, &soft.to_string()).await.check_no_content();
    }
    assert!(listed(&ts).await.is_empty(), "counted, below the threshold");
    let third = sns.notification("s-3", &bounce("Undetermined", "a@example.test", "t-3"));
    post_sns(&ts, &third.to_string()).await.check_no_content();
    let complained = sns.notification("c-1", &complaint("b@example.test", "c-1"));
    post_sns(&ts, &complained.to_string())
        .await
        .check_no_content();
    assert_eq!(
        listed(&ts).await,
        [
            (MailSuppressionReason::Complaint, MailEventSource::Ses, 1),
            (
                MailSuppressionReason::SoftBounceThreshold,
                MailEventSource::Ses,
                3
            ),
        ]
    );
    let delivered = sns.notification("d-1", &delivery());
    post_sns(&ts, &delivered.to_string())
        .await
        .check_no_content();
    assert_eq!(listed(&ts).await.len(), 2, "a delivery says nothing");
}

#[tokio::test]
async fn whatever_is_not_signed_right_is_refused_alike() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let good = sns.notification("m-1", &bounce("Permanent", "a@example.test", "f-1"));
    let mut wrong_topic = good.clone();
    "arn:aws:sns:us-east-1:123456789012:other".clone_into(&mut wrong_topic.topic_arn);
    let wrong_topic = sns.sign(wrong_topic);
    let mut changed = good.clone();
    changed.message = bounce("Permanent", "b@example.test", "f-1").text();
    let mut stale = good.clone();
    "2020-01-01T00:00:00.000Z".clone_into(&mut stale.timestamp);
    let stale = sns.sign(stale);
    let mut elsewhere = good.clone();
    "https://evil.example/SimpleNotificationService-0123456789abcdef0123456789abcdef.pem"
        .clone_into(&mut elsewhere.signing_cert_url);
    let mut version = good.clone();
    "1".clone_into(&mut version.signature_version);
    let mut refusals = Vec::new();
    for body in [
        wrong_topic.to_string(),
        changed.to_string(),
        stale.to_string(),
        elsewhere.to_string(),
        version.to_string(),
        "{not json".to_owned(),
        String::new(),
    ] {
        let answer = post_sns(&ts, &body).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{body}");
        refusals.push(refusal(&answer));
    }
    assert!(
        refusals.windows(2).all(|pair| pair[0] == pair[1]),
        "one refusal for all"
    );
    for kind in [None, Some("SubscriptionConfirmation")] {
        let answer = post_sns_named(&ts, &good.to_string(), kind).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{kind:?}");
        refusals.push(refusal(&answer));
    }
    assert!(
        refusals.windows(2).all(|pair| pair[0] == pair[1]),
        "the header SNS names the type in is the type"
    );
    let none = listed(&ts).await;
    assert!(none.is_empty(), "{none:?}");
    assert_eq!(
        sns.certificate_fetches(),
        1,
        "fetched at the topic's host only, and kept"
    );

    let at = now_seconds();
    let event = json!({"id": "r-1", "provider": "oci", "type": "complaint", "recipients": ["a@example.test"]});
    let forged = post_signed(&ts, &event, "another-secret-of-the-api-tests-0123", at).await;
    let late = post_signed(&ts, &event, RELAY_SECRET, at - 301).await;
    for answer in [forged, late] {
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
        assert_eq!(
            refusal(&answer),
            refusals[0],
            "the relay's refusals are the same"
        );
    }
    let none = listed(&ts).await;
    assert!(none.is_empty(), "{none:?}");

    let oversize = "x".repeat(256 * 1024 + 1);
    assert_eq!(
        post_sns(&ts, &oversize).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

/// A message of a configured topic whose certificate SNS does not have is refused as
/// any message not signed right is (403, counted `refused`), and SNS is not asked of
/// that URL again for a while; one whose certificate SNS cannot give now is answered
/// 503 (counted `failed`) for SNS to send again, and SNS is asked again each time.
#[tokio::test]
async fn a_certificate_sns_has_not_is_refused_and_one_it_cannot_give_now_is_tried_again() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let good = sns.notification("m-1", &bounce("Permanent", "a@example.test", "f-1"));
    let mut elsewhere = good.clone();
    "arn:aws:sns:us-east-1:123456789012:other".clone_into(&mut elsewhere.topic_arn);
    let uniform = refusal(&post_sns(&ts, &sns.sign(elsewhere).to_string()).await);
    let at = |path: &str| {
        let mut message = good.clone();
        message.signing_cert_url = format!("https://sns.us-east-1.amazonaws.com{path}");
        message.to_string()
    };
    for _ in 0..2 {
        let answer = post_sns(&ts, &at(MISSING_CERTIFICATE_PATH)).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
        assert_eq!(refusal(&answer), uniform);
    }
    for _ in 0..2 {
        let answer = post_sns(&ts, &at(UNAVAILABLE_CERTIFICATE_PATH)).await;
        assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    }
    assert_eq!(
        sns.unfetchable_fetches(),
        (1, 2),
        "a certificate SNS has not is asked for once"
    );
    let none = listed(&ts).await;
    assert!(none.is_empty(), "{none:?}");
    let metrics = scrape_until(&ts, |body| {
        sample(
            body,
            "fvoci_mail_events_total",
            &[("endpoint", "sns"), ("result", "failed")],
        ) == Some(2.0)
    })
    .await;
    assert_eq!(
        sample(
            &metrics,
            "fvoci_mail_events_total",
            &[("endpoint", "sns"), ("result", "refused")],
        ),
        Some(3.0),
        "the two refused and the one of another topic"
    );
}

/// The endpoints take what a provider sends in one go, past the 64 KiB of the other
/// routes without a session: their own limit is the one that counts.
#[tokio::test]
async fn an_event_larger_than_the_small_limit_is_taken() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let event = json!({"id": "big-1", "provider": "relay", "type": "complaint", "recipients": ["a@example.test"]});
    let mut body = event.to_string();
    body.push_str(&" ".repeat(128 * 1024));
    post_signed_body(&ts, body, RELAY_SECRET, now_seconds())
        .await
        .check_no_content();
    assert_eq!(
        listed(&ts).await,
        [(MailSuppressionReason::Complaint, MailEventSource::Relay, 1)]
    );
}

/// A relay's events not signed with the secret are refused without counting against
/// their address: a relay may send from addresses others share (a Cloudflare Worker),
/// and what others send from them must not hold back the relay's own events.
#[tokio::test]
async fn forged_relay_events_do_not_close_a_shared_address() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let at = now_seconds();
    let forged = json!({"id": "x-1", "provider": "cloudflare", "type": "complaint", "recipients": ["b@example.test"]});
    for _ in 0..30 {
        let answer = post_signed(&ts, &forged, "another-secret-of-the-api-tests-0123", at).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
    }
    let event = json!({"id": "cf-1", "provider": "cloudflare", "type": "complaint", "recipients": ["a@example.test"]});
    post_signed(&ts, &event, RELAY_SECRET, at)
        .await
        .check_no_content();
    assert_eq!(
        listed(&ts).await,
        [(
            MailSuppressionReason::Complaint,
            MailEventSource::Cloudflare,
            1
        )]
    );
}

#[tokio::test]
async fn a_relay_event_is_taken_once_by_its_provider_and_id() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let at = now_seconds();
    let event = json!({"id": "oci-1", "provider": "oci", "type": "hard_bounce", "recipients": ["A@Example.test"]});
    post_signed(&ts, &event, RELAY_SECRET, at)
        .await
        .check_no_content();
    post_signed(&ts, &event, RELAY_SECRET, at + 1)
        .await
        .check_no_content();
    assert_eq!(
        listed(&ts).await,
        [(MailSuppressionReason::HardBounce, MailEventSource::Oci, 1)]
    );
    // The same identifier of another provider is another event.
    let cloudflare = json!({"id": "oci-1", "provider": "cloudflare", "type": "complaint", "recipients": ["a@example.test"]});
    post_signed(&ts, &cloudflare, RELAY_SECRET, at)
        .await
        .check_no_content();
    assert_eq!(
        listed(&ts).await,
        [(MailSuppressionReason::HardBounce, MailEventSource::Oci, 2)]
    );
}

#[tokio::test]
async fn a_subscription_of_a_configured_topic_is_confirmed_and_no_other() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let subscription = |topic: &str, host: &str| {
        let token = "2336412f37fb687f5d51e6e2425f004a";
        let url =
            format!("https://{host}/?Action=ConfirmSubscription&TopicArn={topic}&Token={token}");
        sns.confirmation(topic, token, url).to_string()
    };
    let other = "arn:aws:sns:us-east-1:123456789012:other";
    let host = "sns.us-east-1.amazonaws.com";
    for (topic, at) in [(other, host), (TOPIC, "sns.us-west-2.amazonaws.com")] {
        assert_eq!(
            post_sns(&ts, &subscription(topic, at)).await.status,
            StatusCode::FORBIDDEN
        );
    }
    let confirmed = sns.confirmations();
    assert!(confirmed.is_empty(), "{confirmed:?}");
    post_sns(&ts, &subscription(TOPIC, host))
        .await
        .check_no_content();
    let confirmations = sns.confirmations();
    assert_eq!(confirmations.len(), 1);
    assert!(
        confirmations[0].starts_with("Action=ConfirmSubscription&TopicArn="),
        "{confirmations:?}"
    );
}

/// A body that names `topic` and no more: no message SNS sends, unsigned.
fn naming_only(topic: &str) -> String {
    format!(r#"{{"Type":"Notification","TopicArn":"{topic}"}}"#)
}

/// An address is stopped for its minute by refusals of what claims a configured
/// topic, whatever else it lacks, and never by messages of other topics: SNS sends
/// every AWS account's topics from the same addresses, and another account's must not
/// close them to ours.
#[tokio::test]
async fn an_address_that_keeps_being_refused_is_stopped_for_its_minute() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let another = "arn:aws:sns:us-east-1:210987654321:another-accounts-topic";
    let mut foreign = sns.notification("m-0", &bounce("Permanent", "a@example.test", "f-0"));
    another.clone_into(&mut foreign.topic_arn);
    for _ in 0..30 {
        for body in [foreign.to_string(), naming_only(another), "{}".to_owned()] {
            assert_eq!(
                post_sns(&ts, &body).await.status,
                StatusCode::FORBIDDEN,
                "{body}"
            );
        }
    }
    let good = sns.notification("m-1", &bounce("Permanent", "a@example.test", "f-1"));
    post_sns(&ts, &good.to_string()).await.check_no_content();

    let forged = sns
        .notification("m-2", &bounce("Permanent", "b@example.test", "f-2"))
        .carrying(BrokenSesJson("{}"));
    for _ in 0..10 {
        for body in [forged.to_string(), naming_only(TOPIC)] {
            assert_eq!(
                post_sns(&ts, &body).await.status,
                StatusCode::FORBIDDEN,
                "{body}"
            );
        }
    }
    let limited = post_sns(&ts, &forged.to_string()).await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers.contains_key("retry-after"));
    let next = sns.notification("m-3", &bounce("Permanent", "c@example.test", "f-3"));
    assert_eq!(
        post_sns(&ts, &next.to_string()).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
}

/// A notification signed right that says nothing SES says of a bounce or a complaint is
/// refused, as what is not signed right is (403, counted `refused` and against its
/// address); one of a kind SES sends that tells the list nothing (a delivery) is taken
/// and ignored.
#[tokio::test]
async fn a_signed_notification_ses_would_not_send_is_refused_and_counted() {
    let sns = FakeSns::start().await;
    let ts = server(&sns, None).await;
    let delivered = sns.notification("d-1", &delivery());
    post_sns(&ts, &delivered.to_string())
        .await
        .check_no_content();
    let malformed = sns.sign(
        sns.notification("m-1", &delivery())
            .carrying(BrokenSesJson(r#"{"notificationType":"Bounce"}"#)),
    );
    let uniform = refusal(&post_sns(&ts, &naming_only(TOPIC)).await);
    for _ in 1..20 {
        let answer = post_sns(&ts, &malformed.to_string()).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
        assert_eq!(refusal(&answer), uniform);
    }
    assert_eq!(
        post_sns(&ts, &malformed.to_string()).await.status,
        StatusCode::TOO_MANY_REQUESTS,
        "each was counted against the address"
    );
    let metrics = scrape_until(&ts, |body| {
        sample(
            body,
            "fvoci_mail_events_total",
            &[("endpoint", "sns"), ("result", "refused")],
        ) == Some(20.0)
    })
    .await;
    assert_eq!(
        sample(
            &metrics,
            "fvoci_mail_events_total",
            &[("endpoint", "sns"), ("result", "ignored")],
        ),
        Some(1.0),
        "the delivery"
    );
    let none = listed(&ts).await;
    assert!(none.is_empty(), "{none:?}");
}

#[tokio::test]
async fn without_configuration_the_endpoints_refuse_everything() {
    let sns = FakeSns::start().await;
    let ts = Setup::native().start().await;
    let good = sns.notification("m-1", &bounce("Permanent", "a@example.test", "f-1"));
    assert_eq!(
        post_sns(&ts, &good.to_string()).await.status,
        StatusCode::FORBIDDEN
    );
    let event =
        json!({"id": "1", "provider": "relay", "type": "complaint", "recipients": ["a@b.test"]});
    let answer = post_signed(&ts, &event, RELAY_SECRET, now_seconds()).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(sns.certificate_fetches(), 0);
}
