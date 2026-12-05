//! The intake forms of a board: its admins make, change, give a new token to and delete
//! them; whoever holds a form's address reads what it asks and nothing else of the
//! board, and every address that takes no cards answers as one that is not there.

use fvoci_model::{Container, UserWorkspace};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::common::TEST_WS;
use crate::common::{ApiResponse, Setup, TEST_WORKSPACE_ID, TestServer};

/// A board of the first user, open to the workspace, with what a form asks and what it
/// sets unasked, and its first form.
pub(crate) struct Fixture {
    pub(crate) ts: TestServer,
    pub(crate) board: Container,
    /// The form as its admin reads it.
    pub(crate) form: Value,
}

impl Fixture {
    /// The path of the board's forms.
    pub(crate) fn forms(&self) -> String {
        format!("{TEST_WS}/boards/{}/forms", self.board.id)
    }

    /// The path of the form.
    pub(crate) fn form_path(&self) -> String {
        format!(
            "{}/{}",
            self.forms(),
            self.form["id"].as_str().expect("an id")
        )
    }

    /// The form's token.
    pub(crate) fn token(&self) -> String {
        self.form["token"].as_str().expect("a token").to_owned()
    }

    /// The form's address, as the API has it.
    pub(crate) fn address(&self) -> String {
        format!("/forms/{}", self.token())
    }
}

pub(crate) fn select(id: &str, options: &[&str]) -> Value {
    let options: Vec<Value> = options
        .iter()
        .map(|option| json!({"id": option, "label": option.to_uppercase()}))
        .collect();
    json!({"id": id, "name": id, "type": "select", "options": options})
}

/// What the fixture's form is made with.
pub(crate) fn settings() -> Value {
    json!({
        "title": "Report a problem",
        "description": "Tell us what happened.",
        "fields": [
            {"propertyId": "kind", "label": "", "helpText": "", "required": true},
            {"propertyId": "steps", "label": "Steps", "helpText": "How", "required": true,
             "showWhen": {"propertyId": "kind", "equalsOptionId": "bug"}},
            {"propertyId": "urgent", "label": "", "helpText": "", "required": false},
            {"propertyId": "mail", "label": "", "helpText": "", "required": true,
             "showWhen": {"propertyId": "urgent", "equalsOptionId": "true"}},
        ],
        "defaultProperties": {"source": "web-intake"},
        "consentRequired": true,
        "consentText": "I agree to be contacted.",
        "thankYouMessage": "Thanks, we read every one.",
        "randomAssignment": {
            "propertyId": "cohort", "optionIds": ["group-a", "group-b"], "strategy": "balanced",
        },
    })
}

/// The digest of the consent text of the fixture's form: what a submission sends back,
/// agreeing to it.
pub(crate) fn agreed() -> String {
    fvoci_model::consent_digest("I agree to be contacted.")
}

pub(crate) async fn fixture() -> Fixture {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let board: Container = ts
        .client
        .post(
            &format!("{TEST_WS}/boards"),
            &json!({
                "workspaceId": TEST_WORKSPACE_ID,
                "visibility": "open",
                "title": "Secret board title",
                "cardProperties": [
                    select("kind", &["bug", "idea"]),
                    {"id": "steps", "name": "Steps", "type": "text", "options": []},
                    {"id": "urgent", "name": "Urgent", "type": "checkbox", "options": []},
                    {"id": "mail", "name": "Mail", "type": "email", "options": []},
                    select("source", &["web-intake", "paper"]),
                    select("cohort", &["group-a", "group-b"]),
                    {"id": "owner", "name": "Owner", "type": "person", "options": []},
                ],
            }),
        )
        .await
        .created_json();
    let path = format!("{TEST_WS}/boards/{}/forms", board.id);
    let form: Value = ts.client.post(&path, &settings()).await.created_json();
    Fixture { ts, board, form }
}

/// What a request answers, without what tells it from another of its kind: its status,
/// title, detail and reason.
pub(crate) fn told(response: &ApiResponse) -> (StatusCode, Value) {
    let value = response.value();
    let said = json!([value["title"], value["detail"], value["reason"]]);
    (response.status, said)
}

