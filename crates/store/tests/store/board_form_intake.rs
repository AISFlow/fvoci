//! A card sent through an intake form, as the store takes it: checked against the form
//! and the organization's policy as they are when it is stored, with consent taken only
//! to the words the form has then and kept with the card; and the order in which a card
//! and a change of the organization's policy wait for each other, met at a gate.

use fvoci_model::{
    BoardForm, BoardFormPatch, BoardFormSettings, ContainerPatch, FormSubmission,
    OrganizationPatch, consent_digest, new_id,
};
use fvoci_store::StoreError;

use crate::board_forms::{board, form, refused_at, select, send, sent, token};
use crate::common::{self, TestStore};
use crate::lock_gate::{Gate, ended};

/// The form `form` makes, asking for consent to "I agree".
fn asking_consent(board_id: &str, user_id: &str, token: &str) -> BoardForm {
    let made = form(board_id, user_id, token);
    BoardForm {
        settings: BoardFormSettings {
            consent_required: true,
            consent_text: "I agree".to_owned(),
            ..made.settings
        },
        ..made
    }
}

/// What is sent, consent given to "I agree".
fn consenting(kind: &str) -> FormSubmission {
    FormSubmission {
        consent_accepted: true,
        consent_digest: Some(consent_digest("I agree")),
        ..sent(kind)
    }
}

#[tokio::test]
async fn the_address_of_a_form_is_read_with_the_organization_it_sends_cards_to() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    test.create_board_form(&form(&board_id, &admin, &token('o')))
        .await
        .expect("the form is made");
    let opened = test
        .open_board_form(&token('o'))
        .await
        .expect("read")
        .expect("the address opens the form");
    let (org_id, _) = test
        .public_board_form(&token('o'))
        .await
        .expect("read")
        .expect("the address reads the form");
    assert_eq!(org_id, opened.org_id, "the organization a card is sent to");
    let none = test.public_board_form(&token('x')).await.expect("read");
    assert!(none.is_none(), "another token reads nothing");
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
        .expect_err("refused: consent is asked for where it was not when the form was read");
    assert!(matches!(error, StoreError::ConsentChanged(_)), "{error:?}");
    let not_given = FormSubmission {
        consent_accepted: false,
        ..consenting("bug")
    };
    let error = send(&test, &opened, &token('j'), &not_given, 0)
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

/// Each column of the line of what a card was sent agreeing to, set to another value.
fn rewrites() -> [String; 4] {
    [
        "consent_text = 'Other words'".to_owned(),
        format!("consent_digest = '{}'", consent_digest("Other words")),
        "accepted_at = now()".to_owned(),
        format!("card_id = '{}'", new_id()),
    ]
}

/// Each of `rewrites` (what follows `SET`) of the line of what the card `card_id` was
/// sent agreeing to: refused, by the trigger that keeps the line as it was stored.
async fn refuses(test: &TestStore, card_id: &str, rewrites: &[String]) {
    for set in rewrites {
        let rewrite = format!("UPDATE board_form_consents SET {set} WHERE card_id = '{card_id}'");
        let error = test
            .execute_unchecked(&rewrite)
            .await
            .expect_err("what a card agreed to is not rewritten")
            .to_string();
        assert!(
            error.contains("what a card was sent agreeing to is not changed"),
            "{set}: {error}"
        );
    }
}

/// How many cards the board holds, how many the form counts as its own, and how many
/// lines of what a card was sent agreeing to the organization keeps.
async fn taken(test: &TestStore, board_id: &str, form_id: &str) -> (usize, u64, i64) {
    let cards = test
        .get_blocks(&fvoci_store::BlockFilter::container(board_id))
        .await
        .expect("read");
    let counted = test
        .board_form(board_id, form_id)
        .await
        .expect("read")
        .expect("the form is there")
        .submission_count;
    let consents = test.count_rows("board_form_consents").await.expect("read");
    (cards.len(), counted, consents)
}

#[tokio::test]
async fn a_card_keeps_the_words_it_was_sent_agreeing_to_and_other_words_are_refused() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&asking_consent(&board_id, &admin, &token('c')))
        .await
        .expect("the form is made");
    let opened = test
        .open_board_form(&token('c'))
        .await
        .expect("read")
        .expect("the address opens the form");
    let card = send(&test, &opened, &token('c'), &consenting("bug"), 0)
        .await
        .expect("taken with consent to the words the form has");
    let kept = test
        .board_form_consent(&board_id, &card.id)
        .await
        .expect("read")
        .expect("what the card was sent agreeing to");
    assert_eq!(kept.card_id, card.id);
    assert_eq!(kept.form_id.as_deref(), Some(made.id.as_str()));
    assert_eq!(kept.consent_text, "I agree");
    assert_eq!(kept.consent_digest, consent_digest("I agree"));
    assert_eq!(kept.accepted_at, 1_700_000_000_000);

    let reworded = BoardFormPatch {
        consent_text: Some("I agree, and you may keep my answers".to_owned()),
        ..BoardFormPatch::default()
    };
    test.update_board_form(&board_id, &made.id, reworded)
        .await
        .expect("the words change");
    for stale in [
        consenting("bug"),
        FormSubmission {
            consent_digest: None,
            ..consenting("bug")
        },
    ] {
        let error = send(&test, &opened, &token('c'), &stale, 0)
            .await
            .expect_err("consent to other words, or to none");
        assert!(matches!(error, StoreError::ConsentChanged(_)), "{error:?}");
    }
    assert_eq!(
        taken(&test, &board_id, &made.id).await,
        (1, 1, 1),
        "nothing written"
    );
    assert_eq!(
        test.board_form_consent(&board_id, &card.id)
            .await
            .expect("read")
            .map(|kept| kept.consent_text),
        Some("I agree".to_owned()),
        "the words agreed to stay what they were"
    );
    // Emptied while the form is there, alone or with the words: only the form's
    // deletion empties it.
    let while_the_form_is_there = [
        format!("form_id = '{}'", new_id()),
        "form_id = NULL".to_owned(),
        "consent_text = 'Other words', form_id = NULL".to_owned(),
    ];
    refuses(
        &test,
        &card.id,
        &[rewrites().as_slice(), &while_the_form_is_there].concat(),
    )
    .await;

    test.delete_board_form(&board_id, &made.id)
        .await
        .expect("the form goes");
    refuses(&test, &card.id, &rewrites()).await;
    let kept = test
        .board_form_consent(&board_id, &card.id)
        .await
        .expect("read")
        .expect("the words stay without the form");
    assert_eq!(
        (kept.form_id, kept.consent_text.as_str()),
        (None, "I agree")
    );
    assert_eq!(
        test.board_form_consent(&new_id(), &card.id)
            .await
            .expect("read"),
        None,
        "read with its board alone"
    );
    // The line goes whole, as it does when its card is gone for good.
    let gone = format!(
        "DELETE FROM board_form_consents WHERE card_id = '{}'",
        card.id
    );
    assert_eq!(test.execute_unchecked(&gone).await.expect("removed"), 1);
    test.teardown().await;
}

