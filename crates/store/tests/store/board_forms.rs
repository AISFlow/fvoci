//! The intake forms of boards: what the admins set is checked against the board as it
//! is held, an address opens a form only while it takes cards in a shared organization
//! with public links on, and a card a form sends is stored with the form's count in one
//! transaction, made by nobody, with the option its assignment draws.

use std::collections::BTreeMap;

use fvoci_model::{
    AssignmentStrategy, Block, BoardForm, BoardFormPatch, BoardFormSettings,
    CardPropertyDefinition, Container, ContainerPatch, ContainerVisibility, FormField,
    FormSubmission, PropertyColor, PropertyOption, PropertyType, RandomAssignment, new_id,
};
use fvoci_store::{FormCard, OpenForm, Store, StoreError};
use serde_json::json;

use crate::common::{self, TestStore};

fn select(id: &str, options: &[&str]) -> CardPropertyDefinition {
    let mut definition = CardPropertyDefinition::new(id, id, PropertyType::Select);
    definition.options = options
        .iter()
        .map(|option| PropertyOption::new(*option, *option, PropertyColor::Default))
        .collect();
    definition
}

/// A board of the test's organization with a question, a group and someone to name.
async fn board(test: &TestStore, user_id: &str) -> String {
    let mut board = Container {
        id: new_id(),
        workspace_id: test.workspace_id.clone(),
        visibility: ContainerVisibility::Open,
        created_by: user_id.to_owned(),
        title: "Intake".to_owned(),
        card_properties: vec![
            select("kind", &["bug", "idea"]),
            select("cohort", &["a", "b"]),
            CardPropertyDefinition::new("owner", "Owner", PropertyType::Person),
        ],
        ..Container::default()
    };
    common::works_in(test, &test.workspace_id, user_id).await;
    test.insert_container(&mut board, user_id)
        .await
        .expect("the board is stored");
    board.id
}

fn form(board_id: &str, user_id: &str, token: &str) -> BoardForm {
    BoardForm {
        id: new_id(),
        board_id: board_id.to_owned(),
        token: token.to_owned(),
        settings: BoardFormSettings {
            title: "Tell us".to_owned(),
            fields: vec![FormField {
                property_id: "kind".to_owned(),
                required: true,
                ..FormField::default()
            }],
            random_assignment: Some(RandomAssignment {
                property_id: "cohort".to_owned(),
                option_ids: vec!["a".to_owned(), "b".to_owned()],
                strategy: AssignmentStrategy::Balanced,
            }),
            ..BoardFormSettings::default()
        },
        assignment_counts: BTreeMap::new(),
        submission_count: 0,
        created_by: user_id.to_owned(),
        created_at: 1_700_000_000_000,
        updated_at: 1_700_000_000_000,
    }
}

fn token(seed: char) -> String {
    std::iter::repeat_n(seed, 43).collect()
}

/// What is sent: a title and the kind `kind`, without consent.
fn sent(kind: &str) -> FormSubmission {
    FormSubmission {
        title: "It broke".to_owned(),
        values: json!({"kind": kind})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ..FormSubmission::default()
    }
}

/// What is sent, consent given.
fn consenting(kind: &str) -> FormSubmission {
    FormSubmission {
        consent_accepted: true,
        ..sent(kind)
    }
}

/// A form of the board, which asks nothing but the title of a card.
pub(crate) async fn a_form_of(store: &Store, board_id: &str, user_id: &str) {
    let mut asks_little = form(board_id, user_id, &new_id().repeat(2));
    asks_little.settings.fields.clear();
    asks_little.settings.random_assignment = None;
    store
        .create_board_form(&asks_little)
        .await
        .expect("the form is made");
}

async fn submit(
    store: &Store,
    form: &BoardForm,
    token: &str,
    roll: u64,
) -> Result<Block, StoreError> {
    let opened = OpenForm {
        org_id: String::new(),
        form_id: form.id.clone(),
        container_id: form.board_id.clone(),
    };
    send(store, &opened, token, &sent("bug"), roll).await
}

