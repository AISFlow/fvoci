//! What the mail providers say of the server's mail after it left: bounces and
//! complaints, taken into the suppression list the queue reads before it sends
//! ([`super::mail`]).
//!
//! Two endpoints take them, without a session, each verifying its sender:
//! Amazon SES's notifications through SNS, signed by SNS ([`sns`], [`ses`]), and the
//! events a relay signs with `mail_events_secret` for the providers whose own events
//! cannot be verified here ([`signed`]). Either refuses alike whatever it does not take
//! (unsigned, signed wrongly, stale, of a topic not configured, malformed, or with the
//! endpoint not configured), saying nothing of why; logs name no address. An event is
//! taken once by its provider's identifier, kept for [`EVENTS_KEPT_MILLIS`], longer
//! than any event is accepted after it was signed, so that a replay is always known.

mod certificates;
mod limit;
mod ses;
mod signed;
mod sns;
#[cfg(test)]
mod tests;

pub(crate) use signed::RelayEvent;

use std::fmt;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use fvoci_model::MailEventSource;
use fvoci_store::{MailEventKind, NewMailEvent, SoftBouncePolicy};

use super::App;
use super::mail::AddressDigests;
use crate::auth::now_millis;
use crate::config::Configuration;
use crate::config::mail_events::SnsTopic;
use crate::error::AppError;
use crate::metrics::{JobOutcome, MailEventEndpoint, MailEventResult};
use certificates::FetchFailed;

/// How long ago an SNS message may have been signed: SNS stops retrying long before.
const SNS_MAX_AGE_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// How far ahead of the server's clock an SNS message's timestamp may be.
const SNS_MAX_AHEAD_MILLIS: i64 = 5 * 60 * 1000;

/// How long the identifiers of the events taken are kept.
pub(crate) const EVENTS_KEPT_MILLIS: i64 = 30 * 24 * 60 * 60 * 1000;

/// What the server needs to take the providers' events.
pub(crate) struct MailEvents {
    /// The digests of the addresses: `None` without `FVOCI_SECRET_KEY`, and then no
    /// event is taken.
    digests: Option<AddressDigests>,
    topics: Vec<SnsTopic>,
    secret: Option<signed::Secret>,
    policy: SoftBouncePolicy,
    limit: limit::Limit,
    certificates: certificates::Certificates,
}

impl fmt::Debug for MailEvents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailEvents")
            .field("topics", &self.topics)
            .field("has_secret", &self.secret.is_some())
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl MailEvents {
    /// What the configuration, checked, says.
    ///
    /// # Errors
    ///
    /// Returns an error if a topic is no ARN or the HTTP client cannot be set up.
    pub(crate) fn new(config: &Configuration) -> anyhow::Result<Self> {
        let settings = &config.mail_events;
        Ok(Self {
            digests: config.secret_key.as_ref().map(AddressDigests::new),
            topics: settings.topics()?,
            secret: (!settings.mail_events_secret.is_empty())
                .then(|| signed::Secret::new(&settings.mail_events_secret)),
            policy: SoftBouncePolicy {
                threshold: settings.mail_soft_bounce_threshold,
                window_millis: settings.soft_bounce_window_millis(),
            },
            limit: limit::Limit::default(),
            certificates: certificates::Certificates::new(settings.sns_test_origin.as_deref())?,
        })
    }

    /// The digests the queue looks its recipients up by.
    pub(crate) fn digests(&self) -> Option<AddressDigests> {
        self.digests.clone()
    }

    /// How long the window of bounces for a while lasts.
    pub(super) fn window_millis(&self) -> i64 {
        self.policy.window_millis
    }
}

