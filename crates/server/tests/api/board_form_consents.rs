//! What a card sent through an intake form agreed to: consent is taken only to the
//! words the form has as the card is stored, and nothing is stored for a consent to
//! other words; the board's admins read what each card agreed to; and a choice the
//! board no longer offers is refused under its question, for the page to read the form
//! again.

use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::blocks::{restore_card, trash_card};
use crate::board_forms::{Fixture, agreed, fixture, select};
use crate::common::{ApiResponse, TEST_WS};

/// An idea, agreeing to the words of `digest`.
fn idea(digest: &str) -> Value {
    json!({"title": "An idea", "values": {"kind": "idea"},
        "consentAccepted": true, "consentDigest": digest})
}

async fn send(f: &Fixture, submission: &Value) -> ApiResponse {
    f.ts.anonymous()
        .post(&format!("{}/submit", f.address()), submission)
        .await
}

/// The identifiers of the board's cards.
async fn cards(f: &Fixture) -> Vec<String> {
    let cards: Vec<Value> =
        f.ts.client
            .get(&format!("{TEST_WS}/boards/{}/cards", f.board.id))
            .await
            .ok_json();
    cards
        .iter()
        .filter_map(|card| card["id"].as_str().map(str::to_owned))
        .collect()
}

/// The path of what the card `card` of the fixture's board agreed to.
fn consent_of(f: &Fixture, card: &str) -> String {
    format!("{TEST_WS}/boards/{}/cards/{card}/form-consent", f.board.id)
}

/// The digest the form's address tells now, if it tells one.
async fn told_digest(f: &Fixture) -> Option<String> {
    let read: Value = f.ts.anonymous().get(&f.address()).await.ok_json();
    read.get("consentDigest")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[track_caller]
fn check_consent_changed(response: &ApiResponse) {
    response.check_status(StatusCode::CONFLICT);
    assert_eq!(
        response.value()["reason"],
        json!("consent_changed"),
        "{}",
        response.text()
    );
}

#[tokio::test]
async fn a_consent_to_words_the_form_no_longer_has_is_refused_and_nothing_is_stored() {
    let f = fixture().await;
    let read_before = told_digest(&f)
        .await
        .expect("a digest while consent is asked");
    assert_eq!(read_before, agreed());
    let words = "I agree to be called.";
    f.ts.client
        .patch(&f.form_path(), &json!({"consentText": words}))
        .await
        .check_ok();
    check_consent_changed(&send(&f, &idea(&read_before)).await);
    let mut no_words = idea(&read_before);
    no_words
        .as_object_mut()
        .expect("an object")
        .remove("consentDigest");
    check_consent_changed(&send(&f, &no_words).await);
    assert_eq!(cards(&f).await, Vec::<String>::new(), "nothing was stored");
    let forms: Vec<Value> = f.ts.client.get(&f.forms()).await.ok_json();
    assert_eq!(forms[0]["submissionCount"], json!(0), "nothing was counted");

    let read_again = told_digest(&f).await.expect("a digest");
    assert_eq!(read_again, fvoci_model::consent_digest(words));
    send(&f, &idea(&read_again)).await.check_ok();
    let [card] = &cards(&f).await[..] else {
        panic!("one card");
    };
    let record: Value = f.ts.client.get(&consent_of(&f, card)).await.ok_json();
    assert_eq!(record["cardId"], json!(card));
    assert_eq!(record["formId"], f.form["id"]);
    assert_eq!(record["consentDigest"], json!(read_again));
    assert_eq!(
        record["consentText"],
        json!(words),
        "the words as they were"
    );
    assert!(
        record["acceptedAt"].as_i64().is_some_and(|at| at > 0),
        "{record}"
    );

    // The words changed back are the words agreed to: the digest names them again.
    f.ts.client
        .patch(
            &f.form_path(),
            &json!({"consentText": "I agree to be contacted."}),
        )
        .await
        .check_ok();
    send(&f, &idea(&read_before)).await.check_ok();
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_form_that_comes_to_ask_for_consent_refuses_a_card_sent_without_it() {
    let f = fixture().await;
    f.ts.client
        .patch(&f.form_path(), &json!({"consentRequired": false}))
        .await
        .check_ok();
    assert_eq!(told_digest(&f).await, None, "no words to agree to");
    let without = json!({"title": "No consent", "values": {"kind": "idea"}});
    send(&f, &without).await.check_ok();
    let [card] = &cards(&f).await[..] else {
        panic!("one card");
    };
    f.ts.client
        .get(&consent_of(&f, card))
        .await
        .check_not_found();

    f.ts.client
        .patch(&f.form_path(), &json!({"consentRequired": true}))
        .await
        .check_ok();
    check_consent_changed(&send(&f, &without).await);
    assert_eq!(cards(&f).await.len(), 1, "nothing more was stored");
    f.ts.teardown().await;
}

#[tokio::test]
async fn only_the_board_s_admins_read_what_a_card_agreed_to_and_it_outlives_its_form() {
    let f = fixture().await;
    send(&f, &idea(&agreed())).await.check_ok();
    let [card] = &cards(&f).await[..] else {
        panic!("one card");
    };
    let path = consent_of(&f, card);
    f.ts.client2
        .post(
            &format!("{TEST_WS}/containers/{}/join", f.board.id),
            &json!({}),
        )
        .await
        .check_ok();
    f.ts.client2.get(&path).await.check_forbidden();
    f.ts.anonymous().get(&path).await.check_unauthorized();
    let other =
        f.ts.create_board(
            crate::common::TEST_WORKSPACE_ID,
            fvoci_model::ContainerVisibility::Open,
        )
        .await;
    f.ts.client
        .get(&format!(
            "{TEST_WS}/boards/{}/cards/{card}/form-consent",
            other.id
        ))
        .await
        .check_not_found();

    trash_card(&f.ts.client, &f.board.id, card)
        .await
        .check_no_content();
    f.ts.client.get(&path).await.check_not_found();
    restore_card(&f.ts.client, &f.board.id, card)
        .await
        .check_ok();
    f.ts.client.delete(&f.form_path()).await.check_no_content();
    let record: Value = f.ts.client.get(&path).await.ok_json();
    assert_eq!(
        record.get("formId"),
        None,
        "the form is gone: no form is named"
    );
    assert_eq!(record["consentText"], json!("I agree to be contacted."));
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_choice_the_board_no_longer_offers_is_refused_under_its_question() {
    let f = fixture().await;
    f.ts.client
        .patch(
            &format!("{TEST_WS}/containers/{}", f.board.id),
            &json!({"updatedCardProperties": [select("kind", &["defect", "idea"])]}),
        )
        .await
        .check_ok();
    let stale = json!({"title": "Broken", "values": {"kind": "bug"},
        "consentAccepted": true, "consentDigest": agreed()});
    let refused = send(&f, &stale).await;
    refused.check_bad_request();
    assert_eq!(refused.refused_places(), ["/values/kind"]);
    assert_eq!(
        refused.value()["errors"][0]["reason"],
        json!("unknown_option")
    );
    assert_eq!(cards(&f).await, Vec::<String>::new(), "nothing was stored");
    let mut chosen_again = stale;
    chosen_again["values"]["kind"] = json!("defect");
    send(&f, &chosen_again).await.check_ok();
    f.ts.teardown().await;
}
