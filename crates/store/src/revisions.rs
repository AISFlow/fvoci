//! Revisions a server keeps its cached reads in step with, read without waiting.
//!
//! A cached read depends on some of three things ([`ReadSet`]): who may see what in an
//! organization ([`crate::visibility`]), an account's credentials (`sessions`,
//! `api_tokens`, `api_token_workspaces`, `users`), and the rows of an organization's
//! boards (`containers`). Each is kept in counts that a write moves on as it starts,
//! before its first statement of them runs, and again as it ends, after its commit or
//! rollback returned; a count also holds how many of its writes are under way, and
//! until when its reads are not cached after one was abandoned (its future dropped
//! between its first such statement and its commit or rollback).
//!
//! Every move of a count takes the next value of one clock as the count's revision. A
//! reader takes a [`Fence`] before it reads the store and, once it knows whose rows it
//! read, asks for a [`Stamp`] ([`Store::stamp`]): one is given only if no write of what
//! it depends on was under way at any time since the fence, and none is abandoned and
//! unsettled. Such a read saw every write that ended before it, and stays current for
//! as long as the stamp does ([`Store::is_current`]). Nothing here waits: a write under
//! way makes a read uncacheable, and its reader asks the store as if nothing were
//! cached.
//!
//! Accounts and organizations are spread over [`BUCKETS`] counts by their identifiers:
//! two that share one move each other's reads on, which is a read more and never one
//! less. A write that does not say whose account it writes ([`Declared::account`]),
//! one of boards through a handle of no organization, and one whose text this store
//! cannot place ([`Written::Unknown`]) move the count of their kind that every stamp
//! includes. A write that only moves a counter no cached read holds says so
//! ([`Counter`]), and its text is held to it.
//!
//! A commit whose outcome was not known when its write was abandoned, and that lands
//! after the settle time, moves no revision: a read cached after the settle time and
//! before it lands stays current until the next write of its scope, or until the
//! greatest age the server gives what it caches.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use sqlx::types::Uuid;

use crate::Store;
use crate::sql_writes::{self, Written};
use crate::visibility::{AccessStamp, Count, SETTLE};

/// How many counts the accounts are spread over, and the organizations' boards.
pub(crate) const BUCKETS: usize = 1024;

/// The tables of an account's credentials.
pub(crate) const ACCOUNT_TABLES: [&str; 4] =
    ["sessions", "api_tokens", "api_token_workspaces", "users"];

/// The table of an organization's boards.
pub(crate) const BOARD_TABLES: [&str; 1] = ["containers"];

/// A clock that only goes forward: one value a move of a count.
#[derive(Debug, Default)]
pub(crate) struct Clock(AtomicU64);

impl Clock {
    /// The next value, for a move made under the lock of its count.
    pub(crate) fn tick(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// The last value given.
    pub(crate) fn now(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Where the clocks stood before a read: a write that moved a count of what the read
/// depends on after this is one the read may not have seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    pub(crate) visibility: u64,
    pub(crate) revisions: u64,
    /// When it was taken: the age of what is read after it counts from here, so that
    /// what was changed past the store's writes before a read that came back late is
    /// not kept any longer for it.
    pub(crate) at: Instant,
}

impl Fence {
    /// This fence, for a read that also rests on another made after `earlier`: the
    /// writes it may not have seen are still those after this fence, and its age counts
    /// from the earlier of the two.
    #[must_use]
    pub fn aged_from(self, earlier: Self) -> Self {
        Self {
            at: self.at.min(earlier.at),
            ..self
        }
    }
}

/// What a cached read depends on, by identifier. A part that is not a valid
/// identifier makes the read uncacheable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReadSet<'a> {
    /// Who may see what in this organization (the visibility counts).
    pub access: Option<&'a str>,
    /// The credentials of this account.
    pub account: Option<&'a str>,
    /// The rows of this organization's boards.
    pub boards: Option<&'a str>,
}

/// The revisions a read was current at, for as long as they stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    access: Option<AccessStamp>,
    account: Option<BucketStamp>,
    boards: Option<BucketStamp>,
    read_at: Instant,
}

impl Stamp {
    /// When the read began ([`Fence`]): its age counts from here.
    #[must_use]
    pub fn read_at(&self) -> Instant {
        self.read_at
    }

    /// Whether this stamp was taken after `other`, of the same things, at revisions that
    /// moved on since or the same, by a read that began no sooner: a read under it is
    /// the newer of the two.
    #[must_use]
    pub fn supersedes(&self, other: &Self) -> bool {
        self != other
            && self.read_at >= other.read_at
            && newer_or_same(self.access, other.access, AccessStamp::newer_or_same)
            && newer_or_same(self.account, other.account, BucketStamp::newer_or_same)
            && newer_or_same(self.boards, other.boards, BucketStamp::newer_or_same)
    }
}

fn newer_or_same<T: Copy>(mine: Option<T>, other: Option<T>, newer: impl Fn(T, T) -> bool) -> bool {
    match (mine, other) {
        (Some(mine), Some(other)) => newer(mine, other),
        (None, None) => true,
        _ => false,
    }
}

