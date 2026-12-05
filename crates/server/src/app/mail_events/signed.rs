//! The events a relay signs for a provider whose own events cannot be verified here
//! (OCI Email Delivery, Cloudflare Email Service), or for any other way of sending.
//!
//! The relay sends `POST /api/v1/mail-events/signed` with a JSON body ([`RelayEvent`])
//! and two headers: `Fvoci-Mail-Event-Timestamp`, the Unix time in seconds, and
//! `Fvoci-Mail-Event-Signature`, `sha256=` and the HMAC-SHA256, in lower-case hexadecimal, of
//! the timestamp, a `.` and the body under `mail_events_secret`. A timestamp more than
//! [`MAX_SKEW_SECONDS`] from the server's clock is refused; the same `id` of a provider
//! is taken once.

use aws_lc_rs::hmac;
use fvoci_model::MailEventSource;
use fvoci_store::MailEventKind;
use serde::Deserialize;

use super::is_event_id;
use super::ses::{MAX_RECIPIENTS, address_of};

/// How far the timestamp may be from the server's clock, either way.
pub(super) const MAX_SKEW_SECONDS: i64 = 5 * 60;

/// An event a relay signed with `mail_events_secret`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RelayEvent {
    /// The provider's identifier of the event, the same however often it is sent: 1 to
    /// 200 characters without control characters. The same `id` of a provider is taken
    /// once.
    #[schema(min_length = 1, max_length = 200)]
    id: String,
    provider: RelayProvider,
    #[serde(rename = "type")]
    kind: RelayEventType,
    /// The addresses the event is about: 1 to 100.
    #[schema(min_items = 1, max_items = 100)]
    recipients: Vec<String>,
}

/// Who sent the mail: `oci` (OCI Email Delivery), `cloudflare` (Cloudflare Email
/// Service), or `relay` for any other way of sending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RelayProvider {
    Oci,
    Cloudflare,
    Relay,
}

impl From<RelayProvider> for MailEventSource {
    fn from(provider: RelayProvider) -> Self {
        match provider {
            RelayProvider::Oci => Self::Oci,
            RelayProvider::Cloudflare => Self::Cloudflare,
            RelayProvider::Relay => Self::Relay,
        }
    }
}

/// What became of the mail: `hard_bounce` (the address does not take mail),
/// `soft_bounce` (it did not for a while) or `complaint` (its person said the mail is
/// unwanted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RelayEventType {
    HardBounce,
    SoftBounce,
    Complaint,
}

impl From<RelayEventType> for MailEventKind {
    fn from(kind: RelayEventType) -> Self {
        match kind {
            RelayEventType::HardBounce => Self::HardBounce,
            RelayEventType::SoftBounce => Self::SoftBounce,
            RelayEventType::Complaint => Self::Complaint,
        }
    }
}

/// Why a body signed with the secret is no event to take. It says nothing of what the
/// body holds, which may be an address.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(super) enum Unreadable {
    /// The body is no [`RelayEvent`].
    #[error("the body is no relay event ({category:?} at line {line}, column {column})")]
    Body {
        category: serde_json::error::Category,
        line: usize,
        column: usize,
    },
    /// The identifier is empty, too long, or has a control character.
    #[error("the event's id is not 1 to 200 characters without control characters")]
    Id,
    /// The recipients are no 1 to 100 addresses.
    #[error("the event's recipients are not 1 to 100 addresses")]
    Recipients,
}

/// A signed event, read.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Event {
    pub(super) source: MailEventSource,
    pub(super) id: String,
    pub(super) kind: MailEventKind,
    pub(super) recipients: Vec<String>,
}

/// The secret of the relay's signatures.
pub(super) struct Secret(hmac::Key);

impl Secret {
    pub(super) fn new(secret: &str) -> Self {
        Self(hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()))
    }

    /// Whether `signature` (the header's value) signs `timestamp` and `body`, and the
    /// timestamp is within [`MAX_SKEW_SECONDS`] of `now` (Unix seconds). The tag is
    /// compared in constant time.
    pub(super) fn verifies(&self, timestamp: &str, signature: &str, body: &[u8], now: i64) -> bool {
        let Some(tag) = signature.strip_prefix("sha256=").and_then(hex_tag) else {
            return false;
        };
        let fresh = timestamp.len() <= 12
            && timestamp.bytes().all(|b| b.is_ascii_digit())
            && timestamp
                .parse::<i64>()
                .is_ok_and(|at| (at - now).abs() <= MAX_SKEW_SECONDS);
        let mut signed = Vec::with_capacity(timestamp.len() + 1 + body.len());
        signed.extend_from_slice(timestamp.as_bytes());
        signed.push(b'.');
        signed.extend_from_slice(body);
        let matches = hmac::verify(&self.0, &signed, &tag).is_ok();
        fresh && matches
    }
}

/// Thirty-two bytes from 64 lower-case hexadecimal digits.
fn hex_tag(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let value = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    let mut tag = [0_u8; 32];
    let (pairs, _) = digits.as_chunks::<2>();
    for (byte, [high, low]) in tag.iter_mut().zip(pairs) {
        *byte = (value(*high)? << 4) | value(*low)?;
    }
    Some(tag)
}

