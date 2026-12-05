//! Amazon SNS's messages to an HTTPS subscription: their envelope, the text their
//! signature is over, and the checks of the URLs they name before anything is fetched
//! from one.
//!
//! SNS signs the text of [`Envelope::signed_text`] with the key of the certificate at
//! `SigningCertURL`: RSA with SHA-1 (`SignatureVersion` 1) or SHA-256 (2). The URL is
//! taken only at the host of SNS in the region of a configured topic
//! (<https://docs.aws.amazon.com/sns/latest/dg/sns-verify-signature-of-message.html>).

use aws_lc_rs::signature::{
    RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey,
};
use base64::Engine as _;
use reqwest::Url;
use serde::Deserialize;

use crate::config::mail_events::SnsTopic;

/// The most bytes of a signature's base64: a key of 8192 bits signs 1024 bytes.
const MAX_SIGNATURE_CHARS: usize = 2048;

/// The topic a message names, read before anything else of it: a message of no
/// configured topic is not counted against its address, whatever else it holds.
#[derive(Debug, Deserialize)]
pub(super) struct Addressed {
    #[serde(rename = "TopicArn")]
    pub(super) topic_arn: String,
}

/// A message SNS posts to an HTTPS subscription. Members SNS adds that its signature
/// does not cover (`UnsubscribeURL`) are not read.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Envelope {
    #[serde(rename = "Type")]
    pub(super) kind: String,
    pub(super) message_id: String,
    pub(super) topic_arn: String,
    #[serde(default)]
    pub(super) subject: Option<String>,
    pub(super) message: String,
    pub(super) timestamp: String,
    pub(super) signature_version: String,
    pub(super) signature: String,
    #[serde(rename = "SigningCertURL")]
    pub(super) signing_cert_url: String,
    #[serde(rename = "SubscribeURL", default)]
    pub(super) subscribe_url: Option<String>,
    #[serde(default)]
    pub(super) token: Option<String>,
}

/// The kinds of message SNS posts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Notification,
    SubscriptionConfirmation,
    UnsubscribeConfirmation,
}

impl Envelope {
    /// The kind of message, if SNS posts it.
    pub(super) fn kind(&self) -> Option<Kind> {
        match self.kind.as_str() {
            "Notification" => Some(Kind::Notification),
            "SubscriptionConfirmation" => Some(Kind::SubscriptionConfirmation),
            "UnsubscribeConfirmation" => Some(Kind::UnsubscribeConfirmation),
            _ => None,
        }
    }

    /// The text the signature is over: each signed member's name and value, each on a
    /// line of its own, in the order of their names. `None` if a member the kind signs
    /// is missing.
    pub(super) fn signed_text(&self) -> Option<String> {
        let mut text = String::with_capacity(self.message.len() + 512);
        let mut add = |name: &str, value: &str| {
            text.push_str(name);
            text.push('\n');
            text.push_str(value);
            text.push('\n');
        };
        add("Message", &self.message);
        add("MessageId", &self.message_id);
        if self.kind()? == Kind::Notification {
            if let Some(subject) = &self.subject {
                add("Subject", subject);
            }
        } else {
            add("SubscribeURL", self.subscribe_url.as_deref()?);
        }
        add("Timestamp", &self.timestamp);
        if self.kind()? != Kind::Notification {
            add("Token", self.token.as_deref()?);
        }
        add("TopicArn", &self.topic_arn);
        add("Type", &self.kind);
        Some(text)
    }

    /// Whether the signature is that of `public_key` (an X.509 `SubjectPublicKeyInfo`
    /// in DER) over [`Envelope::signed_text`].
    pub(super) fn is_signed_by(&self, public_key: &[u8]) -> bool {
        let algorithm = match self.signature_version.as_str() {
            "1" => &RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY,
            "2" => &RSA_PKCS1_2048_8192_SHA256,
            _ => return false,
        };
        if self.signature.len() > MAX_SIGNATURE_CHARS {
            return false;
        }
        let (Some(text), Ok(signature)) = (
            self.signed_text(),
            base64::engine::general_purpose::STANDARD.decode(&self.signature),
        ) else {
            return false;
        };
        UnparsedPublicKey::new(algorithm, public_key)
            .verify(text.as_bytes(), &signature)
            .is_ok()
    }
}

/// `url` read as a URL of `host` that names no port, user, password or fragment, over
/// HTTPS.
fn at_host(url: &str, host: &str) -> Option<Url> {
    let parsed = Url::parse(url).ok()?;
    (parsed.scheme() == "https"
        && parsed.host_str() == Some(host)
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.fragment().is_none())
    .then_some(parsed)
}

/// `url` if it names a signing certificate of SNS at the topic's host:
/// `https://sns.<region>.amazonaws.com/SimpleNotificationService-<name>.pem`, where the
/// name is letters and digits.
pub(super) fn certificate_url(url: &str, topic: &SnsTopic) -> Option<Url> {
    let parsed = at_host(url, &topic.host)?;
    let name = parsed
        .path()
        .strip_prefix("/SimpleNotificationService-")?
        .strip_suffix(".pem")?;
    let name_ok = (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric());
    (name_ok && parsed.query().is_none()).then_some(parsed)
}

