//! The metrics of outgoing mail: the messages the way took, the messages given up, by
//! kind and by why, how many wait in each queue, and whether the way of sending is
//! closed. No label names an address, an account or a reply of the mail provider.

use prometheus::{IntCounter, IntCounterVec, IntGauge, IntGaugeVec, Opts, Registry};

use super::{Metrics, PREFIX};

/// What a message is: it decides its queue, its share and its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailKind {
    PasswordReset,
    Invitation,
    /// The link that confirms the address of a registration.
    EmailVerification,
    /// What an account's change of its address mails: the link that confirms it, to
    /// the new address, and the notice of it, to the one before.
    EmailChange,
    /// Automated `D-1` or due-day reminder for an incomplete assigned card.
    DueReminder,
    /// The yearly notice of how an account's data was used (PIPA Article 20-2).
    PrivacyNotice,
}

impl MailKind {
    const ALL: [Self; 6] = [
        Self::PasswordReset,
        Self::Invitation,
        Self::EmailVerification,
        Self::EmailChange,
        Self::DueReminder,
        Self::PrivacyNotice,
    ];

    /// The value of the `kind` label.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::PasswordReset => "password_reset",
            Self::Invitation => "invitation",
            Self::EmailVerification => "email_verification",
            Self::EmailChange => "email_change",
            Self::DueReminder => "due_reminder",
            Self::PrivacyNotice => "privacy_notice",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::PasswordReset => 0,
            Self::Invitation => 1,
            Self::EmailVerification => 2,
            Self::EmailChange => 3,
            Self::DueReminder => 4,
            Self::PrivacyNotice => 5,
        }
    }

    /// Whether the message lets somebody into their own account: it goes before the
    /// invitations, and gives up a closed way as a reset link does.
    pub(crate) fn goes_first(self) -> bool {
        match self {
            Self::PasswordReset | Self::EmailVerification | Self::EmailChange => true,
            Self::Invitation | Self::DueReminder | Self::PrivacyNotice => false,
        }
    }

    /// Whether the message is asked whether it still stands before its first attempt
    /// too, not only before those after: a due reminder is written of a card and of its
    /// assignee as the sweep read them, which may have changed while it waited for its
    /// turn, and writing it makes nothing (a reset link is made when it is written, and
    /// asked after). So is a yearly notice, of an account that may have been put out of
    /// use while it waited.
    pub(crate) fn is_asked_before_written(self) -> bool {
        match self {
            Self::DueReminder | Self::PrivacyNotice => true,
            Self::PasswordReset
            | Self::Invitation
            | Self::EmailVerification
            | Self::EmailChange => false,
        }
    }
}

/// Why a message was given up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailFailure {
    /// The way of sending refused it for good.
    Permanent,
    /// The way asked for later at every attempt.
    Temporary,
}

impl MailFailure {
    const ALL: [Self; 2] = [Self::Permanent, Self::Temporary];

    /// The value of the `class` label.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Permanent => "permanent",
            Self::Temporary => "temporary",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Permanent => 0,
            Self::Temporary => 1,
        }
    }
}

/// The queues of outgoing mail, the values of the `queue` label.
const QUEUES: [&str; 2] = ["recovery", "invitation"];

/// The metrics of outgoing mail.
#[derive(Debug)]
pub(super) struct MailMetrics {
    /// By [`MailKind::index`].
    sent: [IntCounter; 6],
    /// By [`MailKind::index`], then by [`MailFailure::index`].
    failed: [[IntCounter; 2]; 6],
    /// By queue, in the order of [`QUEUES`].
    queue_depth: IntGaugeVec,
    path_down: IntGauge,
    /// The suppression list's and the providers' events'.
    pub(super) events: super::mail_events::MailEventMetrics,
}

