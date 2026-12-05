//! What whoever holds a form's address sends: a card made by nobody, with the answers
//! the form shows, the values it sets unasked and the option it draws, told to whoever
//! follows the board; refused where an answer is wrong; and limited by address.

use fvoci_model::Card;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::board_broadcasts::WorkspaceSocket;
use crate::board_forms::{Fixture, agreed, fixture};
use crate::common::TEST_WS;
use crate::common::{Client, TEST_WORKSPACE_ID};

async fn cards_of(f: &Fixture) -> Vec<Card> {
    f.ts.client
        .get(&format!("{TEST_WS}/boards/{}/cards", f.board.id))
        .await
        .ok_json()
}

async fn submit(client: &Client, f: &Fixture, submission: &Value) -> crate::common::ApiResponse {
    client
        .post(&format!("{}/submit", f.address()), submission)
        .await
}

/// A submission that every check lets through: an idea, which shows no steps.
fn an_idea(title: &str) -> Value {
    json!({
        "title": title,
        "note": "first line\n\nthird line",
        "values": {"kind": "idea", "steps": "dropped, as the field is hidden"},
        "consentAccepted": true,
        "consentDigest": agreed(),
    })
}

#[tokio::test]
async fn a_card_sent_through_the_form_is_on_the_board_made_by_nobody() {
    let f = fixture().await;
    let me = f.ts.client.me().await;
    let mut socket =
        WorkspaceSocket::subscribe(&f.ts, &f.ts.client, TEST_WORKSPACE_ID, &me.id).await;
    let anonymous = f.ts.anonymous();
    let sent = submit(&anonymous, &f, &an_idea("A new view")).await;
    sent.check_ok();
    assert_eq!(
        sent.value(),
        json!({"submitted": true, "thankYouMessage": "Thanks, we read every one."})
    );

    let cards = cards_of(&f).await;
    let [card] = &cards[..] else {
        panic!("one card: {cards:?}");
    };
    assert_eq!(card.title, "A new view");
    assert_eq!(card.created_by, "", "made by nobody");
    let values = &card.properties;
    assert_eq!(values.get("kind"), Some(&json!("idea")));
    assert_eq!(
        values.get("steps"),
        None,
        "a hidden field's answer is dropped"
    );
    assert_eq!(
        values.get("source"),
        Some(&json!("web-intake")),
        "set unasked"
    );
    let cohort = values.get("cohort").and_then(Value::as_str).expect("drawn");
    assert!(["group-a", "group-b"].contains(&cohort), "{cohort}");
    let message = socket.expect("blockChanged", "/block/id", &card.id).await;
    assert_eq!(message["block"]["title"], json!("A new view"), "{message}");

    let full: Value =
        f.ts.client
            .get(&format!("{TEST_WS}/cards/{}", card.id))
            .await
            .ok_json();
    let body = full["body"].to_string();
    assert!(
        body.contains("first line") && body.contains("third line"),
        "{body}"
    );

    let form: Vec<Value> = f.ts.client.get(&f.forms()).await.ok_json();
    assert_eq!(form[0]["submissionCount"], json!(1));
    assert_eq!(form[0]["assignmentCounts"], json!({cohort: 1}));
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_balanced_assignment_draws_each_option_in_turn() {
    let f = fixture().await;
    let anonymous = f.ts.anonymous();
    for index in 0..4 {
        submit(&anonymous, &f, &an_idea(&format!("card {index}")))
            .await
            .check_ok();
    }
    let mut drawn: Vec<String> = cards_of(&f)
        .await
        .iter()
        .filter_map(|card| card.properties.get("cohort")?.as_str().map(str::to_owned))
        .collect();
    drawn.sort_unstable();
    assert_eq!(drawn, ["group-a", "group-a", "group-b", "group-b"]);
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_shown_field_is_required_and_consent_is_asked_for() {
    let f = fixture().await;
    let anonymous = f.ts.anonymous();
    let refused = submit(
        &anonymous,
        &f,
        &json!({
            "title": " ",
            "values": {"kind": "bug", "urgent": "true", "mail": "not mail", "owner": "x"},
            "consentDigest": agreed(),
        }),
    )
    .await;
    refused.check_bad_request();
    assert_eq!(
        refused.refused_places(),
        [
            "/title",
            "/consentAccepted",
            "/values/owner",
            "/values/steps",
            "/values/mail",
        ]
    );
    let bug = json!({
        "title": "It broke",
        "values": {"kind": "bug", "steps": "Open it", "urgent": "false", "mail": "not mail"},
        "consentAccepted": true,
        "consentDigest": agreed(),
    });
    submit(&anonymous, &f, &bug).await.check_ok();
    let cards = cards_of(&f).await;
    assert_eq!(cards.len(), 1, "nothing was stored for the refused one");
    assert_eq!(cards[0].properties.get("mail"), None, "hidden: not urgent");
    assert_eq!(cards[0].properties.get("steps"), Some(&json!("Open it")));
    let unknown = submit(&anonymous, &f, &json!({"title": "x", "extra": 1})).await;
    unknown.check_bad_request();
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_submission_needs_the_header_of_the_server_s_own_pages() {
    let f = fixture().await;
    let request =
        f.ts.anonymous()
            .bare_request(reqwest::Method::POST, &format!("{}/submit", f.address()))
            .json(&an_idea("forged"));
    let forged = Client::send(request).await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN, "{}", forged.text());
    assert_eq!(cards_of(&f).await, Vec::new());
    f.ts.teardown().await;
}

#[tokio::test]
async fn an_address_that_sent_many_cards_is_held_back() {
    let f = fixture().await;
    let anonymous = f.ts.anonymous();
    let max = fvoci_server::app::MAX_FORM_SUBMISSIONS;
    for index in 0..max {
        let sent = submit(&anonymous, &f, &an_idea(&format!("card {index}"))).await;
        assert_eq!(sent.status, StatusCode::OK, "card {index}: {}", sent.text());
    }
    let held = submit(&anonymous, &f, &an_idea("one too many")).await;
    assert_eq!(held.status, StatusCode::TOO_MANY_REQUESTS);
    // The page reads the wait from the body; the header says the same.
    let wait = held.value()["retryAfter"]
        .as_u64()
        .expect("the body says how long to wait");
    assert!(wait >= 1, "at least a second");
    assert_eq!(held.header("Retry-After"), wait.to_string());
    anonymous.get(&f.address()).await.check_ok();
    assert_eq!(
        cards_of(&f).await.len(),
        usize::try_from(max).expect("small")
    );
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_body_over_the_limit_of_no_session_is_refused() {
    let f = fixture().await;
    let mut big = an_idea("big");
    big["note"] = json!("x".repeat(70 * 1024));
    let refused = submit(&f.ts.anonymous(), &f, &big).await;
    refused.check_request_entity_too_large();
    assert_eq!(cards_of(&f).await, Vec::new());
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_list_of_an_empty_text_answers_nothing_and_an_escape_written_out_is_text() {
    let f = fixture().await;
    f.ts.client
        .patch(
            &format!("{TEST_WS}/containers/{}", f.board.id),
            &json!({"updatedCardProperties": [
                {"id": "phone", "name": "Phone", "type": "phone", "options": []},
                {"id": "tags", "name": "Tags", "type": "multiSelect",
                 "options": [{"id": "x", "label": "X"}, {"id": "y", "label": "Y"}]},
            ]}),
        )
        .await
        .check_ok();
    let asks = json!({"title": "Each", "fields": [
        {"propertyId": "steps", "required": true},
        {"propertyId": "phone", "required": true},
        {"propertyId": "tags", "required": true},
    ]});
    let made: Value = f.ts.client.post(&f.forms(), &asks).await.created_json();
    let address = format!("/forms/{}/submit", made["token"].as_str().expect("a token"));
    let anonymous = f.ts.anonymous();
    let empty = json!({"title": "Empty", "values": {"steps": [""], "phone": [""], "tags": [""]}});
    let refused = anonymous.post(&address, &empty).await;
    refused.check_bad_request();
    assert_eq!(
        refused.refused_places(),
        ["/values/steps", "/values/phone", "/values/tags"]
    );
    let some_empty =
        json!({"title": "Some", "values": {"steps": "a", "phone": "1", "tags": ["x", ""]}});
    let refused = anonymous.post(&address, &some_empty).await;
    refused.check_bad_request();
    assert_eq!(refused.refused_places(), ["/values/tags"]);
    let written_out = json!({"title": "Escaped",
        "values": {"steps": "\\u0000", "phone": "+1 555", "tags": ["x", "x", "y"]}});
    anonymous.post(&address, &written_out).await.check_ok();
    let cards = cards_of(&f).await;
    assert_eq!(cards.len(), 1, "nothing was stored for the refused ones");
    assert_eq!(cards[0].properties.get("steps"), Some(&json!("\\u0000")));
    assert_eq!(cards[0].properties.get("tags"), Some(&json!(["x", "y"])));
    f.ts.teardown().await;
}