/// The revisions of one bucket and of the count every stamp of its kind includes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BucketStamp {
    bucket: usize,
    all: u64,
    own: u64,
}

impl BucketStamp {
    fn newer_or_same(self, other: Self) -> bool {
        self.bucket == other.bucket && self.all >= other.all && self.own >= other.own
    }
}

/// A statement that moves only a counter that no cached read holds: its text must set
/// nothing else, or it is a write as any other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Counter {
    /// When a session or a token was last used (`last_used_at`, and a token's
    /// `last_used_address`). A cached session or token keeps the time it had, which a
    /// recorded use only moves on.
    Use,
    /// The number the next card of a board gets (`containers.next_card_number`), which
    /// no board read holds.
    CardNumber,
}

impl Counter {
    fn holds(self, text: &str) -> bool {
        match self {
            Self::Use => {
                sql_writes::only_sets(text, "sessions", &["last_used_at"])
                    || sql_writes::only_sets(
                        text,
                        "api_tokens",
                        &["last_used_at", "last_used_address"],
                    )
            }
            Self::CardNumber => sql_writes::only_sets(text, "containers", &["next_card_number"]),
        }
    }
}

/// What a statement says of itself beyond its text ([`crate::db::Sql::of_account`],
/// [`crate::db::Sql::moving_counter`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    /// The account every row of the credentials it writes is of.
    pub(crate) account: Option<Uuid>,
    /// The counter it alone moves.
    pub(crate) counter: Option<Counter>,
}

/// One kind of count: one every stamp of the kind includes, and the buckets.
#[derive(Debug)]
struct Family {
    all: Mutex<Count>,
    buckets: Box<[Mutex<Count>]>,
}

impl Default for Family {
    fn default() -> Self {
        Self {
            all: Mutex::default(),
            buckets: (0..BUCKETS).map(|_| Mutex::default()).collect(),
        }
    }
}

impl Family {
    fn count(&self, key: Key) -> &Mutex<Count> {
        match key {
            Key::All => &self.all,
            Key::Bucket(bucket) => &self.buckets[bucket],
        }
    }

    /// The stamp of `bucket` if no write of it or of all was under way since `fence`.
    fn stamp(&self, bucket: usize, fence: u64, now: Instant) -> Option<BucketStamp> {
        let all = idle_since(&self.all, fence, now)?;
        let own = idle_since(&self.buckets[bucket], fence, now)?;
        Some(BucketStamp { bucket, all, own })
    }

    fn is_current(&self, stamp: BucketStamp, now: Instant) -> bool {
        current(&self.all, stamp.all, now) && current(&self.buckets[stamp.bucket], stamp.own, now)
    }
}

/// The revision of `count` if it is idle, settled and moved last before `fence`; `None`
/// also for a lock poisoned by a panic, which caches nothing.
fn idle_since(count: &Mutex<Count>, fence: u64, now: Instant) -> Option<u64> {
    let count = count.lock().ok()?;
    (count.writers == 0 && count.revision <= fence && count.settled_at(now))
        .then_some(count.revision)
}

fn current(count: &Mutex<Count>, revision: u64, now: Instant) -> bool {
    count.lock().is_ok_and(|count| {
        count.writers == 0 && count.revision == revision && count.settled_at(now)
    })
}

/// Which count of a kind a write moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    All,
    Bucket(usize),
}

/// The bucket of an identifier: of its last bytes, which are random in the identifiers
/// the server makes.
pub(crate) fn bucket_of(id: Uuid) -> usize {
    let bytes = id.as_bytes();
    usize::from(u16::from_le_bytes([bytes[14], bytes[15]])) % BUCKETS
}

/// Which kind a count is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Account,
    Boards,
}

/// The counts of accounts and of boards, and their clock.
#[derive(Debug)]
pub(crate) struct Revisions {
    clock: Clock,
    accounts: Family,
    boards: Family,
    settle: Duration,
}

impl Default for Revisions {
    fn default() -> Self {
        Self::settling_for(SETTLE)
    }
}

impl Revisions {
    pub(crate) fn settling_for(settle: Duration) -> Self {
        Self {
            clock: Clock::default(),
            accounts: Family::default(),
            boards: Family::default(),
            settle,
        }
    }

    fn family(&self, kind: Kind) -> &Family {
        match kind {
            Kind::Account => &self.accounts,
            Kind::Boards => &self.boards,
        }
    }

    /// A write of a handle of `org`'s boards, or of none.
    pub(crate) fn writing(&self, org: Option<Uuid>) -> Writing<'_> {
        Writing {
            revisions: self,
            org,
            started: Mutex::default(),
            finished: AtomicBool::new(false),
        }
    }

    fn account_stamp(&self, account: Uuid, fence: u64, now: Instant) -> Option<BucketStamp> {
        self.accounts.stamp(bucket_of(account), fence, now)
    }

    fn boards_stamp(&self, org: Uuid, fence: u64, now: Instant) -> Option<BucketStamp> {
        self.boards.stamp(bucket_of(org), fence, now)
    }
}

