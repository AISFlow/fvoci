//! The handle of an account or a registration that chose none is made of its address:
//! the first of the base and its numbered ones that nobody has, also when several are
//! made at once. A handle an account changes to is held against every other account
//! and registration, in any letter case.

use std::sync::Arc;

use fvoci_model::{PersonNameChange, User, new_id, numbered_handles};
use fvoci_store::{SIGNUP_LIFETIME_MILLIS, Signup, SignupStart, Store, StoreError, Taken};
use tokio::sync::Barrier;

use crate::common;

/// An account at `email` that chose no handle.
fn account(email: &str) -> User {
    User {
        id: new_id(),
        username: String::new(),
        email: email.to_owned(),
        password_hash: "hash".to_owned(),
        ..User::default()
    }
}

/// A registration at `email` that chose no handle.
fn signup(email: &str, now: i64) -> Signup {
    Signup {
        id: new_id(),
        username: String::new(),
        email: email.to_owned(),
        custom_name: String::new(),
        password_hash: "hash".to_owned(),
        language: String::new(),
        start: SignupStart::Organization("Ours".to_owned()),
        browser_hash: String::new(),
        created_at: now,
        expires_at: now + SIGNUP_LIFETIME_MILLIS,
        terms_version: None,
        privacy_version: None,
        consented_at: None,
        age_confirmed: false,
    }
}

/// The handle the account at `email` was given.
async fn made(store: &Store, email: &str) -> String {
    let mut user = account(email);
    store.create_user(&mut user).await.expect("the account");
    user.username
}

/// A handle the account must not be given (its password) is passed over though it is
/// free, by an account and by a registration alike, and is the next one's to have.
#[tokio::test]
async fn a_made_handle_passes_over_the_one_it_is_to_skip() {
    let test = common::setup().await;
    let store = &test.store;
    let now = now_millis();
    assert_eq!(made(store, "skip@a.test").await, "skip");
    let mut alone = account("skip@b.test");
    store
        .sign_up_alone(&mut alone, Some("skip-2"))
        .await
        .expect("the account");
    assert_eq!(alone.username, "skip-3");
    let mut waiting = signup("skip@c.test", now);
    store
        .create_signup(&mut waiting, None, now, Some("skip-2"))
        .await
        .expect("the registration");
    assert_eq!(waiting.username, "skip-4");
    // Not held by anybody: the next account without one to skip has it.
    assert_eq!(made(store, "skip@d.test").await, "skip-2");
    // A chosen handle is the account's whatever it is told to skip.
    let mut chosen = account("skip@e.test");
    "Skip-9".clone_into(&mut chosen.username);
    store
        .sign_up_alone(&mut chosen, Some("skip-9"))
        .await
        .expect("the account");
    assert_eq!(chosen.username, "Skip-9");
}

#[tokio::test]
async fn an_account_that_chose_no_handle_gets_the_first_free_one_of_its_address() {
    let test = common::setup().await;
    let store = &test.store;
    let now = now_millis();
    let mut given = Vec::new();
    for email in ["young@a.test", "Young@b.test", "young+tag@c.test"] {
        given.push(made(store, email).await);
    }
    // A registration is given one as an account is, and holds it against them.
    let mut waiting = signup("young@d.test", now);
    store
        .create_signup(&mut waiting, None, now, None)
        .await
        .expect("the registration");
    given.push(waiting.username);
    assert_eq!(given, ["young", "young-2", "young-3", "young-4"]);
    assert_eq!(
        store
            .get_user_by_username("YOUNG-2")
            .await
            .expect("stored under it")
            .email,
        "Young@b.test"
    );

    // A chosen handle is kept as chosen, and the next made one goes past it.
    let mut chosen = account("chosen@e.test");
    "Young-5".clone_into(&mut chosen.username);
    store.create_user(&mut chosen).await.expect("the account");
    assert_eq!(chosen.username, "Young-5");
    assert_eq!(made(store, "young@f.test").await, "young-6");

    // An address with nothing usable before its `@`.
    assert_eq!(made(store, "한글@g.test").await, "user");
    assert_eq!(made(store, "!!@g.test").await, "user-2");
    test.teardown().await;
}

