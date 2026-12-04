//! Per-scope writer counts and committed visibility revisions.

use std::sync::{Arc, RwLock};
use std::time::Instant;

use sqlx::types::Uuid;

use super::Reach;
use crate::Store;

/// Writers of a part of the data, its revision, and until when its reads are not
/// cached after one of its writes was abandoned. The revision is the value of a clock
/// at the count's last move ([`crate::revisions::Clock`]), given under its lock.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Count {
    pub(crate) revision: u64,
    pub(crate) writers: usize,
    pub(crate) unsettled_until: Option<Instant>,
}

impl Count {
    /// A write starts, at the clock's value `at`.
    pub(crate) fn start(&mut self, at: u64) {
        self.writers += 1;
        self.revision = at;
    }

    /// `count` writes end at `at`; abandoned ones leave reads uncached until
    /// `unsettled_until`, or until a later time another abandoned write already set: an
    /// abandoned write that ends after another, but whose time ran from earlier, does
    /// not bring the other's forward. A write that settled (`None`) changes neither.
    pub(crate) fn end_many(&mut self, count: usize, unsettled_until: Option<Instant>, at: u64) {
        self.writers = self.writers.saturating_sub(count);
        self.revision = at;
        self.unsettled_until = self.unsettled_until.max(unsettled_until);
    }

    pub(crate) fn settled_at(self, now: Instant) -> bool {
        self.unsettled_until.is_none_or(|until| now >= until)
    }
}

/// The revisions of who may see what in one organization that a cached read was made
/// at: the organization's own, and that of the writes of no organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AccessStamp {
    pub(super) org: Uuid,
    pub(super) shared: u64,
    pub(super) own: u64,
}

impl AccessStamp {
    pub(crate) fn newer_or_same(self, other: Self) -> bool {
        self.org == other.org && self.shared >= other.shared && self.own >= other.own
    }
}

/// One count behind a lock of its own: a dispatch reads it while it queues, and only
/// the writers' starts and ends take it alone.
pub(super) type Guarded = Arc<RwLock<Count>>;

/// A committed authorization revision of what one organization reads (or of
/// everything), and whether its reads may be cached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibilityVersion {
    pub(super) reach: Reach,
    pub(super) shared: u64,
    pub(super) revision: u64,
    pub(super) cacheable: bool,
}

impl VisibilityVersion {
    /// False for a while after an abandoned write whose outcome was not known: reads
    /// are made anew each time then.
    pub fn cacheable(self) -> bool {
        self.cacheable
    }

    /// What the version is of: two versions of one scope may share a cache slot.
    pub fn scope(self) -> VisibilityScope {
        VisibilityScope(self.reach)
    }
}

/// What a [`VisibilityVersion`] is of: one organization, or everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VisibilityScope(pub(super) Reach);

impl Store {
    /// The revision of the authorization data this handle's organization reads, after
    /// its pending writers finish (of every write, for a handle of none). Cached reads
    /// are reusable only at the same cacheable revision.
    pub async fn visibility_version(&self) -> VisibilityVersion {
        self.inner.visibility.version(self.tenant).await
    }

    /// Runs a dispatch only while its checked revision is current and settled: no
    /// write of its scope started or ended since.
    pub fn if_visibility_current(&self, version: VisibilityVersion, send: impl FnOnce()) -> bool {
        self.inner.visibility.if_current(version, send)
    }
}