/// What became of a request of an event.
#[derive(Clone, Copy)]
enum Outcome {
    Taken,
    Duplicate,
    Ignored,
    Refused,
    /// Refused as [`Self::Refused`] is, but not counted against its address: an SNS
    /// message of no configured topic, or a relay's event not signed with the secret.
    /// SNS sends every AWS account's topics from the same addresses, and a relay may
    /// send from addresses others share too (a Cloudflare Worker): what anyone else
    /// sends from them must not close them to ours. Telling either apart costs no more
    /// than reading it.
    NotOurs,
    Limited(Duration),
    Failed,
    /// Not taken for now, as [`Self::Failed`] is, because SNS did not give the
    /// certificate; and counted against its address as a refusal: while SNS does not
    /// answer, a message that names a URL of its host is fetched once per refusal the
    /// address has left.
    Unfetched,
}

impl Outcome {
    const fn result(self) -> MailEventResult {
        match self {
            Self::Taken => MailEventResult::Taken,
            Self::Duplicate => MailEventResult::Duplicate,
            Self::Ignored => MailEventResult::Ignored,
            Self::Refused | Self::NotOurs => MailEventResult::Refused,
            Self::Limited(_) => MailEventResult::Limited,
            Self::Failed | Self::Unfetched => MailEventResult::Failed,
        }
    }

    /// Whether the outcome is counted against its address as a refusal.
    const fn is_counted_refusal(self) -> bool {
        matches!(self, Self::Refused | Self::Unfetched)
    }
}

/// An event to take, read from either endpoint.
struct Taking<'a> {
    source: MailEventSource,
    id: &'a str,
    kind: MailEventKind,
    recipients: &'a [String],
    occurred_at: i64,
}

/// Whether `id` may identify an event: 1 to 200 characters, no control character.
fn is_event_id(id: &str) -> bool {
    (1..=200).contains(&id.chars().count()) && !id.chars().any(char::is_control)
}

impl App {
    /// Takes a message SNS posted: a notification of SES's bounces or complaints, or
    /// the confirmation of a subscription to a configured topic. `message_type` is its
    /// `x-amz-sns-message-type` header, which SNS always sends; a message without it is
    /// refused.
    ///
    /// # Errors
    ///
    /// The one refusal (403) for whatever is not taken, 429 for an address that sent
    /// too much, 503 if SNS did not give its certificate now or did not take the
    /// confirmation, or a verified message could not be taken (SNS tries again).
    pub(crate) async fn take_sns_mail_event(
        &self,
        body: &[u8],
        message_type: Option<&str>,
        client: Option<IpAddr>,
    ) -> Result<(), AppError> {
        let outcome = self.sns_outcome(body, message_type, client).await;
        self.answer(MailEventEndpoint::Sns, outcome)
    }

    /// Takes an event a relay signed with `mail_events_secret`.
    ///
    /// # Errors
    ///
    /// As [`App::take_sns_mail_event`].
    pub(crate) async fn take_signed_mail_event(
        &self,
        timestamp: Option<&str>,
        signature: Option<&str>,
        body: &[u8],
        client: Option<IpAddr>,
    ) -> Result<(), AppError> {
        let outcome = self
            .signed_outcome(timestamp, signature, body, client)
            .await;
        self.answer(MailEventEndpoint::Signed, outcome)
    }

    /// Forgets the identifiers of the events taken more than [`EVENTS_KEPT_MILLIS`]
    /// before `now`, and the counts of bounces for a while whose window ended.
    pub(crate) async fn forget_old_mail_events(&self, now: i64) -> JobOutcome {
        let events = &self.inner.mail_events;
        let windows_before = now.saturating_sub(events.policy.window_millis);
        let events_before = now.saturating_sub(EVENTS_KEPT_MILLIS);
        match self
            .store()
            .prune_mail_events(events_before, windows_before)
            .await
        {
            Ok(forgotten) => {
                if forgotten > 0 {
                    tracing::debug!(forgotten, "forgot old mail events and bounce counts");
                }
                JobOutcome::Done
            }
            Err(error) => {
                tracing::error!(%error, "unable to forget old mail events");
                JobOutcome::Failed
            }
        }
    }

