//! The limit on what the endpoints of the providers' events take from one address (an
//! IPv4 address, or the /64 of an IPv6 address, as the login limiter counts them):
//! within a minute, [`MAX_REQUESTS`] requests, of which [`MAX_REFUSED`] refused ones.
//! A provider's bursts of bounces fit far below the first; an address that guesses at
//! signatures meets the second soon. An address past either is answered 429 until its
//! minute ends, which SNS and a relay take as "try again later". An SNS message of no
//! configured topic, and a relay's event not signed with the secret, are refused before
//! they are counted: SNS sends every account's topics from the same addresses, a relay
//! may send from addresses others share (a Cloudflare Worker), and what others send
//! must not close those addresses to ours. What is counted is what claims to be ours:
//! a message of a configured topic, and an event the relay signed.
//!
//! The counts are kept in memory and forgotten when the process ends; the oldest go
//! when there are too many.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::auth::limiter::AddressKey;

/// How many requests an address may send within [`WINDOW`].
pub(super) const MAX_REQUESTS: u32 = 600;

/// How many of them may be refused within [`WINDOW`].
pub(super) const MAX_REFUSED: u32 = 20;

/// The window the requests of an address are counted in.
pub(super) const WINDOW: Duration = Duration::from_mins(1);

/// How many addresses are kept at most.
const MAX_ADDRESSES: usize = 10_000;

/// The requests of one address within its current window.
#[derive(Debug, Clone, Copy)]
struct Count {
    since: Instant,
    requests: u32,
    refused: u32,
}

#[derive(Debug, Default)]
struct Counts {
    by_address: HashMap<AddressKey, Count>,
    order: VecDeque<AddressKey>,
}

/// The limit by the client's address. A request without an address is not limited.
#[derive(Debug, Default)]
pub(super) struct Limit {
    counts: Mutex<Counts>,
}

/// A request [`Limit::admit`] let in: its address and the window it was counted in,
/// which its refusal is counted against.
#[derive(Debug, Clone, Copy)]
pub(super) struct Admitted(Option<(AddressKey, Instant)>);

impl Limit {
    /// Counts a request of `address`, or says how long it waits if the address is past
    /// a limit.
    pub(super) fn admit(
        &self,
        address: Option<IpAddr>,
        now: Instant,
    ) -> Result<Admitted, Duration> {
        let Some(key) = address.map(AddressKey::from) else {
            return Ok(Admitted(None));
        };
        let mut counts = self.counts.lock().expect("the counts of mail events");
        let Counts { by_address, order } = &mut *counts;
        if let Some(count) = by_address.get_mut(&key) {
            let ends = count.since + WINDOW;
            if ends <= now {
                *count = Count {
                    since: now,
                    requests: 0,
                    refused: 0,
                };
            } else if count.requests >= MAX_REQUESTS || count.refused >= MAX_REFUSED {
                return Err(ends - now);
            }
            count.requests = count.requests.saturating_add(1);
            return Ok(Admitted(Some((key, count.since))));
        }
        if by_address.len() >= MAX_ADDRESSES
            && let Some(oldest) = order.pop_front()
        {
            by_address.remove(&oldest);
        }
        by_address.insert(
            key,
            Count {
                since: now,
                requests: 1,
                refused: 0,
            },
        );
        order.push_back(key);
        Ok(Admitted(Some((key, now))))
    }

    /// Counts the refusal of a request that was `admitted`, in the window it was
    /// admitted in: a refusal that comes once that window has ended (a fetch that took
    /// long) closes no later one.
    pub(super) fn refused(&self, admitted: Admitted) {
        let Admitted(Some((key, since))) = admitted else {
            return;
        };
        let mut counts = self.counts.lock().expect("the counts of mail events");
        if let Some(count) = counts.by_address.get_mut(&key)
            && count.since == since
        {
            count.refused = count.refused.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    const ADDRESS: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)));
    const OTHER: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8)));

    #[test]
    fn refusals_close_an_address_for_the_rest_of_its_minute() {
        let limit = Limit::default();
        let start = Instant::now();
        for _ in 0..MAX_REFUSED {
            let admitted = limit.admit(ADDRESS, start).expect("within the limit");
            limit.refused(admitted);
        }
        let wait = limit.admit(ADDRESS, start).expect_err("past the refusals");
        assert_eq!(wait, WINDOW);
        limit
            .admit(OTHER, start)
            .expect("another address is its own");
        limit.admit(None, start).expect("no address, no limit");
        limit.admit(ADDRESS, start + WINDOW).expect("a new minute");
    }

    #[test]
    fn a_refusal_counts_against_the_window_that_admitted_its_request() {
        let limit = Limit::default();
        let start = Instant::now();
        let late: Vec<Admitted> = (0..MAX_REFUSED)
            .map(|_| limit.admit(ADDRESS, start).expect("within the limit"))
            .collect();
        limit.admit(ADDRESS, start + WINDOW).expect("a new minute");
        for admitted in late {
            limit.refused(admitted);
        }
        limit
            .admit(ADDRESS, start + WINDOW)
            .expect("the refusals of the last minute close no other");
    }

    #[test]
    fn many_good_requests_pass_up_to_the_limit() {
        let limit = Limit::default();
        let start = Instant::now();
        for _ in 0..MAX_REQUESTS {
            limit.admit(ADDRESS, start).expect("within the limit");
        }
        assert!(limit.admit(ADDRESS, start + WINDOW / 2).is_err());
    }
}
