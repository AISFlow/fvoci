use super::*;
use crate::Store;

#[tokio::test]
async fn what_a_write_notes_for_later_moves_no_revision() {
    // A handle of one organization: one of no organization moves nothing on what
    // only reads the tables of access anyway.
    let visibility = Visibility::default();
    let of_first = org(1);
    let old = visibility.version(of_first).await;
    let writing = visibility.writing(of_first);
    for text in [
        "INSERT INTO subscriptions (block_id) SELECT b.id FROM blocks AS b \
         JOIN containers AS bo ON bo.id = b.container_id",
        "INSERT INTO notification_outbox (org_id) SELECT w.org_id FROM containers AS bo \
         JOIN workspaces AS w ON w.id = bo.workspace_id",
        "INSERT INTO search_outbox (scope) SELECT 'block' FROM blocks AS b \
         JOIN containers AS bo ON bo.id = b.container_id",
    ] {
        writing.statement(text);
    }
    writing.settled();
    drop(writing);
    assert_eq!(visibility.version(of_first).await, old, "no access changed");

    for text in [
        "INSERT INTO container_members (container_id) SELECT id FROM containers",
        "UPDATE subscriptions SET notified_at = 1 WHERE block_id IN \
         (SELECT id FROM blocks WHERE container_id IN (SELECT id FROM containers))",
    ] {
        let before = visibility.version(of_first).await;
        let writing = visibility.writing(of_first);
        writing.statement(text);
        writing.settled();
        drop(writing);
        assert_ne!(visibility.version(of_first).await, before, "{text}");
    }
}

fn org(n: u128) -> Tenant {
    Tenant::Org(Uuid::from_u128(n))
}

#[tokio::test]
async fn a_dispatch_requires_the_same_settled_revision() {
    let visibility = Visibility::default();
    let old = visibility.version(Tenant::Unset).await;
    let writing = visibility.writing(Tenant::Unset);
    writing.statement("UPDATE workspace_members SET role = 'guest'");
    assert!(!visibility.if_current(old, || panic!("a writer is active")));
    writing.settled();
    drop(writing);
    assert!(!visibility.if_current(old, || panic!("the revision changed")));
    let current = visibility.version(Tenant::Unset).await;
    let mut sent = false;
    assert!(visibility.if_current(current, || sent = true));
    assert!(sent);
}

#[tokio::test]
async fn an_abandoned_write_stops_caching_for_a_while_but_not_dispatch() {
    // Longer than any test runs: the times are read from the count, not waited out.
    const SETTLE: Duration = Duration::from_secs(3600);
    let visibility = Visibility::settling_for(SETTLE);
    let unsettled_until = || {
        visibility
            .every
            .read()
            .expect("unpoisoned")
            .unsettled_until
            .expect("an abandoned write is unsettled")
    };
    let writing = visibility.writing(Tenant::Unset);
    writing.statement("DELETE FROM public_links");
    let abandoned = Instant::now();
    drop(writing);
    let until = unsettled_until();
    assert!(
        until >= abandoned + SETTLE && until <= Instant::now() + SETTLE,
        "unsettled for the settle time from when it was given up"
    );
    let unsettled = visibility.version(Tenant::Unset).await;
    assert!(!unsettled.cacheable(), "its outcome may still land");
    let mut sent = false;
    assert!(
        visibility.if_current(unsettled, || sent = true),
        "a dispatch checked against the store anew goes on"
    );
    assert!(sent);
    let writing = visibility.writing(Tenant::Unset);
    writing.statement("UPDATE containers SET title = 'later'");
    writing.settled();
    drop(writing);
    assert!(
        !visibility.version(Tenant::Unset).await.cacheable(),
        "another successful write does not prove the abandoned one settled"
    );
    assert_eq!(unsettled_until(), until, "nor moves its time");
    let every = *visibility.every.read().expect("unpoisoned");
    let just_before = until
        .checked_sub(Duration::from_millis(1))
        .expect("an instant");
    assert!(!every.settled_at(just_before));
    assert!(
        every.settled_at(until),
        "after the settle time reads are cached again"
    );
}

#[test]
fn an_abandoned_write_that_ends_last_brings_no_others_time_forward() {
    let now = Instant::now();
    let (early, late) = (now + Duration::from_secs(1), now + Duration::from_secs(2));
    let mut count = count::Count::default();
    count.start(1);
    count.start(2);
    count.end_many(1, Some(late), 3);
    count.end_many(1, Some(early), 4);
    assert!(
        !count.settled_at(early),
        "the one given up first, but ended last, does not end the other's time"
    );
    assert!(count.settled_at(late));
    count.start(5);
    count.end_many(1, None, 6);
    assert!(
        !count.settled_at(early),
        "a write that settled ends no abandoned one's time"
    );
}

