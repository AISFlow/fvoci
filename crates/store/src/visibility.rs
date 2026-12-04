//! Revisions for cached authorization reads, spanning the whole writing transaction.
//!
//! Each organization has a revision of its own, which its writes move on, behind a
//! lock of its own: what one organization writes neither empties another's cached
//! reads nor waits for another's dispatch. A reader of no organization takes a
//! revision that every write moves on.
//!
//! A write through a handle of no organization or of every one ([`Tenant::Unset`],
//! [`Tenant::System`]: the housekeeping, the steps after a migration, finding out whose
//! something is) moves no organization's revision for what it throws away of the
//! trash, which changes nobody's access. One that writes a table of who may see what
//! (memberships, sharing, boards, workspaces, organizations, providers) cannot say
//! whose rows those were, and moves every organization's: none does today, as what
//! changes an organization's people's access is written through that organization's
//! handle ([`Store::for_org`]).
//!
//! A write that changes what is read of one organization without writing a table of
//! it says which, whatever handle it is written through ([`Writing::invalidate_of`]):
//! an account that asks to be deleted, or takes that back, or is given its first
//! password, changes what its sessions and the links of its own space open, by its
//! own row alone. That moves the space's revision and no other organization's.
//!
//! A write abandoned before its outcome was known (its future was dropped between its
//! first authorization statement and its commit or rollback) may still land. For
//! a while after that ([`SETTLE`]) nothing of its scope is cached: every check
//! reads the store anew, and a dispatch is still checked against concurrent writers,
//! but none is refused for it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

use sqlx::types::Uuid;
use tokio::sync::watch;

use crate::Tenant;
use crate::revisions::Clock;
use crate::sql_writes::{self, Written};

/// How long after an abandoned authorization write reads are not cached: by then the
/// write has landed or never will, longer than a commit that was already sent takes on PostgreSQL with asynchronous
/// or local commit (a synchronous standby that stalls can hold it longer).
pub(crate) const SETTLE: Duration = Duration::from_secs(60);

/// Maximum time [`Visibility::version`] waits for an active authorization writer to
/// finish before falling back to an uncached snapshot (`cacheable: false`), preventing a
/// long-running write transaction from stalling reads across the organization.
const VERSION_WAIT: Duration = Duration::from_millis(250);

mod count;
use count::Guarded;
pub(crate) use count::{AccessStamp, Count};
pub use count::{VisibilityScope, VisibilityVersion};

/// Whose rows a reader depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Reach {
    Org(Uuid),
    Every,
}

impl Reach {
    fn of_reader(tenant: Tenant) -> Self {
        match tenant {
            Tenant::Org(org) => Self::Org(org),
            // What it reads may be of any organization.
            Tenant::Unset | Tenant::System => Self::Every,
        }
    }
}

/// What a write moves on once it touches who may see what: its organization's
/// revision, or, for a handle of no organization or every one, the revision every
/// organization's includes. The revision of every write moves with either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moves {
    Org(Uuid),
    All,
}