#[tokio::test]
async fn an_admin_makes_changes_rotates_and_deletes_a_form() {
    let f = fixture().await;
    let me = f.ts.client.me().await;
    assert_eq!(f.form["title"], json!("Report a problem"));
    assert_eq!(f.form["enabled"], json!(true), "it takes cards unless told");
    assert_eq!(f.form["createdBy"], json!(me.id));
    assert_eq!(f.form["submissionCount"], json!(0));
    assert!(f.token().len() >= 32, "an unguessable token: {}", f.token());
    let listed: Vec<Value> = f.ts.client.get(&f.forms()).await.ok_json();
    assert_eq!(listed, std::slice::from_ref(&f.form));

    let changed: Value =
        f.ts.client
            .patch(
                &f.form_path(),
                &json!({"title": "Report it", "randomAssignment": null}),
            )
            .await
            .ok_json();
    assert_eq!(changed["title"], json!("Report it"));
    assert_eq!(changed["randomAssignment"], Value::Null, "taken away");
    assert_eq!(changed["fields"], f.form["fields"], "the rest is kept");

    let rotated: Value =
        f.ts.client
            .post_empty(&format!("{}/rotate-token", f.form_path()))
            .await
            .ok_json();
    assert_ne!(rotated["token"], f.form["token"], "a new token");
    let anonymous = f.ts.anonymous();
    anonymous.get(&f.address()).await.check_not_found();
    let new_address = format!("/forms/{}", rotated["token"].as_str().expect("a token"));
    anonymous.get(&new_address).await.check_ok();

    f.ts.client.delete(&f.form_path()).await.check_no_content();
    f.ts.client.delete(&f.form_path()).await.check_not_found();
    anonymous.get(&new_address).await.check_not_found();
    let listed: Vec<Value> = f.ts.client.get(&f.forms()).await.ok_json();
    assert_eq!(listed, Vec::<Value>::new());
    f.ts.teardown().await;
}

#[tokio::test]
async fn only_the_admins_of_the_board_manage_its_forms() {
    let f = fixture().await;
    f.ts.client2
        .post(
            &format!("{TEST_WS}/containers/{}/join", f.board.id),
            &json!({}),
        )
        .await
        .check_ok();
    let editor = &f.ts.client2;
    editor.get(&f.forms()).await.check_forbidden();
    editor.post(&f.forms(), &settings()).await.check_forbidden();
    editor
        .patch(&f.form_path(), &json!({"enabled": false}))
        .await
        .check_forbidden();
    editor.delete(&f.form_path()).await.check_forbidden();
    let anonymous = f.ts.anonymous();
    anonymous.get(&f.forms()).await.check_unauthorized();
    let other_board = format!("{TEST_WS}/boards/{}/forms", fvoci_model::new_id());
    f.ts.client.get(&other_board).await.check_not_found();
    f.ts.teardown().await;
}

#[tokio::test]
async fn settings_that_do_not_fit_the_board_are_refused_where_they_are_wrong() {
    let f = fixture().await;
    let mut asks_a_person = settings();
    asks_a_person["fields"][0] = json!({"propertyId": "owner"});
    let refused = f.ts.client.post(&f.forms(), &asks_a_person).await;
    refused.check_bad_request();
    // The steps waited for the kind, which is no longer asked before them.
    assert_eq!(
        refused.refused_places(),
        ["/fields/0/propertyId", "/fields/1/showWhen"]
    );

    let mut later_condition = settings();
    later_condition["fields"][0]["showWhen"] =
        json!({"propertyId": "urgent", "equalsOptionId": "true"});
    let refused = f.ts.client.post(&f.forms(), &later_condition).await;
    refused.check_bad_request();
    assert_eq!(refused.refused_at(), "/fields/0/showWhen");

    let unknown =
        f.ts.client
            .post(&f.forms(), &json!({"title": "x", "token": "mine"}))
            .await;
    unknown.check_bad_request();
    f.ts.teardown().await;
}

