//! The yearly notice of an account's use (PIPA Article 20-2): the accounts the store
//! claims for a year's notice, once each, what became of each, and the record of the
//! notices, which takes no other change and keeps its proof apart from an erased
//! account. Where the data came from is in `privacy_notice_sources`, and claims that
//! meet an erasure are in `privacy_notice_races`.

use fvoci_model::{CollectionSource, PrivacyDestructionChannel, PrivacyDestructionKind, new_id};
use fvoci_store::testing::time_sql;
use fvoci_store::{
    Erasing, ErasureAudit, ErasureEnd, ErasureStart, NoticeBatch, NoticeClaim, NoticeOutcome,
    subject_ref_hash,
};

use crate::common::{self, TestStore};

pub(crate) const DAY: i64 = 86_400_000;
/// When the sweeps of these tests run: 2026-06-01, UTC.
pub(crate) const SWEEP: i64 = 1_780_272_000_000;
pub(crate) const YEAR: i32 = 2026;

/// A claim of the notice of `year` at [`SWEEP`] of every account made a year before,
/// up to `most`, after `after`.
pub(crate) fn claim(year: i32, after: Option<&str>, most: usize) -> NoticeClaim<'_> {
    NoticeClaim {
        year,
        after,
        window: 500,
        most,
        made_before: SWEEP - 365 * DAY,
        now: SWEEP,
    }
}

/// An account made at `made`, with an address of its own.
pub(crate) async fn account(test: &TestStore, username: &str, made: i64) -> String {
    let user_id = common::user(test, username).await;
    test.execute_unchecked(&format!(
        "UPDATE users SET created_at = {} WHERE id = '{user_id}'",
        time_sql(made)
    ))
    .await
    .expect("the account's time is set");
    user_id
}

/// The rows of the record of the notices, as `user|subject|year|policy|claimed`, and
/// `|delivered <time>` or `|refused <time>` for one with an outcome.
pub(crate) async fn records(test: &TestStore) -> Vec<String> {
    test.texts_unchecked(
        "SELECT concat_ws('|', COALESCE(user_id::text, '-'), COALESCE(subject_ref, '-'), \
         notice_year, policy_version, (extract(epoch FROM claimed_at) * 1000)::bigint, \
         'delivered ' || (extract(epoch FROM delivered_at) * 1000)::bigint, \
         'refused ' || (extract(epoch FROM refused_at) * 1000)::bigint) \
         FROM user_privacy_notice_log ORDER BY user_id, notice_year",
    )
    .await
    .expect("the record is read")
}

/// An account is owed the notice of a year once it is a year old, in use, with its
/// processing going on and an address of its own; it is claimed once a year, whatever
/// sweeps run, and recorded as sent then under the policy's version.
#[tokio::test]
async fn an_account_owed_the_notice_is_claimed_once_a_year() {
    let test = common::setup().await;
    test.execute_unchecked("UPDATE instance SET privacy_version = '2026-03' WHERE id = 1")
        .await
        .expect("the policy's version is set");
    let old = SWEEP - 400 * DAY;
    let owed = account(&test, "owed_ada", old).await;
    let young = account(&test, "young_bea", SWEEP - 30 * DAY).await;
    let stopped = account(&test, "stopped_cy", old).await;
    let leaving = account(&test, "leaving_dee", old).await;
    let addressless = account(&test, "addressless_eve", old).await;
    for (user_id, set) in [
        (
            &stopped,
            format!(
                "processing_suspended_at = {}, processing_suspended_reason = 'asked'",
                time_sql(old)
            ),
        ),
        (&leaving, format!("deleted_at = {}", time_sql(SWEEP - DAY))),
        (&addressless, "email = ''".to_owned()),
    ] {
        test.execute_unchecked(&format!("UPDATE users SET {set} WHERE id = '{user_id}'"))
            .await
            .expect("the account is changed");
    }
    let _ = young;

    let first = test
        .claim_privacy_notices(claim(YEAR, None, 50))
        .await
        .expect("the claim runs");
    assert_eq!(
        first,
        NoticeBatch {
            claimed: vec![owed.clone()],
            next_after: None,
        }
    );
    let again = test
        .claim_privacy_notices(claim(YEAR, None, 50))
        .await
        .expect("the claim runs again");
    assert_eq!(again.claimed, Vec::<String>::new(), "once a year");
    let next_year = test
        .claim_privacy_notices(claim(YEAR + 1, None, 50))
        .await
        .expect("the next year's claim runs");
    assert_eq!(
        next_year.claimed,
        std::slice::from_ref(&owed),
        "owed again the next year"
    );
    assert_eq!(
        records(&test).await,
        [
            format!("{owed}|-|{YEAR}|2026-03|{SWEEP}"),
            format!("{owed}|-|{}|2026-03|{SWEEP}", YEAR + 1),
        ]
    );

    let recipient = test
        .privacy_notice_recipient(&owed, YEAR, SWEEP)
        .await
        .expect("the recipient is read")
        .expect("the account is owed it still");
    assert_eq!(recipient.email, "owed_ada@example.com");
    assert_eq!(recipient.language, "auto");
    assert_eq!(recipient.sources, [CollectionSource::direct(old)]);
    for (user_id, year) in [(&owed, YEAR + 5), (&young, YEAR)] {
        assert_eq!(
            test.privacy_notice_recipient(user_id, year, SWEEP)
                .await
                .expect("the recipient is read"),
            None,
            "no notice was claimed for {user_id} in {year}"
        );
    }
    // Its processing stopped since: the notice claimed is not written.
    test.execute_unchecked(&format!(
        "UPDATE users SET processing_suspended_at = {}, \
         processing_suspended_reason = 'asked' WHERE id = '{owed}'",
        time_sql(SWEEP)
    ))
    .await
    .expect("the processing is stopped");
    assert_eq!(
        test.privacy_notice_recipient(&owed, YEAR, SWEEP)
            .await
            .expect("the recipient is read"),
        None
    );
    test.teardown().await;
}