impl From<Tenant> for Moves {
    fn from(tenant: Tenant) -> Self {
        match tenant {
            Tenant::Org(org) => Self::Org(org),
            Tenant::Unset | Tenant::System => Self::All,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Visibility {
    /// Every write: for readers of no organization.
    every: Guarded,
    /// Writes of no organization or of every one to a table of who may see what,
    /// which every organization's revision includes. A dispatch of an organization
    /// reads it shared, so they do not wait for each other; such a write, which no
    /// request makes, waits for them.
    shared: RwLock<Count>,
    /// Each organization's, by its identifier. The map is held only to find one.
    orgs: Mutex<HashMap<Uuid, Guarded>>,
    /// Moves on whenever a writer starts or ends, for whoever waits for one to end.
    changed: watch::Sender<u64>,
    /// Gives every count its revision as it moves ([`crate::revisions`]).
    clock: Clock,
    settle: Duration,
}

impl Default for Visibility {
    fn default() -> Self {
        Self::settling_for(SETTLE)
    }
}

impl Visibility {
    pub(crate) fn settling_for(settle: Duration) -> Self {
        Self {
            every: Guarded::default(),
            shared: RwLock::default(),
            orgs: Mutex::default(),
            changed: watch::channel(0).0,
            clock: Clock::default(),
            settle,
        }
    }

    /// The clock's last value: a fence for the reads that follow.
    pub(crate) fn clock_now(&self) -> u64 {
        self.clock.now()
    }

    /// The stamp of `org`'s access read after `fence`, if no write of it was under way
    /// since and none abandoned is unsettled: its own count's and the shared one's.
    /// Never waits, not for a dispatch that reads the counts as it queues nor for a
    /// writer that starts or ends: `None` where a count is taken, or its lock poisoned,
    /// and the read is used once.
    pub(crate) fn stamp(&self, org: Uuid, fence: u64, now: Instant) -> Option<AccessStamp> {
        let shared = self.shared.try_read().ok()?;
        let count = self.org(org);
        let own = count.try_read().ok()?;
        let idle =
            |count: &Count| count.writers == 0 && count.revision <= fence && count.settled_at(now);
        (idle(&shared) && idle(&own)).then_some(AccessStamp {
            org,
            shared: shared.revision,
            own: own.revision,
        })
    }

    /// Whether nothing of `stamp`'s organization was written since it was taken, and
    /// nothing is under way or unsettled. Never waits, as [`Self::stamp`]: not current
    /// where a count is taken or its lock poisoned.
    pub(crate) fn is_current(&self, stamp: AccessStamp, now: Instant) -> bool {
        let Ok(shared) = self.shared.try_read() else {
            return false;
        };
        let Some(count) = self.try_org(stamp.org) else {
            return false;
        };
        let Ok(own) = count.try_read() else {
            return false;
        };
        let current = |count: &Count, revision: u64| {
            count.writers == 0 && count.revision == revision && count.settled_at(now)
        };
        current(&shared, stamp.shared) && current(&own, stamp.own)
    }

    /// The count of an organization, made the first time it is asked for: a fresh one
    /// where the map's lock was poisoned, which no stamp is current at.
    fn org(&self, org: Uuid) -> Guarded {
        match self.orgs.lock() {
            Ok(mut orgs) => Arc::clone(orgs.entry(org).or_default()),
            Err(_) => Arc::new(RwLock::new(Count {
                writers: 1,
                ..Count::default()
            })),
        }
    }

    /// The count of an organization, if already created and its map lock is unpoisoned.
    fn try_org(&self, org: Uuid) -> Option<Guarded> {
        self.orgs.lock().ok()?.get(&org).map(Arc::clone)
    }

    pub(crate) fn writing(&self, tenant: Tenant) -> Writing<'_> {
        Writing {
            visibility: self,
            moves: tenant.into(),
            touched: AtomicBool::new(false),
            started: Mutex::default(),
            finished: AtomicBool::new(false),
        }
    }

    /// Starts a writer on the primary count (`org` or `shared`).
    fn start_primary(&self, moves: Moves) {
        match moves {
            Moves::Org(org) => {
                let count = self.org(org);
                let mut count = write(&count);
                count.start(self.clock.tick());
            }
            Moves::All => {
                let mut shared = self.shared.write().unwrap_or_else(PoisonError::into_inner);
                shared.start(self.clock.tick());
            }
        }
    }

    /// Starts a writer on `every`.
    fn start_every(&self) {
        let mut every = write(&self.every);
        every.start(self.clock.tick());
    }

    /// Ends a writer on the primary count, poisoned or not (for `Drop`, which must never
    /// panic during unwinding): the writer [`Visibility::start_primary`] started, on
    /// the same count. An organization's count that the map's poisoning kept from being
    /// found was never started ([`Visibility::org`]).
    fn try_end_primary(&self, moves: Moves, unsettled: Option<Instant>) {
        match moves {
            Moves::Org(org) => {
                if let Some(guarded) = self.try_org(org) {
                    write(&guarded).end_many(1, unsettled, self.clock.tick());
                }
            }
            Moves::All => {
                self.shared
                    .write()
                    .unwrap_or_else(PoisonError::into_inner)
                    .end_many(1, unsettled, self.clock.tick());
            }
        }
    }

    /// Ends `writers` increments on `every`, poisoned or not.
    fn try_end_every(&self, writers: usize, unsettled: Option<Instant>) {
        write(&self.every).end_many(writers, unsettled, self.clock.tick());
    }

    /// Wakes readers waiting on active writers.
    fn notify(&self) {
        self.changed
            .send_modify(|step| *step = step.wrapping_add(1));
    }

    /// Reads the counts of `reach` under their locks and gives the version they make
    /// to `with`, still under them: the shared count's and the organization's for an
    /// organization, the count of every write for none.
    fn under_locks<T>(&self, reach: Reach, with: impl FnOnce(usize, VisibilityVersion) -> T) -> T {
        let now = Instant::now();
        match reach {
            Reach::Org(org) => {
                let shared = self.shared.read().unwrap_or_else(PoisonError::into_inner);
                let count = self.org(org);
                let own = read(&count);
                with(
                    shared.writers + own.writers,
                    VisibilityVersion {
                        reach,
                        shared: shared.revision,
                        revision: own.revision,
                        cacheable: shared.settled_at(now) && own.settled_at(now),
                    },
                )
            }
            Reach::Every => {
                let every = read(&self.every);
                with(
                    every.writers,
                    VisibilityVersion {
                        reach,
                        shared: 0,
                        revision: every.revision,
                        cacheable: every.settled_at(now),
                    },
                )
            }
        }
    }

    pub(crate) fn if_current(&self, version: VisibilityVersion, send: impl FnOnce()) -> bool {
        self.under_locks(version.reach, |writers, now| {
            if writers != 0 || (now.shared, now.revision) != (version.shared, version.revision) {
                return false;
            }
            send();
            true
        })
    }

    pub(crate) async fn version(&self, tenant: Tenant) -> VisibilityVersion {
        self.version_within(tenant, VERSION_WAIT).await
    }

    async fn version_within(&self, tenant: Tenant, max_wait: Duration) -> VisibilityVersion {
        let reach = Reach::of_reader(tenant);
        let mut changes = self.changed.subscribe();
        let deadline = tokio::time::Instant::now() + max_wait;
        loop {
            let settled =
                self.under_locks(reach, |writers, version| (writers == 0).then_some(version));
            if let Some(version) = settled {
                return version;
            }
            // Subscribed before the counts were read, so a commit cannot be missed.
            if tokio::time::timeout_at(deadline, changes.changed())
                .await
                .is_err()
            {
                return self.under_locks(reach, |_, mut version| {
                    version.cacheable = false;
                    version
                });
            }
        }
    }
}

/// A count taken alone, by a writer that starts or ends: poisoned or not, for what a
/// holder does under it (its arithmetic) leaves the count whole, so the writers keep
/// starting and ending exactly. A stamp of a request is not given and not current under
/// a poisoned lock all the same ([`Visibility::stamp`]).
fn write(count: &RwLock<Count>) -> RwLockWriteGuard<'_, Count> {
    count.write().unwrap_or_else(PoisonError::into_inner)
}

/// A count read by a dispatch ([`Visibility::if_current`]), which holds it while it
/// queues: shared with the other dispatches and with the requests' stamps, which only
/// try it, and keeping only the writers out. A panic of a dispatch under it poisons
/// nothing, for a lock held shared is never poisoned.
fn read(count: &RwLock<Count>) -> RwLockReadGuard<'_, Count> {
    count.read().unwrap_or_else(PoisonError::into_inner)
}