impl MailMetrics {
    /// Makes the metrics and registers them in `registry`, every count at zero.
    pub(super) fn register(registry: &Registry) -> prometheus::Result<Self> {
        let sent = IntCounterVec::new(
            Opts::new(
                "mail_sent_total",
                "How many messages the way of sending took, by kind (password_reset, \
                 invitation, email_verification, email_change, due_reminder, \
                 privacy_notice): with \
                 mail_failed_total, the denominator of the share of mail that is given up. \
                 No message sent and none failed leaves that share undefined, not zero.",
            )
            .namespace(PREFIX),
            &["kind"],
        )?;
        registry.register(Box::new(sent.clone()))?;
        let sent = MailKind::ALL.map(|kind| {
            let counter = sent.with_label_values(&[kind.as_str()]);
            counter.reset();
            counter
        });
        let failed = IntCounterVec::new(
            Opts::new(
                "mail_failed_total",
                "How many messages were given up, by kind (password_reset, invitation, \
                 email_verification, email_change, due_reminder, privacy_notice) \
                 and class: permanent (the mail server or provider refused it for good) \
                 or temporary (it asked to try later at every attempt).",
            )
            .namespace(PREFIX),
            &["kind", "class"],
        )?;
        registry.register(Box::new(failed.clone()))?;
        let failed = MailKind::ALL.map(|kind| {
            MailFailure::ALL.map(|class| {
                let counter = failed.with_label_values(&[kind.as_str(), class.as_str()]);
                counter.reset();
                counter
            })
        });
        let path_down = IntGauge::with_opts(
            Opts::new(
                "mail_path_down",
                "1 while the way of sending is closed to this server (it refuses the \
                 server's keys, token or permissions, or cannot be reached): \
                 invitations wait and one message is tried a minute; 0 otherwise.",
            )
            .namespace(PREFIX),
        )?;
        registry.register(Box::new(path_down.clone()))?;
        let queue_depth = IntGaugeVec::new(
            Opts::new(
                "mail_queue_depth",
                "How many messages hold a place in a queue now, by queue: recovery \
                 (password resets, confirmations of an address), invitation. They wait \
                 for their turn or for another attempt, or are being sent; as the last \
                 scrape found them. Kept in memory only.",
            )
            .namespace(PREFIX),
            &["queue"],
        )?;
        registry.register(Box::new(queue_depth.clone()))?;
        for queue in QUEUES {
            queue_depth.with_label_values(&[queue]).set(0);
        }
        Ok(Self {
            sent,
            failed,
            queue_depth,
            path_down,
            events: super::mail_events::MailEventMetrics::register(registry)?,
        })
    }
}

impl Metrics {
    /// Counts a message of `kind` that the way of sending took.
    pub(crate) fn mail_sent(&self, kind: MailKind) {
        if let Some(kept) = &self.kept {
            kept.mail.sent[kind.index()].inc();
        }
    }

    /// Sets how many messages hold a place in the recovery queue and in the invitation
    /// queue.
    pub(crate) fn set_mail_queue(&self, recovery: usize, invitation: usize) {
        let Some(kept) = &self.kept else {
            return;
        };
        for (queue, depth) in QUEUES.into_iter().zip([recovery, invitation]) {
            kept.mail
                .queue_depth
                .with_label_values(&[queue])
                .set(i64::try_from(depth).unwrap_or(i64::MAX));
        }
    }

    /// Counts a message of `kind` that was given up, for `class`.
    pub(crate) fn mail_failed(&self, kind: MailKind, class: MailFailure) {
        if let Some(kept) = &self.kept {
            kept.mail.failed[kind.index()][class.index()].inc();
        }
    }

    /// Records that the way of sending closed.
    pub(crate) fn mail_path_closed(&self) {
        if let Some(kept) = &self.kept {
            kept.mail.path_down.set(1);
        }
    }

    /// Records that the way of sending opened again.
    pub(crate) fn mail_path_opened(&self) {
        if let Some(kept) = &self.kept {
            kept.mail.path_down.set(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_and_class_has_its_own_counter() {
        for (place, kind) in MailKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), place, "{kind:?}");
        }
        for (place, class) in MailFailure::ALL.into_iter().enumerate() {
            assert_eq!(class.index(), place, "{class:?}");
        }
    }

    #[test]
    fn the_queue_depth_is_what_was_set_last() {
        let metrics = Metrics::kept().expect("the metrics register");
        let depth = |queue: &str| {
            metrics.kept.as_ref().map_or(-1, |kept| {
                kept.mail.queue_depth.with_label_values(&[queue]).get()
            })
        };
        assert_eq!((depth("recovery"), depth("invitation")), (0, 0));
        metrics.set_mail_queue(3, 12);
        assert_eq!((depth("recovery"), depth("invitation")), (3, 12));
        metrics.set_mail_queue(0, 11);
        assert_eq!(
            (depth("recovery"), depth("invitation")),
            (0, 11),
            "a queue that emptied is not left at what it held"
        );
    }

    #[test]
    fn a_sent_message_is_counted_under_its_kind_only() {
        let metrics = Metrics::kept().expect("the metrics register");
        metrics.mail_sent(MailKind::Invitation);
        metrics.mail_sent(MailKind::Invitation);
        metrics.mail_sent(MailKind::EmailChange);
        let sent = |kind: MailKind| {
            metrics
                .kept
                .as_ref()
                .map_or(0, |kept| kept.mail.sent[kind.index()].get())
        };
        assert_eq!(sent(MailKind::Invitation), 2);
        assert_eq!(sent(MailKind::EmailChange), 1);
        assert_eq!(sent(MailKind::PasswordReset), 0);
        assert_eq!(sent(MailKind::EmailVerification), 0);
    }
}