#[tokio::test]
async fn once_every_numbered_handle_is_taken_a_random_number_is_added() {
    let test = common::setup().await;
    let store = &test.store;
    for (index, taken) in numbered_handles("full").enumerate() {
        let mut user = account(&format!("taken{index}@x.test"));
        user.username = taken;
        store.create_user(&mut user).await.expect("the account");
    }
    let random = made(store, "full@x.test").await;
    let number: u32 = random
        .strip_prefix("full-")
        .and_then(|digits| digits.parse().ok())
        .unwrap_or_else(|| panic!("full- and a number, not {random}"));
    assert!((1000..=9999).contains(&number), "{random}");
    test.teardown().await;
}

/// Accounts and registrations of one base made at once each get a handle of their own,
/// the first ones of the base: nobody is refused for a handle they did not choose.
#[tokio::test]
async fn accounts_and_registrations_of_one_base_made_at_once_get_handles_of_their_own() {
    let test = common::setup().await;
    let store = &test.store;
    for round in 0..4 {
        let base = format!("race{round}");
        let barrier = Arc::new(Barrier::new(4));
        let (first, second, third, fourth) = tokio::join!(
            make_account(store, &barrier, format!("{base}@a.test")),
            make_account(store, &barrier, format!("{base}@b.test")),
            make_signup(store, &barrier, format!("{base}@c.test")),
            make_signup(store, &barrier, format!("{base}+tag@d.test")),
        );
        let mut given = [first, second, third, fourth];
        given.sort();
        let mut want: Vec<String> = numbered_handles(&base).take(4).collect();
        want.sort();
        assert_eq!(given.as_slice(), want.as_slice(), "round {round}");
    }
    test.teardown().await;
}

async fn make_account(store: &Store, barrier: &Barrier, email: String) -> String {
    barrier.wait().await;
    made(store, &email).await
}

async fn make_signup(store: &Store, barrier: &Barrier, email: String) -> String {
    barrier.wait().await;
    let now = now_millis();
    let mut waiting = signup(&email, now);
    store
        .create_signup(&mut waiting, None, now, None)
        .await
        .expect("the registration");
    waiting.username
}

#[tokio::test]
async fn an_account_changes_its_handle_to_one_nobody_else_has() {
    let test = common::setup().await;
    let store = &test.store;
    let now = now_millis();
    let mut ada = account("ada@a.test");
    store.create_user(&mut ada).await.expect("the account");
    made(store, "bob@a.test").await;
    store
        .create_signup(&mut signup("waits@a.test", now), None, now, None)
        .await
        .expect("the registration");
    let nothing = PersonNameChange::default();

    // Another account's, in any letter case, or a registration's: nothing changes.
    for taken in ["BOB", "waits"] {
        let refused = store.change_account(&ada.id, Some(taken), &nothing).await;
        assert!(
            matches!(refused, Err(StoreError::Conflict(Taken::Username))),
            "{taken}: {refused:?}"
        );
    }
    let unchanged = store.get_user_by_id(&ada.id).await.expect("the account");
    assert_eq!(unchanged.username, "ada");

    // Its own in another letter case is a change; the same again is none.
    let changed = store
        .change_account(&ada.id, Some("Ada"), &nothing)
        .await
        .expect("changed");
    assert!(changed.changed);
    assert_eq!(changed.user.username, "Ada");
    let again = store
        .change_account(&ada.id, Some("Ada"), &nothing)
        .await
        .expect("nothing to change");
    assert!(!again.changed);

    // With a name in one go; the handle it left is free for the next.
    let change = PersonNameChange {
        first_name: Some("Ada".to_owned()),
        ..PersonNameChange::default()
    };
    let both = store
        .change_account(&ada.id, Some("lovelace"), &change)
        .await
        .expect("changed");
    assert_eq!(
        (
            both.user.username.as_str(),
            both.user.name.first_name.as_str()
        ),
        ("lovelace", "Ada")
    );
    assert_eq!(made(store, "ada@b.test").await, "ada");
    test.teardown().await;
}

fn now_millis() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch")
            .as_millis(),
    )
    .expect("a time in range")
}