/// Which counts a [`Writing`] actually incremented, so `Drop` releases only what
/// succeeded and never panics if a lock was poisoned.
#[derive(Debug, Default)]
struct Started {
    /// The organizations named via [`Writing::invalidate_of`].
    named: Vec<Uuid>,
    /// The scopes whose primary count (`org` or `shared`) was incremented.
    primaries: Vec<Moves>,
    /// How many times `every` was incremented.
    every: usize,
}

/// Lives outside the connection/transaction future, including its commit or rollback.
/// Abandonment moves the revision on and keeps reads from being cached for a while.
#[derive(Debug)]
pub(crate) struct Writing<'a> {
    visibility: &'a Visibility,
    moves: Moves,
    touched: AtomicBool,
    /// What this write has incremented on [`Visibility`]. Never held while locking
    /// `self.visibility`.
    started: Mutex<Started>,
    finished: AtomicBool,
}

impl Writing<'_> {
    pub(crate) fn statement(&self, text: &str) {
        if self.touched.load(Ordering::Relaxed) || !affects_visibility(text) {
            return;
        }
        // A handle of no organization cannot say whose rows it wrote: it moves every
        // organization's revision, unless it wrote only what changes no access.
        if self.moves == Moves::All && !writes_access(text) {
            return;
        }
        self.invalidate();
    }

    pub(crate) fn invalidate(&self) {
        if self.touched.swap(true, Ordering::Relaxed) {
            return;
        }
        self.start(self.moves);
    }

    /// Moves on the revision of the organization `org`, which the write changes what
    /// is read of without writing a table of it, whatever the handle: from here to the
    /// end of the write, as a write through the organization's own handle would.
    pub(crate) fn invalidate_of(&self, org: Uuid) {
        if self.moves == Moves::Org(org) {
            return self.invalidate();
        }
        {
            let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
            if started.named.contains(&org) {
                return;
            }
            started.named.push(org);
        }
        self.start(Moves::Org(org));
    }

    /// Increments the primary and `every` counts for `moves`, recording each step only
    /// after it succeeds so unwinding drops only what was actually started.
    fn start(&self, moves: Moves) {
        self.visibility.start_primary(moves);
        self.started
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .primaries
            .push(moves);
        self.visibility.start_every();
        self.started
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .every += 1;
        self.visibility.notify();
    }

    pub(crate) fn settled(&self) {
        self.finished.store(true, Ordering::Relaxed);
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        let Ok(started) = self.started.get_mut() else {
            return;
        };
        if started.primaries.is_empty() && started.every == 0 {
            return;
        }
        let unsettled = (!self.finished.load(Ordering::Relaxed))
            .then(|| Instant::now() + self.visibility.settle);
        for moves in std::mem::take(&mut started.primaries) {
            self.visibility.try_end_primary(moves, unsettled);
        }
        if started.every > 0 {
            self.visibility.try_end_every(started.every, unsettled);
        }
        self.visibility.notify();
    }
}