/// A card that comes while a change of the organization holds its row waits for it,
/// and is refused once the change turned the public links off: no card, no count, no
/// consent kept. Before the policy was held, the card was taken as the change waited
/// to commit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_waits_for_a_change_of_the_policy_and_is_refused_once_links_are_off() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&asking_consent(&board_id, &admin, &token('p')))
        .await
        .expect("the form is made");
    let opened = test
        .open_board_form(&token('p'))
        .await
        .expect("read")
        .expect("the address opens the form");
    let off = format!(
        "UPDATE organizations SET public_links = false WHERE id = '{}'",
        test.org_id
    );
    let mut gate = Gate::holding(&test, &off).await;
    let store = test.store.clone();
    let sending =
        tokio::spawn(
            async move { send(&store, &opened, &token('p'), &consenting("bug"), 0).await },
        );
    gate.stopped(&sending).await;
    gate.commit().await;
    let error = ended(sending).await.expect_err("the links went off first");
    assert!(error.is_not_found(), "{error:?}");
    assert_eq!(
        taken(&test, &board_id, &made.id).await,
        (0, 0, 0),
        "nothing written"
    );
    test.teardown().await;
}

/// A change of the organization that does not happen (rolled back) lets the card that
/// waited for it through, with what it agreed to.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_that_waited_for_a_change_rolled_back_is_taken() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&asking_consent(&board_id, &admin, &token('r')))
        .await
        .expect("the form is made");
    let opened = test
        .open_board_form(&token('r'))
        .await
        .expect("read")
        .expect("the address opens the form");
    let off = format!(
        "UPDATE organizations SET public_links = false WHERE id = '{}'",
        test.org_id
    );
    let mut gate = Gate::holding(&test, &off).await;
    let store = test.store.clone();
    let sending =
        tokio::spawn(
            async move { send(&store, &opened, &token('r'), &consenting("bug"), 0).await },
        );
    gate.stopped(&sending).await;
    gate.open().await;
    ended(sending).await.expect("taken: the links stayed on");
    assert_eq!(
        taken(&test, &board_id, &made.id).await,
        (1, 1, 1),
        "the card, its count and what it agreed to"
    );
    test.teardown().await;
}

/// A change of the policy that comes while a card is being taken waits for the card,
/// which holds the organization's row from its start: the card is stored under the
/// policy it read, and the links go off after it. Before, the change did not wait.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_of_the_policy_waits_for_the_card_being_taken() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let owner = org_admin(&test, "owner").await;
    let board_id = board(&test, &admin).await;
    let made = test
        .create_board_form(&form(&board_id, &admin, &token('w')))
        .await
        .expect("the form is made");
    let opened = test
        .open_board_form(&token('w'))
        .await
        .expect("read")
        .expect("the address opens the form");
    // The card stops where it counts itself, holding all it held before.
    let mut gate = Gate::before(&test, "UPDATE", "board_forms", "true").await;
    let store = test.store.clone();
    let sending =
        tokio::spawn(async move { send(&store, &opened, &token('w'), &sent("bug"), 0).await });
    let taking = gate.stopped(&sending).await;
    let changer = gate.second_store(&test).await;
    let changing = tokio::spawn(async move {
        let off = OrganizationPatch {
            public_links: Some(false),
            ..OrganizationPatch::default()
        };
        changer.update_organization(&off, &owner).await
    });
    gate.waits_for(taking, &changing).await;
    gate.open().await;
    ended(sending)
        .await
        .expect("taken under the policy it held");
    let policy = ended(changing).await.expect("the links go off after it");
    assert!(!policy.public_links);
    assert_eq!(taken(&test, &board_id, &made.id).await, (1, 1, 0));
    test.teardown().await;
}

/// A member of the test's organization who administers it.
async fn org_admin(test: &TestStore, username: &str) -> String {
    let user_id = common::user(test, username).await;
    for statement in [
        format!("UPDATE organization_members SET role = 'admin' WHERE user_id = '{user_id}'"),
        format!("UPDATE users SET is_admin = true WHERE id = '{user_id}'"),
    ] {
        test.execute_unchecked(&statement)
            .await
            .expect("the user administers the organization");
    }
    user_id
}
