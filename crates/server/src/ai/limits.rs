//! How many requests to the assistant a person and an organization may make in an
//! hour: each counted over the last hour, as it slides.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

/// The time over which the requests are counted.
const WINDOW: Duration = Duration::from_hours(1);

/// How many people or organizations are remembered before those who asked nothing in
/// the last hour are forgotten.
const MOST_KEPT: usize = 10_000;

/// The requests of the last hour of each person and each organization.
#[derive(Debug, Default)]
struct Counts {
    users: HashMap<String, VecDeque<Instant>>,
    orgs: HashMap<String, VecDeque<Instant>>,
}

/// How many requests to the assistant one person (in every organization together) and
/// the members of one organization (together) may make in an hour.
#[derive(Debug)]
pub(crate) struct HourlyLimits {
    per_user: Option<u32>,
    per_org: Option<u32>,
    counts: Mutex<Counts>,
}

impl HourlyLimits {
    /// The limits: `None` for none.
    pub(crate) fn new(per_user: Option<u32>, per_org: Option<u32>) -> Self {
        Self {
            per_user,
            per_org,
            counts: Mutex::default(),
        }
    }

    /// Counts a request of `user_id` in `org_id` now, if both have room for it; counts
    /// nothing otherwise.
    ///
    /// # Errors
    ///
    /// Returns how long to wait until the one that is full has room again.
    pub(crate) fn take(&self, user_id: &str, org_id: &str) -> Result<(), Duration> {
        let mut counts = self
            .counts
            .lock()
            .expect("the lock of the assistant's limits is not poisoned");
        // The time is read under the lock: two callers that take a turn at once can never
        // put their times into a window out of order.
        let now = Instant::now();
        self.count(&mut counts, user_id, org_id, now)
    }

    /// Counts a request of `user_id` in `org_id` at `now`, as [`HourlyLimits::take`]
    /// counts one at the clock's own: the boundary tests name their instant instead of
    /// waiting for it.
    #[cfg(test)]
    fn take_at(&self, user_id: &str, org_id: &str, now: Instant) -> Result<(), Duration> {
        let mut counts = self
            .counts
            .lock()
            .expect("the lock of the assistant's limits is not poisoned");
        self.count(&mut counts, user_id, org_id, now)
    }

    /// Counts a request at `now` into `counts`, if both have room for it.
    fn count(
        &self,
        counts: &mut Counts,
        user_id: &str,
        org_id: &str,
        now: Instant,
    ) -> Result<(), Duration> {
        let Counts { users, orgs } = counts;
        let user_wait = wait(users, user_id, self.per_user, now);
        let org_wait = wait(orgs, org_id, self.per_org, now);
        if let Some(longest) = user_wait.into_iter().chain(org_wait).max() {
            return Err(longest);
        }
        for (kept, key, limit) in [
            (users, user_id, self.per_user),
            (orgs, org_id, self.per_org),
        ] {
            if limit.is_some() {
                kept.entry(key.to_owned()).or_default().push_back(now);
            }
        }
        Ok(())
    }
}

/// How long `key` is to wait under `limit` at `now`, its requests older than the window
/// forgotten first; `None` if it has room.
fn wait(
    kept: &mut HashMap<String, VecDeque<Instant>>,
    key: &str,
    limit: Option<u32>,
    now: Instant,
) -> Option<Duration> {
    let limit = usize::try_from(limit?).unwrap_or(usize::MAX);
    if kept.len() >= MOST_KEPT && !kept.contains_key(key) {
        kept.retain(|_, times| times.back().is_some_and(|last| now - *last < WINDOW));
    }
    let times = kept.get_mut(key)?;
    while times.front().is_some_and(|first| now - *first >= WINDOW) {
        times.pop_front();
    }
    if times.len() < limit {
        return None;
    }
    // The oldest of the hour leaves it first, and makes room.
    let oldest = times.front().copied().unwrap_or(now);
    Some(
        WINDOW
            .saturating_sub(now - oldest)
            .max(Duration::from_secs(1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_has_their_requests_of_the_hour_and_then_waits() {
        let limits = HourlyLimits::new(Some(2), None);
        let start = Instant::now();
        limits.take_at("ann", "org", start).expect("the first");
        limits
            .take_at("ann", "org", start + Duration::from_mins(10))
            .expect("the second");
        let wait = limits
            .take_at("ann", "org", start + Duration::from_mins(20))
            .expect_err("a third in the hour");
        assert_eq!(
            wait,
            Duration::from_mins(40),
            "until the first leaves the hour"
        );
        limits
            .take_at("bob", "org", start)
            .expect("another person counts apart");
        limits
            .take_at("ann", "org", start + Duration::from_mins(61))
            .expect("the first left the hour");
    }

    #[test]
    fn an_organization_counts_its_members_together_and_a_refusal_counts_nothing() {
        let limits = HourlyLimits::new(Some(5), Some(2));
        let now = Instant::now();
        limits.take_at("ann", "org", now).expect("one");
        limits.take_at("bob", "org", now).expect("two");
        limits
            .take_at("cat", "org", now)
            .expect_err("the organization is full");
        // Cat's refused request did not count against Cat: five more are taken.
        for org in ["o1", "o2", "o3", "o4", "o5"] {
            limits
                .take_at("cat", org, now)
                .expect("another organization");
        }
        limits
            .take_at("cat", "o6", now)
            .expect_err("Cat's five of the hour");
        let unlimited = HourlyLimits::new(None, None);
        for _ in 0..100 {
            unlimited.take_at("ann", "org", now).expect("no limit");
        }
    }
}