/// The tables of who may see what that a write may change through its own rows.
pub(crate) const ACCESS_TABLES: [&str; 11] = [
    "workspace_members",
    // A team's people and its roles on boards make board members too.
    "teams",
    "team_members",
    "container_teams",
    "organization_members",
    "container_members",
    "public_links",
    "workspaces",
    "organizations",
    "containers",
    // Which provider an organization takes sessions of (`sso_required`).
    "oidc_providers",
];

/// Whether a statement writes a table of who may see what, by the tables it writes and
/// not those it only reads: not the trash (`deleted_containers`, `deleted_blocks`), nor
/// blocks, whose going changes nobody's access, as the purge of the trash writes them;
/// a user's row only as it goes, with the user's memberships. A statement whose target
/// cannot be placed ([`Written::Unknown`]) does.
fn writes_access(text: &str) -> bool {
    sql_writes::written(text).touches(&ACCESS_TABLES) || sql_writes::deletes_from(text, "users")
}

/// Every statement is built by the store. Treat any write mentioning these tables
/// conservatively, including writes with subqueries and the test-only raw SQL path.
/// Ordinary card/body writes stay cacheable; type changes invalidate explicitly,
/// and deleting or restoring cards changes their visibility through the trash.
/// Of a user's row a cached check reads only whether it has a password (which
/// sessions the user's own space takes), and the write of a first one says so
/// ([`Writing::invalidate_of`]); changing it otherwise (a name, another password) moves
/// nothing. Deleting one does, as it takes the user's memberships with it. A text that
/// cannot be read to its end, or whose target cannot be placed, does as well.
fn affects_visibility(text: &str) -> bool {
    const TRASH: [&str; 2] = ["deleted_containers", "deleted_blocks"];
    if notes_for_later(text) {
        return false;
    }
    let Some(names) = sql_writes::names(text) else {
        return true;
    };
    let mentions = |tables: &[&str]| names.iter().any(|name| tables.contains(&name.as_str()));
    let deletes = names.iter().any(|name| name == "delete");
    mentions(&ACCESS_TABLES)
        || mentions(&TRASH)
        || (deletes && mentions(&["blocks", "users"]))
        || sql_writes::written(text) == Written::Unknown
}

/// The lists a write keeps of what to do later: whom to tell, what to index again, who
/// watches what. None of them lets anybody see anything, though the statements that
/// fill them join the boards and the workspaces to find whose rows they note.
const NOTED_FOR_LATER: [&str; 3] = ["notification_outbox", "search_outbox", "subscriptions"];

/// Whether `text` only inserts rows into one of [`NOTED_FOR_LATER`].
fn notes_for_later(text: &str) -> bool {
    sql_writes::inserts_only(text).is_some_and(|table| NOTED_FOR_LATER.contains(&table.as_str()))
}

#[cfg(test)]
mod tests;