/// Lives outside the connection or transaction future, its commit or rollback included.
#[derive(Debug)]
pub(crate) struct Writing<'a> {
    revisions: &'a Revisions,
    /// The organization of the handle, whose boards its writes of boards are: a handle
    /// of an organization reaches no other's rows, for its wall is never open (only
    /// [`crate::Tenant::System`]'s is, which names none and so moves every
    /// organization's), and the one organization it may move its wall to is one it is
    /// making, of which nothing was read yet (`Scope::in_new_organization`).
    org: Option<Uuid>,
    /// The counts this write moved on as it started, each once.
    started: Mutex<Vec<(Kind, Key)>>,
    finished: AtomicBool,
}

impl Writing<'_> {
    /// Moves on what a statement that may write is about to change, before it runs.
    pub(crate) fn statement(&self, text: &str, declared: Declared) {
        if let Some(counter) = declared.counter {
            let held = counter.holds(text);
            debug_assert!(
                held,
                "a statement marked as moving {counter:?} sets more: {text}"
            );
            if held {
                return;
            }
        }
        let written = sql_writes::written(text);
        let placed = written != Written::Unknown;
        if written.touches(&ACCOUNT_TABLES) {
            let key = declared
                .account
                .filter(|_| placed)
                .map_or(Key::All, |account| Key::Bucket(bucket_of(account)));
            self.start(Kind::Account, key);
        }
        if written.touches(&BOARD_TABLES) {
            let key = self
                .org
                .filter(|_| placed)
                .map_or(Key::All, |org| Key::Bucket(bucket_of(org)));
            self.start(Kind::Boards, key);
        }
    }

    fn start(&self, kind: Kind, key: Key) {
        // What this write started, poisoned or not: a write moves its revisions whatever
        // panicked before it.
        let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
        if started.contains(&(kind, key)) {
            return;
        }
        let family = self.revisions.family(kind);
        // A count whose lock a panic poisoned caches nothing anyway ([`idle_since`]).
        if let Ok(mut count) = family.count(key).lock() {
            count.start(self.revisions.clock.tick());
            started.push((kind, key));
        }
    }

    /// Marks the transaction as cleanly committed or rolled back before `Drop`.
    pub(crate) fn settled(&self) {
        self.finished.store(true, Ordering::Relaxed);
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        let started = self
            .started
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if started.is_empty() {
            return;
        }
        let unsettled = (!*self.finished.get_mut()).then(|| Instant::now() + self.revisions.settle);
        for (kind, key) in started.drain(..) {
            if let Ok(mut count) = self.revisions.family(kind).count(key).lock() {
                count.end_many(1, unsettled, self.revisions.clock.tick());
            }
        }
    }
}

impl Store {
    /// Where the revisions stand: taken before a read of the store whose answer may be
    /// cached, and handed to [`Store::stamp`] after it.
    #[must_use]
    pub fn fence(&self) -> Fence {
        Fence {
            visibility: self.inner.visibility.clock_now(),
            revisions: self.inner.revisions.clock.now(),
            at: Instant::now(),
        }
    }

    /// The stamp of a read made after `fence` of what `reads` names, if it may be
    /// cached: no write of any of it was under way since the fence, none abandoned is
    /// unsettled, and every identifier is one. `None` otherwise, and the read's answer
    /// is used once.
    #[must_use]
    pub fn stamp(&self, fence: Fence, reads: ReadSet<'_>) -> Option<Stamp> {
        let now = Instant::now();
        let access = match reads.access {
            Some(org) => Some(self.inner.visibility.stamp(
                Uuid::parse_str(org).ok()?,
                fence.visibility,
                now,
            )?),
            None => None,
        };
        let revisions = &self.inner.revisions;
        let account = match reads.account {
            Some(account) => Some(revisions.account_stamp(
                Uuid::parse_str(account).ok()?,
                fence.revisions,
                now,
            )?),
            None => None,
        };
        let boards = match reads.boards {
            Some(org) => {
                Some(revisions.boards_stamp(Uuid::parse_str(org).ok()?, fence.revisions, now)?)
            }
            None => None,
        };
        Some(Stamp {
            access,
            account,
            boards,
            read_at: fence.at,
        })
    }

    /// Whether what was read under `stamp` is still what the store holds: no write of
    /// it started since, and none is under way or abandoned and unsettled.
    #[must_use]
    pub fn is_current(&self, stamp: &Stamp) -> bool {
        let now = Instant::now();
        let revisions = &self.inner.revisions;
        stamp
            .access
            .is_none_or(|access| self.inner.visibility.is_current(access, now))
            && stamp
                .account
                .is_none_or(|account| revisions.accounts.is_current(account, now))
            && stamp
                .boards
                .is_none_or(|boards| revisions.boards.is_current(boards, now))
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Revisions>();
    assert_send_sync::<Stamp>();
    assert_send_sync::<Fence>();
};

#[cfg(feature = "test-util")]
mod held;
#[cfg(feature = "test-util")]
pub use held::HeldWrite;

#[cfg(test)]
mod tests;