#[tokio::test]
async fn whoever_holds_the_address_reads_what_the_form_asks_and_nothing_else() {
    let f = fixture().await;
    let me = f.ts.client.me().await;
    let workspaces: Vec<UserWorkspace> = f.ts.client.get("/users/me/workspaces").await.ok_json();
    let org_id = &workspaces[0].org_id;
    let response = f.ts.anonymous().get(&f.address()).await;
    response.check_ok();
    let form = response.value();
    let mut members: Vec<&str> = form
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "consentDigest",
            "consentRequired",
            "consentText",
            "description",
            "fields",
            "submitLabel",
            "thankYouMessage",
            "title",
            "titleFieldLabel",
        ]
    );
    let fields: Vec<&str> = form["fields"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|field| field["propertyId"].as_str())
        .collect();
    assert_eq!(fields, ["kind", "steps", "urgent", "mail"]);
    assert_eq!(
        form["consentDigest"],
        json!(agreed()),
        "the words, by their digest"
    );
    assert_eq!(
        form["fields"][0]["label"],
        json!("kind"),
        "the property's name"
    );
    assert_eq!(form["fields"][0]["type"], json!("select"));
    let text = response.text();
    for hidden in [
        f.board.id.as_str(),
        TEST_WORKSPACE_ID,
        org_id.as_str(),
        me.id.as_str(),
        "Secret board title",
        "web-intake",
        "source",
        "cohort",
        "group-a",
        "submissionCount",
        "assignmentCounts",
        "createdBy",
        f.form["id"].as_str().expect("an id"),
    ] {
        assert!(!text.contains(hidden), "{hidden} is not told: {text}");
    }
    f.ts.teardown().await;
}

#[tokio::test]
async fn every_address_that_takes_no_cards_answers_alike() {
    let f = fixture().await;
    let anonymous = f.ts.anonymous();
    let nothing = told(
        &anonymous
            .get("/forms/nothing-at-all-is-behind-this-token")
            .await,
    );
    assert_eq!(nothing.0, StatusCode::NOT_FOUND);
    let submit = format!("{}/submit", f.address());

    f.ts.client
        .patch(&f.form_path(), &json!({"enabled": false}))
        .await
        .check_ok();
    assert_eq!(
        told(&anonymous.get(&f.address()).await),
        nothing,
        "turned off"
    );
    let sent = anonymous.post(&submit, &json!({"title": "x"})).await;
    assert_eq!(told(&sent), nothing, "takes nothing either");
    f.ts.client
        .patch(&f.form_path(), &json!({"enabled": true}))
        .await
        .check_ok();
    anonymous.get(&f.address()).await.check_ok();

    let workspaces: Vec<UserWorkspace> = f.ts.client.get("/users/me/workspaces").await.ok_json();
    let org = format!("/org/{}", workspaces[0].org_id);
    f.ts.client
        .patch(&org, &json!({"publicLinks": false}))
        .await
        .check_ok();
    assert_eq!(
        told(&anonymous.get(&f.address()).await),
        nothing,
        "policy off"
    );
    let enabling = f.ts.client.post(&f.forms(), &settings()).await;
    enabling.check_forbidden();
    assert_eq!(enabling.value()["reason"], json!("public_links_off"));
    let mut off = settings();
    off["enabled"] = json!(false);
    f.ts.client.post(&f.forms(), &off).await.check_created();
    f.ts.client
        .patch(&org, &json!({"publicLinks": true}))
        .await
        .check_ok();
    anonymous.get(&f.address()).await.check_ok();

    f.ts.client
        .delete(&format!("{TEST_WS}/containers/{}", f.board.id))
        .await
        .check_no_content();
    assert_eq!(
        told(&anonymous.get(&f.address()).await),
        nothing,
        "in the trash"
    );
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_server_without_public_links_opens_no_form_and_makes_none_that_takes_cards() {
    let ts = Setup::native().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Open)
        .await;
    let forms = format!("{TEST_WS}/boards/{}/forms", board.id);
    let refused = ts.client.post(&forms, &json!({"title": "Ask"})).await;
    refused.check_forbidden();
    assert_eq!(refused.value()["reason"], json!("sharing_disabled"));
    let off: Value = ts
        .client
        .post(&forms, &json!({"title": "Ask", "enabled": false}))
        .await
        .created_json();
    let token = off["token"].as_str().expect("a token");
    ts.anonymous()
        .get(&format!("/forms/{token}"))
        .await
        .check_not_found();
    ts.teardown().await;
}

