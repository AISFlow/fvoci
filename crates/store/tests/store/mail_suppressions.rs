//! The suppression list of outgoing mail: an event of a provider is taken once, a bounce
//! for good and a complaint put their addresses on the list, bounces for a while are
//! counted within a window up to the threshold, the operator puts an address there and
//! lifts it with an audit entry in the same transaction, and the record of events is
//! forgotten after its time.

use fvoci_model::{
    MailEventSource, MailSuppressionCursor, MailSuppressionReason, OperatorAuditChannel,
    OperatorAuditOutcome,
};
use fvoci_store::{
    MAIL_SUPPRESSIONS_MAX_PAGE, MailEventKind, MailEventTaken, NewMailEvent, NewOperatorAudit,
    SoftBouncePolicy, Store,
};
use serde_json::json;

use crate::common;
use crate::lock_gate::{Gate, ended};

const T0: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;
const POLICY: SoftBouncePolicy = SoftBouncePolicy {
    threshold: 3,
    window_millis: 7 * DAY,
};

/// A digest of 64 hexadecimal digits, one per `n`.
fn digest(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn event<'a>(id: &'a str, kind: MailEventKind, digests: &'a [String], at: i64) -> NewMailEvent<'a> {
    NewMailEvent {
        source: MailEventSource::Ses,
        event_id: id,
        kind,
        address_digests: digests,
        occurred_at: at - 1_000,
        received_at: at,
    }
}

async fn take(store: &Store, event: &NewMailEvent<'_>) -> MailEventTaken {
    store
        .take_mail_event(event, POLICY)
        .await
        .expect("the event is taken")
}

async fn reason_of(store: &Store, digest: &str) -> Option<MailSuppressionReason> {
    store
        .mail_suppressed(digest)
        .await
        .expect("the list is read")
}

/// A bounce for good puts each of its recipients on the list at once; the same event
/// delivered again changes nothing, and a complaint of an address already there counts
/// one more event and keeps why it was put there.
#[tokio::test]
async fn a_hard_bounce_suppresses_once_and_its_retry_changes_nothing() {
    let test = common::setup().await;
    let both = [digest(1), digest(2), digest(1)];
    let taken = take(&test, &event("b-1", MailEventKind::HardBounce, &both, T0)).await;
    assert_eq!(
        taken,
        MailEventTaken {
            duplicate: false,
            suppressed: 2,
            counted: 0
        }
    );
    assert_eq!(
        reason_of(&test, &digest(1)).await,
        Some(MailSuppressionReason::HardBounce)
    );
    let again = take(
        &test,
        &event("b-1", MailEventKind::HardBounce, &both, T0 + 5),
    )
    .await;
    assert!(again.duplicate, "{again:?}");
    assert_eq!((again.suppressed, again.counted), (0, 0));

    let one = [digest(1)];
    let complaint = take(
        &test,
        &event("c-1", MailEventKind::Complaint, &one, T0 + DAY),
    )
    .await;
    assert_eq!((complaint.suppressed, complaint.counted), (0, 0));
    let (row, _) = test
        .mail_suppression_lookup(&digest(1), T0)
        .await
        .expect("looked up");
    let row = row.expect("on the list");
    assert_eq!(row.reason, MailSuppressionReason::HardBounce);
    assert_eq!(
        row.event_count, 2,
        "the complaint is counted, not a second row"
    );
    assert_eq!(row.last_seen_at, T0 + DAY);
    assert_eq!(row.suppressed_at, T0);
    assert!(
        row.address_ref.starts_with("hmac-sha256:"),
        "{}",
        row.address_ref
    );
    assert_eq!(reason_of(&test, &digest(3)).await, None);
    test.teardown().await;
}

/// Bounces for a while are counted until the threshold, which puts the address on the
/// list with all of them counted; a window that ended starts again; a threshold of 0
/// never suppresses.
#[tokio::test]
async fn soft_bounces_suppress_at_the_threshold_within_their_window() {
    let test = common::setup().await;
    let one = [digest(7)];
    for (n, at) in [(1, T0), (2, T0 + DAY)] {
        let id = format!("s-{n}");
        let taken = take(&test, &event(&id, MailEventKind::SoftBounce, &one, at)).await;
        assert_eq!((taken.suppressed, taken.counted), (0, 1), "bounce {n}");
    }
    let (_, counted) = test
        .mail_suppression_lookup(&digest(7), T0 - POLICY.window_millis)
        .await
        .expect("looked up");
    assert_eq!(counted, 2);
    // Past the window of the first, the count starts again.
    let late = T0 + POLICY.window_millis + DAY;
    let restarted = take(&test, &event("s-3", MailEventKind::SoftBounce, &one, late)).await;
    assert_eq!(restarted.counted, 1);
    assert_eq!(reason_of(&test, &digest(7)).await, None);
    take(
        &test,
        &event("s-4", MailEventKind::SoftBounce, &one, late + 1),
    )
    .await;
    let third = take(
        &test,
        &event("s-5", MailEventKind::SoftBounce, &one, late + 2),
    )
    .await;
    assert_eq!((third.suppressed, third.counted), (1, 0));
    let (row, counted) = test
        .mail_suppression_lookup(&digest(7), late - POLICY.window_millis)
        .await
        .expect("looked up");
    let row = row.expect("on the list");
    assert_eq!(row.reason, MailSuppressionReason::SoftBounceThreshold);
    assert_eq!((row.event_count, row.first_seen_at), (3, late));
    assert_eq!(counted, 0, "the count went with the suppression");

    let never = SoftBouncePolicy {
        threshold: 0,
        ..POLICY
    };
    let other = [digest(8)];
    for n in 0..5 {
        let id = format!("n-{n}");
        let taken = test
            .take_mail_event(
                &event(&id, MailEventKind::SoftBounce, &other, T0 + n),
                never,
            )
            .await
            .expect("taken");
        assert_eq!(taken.suppressed, 0);
    }
    assert_eq!(reason_of(&test, &digest(8)).await, None);
    test.teardown().await;
}

/// A bounce for good of an address whose bounces for a while were being counted takes
/// them along: the suppression starts at the first of them.
#[tokio::test]
async fn a_hard_bounce_takes_the_count_of_soft_bounces_along() {
    let test = common::setup().await;
    let one = [digest(9)];
    take(&test, &event("s-1", MailEventKind::SoftBounce, &one, T0)).await;
    take(
        &test,
        &event("h-1", MailEventKind::HardBounce, &one, T0 + DAY),
    )
    .await;
    let (row, counted) = test
        .mail_suppression_lookup(&digest(9), T0 - DAY)
        .await
        .expect("looked up");
    let row = row.expect("on the list");
    assert_eq!(row.reason, MailSuppressionReason::HardBounce);
    assert_eq!((row.event_count, row.first_seen_at), (2, T0));
    assert_eq!(counted, 0);
    test.teardown().await;
}

fn audit<'a>(action: &'a str, detail: serde_json::Value, actor: &'a str) -> NewOperatorAudit<'a> {
    NewOperatorAudit {
        actor_user_id: Some(actor),
        actor_channel: OperatorAuditChannel::WebAdmin,
        client_ip: "127.0.0.1",
        user_agent: "test",
        action,
        subject_user_id: None,
        target_org_id: None,
        reason: "ticket 42",
        outcome: OperatorAuditOutcome::Succeeded,
        detail,
        created_at: T0,
    }
}

/// The operator puts an address on the list by hand (once: a second time finds it
/// there) and lifts it, each with its audit entry in the same transaction; lifting what
/// is not there records nothing.
#[tokio::test]
async fn the_operator_suppresses_and_lifts_with_an_audit_entry_each() {
    let test = common::setup().await;
    let actor = common::user(&test, "operator").await;
    let one = [digest(4)];
    take(&test, &event("s-1", MailEventKind::SoftBounce, &one, T0)).await;
    let (added, first) = test
        .suppress_mail_by_hand(&digest(4), T0, |row, added| {
            audit(
                "mail_suppression_add",
                json!({"id": row.id, "added": added}),
                &actor,
            )
        })
        .await
        .expect("suppressed");
    assert!(first);
    assert_eq!(added.reason, MailSuppressionReason::Manual);
    assert_eq!(added.source, MailEventSource::Operator);
    let (_, counted) = test
        .mail_suppression_lookup(&digest(4), T0 - DAY)
        .await
        .expect("looked up");
    assert_eq!(counted, 0, "the count of bounces for a while went");
    let (again, second) = test
        .suppress_mail_by_hand(&digest(4), T0 + 1, |row, added| {
            audit(
                "mail_suppression_add",
                json!({"id": row.id, "added": added}),
                &actor,
            )
        })
        .await
        .expect("asked again");
    assert!(!second);
    assert_eq!(again.id, added.id);

    let lifted = test
        .lift_mail_suppression(&added.id, |row| {
            audit("mail_suppression_lift", json!({"id": row.id}), &actor)
        })
        .await
        .expect("lifted")
        .expect("it was there");
    assert_eq!(lifted.id, added.id);
    assert_eq!(reason_of(&test, &digest(4)).await, None);
    let nothing = test
        .lift_mail_suppression(&added.id, |row| {
            audit("mail_suppression_lift", json!({"id": row.id}), &actor)
        })
        .await
        .expect("asked");
    assert!(nothing.is_none());
    let recorded = test
        .system()
        .texts_unchecked(
            "SELECT action || ':' || (detail->>'added') FROM operator_audit_log \
             WHERE action = 'mail_suppression_add' ORDER BY created_at, id",
        )
        .await
        .expect("the audit is read");
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    let lifts = test
        .system()
        .texts_unchecked(
            "SELECT action FROM operator_audit_log WHERE action = 'mail_suppression_lift'",
        )
        .await
        .expect("the audit is read");
    assert_eq!(
        lifts.len(),
        1,
        "a lift of nothing records nothing: {lifts:?}"
    );
    test.teardown().await;
}

/// The cursor a page of the list ended with.
fn cursor(next_before: Option<&str>) -> MailSuppressionCursor {
    MailSuppressionCursor::parse(next_before.expect("more to come")).expect("a cursor it wrote")
}

/// The list is read a page at a time, the most recently suppressed first; the cursor
/// names a place in that order, so the next page reads on after the suppression it was
/// taken from is lifted. An identifier alone is no cursor.
#[tokio::test]
async fn the_list_pages_newest_first_past_a_lifted_suppression() {
    let test = common::setup().await;
    let actor = common::user(&test, "operator").await;
    for n in 0..5_u8 {
        let digests = [digest(20 + n)];
        let id = format!("h-{n}");
        let at = T0 + i64::from(n) * DAY;
        take(&test, &event(&id, MailEventKind::HardBounce, &digests, at)).await;
    }
    let first = test.list_mail_suppressions(2, None).await.expect("a page");
    let ats: Vec<i64> = first.entries.iter().map(|row| row.suppressed_at).collect();
    assert_eq!(ats, [T0 + 4 * DAY, T0 + 3 * DAY]);
    let before = cursor(first.next_before.as_deref());
    test.lift_mail_suppression(&first.entries[1].id, |row| {
        audit("mail_suppression_lift", json!({"id": row.id}), &actor)
    })
    .await
    .expect("lifted")
    .expect("it was there");
    let second = test
        .list_mail_suppressions(2, Some(&before))
        .await
        .expect("a page");
    let ats: Vec<i64> = second.entries.iter().map(|row| row.suppressed_at).collect();
    assert_eq!(ats, [T0 + 2 * DAY, T0 + DAY], "read on past the lifted one");
    let last = test
        .list_mail_suppressions(
            MAIL_SUPPRESSIONS_MAX_PAGE + 1,
            Some(&cursor(second.next_before.as_deref())),
        )
        .await
        .expect("a page");
    assert_eq!(last.entries.len(), 1);
    assert_eq!(last.next_before, None, "the end of the list");
    assert_eq!(
        MailSuppressionCursor::parse(&fvoci_model::new_id()),
        None,
        "an identifier alone"
    );
    test.teardown().await;
}

/// A lookup reads the suppression and the count of bounces for a while as of one
/// moment: the bounce that reaches the threshold ends the count and puts the address
/// on the list in one transaction, and a lookup that reads across its commit sees
/// both changes or neither.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lookup_reads_the_list_and_the_count_as_of_one_moment() {
    let test = common::setup().await;
    let one = [digest(70)];
    take(&test, &event("s-70", MailEventKind::SoftBounce, &one, T0)).await;
    take(
        &test,
        &event("s-71", MailEventKind::SoftBounce, &one, T0 + 1),
    )
    .await;
    // What the bounce that reaches the threshold writes, held uncommitted with the
    // table of counts locked: the lookup has read the list when it stops at the count.
    let reached = format!(
        "LOCK TABLE mail_soft_bounces IN ACCESS EXCLUSIVE MODE; \
         DELETE FROM mail_soft_bounces WHERE address_digest = '{digest}'; \
         INSERT INTO mail_suppressions (id, address_digest, reason, source, first_seen_at, \
         last_seen_at, suppressed_at, event_count) VALUES ('{id}', '{digest}', \
         'soft_bounce_threshold', 'ses', '2027-01-15T08:00:00Z', '2027-01-15T08:00:01Z', \
         '2027-01-15T08:00:01Z', 3)",
        digest = one[0],
        id = fvoci_model::new_id(),
    );
    let mut gate = Gate::holding(&test, &reached).await;
    let store = test.store.clone();
    let lookup =
        tokio::spawn(async move { store.mail_suppression_lookup(&digest(70), T0 - DAY).await });
    gate.stopped(&lookup).await;
    gate.commit().await;
    let (row, counted) = ended(lookup).await.expect("looked up");
    assert_eq!(
        (row.map(|row| row.reason), counted),
        (None, 2),
        "as of before the bounce that reached the threshold"
    );
    let (row, counted) = test
        .mail_suppression_lookup(&digest(70), T0 - DAY)
        .await
        .expect("looked up");
    assert_eq!(
        (row.map(|row| row.reason), counted),
        (Some(MailSuppressionReason::SoftBounceThreshold), 0),
        "as of after it"
    );
    test.teardown().await;
}

