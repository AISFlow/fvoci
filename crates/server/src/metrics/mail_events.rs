//! The metrics of what the server learns of its mail after it left: the messages not
//! sent because their recipient is on the suppression list, by why it is there, the
//! messages sent because the list could not say, and the requests of the providers'
//! events, by endpoint and by what became of them. No label names an address or an
//! event.

use prometheus::{IntCounter, IntCounterVec, Opts, Registry};

use super::{Metrics, PREFIX};

/// Where an event of a provider came in: the values of the `endpoint` label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailEventEndpoint {
    /// Amazon SNS's notifications of SES.
    Sns,
    /// The events a relay signs with `mail_events_secret`.
    Signed,
}

impl MailEventEndpoint {
    const ALL: [Self; 2] = [Self::Sns, Self::Signed];

    fn as_str(self) -> &'static str {
        match self {
            Self::Sns => "sns",
            Self::Signed => "signed",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Sns => 0,
            Self::Signed => 1,
        }
    }
}

/// What became of a request of an event: the values of the `result` label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailEventResult {
    /// The event was taken: its addresses were suppressed or counted.
    Taken,
    /// The event had been taken before and changed nothing.
    Duplicate,
    /// A verified message that says nothing of a bounce or a complaint (a delivery, a
    /// subscription's confirmation).
    Ignored,
    /// Refused: unsigned, signed wrongly, too old, of an unknown topic, or malformed.
    Refused,
    /// Refused because its address sent too much.
    Limited,
    /// Not taken for now: SNS did not give a certificate (no answer, its error, 408 or
    /// 429) or did not take a confirmation, or the database failed. The sender is asked
    /// to try again.
    Failed,
}

impl MailEventResult {
    const ALL: [Self; 6] = [
        Self::Taken,
        Self::Duplicate,
        Self::Ignored,
        Self::Refused,
        Self::Limited,
        Self::Failed,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Taken => "taken",
            Self::Duplicate => "duplicate",
            Self::Ignored => "ignored",
            Self::Refused => "refused",
            Self::Limited => "limited",
            Self::Failed => "failed",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Taken => 0,
            Self::Duplicate => 1,
            Self::Ignored => 2,
            Self::Refused => 3,
            Self::Limited => 4,
            Self::Failed => 5,
        }
    }
}

/// Why a message was not sent: the values of the `reason` label, one for each reason
/// an address is on the suppression list, spelled as the list spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SuppressedFor {
    /// A provider reported a permanent bounce.
    HardBounce,
    /// The recipient marked a message as spam.
    Complaint,
    /// The operator put the address on the list.
    Manual,
    /// The address bounced for a while as often as the threshold.
    SoftBounceThreshold,
}

impl SuppressedFor {
    const ALL: [Self; 4] = [
        Self::HardBounce,
        Self::Complaint,
        Self::Manual,
        Self::SoftBounceThreshold,
    ];

    /// The label's value.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::HardBounce => "hard_bounce",
            Self::Complaint => "complaint",
            Self::Manual => "manual",
            Self::SoftBounceThreshold => "soft_bounce_threshold",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::HardBounce => 0,
            Self::Complaint => 1,
            Self::Manual => 2,
            Self::SoftBounceThreshold => 3,
        }
    }
}

/// Why the suppression list could not say whether a recipient may be mailed, so that
/// the message was sent: the values of the `cause` label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListUnread {
    /// The store failed.
    Error,
    /// The store did not answer in time, a connection included.
    Timeout,
}

impl ListUnread {
    const ALL: [Self; 2] = [Self::Error, Self::Timeout];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Timeout => "timeout",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Error => 0,
            Self::Timeout => 1,
        }
    }
}

/// The metrics of the suppression list and of the providers' events.
#[derive(Debug)]
pub(super) struct MailEventMetrics {
    /// By [`SuppressedFor::index`].
    suppressed: [IntCounter; 4],
    /// By [`ListUnread::index`].
    unread: [IntCounter; 2],
    /// By [`MailEventEndpoint::index`], then by [`MailEventResult::index`].
    events: [[IntCounter; 6]; 2],
}