    fn answer(&self, endpoint: MailEventEndpoint, outcome: Outcome) -> Result<(), AppError> {
        self.metrics().mail_event(endpoint, outcome.result());
        match outcome {
            Outcome::Taken | Outcome::Duplicate | Outcome::Ignored => Ok(()),
            Outcome::Refused | Outcome::NotOurs => {
                Err(AppError::forbidden("the event is not accepted"))
            }
            Outcome::Limited(wait) => Err(AppError::rate_limited(wait)),
            Outcome::Failed | Outcome::Unfetched => Err(AppError::service_unavailable(
                "the event could not be taken; try again",
            )),
        }
    }

    /// Counts `outcome`, of a request `admitted` let in, against the window that let it
    /// in if it is a refusal.
    fn counted(&self, admitted: limit::Admitted, outcome: Outcome) -> Outcome {
        if outcome.is_counted_refusal() {
            self.inner.mail_events.limit.refused(admitted);
        }
        outcome
    }

    async fn sns_outcome(
        &self,
        body: &[u8],
        message_type: Option<&str>,
        client: Option<IpAddr>,
    ) -> Outcome {
        let events = &self.inner.mail_events;
        // What names no configured topic is refused before its address is counted: it
        // costs no more than its reading, and SNS sends every account's topics from
        // the same addresses. Only the topic is read first, so that a message of a
        // configured topic that is no message of SNS is counted.
        let Ok(addressed) = serde_json::from_slice::<sns::Addressed>(body) else {
            return Outcome::NotOurs;
        };
        let Some(topic) = events.topics.iter().find(|t| t.arn == addressed.topic_arn) else {
            return Outcome::NotOurs;
        };
        let admitted = match events.limit.admit(client, Instant::now()) {
            Ok(admitted) => admitted,
            Err(wait) => return Outcome::Limited(wait),
        };
        let outcome = self.sns_message(body, message_type, topic).await;
        self.counted(admitted, outcome)
    }

    /// Takes a message SNS posted for `topic`, once its address is counted.
    async fn sns_message(
        &self,
        body: &[u8],
        message_type: Option<&str>,
        topic: &SnsTopic,
    ) -> Outcome {
        let events = &self.inner.mail_events;
        let Ok(envelope) = serde_json::from_slice::<sns::Envelope>(body) else {
            return Outcome::Refused;
        };
        let now = now_millis();
        let sent_at = jiff_millis(&envelope.timestamp)
            .filter(|at| (now - SNS_MAX_AGE_MILLIS..=now + SNS_MAX_AHEAD_MILLIS).contains(at));
        let (Some(digests), Some(kind), Some(sent_at)) =
            (&events.digests, envelope.kind(), sent_at)
        else {
            return Outcome::Refused;
        };
        if message_type != Some(envelope.kind.as_str()) {
            return Outcome::Refused;
        }
        let Some(url) = sns::certificate_url(&envelope.signing_cert_url, topic) else {
            return Outcome::Refused;
        };
        let key = match events.certificates.key(&url).await {
            Ok(key) => key,
            Err(FetchFailed::Permanent) => return Outcome::Refused,
            Err(FetchFailed::Transient) => return Outcome::Unfetched,
        };
        if !envelope.is_signed_by(&key) {
            return Outcome::Refused;
        }
        match kind {
            sns::Kind::Notification => self.take_ses(digests, &envelope, sent_at).await,
            sns::Kind::SubscriptionConfirmation => {
                let checked = envelope
                    .subscribe_url
                    .as_deref()
                    .zip(envelope.token.as_deref())
                    .and_then(|(url, token)| sns::subscribe_url(url, topic, token));
                let Some(url) = checked else {
                    return Outcome::Refused;
                };
                // Verified: whatever SNS answers, it may send the confirmation again.
                if events.certificates.confirm(&url).await.is_err() {
                    return Outcome::Failed;
                }
                tracing::info!(topic = %topic.arn, "confirmed the subscription to an SNS topic");
                Outcome::Ignored
            }
            sns::Kind::UnsubscribeConfirmation => {
                tracing::warn!(topic = %topic.arn, "SNS says a subscription to a topic ended");
                Outcome::Ignored
            }
        }
    }

