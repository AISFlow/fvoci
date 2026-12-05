//! The providers' events of mail, which no organization sends, and the operator's
//! suppression list, which is the instance's: each founder's events are taken alike,
//! and only the instance's administrator reads or changes the list ([`operator`], run
//! with the other operator endpoints while the founder's password is confirmed).

use reqwest::Method;
use serde_json::json;

use super::super::fake_sns::{FakeSns, delivery, relay_signature};
use super::service::send_operator_case;
use super::{Case, Client, TestServer};
use fvoci_server::config::mail_events::MailEventSettings;

/// The relay's secret.
const RELAY_SECRET: &str = "the-relay-secret-of-the-parity-tests";

/// The server's keys of the providers' events.
pub(super) fn settings(sns: &FakeSns) -> MailEventSettings {
    MailEventSettings {
        mail_events_secret: RELAY_SECRET.to_owned(),
        ..sns.settings()
    }
}

pub(super) async fn exercise(case: &mut Case, server: &TestServer, sns: &FakeSns) {
    // A delivery of SES says nothing to the list, and changes no address of the tests.
    let delivery = sns.notification(&format!("{}-delivery", case.label), &delivery());
    let request = server
        .anonymous()
        .raw_request(Method::POST, "/api/v1/mail-events/sns")
        .header("content-type", "text/plain; charset=UTF-8")
        .header("x-amz-sns-message-type", "Notification")
        .body(delivery.to_string());
    let answer = Client::send(request).await;
    answer.check_no_content();
    case.record("takeSnsMailEvent", &answer);

    let at = jiff::Timestamp::now().as_second();
    let event = json!({
        "id": format!("{}-relay", case.label),
        "provider": "relay",
        "type": "soft_bounce",
        "recipients": [format!("{}-bounced@example.test", case.label)],
    })
    .to_string();
    let request = server
        .anonymous()
        .raw_request(Method::POST, "/api/v1/mail-events/signed")
        .header("content-type", "application/json")
        .header("Fvoci-Mail-Event-Timestamp", at.to_string())
        .header(
            "Fvoci-Mail-Event-Signature",
            relay_signature(RELAY_SECRET, at, &event),
        )
        .body(event);
    let answer = Client::send(request).await;
    answer.check_no_content();
    case.record("takeSignedMailEvent", &answer);
}

/// The operator's reads and writes of the list, of an address of no account.
pub(super) async fn operator(case: &mut Case) {
    let address = json!({
        "address": format!("{}-suppressed@example.test", case.label),
        "reason": "parity suppression check",
    });
    send_operator_case(case, "operatorListMailSuppressions", &[], &json!({})).await;
    send_operator_case(case, "operatorLookupMailSuppression", &[], &address).await;
    let suppressed = send_operator_case(case, "operatorSuppressMailAddress", &[], &address).await;
    let id = suppressed.value()["id"]
        .as_str()
        .map_or_else(fvoci_model::new_id, str::to_owned);
    let reason = json!({"reason": "parity lift"});
    send_operator_case(
        case,
        "operatorLiftMailSuppression",
        &[("suppressionId", id.as_str())],
        &reason,
    )
    .await;
}