/// A sweep reads the accounts a window at a time and claims no more than the queue has
/// places for: where it stops, the next claim goes on, and the last one says it read
/// the last account. Two claims at once never claim one account twice.
#[tokio::test]
async fn claims_go_on_where_the_last_stopped_and_never_take_an_account_twice() {
    let test = common::setup().await;
    let mut owed = Vec::new();
    for index in 0..5 {
        owed.push(account(&test, &format!("owed_{index}"), SWEEP - 500 * DAY).await);
    }
    owed.sort();

    let one = test
        .claim_privacy_notices(claim(YEAR, None, 2))
        .await
        .expect("the claim runs");
    assert_eq!(one.claimed, owed[..2]);
    assert_eq!(one.next_after.as_deref(), Some(owed[1].as_str()));
    let narrow = NoticeClaim {
        window: 1,
        ..claim(YEAR, one.next_after.as_deref(), 10)
    };
    let two = test
        .claim_privacy_notices(narrow)
        .await
        .expect("the claim runs");
    assert_eq!(two.claimed, owed[2..3], "one account read, one claimed");
    assert_eq!(two.next_after.as_deref(), Some(owed[2].as_str()));

    let after = two.next_after.as_deref();
    let (left, right) = tokio::join!(
        test.claim_privacy_notices(claim(YEAR, after, 10)),
        test.claim_privacy_notices(claim(YEAR, after, 10)),
    );
    let (left, right) = (left.expect("one claim"), right.expect("the other"));
    assert_eq!(left.next_after, None, "the last account was read");
    let mut both: Vec<String> = left.claimed.into_iter().chain(right.claimed).collect();
    both.sort();
    assert_eq!(
        both,
        owed[3..],
        "each of the rest is claimed by one of them"
    );
    assert_eq!(records(&test).await.len(), owed.len());
    test.teardown().await;
}

