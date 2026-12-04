//! The revisions a server keeps its cached reads in step with ([`Store::stamp`],
//! [`Store::is_current`]): what each write moves, that a
//! write under way leaves nothing stamped and keeps nobody waiting, and that an
//! abandoned one leaves its scope uncached.

use std::time::{Duration, Instant};

use fvoci_model::{
    ApiTokenScope, Block, BlockType, Container, ContainerPatch, ContainerVisibility, Session,
    new_id,
};
use fvoci_store::testing::{share_a_count_of_accounts, share_a_count_of_boards, time_sql};
use fvoci_store::{
    GrantedWorkspace, Issuance, ReadSet, Stamp, Store, SuspensionAction, SuspensionOutcome,
    TokenToIssue,
};

use crate::common;

const T0: i64 = 1_800_000_000_000;

fn of_account(account: &str) -> ReadSet<'_> {
    ReadSet {
        account: Some(account),
        ..ReadSet::default()
    }
}

fn of_access(org: &str) -> ReadSet<'_> {
    ReadSet {
        access: Some(org),
        ..ReadSet::default()
    }
}

fn of_boards(org: &str) -> ReadSet<'_> {
    ReadSet {
        boards: Some(org),
        ..ReadSet::default()
    }
}

/// The stamp of a read made now, with nothing under way.
fn stamp(store: &Store, reads: ReadSet<'_>) -> Stamp {
    store
        .stamp(store.fence(), reads)
        .expect("nothing is under way")
}

/// Two accounts whose cached reads no count shares, after an administrator of the
/// server, who is the first account.
async fn two_accounts(store: &Store) -> (String, String) {
    let _admin = common::user(store, "admin").await;
    let alice = common::user(store, "alice").await;
    for n in 0.. {
        let other = common::user(store, &format!("bob{n}")).await;
        if !share_a_count_of_accounts(&alice, &other) {
            return (alice, other);
        }
    }
    unreachable!("an account of another count is found")
}

fn session_of(user_id: &str) -> Session {
    Session {
        id: new_id(),
        user_id: user_id.to_owned(),
        created_at: T0,
        last_used_at: T0,
        expires_at: T0 + 100_000,
        user_agent: "test".to_owned(),
        ..Session::default()
    }
}

#[tokio::test]
async fn a_login_and_a_logout_move_their_account_alone_and_a_use_moves_nothing() {
    let test = common::setup().await;
    let store = &test.store;
    let (alice, bob) = two_accounts(store).await;
    let bobs = stamp(store, of_account(&bob));
    let access = stamp(store, of_access(&test.org_id));
    let boards = stamp(store, of_boards(&test.org_id));

    let before = stamp(store, of_account(&alice));
    let session = session_of(&alice);
    let created = store
        .create_session(&session, "digest-alice", "")
        .await
        .expect("the session is stored");
    assert!(created, "the session is made");
    assert!(!store.is_current(&before), "the login moves alice");

    let before = stamp(store, of_account(&alice));
    store
        .touch_session(&session.id, T0 + 60_000)
        .await
        .expect("the use is recorded");
    assert!(store.is_current(&before), "a recorded use moves nothing");

    let _ = store
        .delete_session(&session.id, &alice)
        .await
        .expect("the session ends");
    assert!(!store.is_current(&before), "the logout moves alice");

    for (stamp, what) in [(bobs, "bob"), (access, "access"), (boards, "boards")] {
        assert!(store.is_current(&stamp), "{what} stays current");
    }
    test.teardown().await;
}

#[tokio::test]
async fn a_token_moves_every_account_unless_it_says_whose_and_its_use_moves_nothing() {
    let test = common::setup().await;
    let store = &test.store;
    let (alice, bob) = two_accounts(store).await;
    let session = session_of(&alice);
    store
        .create_session(&session, "digest-alice", "")
        .await
        .expect("the session is stored");
    let bobs = stamp(store, of_account(&bob));
    let token_id = new_id();
    let granted = [GrantedWorkspace {
        workspace_id: &test.workspace_id,
        org_id: &test.org_id,
    }];
    let issued = store
        .issue_api_token(&TokenToIssue {
            id: &token_id,
            user_id: &alice,
            session_id: &session.id,
            name: "agent",
            token_prefix: "fvoci_pat_123456",
            token_digest: "token-digest-alice",
            scope: ApiTokenScope::Read,
            workspaces: &granted,
            allow_personal_space: false,
            notify_self: false,
            created_at: T0,
            expires_at: T0 + 100_000,
        })
        .await
        .expect("the token is issued");
    assert!(matches!(issued, Issuance::Issued(_)), "{issued:?}");
    assert!(
        !store.is_current(&bobs),
        "an issue that names no account moves every account"
    );

    let before = stamp(store, of_account(&alice));
    store
        .record_api_token_use(&token_id, T0 + 1_000, Some("192.0.2.1"))
        .await
        .expect("the use is recorded");
    assert!(store.is_current(&before), "a recorded use moves nothing");
    test.teardown().await;
}

