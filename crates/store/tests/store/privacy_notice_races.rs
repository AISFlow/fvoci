//! The claim of a year's notice (PIPA Article 20-2) meeting an erasure or another
//! transaction on the same account: the claim waits for nobody, reads its accounts
//! again as it holds them, and an erasure that comes after it finds its record.

use fvoci_store::testing::time_sql;
use fvoci_store::{Erasing, ErasureStart, subject_ref_hash};

use crate::common;
use crate::lock_gate::{Gate, ended};
use crate::privacy_notices::{DAY, SWEEP, YEAR, account, claim, finish_erasure, records};

/// A claim waits for nobody: an account another transaction holds (its erasure, or
/// another change of it, under way) is passed over, and a later claim takes it if it
/// is owed the notice still.
#[tokio::test]
async fn a_claim_passes_over_an_account_another_transaction_holds() {
    let test = common::setup().await;
    let kept = account(&test, "kept_cid", SWEEP - 400 * DAY).await;
    let held = account(&test, "held_dot", SWEEP - 400 * DAY).await;
    let gate = Gate::holding(
        &test,
        &format!("SELECT 1 FROM users WHERE id = '{held}' FOR NO KEY UPDATE"),
    )
    .await;
    let batch = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        test.claim_privacy_notices(claim(YEAR, None, 10)),
    )
    .await
    .expect("the claim waits for nobody")
    .expect("the claim runs");
    assert_eq!(batch.claimed, std::slice::from_ref(&kept), "{batch:?}");
    gate.open().await;
    let later = test
        .claim_privacy_notices(claim(YEAR, None, 10))
        .await
        .expect("the claim runs");
    assert_eq!(later.claimed, std::slice::from_ref(&held), "{later:?}");
    test.teardown().await;
}

/// An account whose erasure began after a claim read its window, and before the claim
/// held it, is not claimed: the claim reads its accounts again as it holds them. The
/// gate holds the table of accounts against holding its rows, not against reading
/// them, so the claim stops as it holds its accounts, its window read; the erasure
/// begins in the gate's own transaction, which then ends.
#[tokio::test]
async fn an_account_whose_erasure_began_after_its_window_was_read_is_not_claimed() {
    let test = common::setup().await;
    let kept = account(&test, "kept_gil", SWEEP - 400 * DAY).await;
    let erased = account(&test, "erased_hal", SWEEP - 400 * DAY).await;
    let mut gate = Gate::holding(&test, "LOCK TABLE users IN EXCLUSIVE MODE").await;
    let store = test.store.clone();
    let claiming =
        tokio::spawn(async move { store.claim_privacy_notices(claim(YEAR, None, 10)).await });
    gate.stopped(&claiming).await;
    gate.commit_after(&format!(
        "UPDATE users SET deleted_at = {0}, erase_started_at = {0} WHERE id = '{erased}'",
        time_sql(SWEEP)
    ))
    .await;
    let batch = ended(claiming).await.expect("the claim runs");
    assert_eq!(batch.claimed, std::slice::from_ref(&kept), "{batch:?}");
    assert_eq!(records(&test).await, [format!("{kept}|-|{YEAR}||{SWEEP}")]);
    test.teardown().await;
}

/// An erasure begun while a claim holds the account waits for the claim, and then
/// finds the claim's record and de-identifies it: no record is left naming an erased
/// account. The gate stops the claim as it records, holding the accounts it claims.
#[tokio::test]
async fn an_erasure_begun_during_a_claim_waits_for_it_and_finds_its_record() {
    let test = common::setup().await;
    let kept = account(&test, "kept_eve", SWEEP - 400 * DAY).await;
    let erased = account(&test, "erased_fox", SWEEP - 400 * DAY).await;
    let mut gate = Gate::before(&test, "INSERT", "user_privacy_notice_log", "true").await;
    let store = test.store.clone();
    let claiming =
        tokio::spawn(async move { store.claim_privacy_notices(claim(YEAR, None, 10)).await });
    let claimer = gate.stopped(&claiming).await;
    let second = gate.second_store(&test).await;
    let target = erased.clone();
    let beginning = tokio::spawn(async move {
        second
            .system()
            .begin_account_erasure(&target, SWEEP, Erasing::AtOnce)
            .await
    });
    gate.waits_for(claimer, &beginning).await;
    gate.open().await;
    let mut both = vec![kept.clone(), erased.clone()];
    both.sort();
    assert_eq!(ended(claiming).await.expect("the claim runs").claimed, both);
    let started = ended(beginning).await.expect("the erasure begins");
    assert!(matches!(started, ErasureStart::Begun(_)), "{started:?}");
    finish_erasure(&test, &erased).await;
    let digest = subject_ref_hash("account", &erased);
    let mut expected = vec![
        format!("-|{digest}|{YEAR}||{SWEEP}"),
        format!("{kept}|-|{YEAR}||{SWEEP}"),
    ];
    expected.sort();
    let mut found = records(&test).await;
    found.sort();
    assert_eq!(found, expected);
    test.teardown().await;
}