#[tokio::test]
async fn a_board_of_the_own_space_has_no_forms() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let own = crate::own_space::own_workspace(&ts.client).await;
    let board = ts
        .create_board(&own.id, fvoci_model::ContainerVisibility::Private)
        .await;
    let forms = format!("/w/{}/boards/{}/forms", own.id, board.id);
    ts.client.get(&forms).await.check_not_found();
    ts.client
        .post(&forms, &json!({"title": "Ask"}))
        .await
        .check_not_found();
    ts.teardown().await;
}

#[tokio::test]
async fn a_board_template_has_no_forms() {
    let f = fixture().await;
    let template: Container =
        f.ts.client
            .post(
                &format!("{TEST_WS}/boards"),
                &json!({"workspaceId": TEST_WORKSPACE_ID, "visibility": "open",
                    "title": "A template", "isTemplate": true}),
            )
            .await
            .created_json();
    assert!(template.is_template, "a template");
    let forms = format!("{TEST_WS}/boards/{}/forms", template.id);
    f.ts.client.get(&forms).await.check_not_found();
    f.ts.client
        .post(&forms, &json!({"title": "Ask", "enabled": false}))
        .await
        .check_not_found();
    let id = f.form["id"].as_str().expect("an id");
    f.ts.client
        .patch(&format!("{forms}/{id}"), &json!({"enabled": false}))
        .await
        .check_not_found();
    f.ts.teardown().await;
}

#[tokio::test]
async fn a_form_naming_what_its_board_no_longer_has_is_turned_off_and_edited() {
    let f = fixture().await;
    // The option a question waits for, the property of the value set unasked and the
    // one drawn go from the board.
    f.ts.client
        .patch(
            &format!("{TEST_WS}/containers/{}", f.board.id),
            &json!({"updatedCardProperties": [select("kind", &["idea"])],
                "deletedCardProperties": ["source", "cohort"]}),
        )
        .await
        .check_ok();
    let off: Value =
        f.ts.client
            .patch(&f.form_path(), &json!({"enabled": false}))
            .await
            .ok_json();
    assert_eq!(off["enabled"], json!(false));
    assert_eq!(off["fields"], f.form["fields"], "kept as it was");
    let anonymous = f.ts.anonymous();
    anonymous.get(&f.address()).await.check_not_found();
    f.ts.client
        .patch(&f.form_path(), &json!({"enabled": true}))
        .await
        .check_ok();
    // As stored, the address asks what the board still has, and takes a card.
    let read: Value = anonymous.get(&f.address()).await.ok_json();
    let asked: Vec<&str> = read["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .filter_map(|field| field["propertyId"].as_str())
        .collect();
    assert_eq!(asked, ["kind", "urgent", "mail"]);
    let idea = json!({"title": "An idea", "values": {"kind": "idea"},
        "consentAccepted": true, "consentDigest": agreed()});
    anonymous
        .post(&format!("{}/submit", f.address()), &idea)
        .await
        .check_ok();
    // What still names what went is refused where it does.
    let stale =
        f.ts.client
            .patch(
                &f.form_path(),
                &json!({"defaultProperties": {"source": "paper"}}),
            )
            .await;
    stale.check_bad_request();
    assert_eq!(stale.refused_at(), "/defaultProperties/source");
    // What the editor sends once it took away what went is taken.
    let mut edited = settings();
    edited["fields"][1]
        .as_object_mut()
        .expect("a field")
        .remove("showWhen");
    edited["defaultProperties"] = json!({});
    edited["randomAssignment"] = Value::Null;
    let saved: Value = f.ts.client.patch(&f.form_path(), &edited).await.ok_json();
    assert_eq!(saved["fields"][1].get("showWhen"), None);
    assert_eq!(saved["randomAssignment"], Value::Null);
    assert_eq!(saved["enabled"], json!(true), "left as it was");
    f.ts.teardown().await;
}