/// Sends `submission` to the form an address opened, under `token`.
async fn send(
    store: &Store,
    opened: &OpenForm,
    token: &str,
    submission: &FormSubmission,
    roll: u64,
) -> Result<Block, StoreError> {
    store
        .submit_board_form(FormCard {
            form_id: &opened.form_id,
            container_id: &opened.container_id,
            token,
            submission,
            card_id: &new_id(),
            at: 1_700_000_000_000,
            rolls: std::iter::repeat(roll),
        })
        .await
        .map(|taken| taken.card)
}

/// The members a refusal names.
fn refused_at(error: &StoreError) -> Vec<String> {
    match error {
        StoreError::Refused(refused) => refused
            .iter()
            .map(|refusal| refusal.pointer.clone())
            .collect(),
        other => panic!("not refused: {other:?}"),
    }
}

#[tokio::test]
async fn a_form_is_made_changed_given_a_new_token_and_deleted() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&form(&board_id, &admin, &token('a')))
        .await
        .expect("the form is made");
    assert_eq!(made.settings.title, "Tell us");
    assert_eq!(made.created_by, admin);
    assert_eq!(
        test.board_forms(&board_id).await.expect("listed"),
        std::slice::from_ref(&made)
    );

    let patch = BoardFormPatch {
        title: Some("Tell us more".to_owned()),
        random_assignment: Some(None),
        ..BoardFormPatch::default()
    };
    let changed = test
        .update_board_form(&board_id, &made.id, patch)
        .await
        .expect("the form is changed");
    assert_eq!(changed.settings.title, "Tell us more");
    assert_eq!(changed.settings.random_assignment, None);
    assert_eq!(changed.settings.fields, made.settings.fields, "kept");
    assert!(changed.updated_at >= made.updated_at);

    let rotated = test
        .set_board_form_token(&board_id, &made.id, &token('b'))
        .await
        .expect("a new token");
    assert_eq!(rotated.token, token('b'));
    assert_eq!(test.open_board_form(&token('a')).await.expect("read"), None);
    assert!(
        test.open_board_form(&token('b'))
            .await
            .expect("read")
            .is_some()
    );

    test.delete_board_form(&board_id, &made.id)
        .await
        .expect("deleted");
    assert_eq!(
        test.board_forms(&board_id).await.expect("listed"),
        Vec::new()
    );
    let again = test.delete_board_form(&board_id, &made.id).await;
    assert!(again.expect_err("gone").is_not_found());
    test.teardown().await;
}

#[tokio::test]
async fn settings_that_do_not_fit_the_board_are_refused() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let mut asks_a_person = form(&board_id, &admin, &token('c'));
    asks_a_person.settings.fields.push(FormField {
        property_id: "owner".to_owned(),
        ..FormField::default()
    });
    let error = test
        .create_board_form(&asks_a_person)
        .await
        .expect_err("a person is not asked for");
    assert!(matches!(error, StoreError::Refused(_)), "{error:?}");
    let error = test
        .create_board_form(&form(&new_id(), &admin, &token('d')))
        .await
        .expect_err("no such board");
    assert!(error.is_not_found(), "{error:?}");
    test.teardown().await;
}

