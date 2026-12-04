//! The limit on what the intake forms take from one address.
//!
//! Whoever holds a form's address sends it cards without a session, so the cards one
//! client sends are counted against its address (an IPv4 address, or the /64 of an IPv6
//! address, as the login limiter counts them): an address that sent
//! [`MAX_FORM_SUBMISSIONS`] within [`FORM_SUBMISSION_WINDOW`], to whichever forms, is
//! refused (429) until the window that has them is over. A submission is counted as it
//! comes in, before it is checked, so that many at once cannot pass the limit together.
//!
//! The counts are kept in memory and forgotten when the process ends; the oldest go
//! when there are too many.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::auth::limiter::AddressKey;
use crate::error::AppError;

/// How many submissions an address may send within [`FORM_SUBMISSION_WINDOW`].
pub const MAX_FORM_SUBMISSIONS: u32 = 30;

/// The window the submissions of an address are counted in.
pub const FORM_SUBMISSION_WINDOW: Duration = Duration::from_mins(10);

/// How many addresses are kept at most.
const MAX_ADDRESSES: usize = 100_000;

/// The submissions of one address within its current window.
#[derive(Debug, Clone, Copy)]
struct Count {
    /// When the window began: at the first submission after the last window ended.
    since: Instant,
    /// The submissions since then.
    sent: u32,
}

/// The counts of the addresses, and the order they were first counted in.
#[derive(Debug, Default)]
struct Counts {
    by_address: HashMap<AddressKey, Count>,
    order: VecDeque<AddressKey>,
}

/// The limit on submissions to intake forms, by the client's address.
#[derive(Debug, Default)]
pub struct FormSubmissions {
    counts: Mutex<Counts>,
}

impl FormSubmissions {
    /// Counts a submission against its address, or refuses it with 429 if the address
    /// has sent too many within the window. A request without an address is not
    /// limited.
    ///
    /// # Errors
    ///
    /// Returns the 429 of an address over the limit, with the wait until its window ends.
    ///
    /// # Panics
    ///
    /// If a thread panicked while it held the counts.
    pub fn take(&self, address: Option<IpAddr>) -> Result<(), AppError> {
        self.take_at(address, Instant::now())
    }

    fn take_at(&self, address: Option<IpAddr>, now: Instant) -> Result<(), AppError> {
        let Some(address) = address.map(AddressKey::from) else {
            return Ok(());
        };
        let mut counts = self.counts.lock().expect("the counts of form submissions");
        let Counts { by_address, order } = &mut *counts;
        if let Some(count) = by_address.get_mut(&address) {
            let ends = count.since + FORM_SUBMISSION_WINDOW;
            if ends <= now {
                *count = Count {
                    since: now,
                    sent: 0,
                };
            } else if count.sent >= MAX_FORM_SUBMISSIONS {
                return Err(AppError::rate_limited(ends - now));
            }
            count.sent = count.sent.saturating_add(1);
            return Ok(());
        }
        if by_address.len() >= MAX_ADDRESSES
            && let Some(oldest) = order.pop_front()
        {
            by_address.remove(&oldest);
        }
        by_address.insert(
            address,
            Count {
                since: now,
                sent: 1,
            },
        );
        order.push_back(address);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;

    const ADDRESS: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)));
    const OTHER: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8)));

    #[test]
    fn an_address_is_refused_after_its_submissions_until_the_window_ends() {
        let limit = FormSubmissions::default();
        let start = Instant::now();
        for _ in 0..MAX_FORM_SUBMISSIONS {
            limit.take_at(ADDRESS, start).expect("within the limit");
        }
        let refused = limit
            .take_at(ADDRESS, start + Duration::from_secs(1))
            .expect_err("over the limit");
        assert_eq!(refused.status(), 429, "too many");
        assert!(limit.take_at(OTHER, start).is_ok(), "another address");
        assert!(limit.take_at(None, start).is_ok(), "no address");
        assert!(
            limit
                .take_at(ADDRESS, start + FORM_SUBMISSION_WINDOW)
                .is_ok(),
            "the window is over, and a new one counts anew"
        );
    }

    #[test]
    fn the_addresses_of_one_ipv6_network_count_together() {
        let limit = FormSubmissions::default();
        let now = Instant::now();
        let in_network = |host: u16| {
            Some(IpAddr::V6(Ipv6Addr::new(
                0x2001, 0xdb8, 0, 1, 0, 0, 0, host,
            )))
        };
        for host in 0..u16::try_from(MAX_FORM_SUBMISSIONS).expect("a small number") {
            limit
                .take_at(in_network(host), now)
                .expect("within the limit");
        }
        assert!(limit.take_at(in_network(999), now).is_err(), "same /64");
        let elsewhere = Some(IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, 1)));
        assert!(limit.take_at(elsewhere, now).is_ok(), "another /64");
    }

    #[test]
    fn the_oldest_address_goes_when_there_are_too_many() {
        let limit = FormSubmissions::default();
        let now = Instant::now();
        for _ in 0..MAX_FORM_SUBMISSIONS {
            limit.take_at(ADDRESS, now).expect("within the limit");
        }
        assert!(limit.take_at(ADDRESS, now).is_err(), "limited");
        for n in 0..MAX_ADDRESSES {
            let n = u32::try_from(n).expect("a small number");
            limit
                .take_at(Some(IpAddr::V4(Ipv4Addr::from(n))), now)
                .expect("each once");
        }
        assert!(limit.take_at(ADDRESS, now).is_ok(), "forgotten");
    }
}
