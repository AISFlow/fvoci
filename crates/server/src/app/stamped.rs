//! Reads of the store kept for the requests that come after, for as long as the store
//! says they are current ([`Store::is_current`]) and no longer than [`MAX_AGE`].
//!
//! A read is kept with the [`Stamp`] the store gave it ([`Store::stamp`]): only a read
//! no write of what it depends on was under way during, so one that saw every write
//! that ended before it. It is answered again while no such write started since, none
//! is under way, and none abandoned is unsettled. Nothing here waits: a read that is
//! not current, or was never stamped, is made anew by its caller.
//!
//! A cache holds at most so many entries and so many bytes ([`Limits`]); past either,
//! the entries put in first go first. A lock poisoned by a panic is a cache that
//! answers nothing and keeps nothing: the store is asked as if nothing were kept.
//!
//! Only requests that change nothing (`GET`, `HEAD`) are answered from these caches,
//! and only while this process holds the lock of the server of its database
//! ([`Reuse`]): every other request, and every request of a process that is not the
//! one server of its database, asks the store.

use std::borrow::Borrow;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use fvoci_store::{Stamp, Store};

/// The longest a read is answered from a cache, current or not: what was changed past
/// the store's writes (an operator's statement, a restore, a commit that landed after
/// its write was given up) is read again within it.
pub const MAX_AGE: Duration = Duration::from_secs(5);

/// The greatest age of the reads of one server's caches, shared by them: [`MAX_AGE`],
/// unless a test sets another (`App::set_cached_reads_max_age`).
#[derive(Debug, Clone)]
pub(crate) struct MaxAge(Arc<AtomicU64>);

impl Default for MaxAge {
    fn default() -> Self {
        Self(Arc::new(AtomicU64::new(millis(MAX_AGE))))
    }
}

impl MaxAge {
    fn get(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::Relaxed))
    }

    #[cfg(feature = "test-util")]
    fn set(&self, age: Duration) {
        self.0.store(millis(age), Ordering::Relaxed);
    }
}

fn millis(age: Duration) -> u64 {
    u64::try_from(age.as_millis()).unwrap_or(u64::MAX)
}

/// What an entry costs beyond what its key and value hold elsewhere: the map's and the
/// queue's share, and the entry's own fields.
const ENTRY_OVERHEAD: usize = 96;

/// Whether a lookup may be answered from what an earlier one read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reuse {
    /// Every lookup asks the store: a request that changes something, or one of a
    /// process that does not hold the lock of the server of its database.
    #[default]
    Never,
    /// A lookup is answered from a cache while what it read is current.
    WhileCurrent,
}

impl Reuse {
    /// Whether a cached read may answer.
    #[must_use]
    pub fn allows(self) -> bool {
        self == Self::WhileCurrent
    }
}

/// How much one cache holds at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Entries.
    pub(crate) entries: usize,
    /// Bytes, of the keys and values and what they hold.
    pub(crate) bytes: usize,
}

/// One kept read, as old as its stamp's read ([`Stamp::read_at`]).
#[derive(Debug)]
struct Entry<V> {
    value: V,
    stamp: Stamp,
    weight: usize,
    /// Which insertion of its key this is: the queue's older mentions of the key are
    /// of insertions that were replaced.
    generation: u64,
}

#[derive(Debug)]
struct Entries<K, V> {
    map: HashMap<K, Entry<V>>,
    /// The keys in the order they were put in, each with the generation it was put in
    /// with: the first to go when the cache is full.
    order: VecDeque<(K, u64)>,
    bytes: usize,
    generation: u64,
}

impl<K, V> Default for Entries<K, V> {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            generation: 0,
        }
    }
}

/// A cache of reads of the store, each kept with its stamp.
#[derive(Debug)]
pub(crate) struct Stamped<K, V> {
    entries: RwLock<Entries<K, V>>,
    limits: Limits,
    max_age: MaxAge,
}

impl<K: Eq + Hash + Clone, V: Clone> Stamped<K, V> {
    pub(crate) fn new(limits: Limits, max_age: MaxAge) -> Self {
        Self {
            entries: RwLock::default(),
            limits,
            max_age,
        }
    }

    /// What was read for `key`, if it is still current and younger than its greatest
    /// age ([`MAX_AGE`]), counted from when the read began.
    pub(crate) fn get<Q>(&self, store: &Store, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.get_at(store, key, Instant::now())
            .map(|(value, _)| value)
    }