#[tokio::test]
async fn a_submission_is_stored_with_its_count_and_drawn_group_by_nobody() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&form(&board_id, &admin, &token('e')))
        .await
        .expect("the form is made");
    let opened = test
        .open_board_form(&token('e'))
        .await
        .expect("read")
        .expect("the address opens the form");
    assert_eq!(
        (
            opened.org_id.as_str(),
            opened.form_id.as_str(),
            opened.container_id.as_str()
        ),
        (test.org_id.as_str(), made.id.as_str(), board_id.as_str())
    );

    let mut groups = Vec::new();
    for roll in [0, 0, 1, 1] {
        let stored = submit(&test, &made, &token('e'), roll)
            .await
            .expect("taken");
        assert_eq!(stored.created_by, "", "made by nobody");
        assert_eq!(stored.title, "It broke");
        let values = stored.fields["properties"].clone();
        groups.push(values["cohort"].as_str().expect("a group").to_owned());
    }
    let mut sorted = groups.clone();
    sorted.sort();
    assert_eq!(sorted, ["a", "a", "b", "b"], "balanced: {groups:?}");
    let counted = test
        .board_form(&board_id, &made.id)
        .await
        .expect("read")
        .expect("there");
    assert_eq!(counted.submission_count, 4);
    assert_eq!(
        counted.assignment_counts,
        BTreeMap::from([("a".to_owned(), 2), ("b".to_owned(), 2)])
    );

    let wrong = submit(&test, &made, &token('z'), 0).await;
    assert!(wrong.expect_err("another token").is_not_found());
    let patch = BoardFormPatch {
        enabled: Some(false),
        ..BoardFormPatch::default()
    };
    test.update_board_form(&board_id, &made.id, patch)
        .await
        .expect("turned off");
    let off = submit(&test, &made, &token('e'), 0).await;
    assert!(off.expect_err("turned off").is_not_found());
    assert_eq!(test.open_board_form(&token('e')).await.expect("read"), None);
    let cards = test
        .get_blocks(&fvoci_store::BlockFilter::container(&board_id))
        .await
        .expect("read");
    assert_eq!(cards.len(), 4, "nothing stored for what was refused");
    test.teardown().await;
}

#[tokio::test]
async fn a_form_naming_what_its_board_no_longer_has_is_turned_off_and_changed() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&form(&board_id, &admin, &token('i')))
        .await
        .expect("the form is made");
    // The property the form asks for goes, and so does an option it draws.
    let narrowed = ContainerPatch {
        deleted_card_properties: vec!["kind".to_owned()],
        updated_card_properties: vec![select("cohort", &["b"])],
        ..ContainerPatch::default()
    };
    test.patch_container(&board_id, &narrowed, &admin)
        .await
        .expect("the board's properties change");
    for enabled in [false, true] {
        let turned = BoardFormPatch {
            enabled: Some(enabled),
            ..BoardFormPatch::default()
        };
        let turned = test
            .update_board_form(&board_id, &made.id, turned)
            .await
            .expect("turning a form on or off is never refused");
        assert_eq!(turned.settings.enabled, enabled);
        assert_eq!(turned.settings.fields, made.settings.fields, "as it was");
    }
    let renamed = BoardFormPatch {
        title: Some("Tell us again".to_owned()),
        ..BoardFormPatch::default()
    };
    let renamed = test
        .update_board_form(&board_id, &made.id, renamed)
        .await
        .expect("a change of what still fits is taken");
    assert_eq!(renamed.settings.fields, Vec::new(), "what is gone goes");
    assert_eq!(
        renamed
            .settings
            .random_assignment
            .map(|drawn| drawn.option_ids),
        Some(vec!["b".to_owned()])
    );
    let stale = BoardFormPatch {
        fields: Some(made.settings.fields.clone()),
        ..BoardFormPatch::default()
    };
    let error = test
        .update_board_form(&board_id, &made.id, stale)
        .await
        .expect_err("what it sends is checked");
    assert_eq!(refused_at(&error), ["/fields/0/propertyId"]);
    test.teardown().await;
}