impl MailEventMetrics {
    /// Makes the metrics and registers them in `registry`, every count at zero.
    pub(super) fn register(registry: &Registry) -> prometheus::Result<Self> {
        let suppressed = IntCounterVec::new(
            Opts::new(
                "mail_suppressed_total",
                "How many messages were not sent because their recipient is on the \
                 suppression list, by why it is there: hard_bounce, complaint, manual, \
                 soft_bounce_threshold. They are not retried, and not counted in \
                 mail_failed_total.",
            )
            .namespace(PREFIX),
            &["reason"],
        )?;
        registry.register(Box::new(suppressed.clone()))?;
        let suppressed = SuppressedFor::ALL.map(|reason| {
            let counter = suppressed.with_label_values(&[reason.as_str()]);
            counter.reset();
            counter
        });
        let unread = IntCounterVec::new(
            Opts::new(
                "mail_suppression_unread_total",
                "How many messages were sent without the suppression list saying whether \
                 their recipient is on it, by cause: error (the store failed), timeout \
                 (it did not answer in time, a connection included).",
            )
            .namespace(PREFIX),
            &["cause"],
        )?;
        registry.register(Box::new(unread.clone()))?;
        let unread = ListUnread::ALL.map(|cause| {
            let counter = unread.with_label_values(&[cause.as_str()]);
            counter.reset();
            counter
        });
        let events = IntCounterVec::new(
            Opts::new(
                "mail_events_total",
                "How many requests of the mail providers' events came in, by endpoint \
                 (sns, signed) and result: taken, duplicate (taken before, changed \
                 nothing), ignored (verified, of no bounce or complaint), refused (not \
                 verified, unknown topic, stale or malformed), limited (its address sent \
                 too many), failed (not taken for now, SNS not answering or the \
                 database failing: asked to try again).",
            )
            .namespace(PREFIX),
            &["endpoint", "result"],
        )?;
        registry.register(Box::new(events.clone()))?;
        let events = MailEventEndpoint::ALL.map(|endpoint| {
            MailEventResult::ALL.map(|result| {
                let counter = events.with_label_values(&[endpoint.as_str(), result.as_str()]);
                counter.reset();
                counter
            })
        });
        Ok(Self {
            suppressed,
            unread,
            events,
        })
    }
}

impl Metrics {
    /// Counts a message not sent because its recipient is suppressed for `reason`.
    pub(crate) fn mail_suppressed(&self, reason: SuppressedFor) {
        if let Some(kept) = &self.kept {
            kept.mail.events.suppressed[reason.index()].inc();
        }
    }

    /// Counts a message sent because the suppression list could not say, for `cause`.
    pub(crate) fn mail_suppression_unread(&self, cause: ListUnread) {
        if let Some(kept) = &self.kept {
            kept.mail.events.unread[cause.index()].inc();
        }
    }

    /// Counts a request of an event at `endpoint` that became `result`.
    pub(crate) fn mail_event(&self, endpoint: MailEventEndpoint, result: MailEventResult) {
        if let Some(kept) = &self.kept {
            kept.mail.events.events[endpoint.index()][result.index()].inc();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_has_its_own_counter() {
        for (place, endpoint) in MailEventEndpoint::ALL.into_iter().enumerate() {
            assert_eq!(endpoint.index(), place, "{endpoint:?}");
        }
        for (place, result) in MailEventResult::ALL.into_iter().enumerate() {
            assert_eq!(result.index(), place, "{result:?}");
        }
        for (place, reason) in SuppressedFor::ALL.into_iter().enumerate() {
            assert_eq!(reason.index(), place, "{reason:?}");
        }
        for (place, cause) in ListUnread::ALL.into_iter().enumerate() {
            assert_eq!(cause.index(), place, "{cause:?}");
        }
        let metrics = Metrics::kept().expect("the metrics register");
        metrics.mail_suppressed(SuppressedFor::Complaint);
        metrics.mail_event(MailEventEndpoint::Signed, MailEventResult::Duplicate);
        let kept = metrics.kept.as_ref().expect("kept");
        let counts: Vec<u64> = kept
            .mail
            .events
            .suppressed
            .iter()
            .map(IntCounter::get)
            .collect();
        assert_eq!(counts, [0, 1, 0, 0]);
        assert_eq!(kept.mail.events.events[1][1].get(), 1);
        assert_eq!(kept.mail.events.events[0][1].get(), 0);
    }
}