#[tokio::test]
async fn a_suspension_and_raw_sql_move_every_account() {
    let test = common::setup().await;
    let store = &test.store;
    let (alice, bob) = two_accounts(store).await;
    let bobs = stamp(store, of_account(&bob));
    let access = stamp(store, of_access(&test.org_id));
    let outcome = store
        .operator_set_processing_suspended(
            &alice,
            SuspensionAction::Suspend { reason: "audit" },
            T0 + 2_000,
            None,
        )
        .await
        .expect("the suspension is applied");
    assert!(
        matches!(outcome, SuspensionOutcome::Applied(_)),
        "{outcome:?}"
    );
    assert!(
        !store.is_current(&bobs),
        "the suspension moves every account"
    );
    assert!(store.is_current(&access), "and nobody's access");

    let bobs = stamp(store, of_account(&bob));
    store
        .execute_unchecked(&format!(
            "UPDATE users SET updated_at = {} WHERE id = '{alice}'",
            time_sql(T0 + 3_000)
        ))
        .await
        .expect("the raw statement runs");
    assert!(
        !store.is_current(&bobs),
        "a raw statement moves every account"
    );
    test.teardown().await;
}

#[tokio::test]
async fn a_boards_title_moves_its_organizations_boards_and_a_card_moves_nothing() {
    let test = common::setup().await;
    let store = &test.store;
    let user_id = common::user(store, "editor").await;
    // Another organization's counts, which need no rows of it.
    let other_org = std::iter::repeat_with(new_id)
        .find(|org| !share_a_count_of_boards(&test.org_id, org))
        .expect("an organization of another count");
    let mut board = Container {
        id: new_id(),
        workspace_id: test.workspace_id.clone(),
        visibility: ContainerVisibility::Private,
        title: "Before".to_owned(),
        ..Container::default()
    };
    store
        .insert_container_with_admin(&mut board, &user_id)
        .await
        .expect("the board is made");
    let reads = ReadSet {
        access: Some(&test.org_id),
        account: Some(&user_id),
        boards: Some(&test.org_id),
    };
    let ours = stamp(store, reads);
    let theirs = stamp(
        store,
        ReadSet {
            access: Some(&other_org),
            boards: Some(&other_org),
            ..ReadSet::default()
        },
    );

    let mut card = Block {
        id: new_id(),
        container_id: board.id.clone(),
        block_type: BlockType::Card,
        title: "Task 1".to_owned(),
        ..Block::default()
    };
    store
        .insert_block(&mut card, &user_id)
        .await
        .expect("the card is added");
    assert!(
        store.is_current(&ours),
        "a card, and the number it takes, moves nothing"
    );

    let patch = ContainerPatch {
        title: Some("After".to_owned()),
        ..ContainerPatch::default()
    };
    store
        .patch_container(&board.id, &patch, &user_id)
        .await
        .expect("the board is renamed");
    // The row of a board also says who may see it, and a write is placed by the table
    // it writes: a title moves who may see what in the organization too.
    assert!(!store.is_current(&ours), "a title moves the boards");
    assert!(
        store.is_current(&theirs),
        "and nothing of another organization, read before it"
    );
    test.teardown().await;
}

#[tokio::test]
async fn a_write_under_way_leaves_its_scope_unstamped_and_keeps_nobody_waiting() {
    let test = common::setup().await;
    let store = &test.store;
    let other_org = new_id();
    let ours = stamp(store, of_boards(&test.org_id));
    let access = stamp(store, of_access(&other_org));

    let held = store
        .hold_write_for_test(&["UPDATE containers SET title = title WHERE 1 = 0"])
        .await;
    let asked = Instant::now();
    let fence = store.fence();
    assert_eq!(
        store.stamp(fence, of_boards(&test.org_id)),
        None,
        "a write of our boards is under way"
    );
    assert!(!store.is_current(&ours), "and what was read is not current");
    assert!(
        store.is_current(&access),
        "another organization's access is"
    );
    // The wait this replaced was 250 ms a read; a busy machine may hold a thread a while.
    assert!(
        asked.elapsed() < Duration::from_millis(200),
        "nothing waited for the write: {:?}",
        asked.elapsed()
    );
    held.release().await.expect("the write commits");
    assert_eq!(
        store.stamp(fence, of_boards(&test.org_id)),
        None,
        "a read fenced before it ended may have missed it"
    );
    assert!(
        store
            .stamp(store.fence(), of_boards(&test.org_id))
            .is_some(),
        "one fenced after it ended is stamped"
    );
    test.teardown().await;
}

#[tokio::test]
async fn an_abandoned_write_leaves_what_it_wrote_uncached() {
    let test = common::setup().await;
    let store = &test.store;
    let alice = common::user(store, "alice").await;
    store
        .hold_write_for_test(&["UPDATE users SET username = username WHERE 1 = 0"])
        .await
        .abandon()
        .await;
    assert_eq!(
        store.stamp(store.fence(), of_account(&alice)),
        None,
        "an abandoned write of accounts is unsettled"
    );
    assert!(
        store
            .stamp(store.fence(), of_boards(&test.org_id))
            .is_some(),
        "the boards are not"
    );
    test.teardown().await;
}