/// Reads the body of a signed event.
///
/// # Errors
///
/// Returns [`Unreadable`] if the body is no [`RelayEvent`], or its identifier or its
/// recipients are not ones to take.
pub(super) fn read(body: &[u8]) -> Result<Event, Unreadable> {
    let event: RelayEvent = serde_json::from_slice(body).map_err(|error| Unreadable::Body {
        category: error.classify(),
        line: error.line(),
        column: error.column(),
    })?;
    if !is_event_id(&event.id) {
        return Err(Unreadable::Id);
    }
    let recipients: Vec<String> = event
        .recipients
        .iter()
        .map(|recipient| address_of(recipient).to_owned())
        .collect();
    if !(1..=MAX_RECIPIENTS).contains(&recipients.len())
        || !recipients.iter().all(|address| address.contains('@'))
    {
        return Err(Unreadable::Recipients);
    }
    Ok(Event {
        source: event.provider.into(),
        id: event.id,
        kind: event.kind.into(),
        recipients,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_428_800;

    fn sign(secret: &str, timestamp: &str, body: &[u8]) -> String {
        let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
        let mut signed = timestamp.as_bytes().to_vec();
        signed.push(b'.');
        signed.extend_from_slice(body);
        let tag = hmac::sign(&key, &signed);
        format!("sha256={}", fvoci_model::lower_hex(tag.as_ref()))
    }

    #[test]
    fn a_signature_verifies_its_timestamp_and_body_within_five_minutes() {
        let secret = Secret::new("the-relay-secret-of-thirty-two-chars");
        let body = br#"{"id":"e1"}"#;
        let at = NOW.to_string();
        let good = sign("the-relay-secret-of-thirty-two-chars", &at, body);
        assert!(secret.verifies(&at, &good, body, NOW));
        assert!(secret.verifies(&at, &good, body, NOW + MAX_SKEW_SECONDS));
        assert!(
            !secret.verifies(&at, &good, body, NOW + MAX_SKEW_SECONDS + 1),
            "stale"
        );
        assert!(
            !secret.verifies(&at, &good, body, NOW - MAX_SKEW_SECONDS - 1),
            "ahead"
        );
        assert!(
            !secret.verifies(&at, &good, br#"{"id":"e2"}"#, NOW),
            "another body"
        );
        let later = (NOW + 1).to_string();
        assert!(
            !secret.verifies(&later, &good, body, NOW),
            "another timestamp"
        );
        let other = sign("another-secret-of-thirty-two-chars!!", &at, body);
        assert!(!secret.verifies(&at, &other, body, NOW), "another secret");
        assert!(
            !secret.verifies(&at, &good.to_uppercase(), body, NOW),
            "upper case"
        );
        assert!(!secret.verifies(&at, &good[7..], body, NOW), "no prefix");
        assert!(!secret.verifies("+1796428800", &good, body, NOW), "a sign");
        assert!(!secret.verifies(&at, "sha256=", body, NOW), "no tag");
    }

    #[test]
    fn an_event_names_its_provider_kind_id_and_recipients() {
        let body = br#"{"id":"oci-1","provider":"oci","type":"hard_bounce",
            "recipients":["A@Example.test","<b@example.test>"]}"#;
        assert_eq!(
            read(body),
            Ok(Event {
                source: MailEventSource::Oci,
                id: "oci-1".to_owned(),
                kind: MailEventKind::HardBounce,
                recipients: vec!["A@Example.test".to_owned(), "b@example.test".to_owned()],
            })
        );
        for bad in [
            r#"{"id":"1","provider":"ses","type":"hard_bounce","recipients":["a@b"]}"#,
            r#"{"id":"1","provider":"operator","type":"hard_bounce","recipients":["a@b"]}"#,
            r#"{"id":"1","provider":"oci","type":"delivery","recipients":["a@b"]}"#,
            r#"{"id":"1","provider":"oci","type":"complaint","recipients":["a@b"],"x":1}"#,
            r#"{"id":"1","provider":"oci","type":"complaint"}"#,
            "not json",
        ] {
            assert!(
                matches!(read(bad.as_bytes()), Err(Unreadable::Body { .. })),
                "{bad}"
            );
        }
        let long = format!(
            r#"{{"id":"{}","provider":"relay","type":"soft_bounce","recipients":["a@b"]}}"#,
            "x".repeat(201)
        );
        for bad in [
            r#"{"id":"","provider":"oci","type":"complaint","recipients":["a@b"]}"#,
            r#"{"id":"a\nb","provider":"oci","type":"complaint","recipients":["a@b"]}"#,
            &long,
        ] {
            assert_eq!(read(bad.as_bytes()), Err(Unreadable::Id), "{bad}");
        }
        for bad in [
            r#"{"id":"1","provider":"oci","type":"complaint","recipients":[]}"#,
            r#"{"id":"1","provider":"oci","type":"complaint","recipients":["nobody"]}"#,
        ] {
            assert_eq!(read(bad.as_bytes()), Err(Unreadable::Recipients), "{bad}");
        }
    }

    #[test]
    fn why_an_event_is_unread_names_no_address_it_holds() {
        let body =
            br#"{"id":"1","provider":"oci","type":"complaint","recipients":"who@example.test"}"#;
        let error = read(body).expect_err("no list of recipients");
        assert!(!error.to_string().contains("who@"), "{error}");
    }
}