    /// What was read for `key`, as [`Self::get`], together with what `then` looks up
    /// after it: only if the read is still current once `then` has looked. It was
    /// current before `then` looked and after, and a write moves the revisions of what
    /// it writes both when it starts and when it ends, so it was current all the while:
    /// the two held together at the moment `then` looked, and no write between them
    /// pairs what this read with what `then` read after that write.
    pub(crate) fn get_together<Q, T>(
        &self,
        store: &Store,
        key: &Q,
        then: impl FnOnce() -> Option<T>,
    ) -> Option<(V, T)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (value, stamp) = self.get_at(store, key, Instant::now())?;
        let other = then()?;
        store.is_current(&stamp).then_some((value, other))
    }

    fn get_at<Q>(&self, store: &Store, key: &Q, now: Instant) -> Option<(V, Stamp)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let entries = self.entries.read().ok()?;
        let entry = entries.map.get(key)?;
        let fresh = now.saturating_duration_since(entry.stamp.read_at()) < self.max_age.get();
        (fresh && store.is_current(&entry.stamp)).then(|| (entry.value.clone(), entry.stamp))
    }

    /// Keeps what was read for `key` under `stamp`, at the cost of `heap` bytes beyond
    /// the key's and the value's own size. Kept only while the stamp is current and the
    /// read younger than its greatest age, counted from when it began, and in place of
    /// what is kept for the key unless that was read later: a read that comes back late
    /// keeps nothing, and one that took longer than it may be kept is not kept at all.
    pub(crate) fn insert(&self, store: &Store, key: K, value: V, stamp: Stamp, heap: usize) {
        self.insert_at(store, (key, value), stamp, heap, Instant::now());
    }

    fn insert_at(
        &self,
        store: &Store,
        (key, value): (K, V),
        stamp: Stamp,
        heap: usize,
        now: Instant,
    ) {
        if now.saturating_duration_since(stamp.read_at()) >= self.max_age.get()
            || !store.is_current(&stamp)
        {
            return;
        }
        let weight = heap
            .saturating_add(size_of::<K>().saturating_mul(2))
            .saturating_add(size_of::<V>())
            .saturating_add(ENTRY_OVERHEAD);
        if weight > self.limits.bytes || self.limits.entries == 0 {
            return;
        }
        let Ok(mut entries) = self.entries.write() else {
            return;
        };
        if let Some(kept) = entries.map.get(&key)
            && kept.stamp.supersedes(&stamp)
        {
            return;
        }
        if let Some(replaced) = entries.map.remove(&key) {
            entries.bytes -= replaced.weight;
        }
        entries.make_room(self.limits, weight);
        entries.generation += 1;
        let generation = entries.generation;
        entries.order.push_back((key.clone(), generation));
        entries.bytes += weight;
        entries.map.insert(
            key,
            Entry {
                value,
                stamp,
                weight,
                generation,
            },
        );
    }

    /// Changes what is kept for `key` in place, keeping its stamp and its age: for what
    /// a cached value holds that no stamp covers, such as when a session was last used.
    pub(crate) fn update<Q>(&self, key: &Q, change: impl FnOnce(&mut V))
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        if let Ok(mut entries) = self.entries.write()
            && let Some(entry) = entries.map.get_mut(key)
        {
            change(&mut entry.value);
        }
    }
}

impl<K: Eq + Hash + Clone, V> Entries<K, V> {
    /// Lets the entries put in first go until one of `weight` fits.
    fn make_room(&mut self, limits: Limits, weight: usize) {
        while self.map.len() >= limits.entries || self.bytes + weight > limits.bytes {
            let Some((key, generation)) = self.order.pop_front() else {
                break;
            };
            if self
                .map
                .get(&key)
                .is_some_and(|entry| entry.generation == generation)
                && let Some(gone) = self.map.remove(&key)
            {
                self.bytes -= gone.weight;
            }
        }
        // The mentions of keys that were put in again, which nothing pops while the
        // cache has room: never more than one a kept entry, and as many again.
        if self.order.len() > limits.entries.saturating_mul(2) {
            let map = &self.map;
            self.order.retain(|(key, generation)| {
                map.get(key)
                    .is_some_and(|entry| entry.generation == *generation)
            });
        }
    }
}

/// Whether a handle's lookups reuse what an earlier request read.
impl super::App {
    /// The same handle, for a request that changes nothing (`GET`, `HEAD`): what it is
    /// let into may be answered from what an earlier request read, while that is
    /// current (this module). Every other request asks the store.
    #[must_use]
    pub(crate) fn reusing_cached_reads(&self) -> Self {
        let mut app = self.clone();
        app.reach.reuse = Reuse::WhileCurrent;
        app
    }

    /// The same handle, every lookup of which asks the store: for a read whose count of
    /// store calls must not tell what it found, such as which of the boards a question
    /// names the user reads ([`super::App::container_access`] keeps only what it grants).
    #[must_use]
    pub(crate) fn asking_the_store(&self) -> Self {
        let mut app = self.clone();
        app.reach.reuse = Reuse::Never;
        app
    }

    /// Whether this handle's lookups may be answered from what an earlier request
    /// read: where its request said so (`reusing_cached_reads`), and only while
    /// this process holds the lock of the server of its database. A process that does
    /// not is not the one server of its database, and does not see every write of it.
    #[must_use]
    pub fn cached_reads(&self) -> Reuse {
        self.reuse_where(self.reach.reuse)
    }

    /// Sets how long a read is answered from the caches of this server at most, in place
    /// of [`MAX_AGE`]: longer for a test that counts the calls of the store over more
    /// than [`MAX_AGE`] of a slow machine, shorter for one that waits for a read to go.
    /// It holds for what is kept already too.
    #[cfg(feature = "test-util")]
    pub fn set_cached_reads_max_age(&self, age: Duration) {
        self.authenticator().cached_reads_max_age().set(age);
    }

    /// `asked`, where this process holds the lock of the server of its database;
    /// [`Reuse::Never`] where it does not ([`Self::cached_reads`]).
    #[must_use]
    pub fn reuse_where(&self, asked: Reuse) -> Reuse {
        if asked.allows() && self.holds_server_lock() {
            Reuse::WhileCurrent
        } else {
            Reuse::Never
        }
    }
}

#[cfg(test)]
mod tests;