#[tokio::test]
async fn a_submission_is_checked_against_the_form_and_policy_as_they_are_when_it_is_stored() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&form(&board_id, &admin, &token('j')))
        .await
        .expect("the form is made");
    // The address is read first, as a request does before it sends anything.
    let opened = test
        .open_board_form(&token('j'))
        .await
        .expect("read")
        .expect("the address opens the form");
    let consent = BoardFormPatch {
        consent_required: Some(true),
        consent_text: Some("I agree".to_owned()),
        ..BoardFormPatch::default()
    };
    test.update_board_form(&board_id, &made.id, consent)
        .await
        .expect("consent is asked for from now on");
    let error = send(&test, &opened, &token('j'), &sent("bug"), 0)
        .await
        .expect_err("refused without consent");
    assert_eq!(refused_at(&error), ["/consentAccepted"]);
    send(&test, &opened, &token('j'), &consenting("bug"), 0)
        .await
        .expect("taken with consent");
    let narrowed = ContainerPatch {
        updated_card_properties: vec![select("kind", &["idea"])],
        ..ContainerPatch::default()
    };
    test.patch_container(&board_id, &narrowed, &admin)
        .await
        .expect("an option goes");
    let error = send(&test, &opened, &token('j'), &consenting("bug"), 0)
        .await
        .expect_err("an option the board no longer has");
    assert_eq!(refused_at(&error), ["/values/kind"]);
    let off = format!(
        "UPDATE organizations SET public_links = false WHERE id = '{}'",
        test.org_id
    );
    common::execute_raw(&test.database_connection(), &off).await;
    let error = send(&test, &opened, &token('j'), &consenting("idea"), 0)
        .await
        .expect_err("public links are off");
    assert!(error.is_not_found(), "{error:?}");
    let cards = test
        .get_blocks(&fvoci_store::BlockFilter::container(&board_id))
        .await
        .expect("read");
    assert_eq!(cards.len(), 1, "nothing stored for what was refused");
    test.teardown().await;
}

#[tokio::test]
async fn an_address_opens_nothing_once_public_links_are_off_or_the_board_is_gone() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    test.create_board_form(&form(&board_id, &admin, &token('f')))
        .await
        .expect("the form is made");
    assert!(
        test.open_board_form(&token('f'))
            .await
            .expect("read")
            .is_some()
    );
    assert_eq!(test.open_board_form("").await.expect("read"), None);

    let off = format!(
        "UPDATE organizations SET public_links = false WHERE id = '{}'",
        test.org_id
    );
    common::execute_raw(&test.database_connection(), &off).await;
    assert_eq!(test.open_board_form(&token('f')).await.expect("read"), None);
    let on = format!(
        "UPDATE organizations SET public_links = true WHERE id = '{}'",
        test.org_id
    );
    common::execute_raw(&test.database_connection(), &on).await;
    assert!(
        test.open_board_form(&token('f'))
            .await
            .expect("read")
            .is_some()
    );

    test.delete_container(&board_id, &admin)
        .await
        .expect("the board goes to the trash");
    assert_eq!(test.open_board_form(&token('f')).await.expect("read"), None);
    let left = test
        .system()
        .texts_unchecked("SELECT CAST(id AS TEXT) FROM board_forms")
        .await
        .expect("read");
    assert!(left.is_empty(), "the form went with its board: {left:?}");
    test.teardown().await;
}

#[tokio::test]
async fn the_forms_of_one_organization_are_not_another_s_and_no_own_space_has_one() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&form(&board_id, &admin, &token('g')))
        .await
        .expect("the form is made");
    let (other_org, _) = common::organization(&test, "Other").await;
    let other = test.for_org(&other_org).expect("an identifier");
    assert_eq!(
        other.board_forms(&board_id).await.expect("read"),
        Vec::new()
    );
    assert_eq!(
        other.board_form(&board_id, &made.id).await.expect("read"),
        None
    );
    let error = other
        .delete_board_form(&board_id, &made.id)
        .await
        .expect_err("not there for another organization");
    assert!(error.is_not_found(), "{error:?}");

    let (own, own_workspace) = common::in_own_space(&test, &admin).await;
    let mut own_board = Container {
        id: new_id(),
        workspace_id: own_workspace,
        created_by: admin.clone(),
        title: "Mine".to_owned(),
        card_properties: vec![select("kind", &["bug"])],
        ..Container::default()
    };
    own.insert_container(&mut own_board, &admin)
        .await
        .expect("a board of the own space");
    let mut in_own = form(&own_board.id, &admin, &token('h'));
    in_own.settings.random_assignment = None;
    let error = own
        .create_board_form(&in_own)
        .await
        .expect_err("no own space takes cards from outside");
    assert!(matches!(error, StoreError::Database(_)), "{error:?}");
    test.teardown().await;
}