#[tokio::test]
async fn one_organizations_writes_leave_anothers_revision() {
    let visibility = Visibility::default();
    let (first, second) = (org(1), org(2));
    let of_second = visibility.version(second).await;
    let of_everything = visibility.version(Tenant::Unset).await;
    let writing = visibility.writing(first);
    writing.statement("UPDATE container_members SET role = 'admin'");
    assert!(
        visibility.if_current(of_second, || {}),
        "a writer of the first organization does not hold up the second's dispatch"
    );
    writing.settled();
    drop(writing);
    assert_eq!(visibility.version(second).await, of_second);
    assert_ne!(visibility.version(Tenant::Unset).await, of_everything);
    assert!(!visibility.if_current(of_everything, || panic!("everything moved on")));

    assert_ne!(
        visibility.version(second).await.scope(),
        visibility.version(first).await.scope()
    );
}

#[tokio::test]
async fn the_systems_purge_of_the_trash_moves_no_revision() {
    let visibility = Visibility::default();
    let of_first = visibility.version(org(1)).await;
    let of_everything = visibility.version(Tenant::Unset).await;
    let writing = visibility.writing(Tenant::System);
    writing.statement("DELETE FROM deleted_containers WHERE deleted_at < 1");
    writing.statement(
        "DELETE FROM deleted_blocks WHERE NOT EXISTS (SELECT 1 FROM containers b \
         WHERE b.id = deleted_blocks.container_id)",
    );
    writing.statement("DELETE FROM blocks WHERE container_id = $1");
    assert!(
        visibility.if_current(of_first, || {}),
        "a pending purge holds up no organization's dispatch"
    );
    assert!(visibility.if_current(of_everything, || {}));
    drop(writing);
    assert_eq!(visibility.version(org(1)).await, of_first);
    assert_eq!(
        visibility.version(Tenant::Unset).await,
        of_everything,
        "not even abandoned"
    );
}

#[tokio::test]
async fn a_write_of_no_organization_to_who_may_see_what_moves_every_organization() {
    for tenant in [Tenant::Unset, Tenant::System] {
        let visibility = Visibility::default();
        let of_first = visibility.version(org(1)).await;
        let of_everything = visibility.version(Tenant::Unset).await;
        let writing = visibility.writing(tenant);
        writing.statement("UPDATE workspace_members SET role = 'guest'");
        assert!(
            !visibility.if_current(of_first, || panic!("a writer is active")),
            "{tenant:?} cannot say whose rows it writes"
        );
        assert!(!visibility.if_current(of_everything, || panic!("a writer is active")));
        writing.settled();
        drop(writing);
        assert_ne!(visibility.version(org(1)).await, of_first);
        assert_ne!(visibility.version(Tenant::Unset).await, of_everything);
    }
}

#[test]
fn what_a_statement_writes_is_told_from_what_it_reads() {
    assert!(writes_access("UPDATE workspace_members SET role = $1"));
    assert!(writes_access("INSERT INTO public_links (id) VALUES ($1)"));
    assert!(writes_access("DELETE FROM users WHERE id = $1"));
    assert!(writes_access(
        "WITH gone AS (DELETE FROM container_members RETURNING 1) SELECT 1"
    ));
    assert!(!writes_access("UPDATE users SET props = $1"));
    assert!(!writes_access(
        "DELETE FROM deleted_containers WHERE deleted_at < $1"
    ));
    assert!(!writes_access(
        "DELETE FROM deleted_blocks WHERE NOT EXISTS (SELECT 1 FROM containers b)"
    ));
    assert!(!writes_access(
        "DELETE FROM blocks WHERE container_id IN (SELECT id FROM containers)"
    ));
}

#[test]
fn a_dispatch_holds_only_its_own_organizations_writers() {
    let visibility = Visibility::default();
    let version = VisibilityVersion {
        reach: Reach::Org(Uuid::from_u128(1)),
        shared: 0,
        revision: 0,
        cacheable: true,
    };
    std::thread::scope(|scope| {
        let (entered, entering) = std::sync::mpsc::sync_channel(0);
        assert!(visibility.if_current(version, || {
            let visibility = &visibility;
            scope.spawn(move || {
                let writing = visibility.writing(org(2));
                writing.statement("DELETE FROM container_members");
                writing.settled();
                drop(writing);
                entered.send(()).expect("writer entered");
            });
            entering
                .recv_timeout(Duration::from_secs(5))
                .expect("another organization's writer goes on during the dispatch");
        }));
    });
}