    async fn take_ses(
        &self,
        digests: &AddressDigests,
        envelope: &sns::Envelope,
        sent_at: i64,
    ) -> Outcome {
        let event = match ses::read(&envelope.message) {
            ses::Read::Event(event) => event,
            ses::Read::Other => return Outcome::Ignored,
            ses::Read::Malformed => {
                tracing::warn!(
                    topic = %envelope.topic_arn,
                    "a signed notification says nothing SES says of a bounce or a complaint"
                );
                return Outcome::Refused;
            }
        };
        // The same bounce has one feedback identifier in every topic that carries it.
        let id = event
            .feedback_id
            .as_deref()
            .filter(|id| is_event_id(id))
            .unwrap_or(&envelope.message_id);
        if !is_event_id(id) {
            return Outcome::Refused;
        }
        let occurred_at = event
            .timestamp
            .as_deref()
            .and_then(jiff_millis)
            .unwrap_or(sent_at);
        let taking = Taking {
            source: MailEventSource::Ses,
            id,
            kind: event.kind,
            recipients: &event.recipients,
            occurred_at,
        };
        self.take_mail_event(digests, &taking).await
    }

    async fn signed_outcome(
        &self,
        timestamp: Option<&str>,
        signature: Option<&str>,
        body: &[u8],
        client: Option<IpAddr>,
    ) -> Outcome {
        let events = &self.inner.mail_events;
        let now = now_millis();
        let (Some(digests), Some(secret), Some(timestamp), Some(signature)) =
            (&events.digests, &events.secret, timestamp, signature)
        else {
            return Outcome::NotOurs;
        };
        if !secret.verifies(timestamp, signature, body, now.div_euclid(1000)) {
            return Outcome::NotOurs;
        }
        let admitted = match events.limit.admit(client, Instant::now()) {
            Ok(admitted) => admitted,
            Err(wait) => return Outcome::Limited(wait),
        };
        let outcome = match signed::read(body) {
            Ok(event) => {
                let taking = Taking {
                    source: event.source,
                    id: &event.id,
                    kind: event.kind,
                    recipients: &event.recipients,
                    occurred_at: now,
                };
                self.take_mail_event(digests, &taking).await
            }
            Err(error) => {
                tracing::warn!(%error, "the relay signed an event that is not taken");
                Outcome::Refused
            }
        };
        self.counted(admitted, outcome)
    }

    async fn take_mail_event(&self, digests: &AddressDigests, taking: &Taking<'_>) -> Outcome {
        let address_digests: Vec<String> =
            taking.recipients.iter().map(|a| digests.of(a)).collect();
        let event = NewMailEvent {
            source: taking.source,
            event_id: taking.id,
            kind: taking.kind,
            address_digests: &address_digests,
            occurred_at: taking.occurred_at,
            received_at: now_millis(),
        };
        let policy = self.inner.mail_events.policy;
        match self.store().take_mail_event(&event, policy).await {
            Ok(taken) if taken.duplicate => Outcome::Duplicate,
            Ok(taken) => {
                tracing::info!(
                    source = taking.source.as_str(),
                    kind = ?taking.kind,
                    suppressed = taken.suppressed,
                    counted = taken.counted,
                    "took a mail event"
                );
                Outcome::Taken
            }
            Err(error) => {
                tracing::error!(%error, "unable to take a mail event");
                Outcome::Failed
            }
        }
    }
}

/// The milliseconds since the Unix epoch of an RFC 3339 time.
fn jiff_millis(text: &str) -> Option<i64> {
    text.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}