/// The record of the notices is changed by nothing but its outcome, a claim made again
/// and an account's erasure, which takes the account out of it: its rows keep the year,
/// the policy and the time, and name the account by the digest the privacy destruction
/// log names it by.
#[tokio::test]
async fn an_erased_account_leaves_its_notices_without_its_identity() {
    let test = common::setup().await;
    // The first account is the organization's administrator, which the second, being
    // erased, is not.
    let kept = account(&test, "kept_bea", SWEEP - 400 * DAY).await;
    let target = account(&test, "erased_ada", SWEEP - 400 * DAY).await;
    test.claim_privacy_notices(claim(YEAR, None, 10))
        .await
        .expect("the claim runs");
    for statement in [
        format!("UPDATE user_privacy_notice_log SET notice_year = 2001 WHERE user_id = '{target}'"),
        format!(
            "UPDATE user_privacy_notice_log SET user_id = NULL, subject_ref = 'x' \
             WHERE user_id = '{target}'"
        ),
        format!("DELETE FROM user_privacy_notice_log WHERE user_id = '{target}'"),
        format!(
            "INSERT INTO user_privacy_notice_log (id, user_id, notice_year, claimed_at) \
             VALUES ('{}', '{target}', {YEAR}, now())",
            new_id()
        ),
    ] {
        assert!(
            test.execute_unchecked(&statement).await.is_err(),
            "refused: {statement}"
        );
    }

    erase(&test, &target).await;
    let digest = subject_ref_hash("account", &target);
    let mut found = records(&test).await;
    found.sort();
    let mut expected = vec![
        format!("-|{digest}|{YEAR}||{SWEEP}"),
        format!("{kept}|-|{YEAR}||{SWEEP}"),
    ];
    expected.sort();
    assert_eq!(found, expected);
    let origin = test
        .texts_unchecked(&format!(
            "SELECT concat_ws('|', origin, COALESCE(origin_org_name, '-'), \
             COALESCE(origin_at::text, '-')) FROM users WHERE id = '{target}'"
        ))
        .await
        .expect("the account is read");
    assert_eq!(
        origin,
        ["direct|-|-"],
        "nothing of where it came from is left"
    );
    assert!(
        test.execute_unchecked(&format!(
            "UPDATE user_privacy_notice_log SET subject_ref = 'other' \
             WHERE subject_ref = '{digest}'"
        ))
        .await
        .is_err(),
        "the record of an erased account is changed no more"
    );
    test.teardown().await;
}

/// A notice delivered or refused is owed no more that year, and its outcome is written
/// once, to the claim it is of; one left without an outcome a day after its claim is
/// claimed again, and the outcome of the claim before is not written to it.
#[tokio::test]
async fn a_claim_answered_is_owed_no_more_and_one_left_a_day_is_claimed_again() {
    let test = common::setup().await;
    let delivered = account(&test, "delivered_ann", SWEEP - 400 * DAY).await;
    let refused = account(&test, "refused_bo", SWEEP - 400 * DAY).await;
    let waiting = account(&test, "waiting_cat", SWEEP - 400 * DAY).await;
    let mut accounts = vec![delivered.clone(), refused.clone(), waiting.clone()];
    accounts.sort();
    let first = test
        .claim_privacy_notices(claim(YEAR, None, 10))
        .await
        .expect("the claim runs");
    assert_eq!(first.claimed, accounts);
    let answer = async |user_id: &str, claimed_at: i64, outcome: NoticeOutcome| {
        test.record_privacy_notice_outcome(user_id, YEAR, claimed_at, outcome, SWEEP + 60_000)
            .await
            .expect("the outcome is written")
    };
    assert!(answer(&delivered, SWEEP, NoticeOutcome::Delivered).await);
    assert!(answer(&refused, SWEEP, NoticeOutcome::Refused).await);
    assert!(
        !answer(&delivered, SWEEP, NoticeOutcome::Refused).await,
        "an outcome is written once"
    );
    for user_id in [&delivered, &refused] {
        assert_eq!(
            test.privacy_notice_recipient(user_id, YEAR, SWEEP)
                .await
                .expect("the recipient is read"),
            None,
            "answered"
        );
    }

    let at = |now: i64| NoticeClaim {
        now,
        made_before: now - 365 * DAY,
        ..claim(YEAR, None, 10)
    };
    let within = test
        .claim_privacy_notices(at(SWEEP + DAY - 1))
        .await
        .expect("the claim runs");
    assert_eq!(
        within.claimed,
        Vec::<String>::new(),
        "the claim waits a day"
    );
    let later = SWEEP + DAY;
    let again = test
        .claim_privacy_notices(at(later))
        .await
        .expect("the claim runs");
    assert_eq!(
        again.claimed,
        std::slice::from_ref(&waiting),
        "only the claim left without an outcome is made again"
    );
    let recipient = async |claimed_at: i64| {
        test.privacy_notice_recipient(&waiting, YEAR, claimed_at)
            .await
            .expect("the recipient is read")
    };
    assert_eq!(
        recipient(SWEEP).await,
        None,
        "a message of the claim before, still on its way, goes no more"
    );
    assert!(
        recipient(later).await.is_some(),
        "this claim's message goes"
    );
    assert!(
        !answer(&waiting, SWEEP, NoticeOutcome::Delivered).await,
        "the outcome of the claim before is not this claim's"
    );
    assert!(answer(&waiting, later, NoticeOutcome::Delivered).await);
    let mut expected = vec![
        format!("{delivered}|-|{YEAR}||{SWEEP}|delivered {}", SWEEP + 60_000),
        format!("{refused}|-|{YEAR}||{SWEEP}|refused {}", SWEEP + 60_000),
        format!("{waiting}|-|{YEAR}||{later}|delivered {}", SWEEP + 60_000),
    ];
    expected.sort();
    assert_eq!(records(&test).await, expected);

    test.teardown().await;
}