#[tokio::test]
async fn an_abandoned_write_unsettles_its_own_organization_only() {
    let visibility = Visibility::settling_for(Duration::from_secs(60));
    let writing = visibility.writing(org(1));
    writing.statement("DELETE FROM container_members");
    drop(writing);
    assert!(!visibility.version(org(1)).await.cacheable());
    assert!(!visibility.version(Tenant::Unset).await.cacheable());
    assert!(
        visibility.version(org(2)).await.cacheable(),
        "another organization keeps its cache"
    );
    let writing = visibility.writing(Tenant::Unset);
    writing.statement("UPDATE organizations SET deleted_at = 1");
    drop(writing);
    assert!(
        !visibility.version(org(2)).await.cacheable(),
        "an abandoned write of every organization unsettles each"
    );
}

#[test]
fn a_write_of_a_teams_people_or_roles_moves_the_revision() {
    for statement in [
        "INSERT INTO team_members (team_id, org_id, workspace_id, user_id) VALUES ($1, $2, $3, $4)",
        "INSERT INTO container_teams (container_id, team_id, workspace_id, org_id, role) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (container_id, team_id, org_id) DO UPDATE SET role = EXCLUDED.role",
        "DELETE FROM teams WHERE id = $1",
    ] {
        assert!(affects_visibility(statement), "{statement}");
        assert!(writes_access(statement), "{statement}");
    }
}

#[test]
fn a_users_row_moves_the_revision_only_as_it_goes() {
    assert!(!affects_visibility(
        "UPDATE users SET props = $1 WHERE id = $2"
    ));
    assert!(!affects_visibility(
        "UPDATE users SET password = $1 WHERE id = $2"
    ));
    assert!(affects_visibility("DELETE FROM users WHERE id = $1"));
    assert!(affects_visibility("DELETE FROM blocks WHERE id = $1"));
    assert!(!affects_visibility("UPDATE blocks SET title = $1"));
}