/// A lift takes its address's turn, as the operator putting the address on the list
/// does: while the operator puts it there again, a lift of its suppression waits, and
/// then lifts the suppression the operator found there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lift_waits_for_the_operator_suppressing_its_address() {
    let test = common::setup().await;
    let actor = common::user(&test, "operator").await;
    let one = [digest(60)];
    take(&test, &event("h-60", MailEventKind::HardBounce, &one, T0)).await;
    let (on_list, _) = test
        .mail_suppression_lookup(&one[0], T0 - DAY)
        .await
        .expect("looked up");
    let on_list = on_list.expect("on the list");
    let mut gate = Gate::before(&test, "INSERT", "mail_suppressions", "true").await;
    let lift_store = gate.second_store(&test).await;
    let store = test.store.clone();
    let suppressor = actor.clone();
    let suppress = tokio::spawn(async move {
        let audit = |row: &fvoci_model::MailSuppression, added| {
            audit(
                "mail_suppression_add",
                json!({"id": row.id, "added": added}),
                &suppressor,
            )
        };
        store
            .suppress_mail_by_hand(&digest(60), T0 + 1, audit)
            .await
    });
    let suppressing = gate.stopped(&suppress).await;
    let id = on_list.id.clone();
    let lift = tokio::spawn(async move {
        let audit = |row: &fvoci_model::MailSuppression| {
            audit("mail_suppression_lift", json!({"id": row.id}), &actor)
        };
        lift_store.lift_mail_suppression(&id, audit).await
    });
    gate.waits_for(suppressing, &lift).await;
    gate.open().await;
    let (found, added) = ended(suppress).await.expect("suppressed");
    assert!(!added, "the operator found the suppression there");
    assert_eq!(found.id, on_list.id);
    let lifted = ended(lift).await.expect("lifted");
    assert_eq!(lifted.map(|row| row.id), Some(on_list.id), "then lifted it");
    assert_eq!(reason_of(&test, &one[0]).await, None);
    test.teardown().await;
}