/// A claim's record takes no change but its one outcome, or a claim made again a day
/// later while it has none: not both outcomes, not another policy or claim time with
/// the outcome, not a claim moved back or made again within the day, and nothing once
/// it has an outcome.
#[tokio::test]
async fn a_claims_record_takes_no_other_change() {
    let test = common::setup().await;
    let delivered = account(&test, "delivered_eli", SWEEP - 400 * DAY).await;
    let refused = account(&test, "refused_fay", SWEEP - 400 * DAY).await;
    let other = account(&test, "other_dan", SWEEP - 400 * DAY).await;
    let later = SWEEP;
    test.claim_privacy_notices(claim(YEAR, None, 10))
        .await
        .expect("the claim runs");
    for (user_id, outcome) in [
        (&delivered, NoticeOutcome::Delivered),
        (&refused, NoticeOutcome::Refused),
    ] {
        assert!(
            test.record_privacy_notice_outcome(user_id, YEAR, SWEEP, outcome, SWEEP)
                .await
                .expect("the outcome is written")
        );
    }
    let row =
        |set: &str| format!("UPDATE user_privacy_notice_log SET {set} WHERE user_id = '{other}'");
    for statement in [
        row(&format!("claimed_at = {}", time_sql(later - DAY))),
        row(&format!("claimed_at = {}", time_sql(later + DAY - 1))),
        row(&format!(
            "delivered_at = {0}, refused_at = {0}",
            time_sql(later)
        )),
        row(&format!(
            "delivered_at = {}, policy_version = 'x'",
            time_sql(later)
        )),
        row(&format!(
            "delivered_at = {}, claimed_at = {}",
            time_sql(later),
            time_sql(later + 2 * DAY)
        )),
        format!(
            "UPDATE user_privacy_notice_log SET delivered_at = {} WHERE user_id = '{delivered}'",
            time_sql(later)
        ),
        format!(
            "UPDATE user_privacy_notice_log SET claimed_at = {}, refused_at = NULL \
             WHERE user_id = '{refused}'",
            time_sql(later + DAY)
        ),
    ] {
        assert!(
            test.execute_unchecked(&statement).await.is_err(),
            "refused: {statement}"
        );
    }
    test.execute_unchecked(&row(&format!("claimed_at = {}", time_sql(later + DAY))))
        .await
        .expect("a claim made again a day later");
    test.teardown().await;
}

/// Erases the account `user_id` at once, out of every organization.
async fn erase(test: &TestStore, user_id: &str) {
    let started = test
        .system()
        .begin_account_erasure(user_id, SWEEP, Erasing::AtOnce)
        .await
        .expect("the erasure begins");
    assert!(matches!(started, ErasureStart::Begun(_)), "{started:?}");
    finish_erasure(test, user_id).await;
}

/// Erases the account `user_id`, whose erasure began, out of every organization, and
/// ends its erasure.
pub(crate) async fn finish_erasure(test: &TestStore, user_id: &str) {
    for org_id in test
        .organizations_of_account(user_id)
        .await
        .expect("the account's organizations")
    {
        test.for_org(&org_id)
            .expect("an identifier")
            .erase_account_from_organization(user_id, Erasing::AtOnce)
            .await
            .expect("erased from the organization");
    }
    let ended = test
        .system()
        .finish_account_erasure_with_audit(
            user_id,
            SWEEP + 10,
            ErasureAudit {
                kind: PrivacyDestructionKind::AccountErasedOperator,
                actor_channel: PrivacyDestructionChannel::Housekeeping,
                actor_user_id: None,
                personal_space_destroyed: false,
            },
            None,
        )
        .await
        .expect("the erasure ends");
    assert_eq!(ended, ErasureEnd::Erased, "the account is erased");
}