#[test]
fn authorization_writers_cannot_enter_a_checked_dispatch() {
    let visibility = Visibility::default();
    let version = VisibilityVersion {
        reach: Reach::Every,
        shared: 0,
        revision: 0,
        cacheable: true,
    };
    std::thread::scope(|scope| {
        let (started, starting) = std::sync::mpsc::sync_channel(0);
        let (entered, entering) = std::sync::mpsc::sync_channel(0);
        assert!(visibility.if_current(version, || {
            let visibility = &visibility;
            scope.spawn(move || {
                let writing = visibility.writing(Tenant::Unset);
                started.send(()).expect("writer starts");
                writing.statement("DELETE FROM container_members");
                entered.send(()).expect("writer entered");
                writing.settled();
            });
            starting.recv().expect("writer attempted to enter");
            assert!(
                entering
                    .recv_timeout(std::time::Duration::from_millis(20))
                    .is_err(),
                "writer cannot enter until enqueue ends"
            );
        }));
        entering
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("writer enters after enqueue ends");
    });
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_write_marked_as_changing_no_access_leaves_the_revision() {
    use crate::StoreError;
    use crate::testing::TestDatabase;
    let database = TestDatabase::create().await;
    let store = Store::connect(database.database_connection())
        .await
        .expect("test store");
    let write = async |marked: bool| {
        store
            .transaction(async |scope| {
                let mut sql = scope.sql("UPDATE containers SET next_card_number = 1");
                if marked {
                    sql.changing_no_access();
                }
                scope.execute(sql).await?;
                Ok::<(), StoreError>(())
            })
            .await
            .expect("the write");
    };
    let before = store.visibility_version().await;
    write(true).await;
    assert_eq!(store.visibility_version().await, before, "a marked write");
    write(false).await;
    assert_ne!(
        store.visibility_version().await,
        before,
        "the same write unmarked"
    );
    store.close().await;
    database.remove().await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn confirmed_rollback_is_settled_but_abandoned_transaction_is_not() {
    use crate::StoreError;
    use crate::testing::TestDatabase;
    let database = TestDatabase::create().await;
    let store = Store::connect(database.database_connection())
        .await
        .expect("test store");
    let error: Result<(), StoreError> = store
        .transaction(async |scope| {
            let write = scope.sql("UPDATE containers SET title = title");
            scope.execute(write).await?;
            let invalid = scope.sql("SELECT missing_visibility_test_column FROM users");
            scope.fetch_optional(invalid).await?;
            Ok(())
        })
        .await;
    assert!(matches!(error, Err(StoreError::Database(_))));
    assert!(
        store.visibility_version().await.cacheable(),
        "rollback confirmed the failed write settled"
    );
    let reached = tokio::sync::Notify::new();
    let mut writing = Box::pin(store.transaction(async |scope| {
        let write = scope.sql("UPDATE containers SET title = title");
        scope.execute(write).await?;
        reached.notify_one();
        std::future::pending::<Result<(), StoreError>>().await
    }));
    tokio::select! {
        result = &mut writing => panic!("transaction must remain pending: {result:?}"),
        () = reached.notified() => {}
    }
    drop(writing);
    let version = store.inner.visibility.version(store.tenant).await;
    assert!(
        !version.cacheable(),
        "an abandoned transaction's reads are not cached until it settles"
    );
    let mut sent = false;
    assert!(store.if_visibility_current(version, || sent = true));
    assert!(sent, "a dispatch checked anew is not refused for it");
    store.close().await;
    database.remove().await;
}

#[tokio::test]
async fn a_dispatch_holds_up_no_request_and_one_that_panics_poisons_nothing() {
    let visibility = Visibility::default();
    let (dispatched, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let version = visibility.version(Tenant::Org(dispatched)).await;

    // A request's read is stamped, and its stamp checked, while a dispatch queues
    // under the counts: from the very thread, which would never come back if either
    // waited for the dispatch.
    let mut stamped_meanwhile = false;
    assert!(visibility.if_current(version, || {
        stamped_meanwhile = visibility
            .stamp(dispatched, visibility.clock_now(), Instant::now())
            .is_some_and(|stamp| visibility.is_current(stamp, Instant::now()));
    }));
    assert!(
        stamped_meanwhile,
        "a request is stamped while a dispatch queues"
    );

    let panic_in_send = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        visibility.if_current(version, || panic!("caller callback panicked"));
    }));
    assert!(panic_in_send.is_err(), "callback panic propagates");

    // A write of that organization starts and ends, and one of another that names it
    // too: neither panics, on its way or as it drops.
    let writing = visibility.writing(Tenant::Org(dispatched));
    writing.invalidate();
    writing.settled();
    drop(writing);
    let writing = visibility.writing(Tenant::Org(other));
    writing.invalidate();
    writing.invalidate_of(dispatched);
    writing.settled();
    drop(writing);

    // Every writer ended: nothing waits for one, and the broadcasts go on.
    for tenant in [Tenant::Org(dispatched), Tenant::Org(other), Tenant::Unset] {
        let version = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            visibility.version(tenant),
        )
        .await
        .expect("no writer is left started");
        assert!(version.cacheable(), "{tenant:?} is settled");
    }
    // The dispatch's panic poisoned nothing: both organizations' reads are stamped.
    let fence = visibility.clock_now();
    let now = Instant::now();
    let stamp = visibility
        .stamp(dispatched, fence, now)
        .expect("the panic of a dispatch poisons nothing");
    assert!(visibility.stamp(other, fence, now).is_some());

    // A count a writer has taken, as it starts or ends, gives a request no stamp and
    // keeps none current, at once: the request asks the store.
    let count = visibility.org(dispatched);
    let taken = count.write().expect("unpoisoned");
    assert_eq!(visibility.stamp(dispatched, fence, now), None);
    assert!(!visibility.is_current(stamp, now));
    drop(taken);
    assert!(visibility.is_current(stamp, now), "and it was only taken");
}

#[tokio::test]
async fn a_poisoned_organization_count_keeps_its_writers_exact_and_caches_nothing() {
    let visibility = Visibility::default();
    let (poisoned, healthy) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let count = visibility.org(poisoned);
    let panicked = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _taken = count.write().expect("unpoisoned");
                panic!("a writer panics with the count taken");
            })
            .join()
    });
    assert!(panicked.is_err() && count.is_poisoned());

    let writing = visibility.writing(Tenant::Org(poisoned));
    writing.invalidate();
    writing.settled();
    drop(writing);
    let writing = visibility.writing(Tenant::Org(healthy));
    writing.invalidate();
    writing.invalidate_of(poisoned);
    writing.settled();
    drop(writing);
    for tenant in [Tenant::Org(poisoned), Tenant::Org(healthy), Tenant::Unset] {
        let version = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            visibility.version(tenant),
        )
        .await
        .expect("no writer is left started");
        assert!(version.cacheable(), "{tenant:?} is settled");
    }
    // A request's read of the poisoned organization is never stamped; another's is.
    let fence = visibility.clock_now();
    let now = Instant::now();
    assert_eq!(visibility.stamp(poisoned, fence, now), None);
    assert!(visibility.stamp(healthy, fence, now).is_some());
}