/// The record of events and the windows of bounces for a while are forgotten after
/// their time; an event forgotten is taken again if it comes again.
#[tokio::test]
async fn old_events_and_windows_are_forgotten() {
    let test = common::setup().await;
    let one = [digest(30)];
    take(&test, &event("old", MailEventKind::SoftBounce, &one, T0)).await;
    take(
        &test,
        &event(
            "new",
            MailEventKind::Complaint,
            &[digest(31)],
            T0 + 40 * DAY,
        ),
    )
    .await;
    let gone = test
        .prune_mail_events(T0 + 30 * DAY, T0 + 30 * DAY - POLICY.window_millis)
        .await
        .expect("pruned");
    assert_eq!(gone, 2, "the old event and its window");
    let again = take(
        &test,
        &event("old", MailEventKind::SoftBounce, &one, T0 + 41 * DAY),
    )
    .await;
    assert!(!again.duplicate);
    let kept = take(
        &test,
        &event(
            "new",
            MailEventKind::Complaint,
            &[digest(31)],
            T0 + 41 * DAY,
        ),
    )
    .await;
    assert!(kept.duplicate);
    test.teardown().await;
}

/// The role a server runs as adds to and removes from the record of events, and never
/// changes a row of it.
#[tokio::test]
async fn the_record_of_events_is_not_changed_by_the_server() {
    let test = common::setup().await;
    take(
        &test,
        &event("e-1", MailEventKind::Complaint, &[digest(40)], T0),
    )
    .await;
    let mut conn = common::connect_past_the_store(&test.database_connection()).await;
    let privileges: (bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT has_table_privilege('mail_events', 'SELECT'), \
         has_table_privilege('mail_events', 'INSERT'), \
         has_table_privilege('mail_events', 'DELETE'), \
         has_table_privilege('mail_events', 'UPDATE'), \
         has_table_privilege('mail_events', 'TRUNCATE')",
    )
    .fetch_one(&mut conn)
    .await
    .expect("the privileges are read");
    assert_eq!(privileges, (true, true, true, false, false));
    let refused = sqlx::query("UPDATE mail_events SET event_id = 'other'")
        .execute(&mut conn)
        .await;
    assert!(refused.is_err(), "{refused:?}");
    test.teardown().await;
}

