use fvoci_store::ReadSet;

use super::*;

const ORG: &str = "0193a6f0-0000-7000-8000-000000000001";

const ROOMY: Limits = Limits {
    entries: 16,
    bytes: 1 << 20,
};

/// A store on the database of the tests' server, with no schema: a write of the boards
/// is one of a table of its transaction alone ([`WRITE_OF_BOARDS`]).
async fn store() -> Store {
    fvoci_store::testing::store_on_the_server().await
}

/// A write of the boards (`containers`), held while it is under way: of a table that
/// lives as long as its transaction.
const WRITE_OF_BOARDS: &[&str] = &[
    "CREATE TEMPORARY TABLE containers (id uuid) ON COMMIT DROP",
    "UPDATE containers SET id = id",
];

fn stamp(store: &Store) -> Stamp {
    store
        .stamp(
            store.fence(),
            ReadSet {
                boards: Some(ORG),
                ..ReadSet::default()
            },
        )
        .expect("nothing is under way")
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_read_is_answered_until_a_write_of_it_starts() {
    let store = store().await;
    let cache = Stamped::new(ROOMY, MaxAge::default());
    cache.insert(&store, "k".to_owned(), 1, stamp(&store), 0);
    assert_eq!(cache.get(&store, "k"), Some(1), "current");
    let held = store.hold_write_for_test(WRITE_OF_BOARDS).await;
    assert_eq!(cache.get(&store, "k"), None, "a write is under way");
    held.release().await.expect("the write commits");
    assert_eq!(cache.get(&store, "k"), None, "and it ended");
    assert_eq!(cache.get(&store, "other"), None, "nothing was kept for it");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_read_is_not_kept_past_its_greatest_age() {
    let store = store().await;
    let cache = Stamped::new(ROOMY, MaxAge::default());
    cache.insert(&store, "k".to_owned(), 1, stamp(&store), 0);
    let now = Instant::now();
    assert_eq!(value_at(&cache, &store, now), Some(1), "young");
    assert_eq!(
        value_at(&cache, &store, now + MAX_AGE),
        None,
        "as old as it may be"
    );
}

fn value_at(cache: &Stamped<String, i32>, store: &Store, now: Instant) -> Option<i32> {
    cache.get_at(store, "k", now).map(|(value, _)| value)
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_read_is_as_old_as_when_it_began() {
    let store = store().await;
    let cache = Stamped::new(ROOMY, MaxAge::default());
    let stamp = stamp(&store);
    let began = stamp.read_at();
    let just_before = began + MAX_AGE.saturating_sub(Duration::from_millis(1));
    cache.insert_at(&store, ("k".to_owned(), 1), stamp, 0, began + MAX_AGE);
    assert_eq!(
        value_at(&cache, &store, began),
        None,
        "a read that came back as old as it may be is not kept"
    );
    cache.insert_at(&store, ("k".to_owned(), 1), stamp, 0, just_before);
    assert_eq!(
        value_at(&cache, &store, just_before),
        Some(1),
        "one that came back sooner is kept for the rest of its age"
    );
    assert_eq!(
        value_at(&cache, &store, began + MAX_AGE),
        None,
        "and no longer than from when it began"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_read_is_given_with_another_only_if_it_held_while_the_other_was_looked_up() {
    let store = store().await;
    let decisions = Stamped::new(ROOMY, MaxAge::default());
    let boards = Stamped::new(ROOMY, MaxAge::default());
    decisions.insert(&store, "k".to_owned(), "may see", stamp(&store), 0);
    boards.insert(&store, "k".to_owned(), "as it was", stamp(&store), 0);
    assert_eq!(
        decisions.get_together(&store, "k", || boards.get(&store, "k")),
        Some(("may see", "as it was")),
        "both current"
    );
    // Between the two lookups a write moves what the decision rests on, and the board
    // is read again after it and kept: the decision is not given with that board.
    let together = decisions.get_together(&store, "k", || {
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                store
                    .hold_write_for_test(WRITE_OF_BOARDS)
                    .await
                    .release()
                    .await
                    .expect("the write commits");
            });
        });
        boards.insert(&store, "k".to_owned(), "as it is now", stamp(&store), 0);
        boards.get(&store, "k")
    });
    assert_eq!(
        together, None,
        "a decision read before the write is not paired with a board read after it"
    );
    assert_eq!(boards.get(&store, "k"), Some("as it is now"));
    assert_eq!(decisions.get(&store, "k"), None, "nor current itself");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_stamp_that_is_no_longer_current_keeps_nothing() {
    let store = store().await;
    let cache = Stamped::new(ROOMY, MaxAge::default());
    let late = stamp(&store);
    store
        .hold_write_for_test(WRITE_OF_BOARDS)
        .await
        .release()
        .await
        .expect("the write commits");
    cache.insert(&store, "k".to_owned(), 0, stamp(&store), 0);
    cache.insert(&store, "k".to_owned(), 1, late, 0);
    assert_eq!(
        cache.get(&store, "k"),
        Some(0),
        "the read that came back late replaced nothing"
    );
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn the_entries_put_in_first_go_first() {
    let store = store().await;
    let cache = Stamped::new(
        Limits {
            entries: 2,
            bytes: 1 << 20,
        },
        MaxAge::default(),
    );
    for (key, value) in [("a", 1), ("b", 2), ("a", 3), ("c", 4)] {
        cache.insert(&store, key.to_owned(), value, stamp(&store), 0);
    }
    assert_eq!(cache.get(&store, "a"), Some(3), "put in again after b");
    assert_eq!(cache.get(&store, "b"), None, "the first to go");
    assert_eq!(cache.get(&store, "c"), Some(4), "the last");
    let entries = cache.entries.read().expect("unpoisoned");
    assert_eq!(entries.map.len(), 2, "within its entries");
    assert!(entries.order.len() <= 4, "{} mentions", entries.order.len());
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_cache_holds_no_more_bytes_than_it_may() {
    let store = store().await;
    let one = size_of::<String>() * 2 + size_of::<u8>() + ENTRY_OVERHEAD + 1_000;
    let cache = Stamped::new(
        Limits {
            entries: 100,
            bytes: one * 3,
        },
        MaxAge::default(),
    );
    for key in ["a", "b", "c", "d"] {
        cache.insert(&store, key.to_owned(), 0_u8, stamp(&store), 1_000);
    }
    assert_eq!(cache.get(&store, "a"), None, "made room for d");
    assert_eq!(cache.get(&store, "d"), Some(0), "kept");
    assert!(
        cache.entries.read().expect("unpoisoned").bytes <= one * 3,
        "within its bytes"
    );
    cache.insert(&store, "huge".to_owned(), 0, stamp(&store), one * 3);
    assert_eq!(cache.get(&store, "huge"), None, "larger than the cache");
    assert_eq!(cache.get(&store, "d"), Some(0), "and nothing went for it");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_change_in_place_keeps_the_stamp() {
    let store = store().await;
    let cache = Stamped::new(ROOMY, MaxAge::default());
    cache.insert(&store, "k".to_owned(), 1, stamp(&store), 0);
    cache.update("k", |value| *value = 2);
    cache.update("absent", |value| *value = 9);
    assert_eq!(cache.get(&store, "k"), Some(2), "changed and current");
    assert_eq!(cache.get(&store, "absent"), None, "nothing was made");
}

#[tokio::test]
#[ignore = "needs PostgreSQL: cargo xtask test runs it"]
async fn a_poisoned_cache_answers_nothing_and_does_not_panic() {
    let store = store().await;
    let cache = std::sync::Arc::new(Stamped::new(ROOMY, MaxAge::default()));
    cache.insert(&store, "k".to_owned(), 1, stamp(&store), 0);
    let poisoning = std::sync::Arc::clone(&cache);
    let _ = std::thread::spawn(move || {
        let _entries = poisoning.entries.write().expect("unpoisoned");
        panic!("poisons the lock");
    })
    .join();
    assert_eq!(cache.get(&store, "k"), None, "nothing is answered");
    cache.insert(&store, "j".to_owned(), 1, stamp(&store), 0);
    cache.update("k", |value| *value = 2);
    assert_eq!(cache.get(&store, "j"), None, "nothing is kept");
}

#[test]
fn only_a_lookup_that_may_reuse_does() {
    assert!(!Reuse::default().allows(), "never, unless said");
    assert!(Reuse::WhileCurrent.allows(), "while current");
}