/// `url` if it confirms the subscription of the topic with `token` at the topic's
/// host, and does nothing else: `https://<host>/?Action=ConfirmSubscription&TopicArn=
/// <the topic>&Token=<token>`, each of the three once and nothing more.
pub(super) fn subscribe_url(url: &str, topic: &SnsTopic, token: &str) -> Option<Url> {
    let parsed = at_host(url, &topic.host)?;
    if parsed.path() != "/" || token.is_empty() {
        return None;
    }
    let mut seen = [false; 3];
    for (name, value) in parsed.query_pairs() {
        let (place, expected) = match name.as_ref() {
            "Action" => (0, "ConfirmSubscription"),
            "TopicArn" => (1, topic.arn.as_str()),
            "Token" => (2, token),
            _ => return None,
        };
        if seen[place] || value != expected {
            return None;
        }
        seen[place] = true;
    }
    (seen == [true; 3]).then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn topic() -> SnsTopic {
        SnsTopic::parse("arn:aws:sns:us-east-1:123456789012:fvoci-ses").expect("a topic")
    }

    #[test]
    fn only_a_certificate_of_sns_at_the_topics_host_is_fetched() {
        let good = "https://sns.us-east-1.amazonaws.com/SimpleNotificationService-6aad65c2f9911b05cd53efda11f913f9.pem";
        assert!(certificate_url(good, &topic()).is_some());
        for bad in [
            "http://sns.us-east-1.amazonaws.com/SimpleNotificationService-abc.pem",
            "https://sns.us-west-2.amazonaws.com/SimpleNotificationService-abc.pem",
            "https://sns.us-east-1.amazonaws.com.evil.example/SimpleNotificationService-abc.pem",
            "https://evil.example/sns.us-east-1.amazonaws.com/SimpleNotificationService-abc.pem",
            "https://sns.us-east-1.amazonaws.com:8443/SimpleNotificationService-abc.pem",
            "https://user@sns.us-east-1.amazonaws.com/SimpleNotificationService-abc.pem",
            "https://sns.us-east-1.amazonaws.com/SimpleNotificationService-abc.pem?x=1",
            "https://sns.us-east-1.amazonaws.com/SimpleNotificationService-abc.pem#x",
            "https://sns.us-east-1.amazonaws.com/SimpleNotificationService-.pem",
            "https://sns.us-east-1.amazonaws.com/SimpleNotificationService-a/b.pem",
            "https://sns.us-east-1.amazonaws.com/SimpleNotificationService-..%2Fa.pem",
            "https://sns.us-east-1.amazonaws.com/other.pem",
            "https://127.0.0.1/SimpleNotificationService-abc.pem",
            "not a url",
        ] {
            assert!(certificate_url(bad, &topic()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_subscription_is_confirmed_only_at_its_topic_with_its_token() {
        let arn = "arn:aws:sns:us-east-1:123456789012:fvoci-ses";
        let base = "https://sns.us-east-1.amazonaws.com/";
        let good = format!("{base}?Action=ConfirmSubscription&TopicArn={arn}&Token=t0k");
        assert!(subscribe_url(&good, &topic(), "t0k").is_some());
        assert!(subscribe_url(&good, &topic(), "other").is_none());
        assert!(subscribe_url(&good, &topic(), "").is_none());
        for bad in [
            format!("{base}?Action=Unsubscribe&TopicArn={arn}&Token=t0k"),
            format!("{base}?Action=ConfirmSubscription&TopicArn={arn}:x&Token=t0k"),
            format!("{base}?Action=ConfirmSubscription&TopicArn={arn}"),
            format!("{base}?Action=ConfirmSubscription&TopicArn={arn}&Token=t0k&Token=t0k"),
            format!("{base}?Action=ConfirmSubscription&TopicArn={arn}&Token=t0k&Next=x"),
            format!("{base}x?Action=ConfirmSubscription&TopicArn={arn}&Token=t0k"),
            format!(
                "http://sns.us-east-1.amazonaws.com/?Action=ConfirmSubscription&TopicArn={arn}&Token=t0k"
            ),
        ] {
            assert!(subscribe_url(&bad, &topic(), "t0k").is_none(), "{bad}");
        }
    }

    fn envelope(kind: &str, subject: Option<&str>) -> Envelope {
        Envelope {
            kind: kind.to_owned(),
            message_id: "id".to_owned(),
            topic_arn: "arn".to_owned(),
            subject: subject.map(str::to_owned),
            message: "body".to_owned(),
            timestamp: "2026-12-05T00:00:00.000Z".to_owned(),
            signature_version: "2".to_owned(),
            signature: String::new(),
            signing_cert_url: String::new(),
            subscribe_url: Some("https://sub".to_owned()),
            token: Some("tok".to_owned()),
        }
    }

    #[test]
    fn each_kind_signs_its_members_in_the_order_of_their_names() {
        assert_eq!(
            envelope("Notification", Some("")).signed_text().as_deref(),
            Some(
                "Message\nbody\nMessageId\nid\nSubject\n\nTimestamp\n2026-12-05T00:00:00.000Z\n\
                 TopicArn\narn\nType\nNotification\n"
            )
        );
        assert!(
            !envelope("Notification", None)
                .signed_text()
                .expect("text")
                .contains("Subject")
        );
        assert_eq!(
            envelope("SubscriptionConfirmation", Some("ignored"))
                .signed_text()
                .as_deref(),
            Some(
                "Message\nbody\nMessageId\nid\nSubscribeURL\nhttps://sub\nTimestamp\n\
                 2026-12-05T00:00:00.000Z\nToken\ntok\nTopicArn\narn\nType\n\
                 SubscriptionConfirmation\n"
            )
        );
        let mut no_token = envelope("UnsubscribeConfirmation", None);
        no_token.token = None;
        assert_eq!(no_token.signed_text(), None);
        assert_eq!(envelope("Other", None).signed_text(), None);
    }
}