/// What a bounce for good or the operator's suppression of an address did, once it ends.
type Ended = Result<(), fvoci_store::StoreError>;

/// What puts the address on the list while a bounce for a while of it comes.
#[derive(Clone, Copy)]
enum Suppressor {
    HardBounce,
    Operator,
}

/// A bounce for a while of an address that another transaction is putting on the list
/// waits for that transaction, and is then counted on the list instead of in a window:
/// no count of bounces for a while stands beside a suppression of the same address.
async fn a_soft_bounce_waits_for_the_suppression(by: Suppressor) {
    let test = common::setup().await;
    let actor = common::user(&test, "operator").await;
    let mut gate = Gate::before(&test, "INSERT", "mail_suppressions", "true").await;
    let soft_store = gate.second_store(&test).await;
    let store = test.store.clone();
    let suppress = tokio::spawn(async move {
        let one = [digest(50)];
        match by {
            Suppressor::Operator => {
                let audit = |row: &fvoci_model::MailSuppression, _| {
                    audit("mail_suppression_add", json!({"id": row.id}), &actor)
                };
                store.suppress_mail_by_hand(&one[0], T0, audit).await?;
            }
            Suppressor::HardBounce => {
                let hard = event("h", MailEventKind::HardBounce, &one, T0);
                store.take_mail_event(&hard, POLICY).await?;
            }
        }
        Ended::Ok(())
    });
    let suppressing = gate.stopped(&suppress).await;
    let soft = tokio::spawn(async move {
        let one = [digest(50)];
        let soft = event("s", MailEventKind::SoftBounce, &one, T0 + 1);
        soft_store.take_mail_event(&soft, POLICY).await
    });
    gate.waits_for(suppressing, &soft).await;
    gate.open().await;
    ended(suppress).await.expect("the address is suppressed");
    let taken = ended(soft).await.expect("the soft bounce is taken");
    assert_eq!(taken.counted, 0, "counted on the list");
    let (row, counted) = test
        .mail_suppression_lookup(&digest(50), T0 - DAY)
        .await
        .expect("looked up");
    assert_eq!(counted, 0, "no window beside the list");
    assert_eq!(
        row.expect("on the list").event_count,
        2,
        "the bounce for a while is one more event of the suppression"
    );
    test.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_soft_bounce_waits_for_a_hard_bounce_of_its_address() {
    a_soft_bounce_waits_for_the_suppression(Suppressor::HardBounce).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_soft_bounce_waits_for_the_operator_suppressing_its_address() {
    a_soft_bounce_waits_for_the_suppression(Suppressor::Operator).await;
}
