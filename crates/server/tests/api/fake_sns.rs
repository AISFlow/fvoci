//! A stand-in for Amazon SNS: the certificate of a key of its own at the path of a
//! signing certificate, the messages it signs with that key (`SignatureVersion` 2), and
//! the confirmations of subscriptions it is asked for. Two other paths of certificates
//! answer as SNS may: one it does not have (404), one it cannot give now (503). The
//! server under test fetches from it in place of the SNS host the URLs name
//! (`sns_test_origin`). The messages and SES's notifications in them are typed
//! ([`SnsMessage`], [`SesNotification`]); what is broken on purpose is named so
//! ([`BrokenSesJson`]). And the signature a relay of the other providers' events puts
//! on them ([`relay_signature`]).
#![allow(
    dead_code,
    reason = "the parity tests of organizations use a part of it, the API tests all"
)]

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aws_lc_rs::encoding::{AsDer as _, Pkcs8V1Der};
use aws_lc_rs::hmac;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use axum::Router;
use axum::extract::RawQuery;
use axum::http::StatusCode;
use axum::routing::get;
use base64::Engine as _;
use fvoci_server::config::mail_events::MailEventSettings;
use serde::Serialize;

/// The topic the server takes notifications of.
pub(crate) const TOPIC: &str = "arn:aws:sns:us-east-1:123456789012:fvoci-ses";

/// The path of the certificate, at SNS's host in the topic's region.
const CERTIFICATE_PATH: &str = "/SimpleNotificationService-0123456789abcdef0123456789abcdef.pem";

/// The path of a certificate SNS does not have: answered 404.
pub(crate) const MISSING_CERTIFICATE_PATH: &str = "/SimpleNotificationService-missing.pem";

/// The path of a certificate SNS cannot give now: answered 503.
pub(crate) const UNAVAILABLE_CERTIFICATE_PATH: &str = "/SimpleNotificationService-unavailable.pem";

/// What the fake was asked for.
#[derive(Clone, Default)]
struct Seen {
    certificates: Arc<AtomicUsize>,
    missing: Arc<AtomicUsize>,
    unavailable: Arc<AtomicUsize>,
    confirmations: Arc<Mutex<Vec<String>>>,
}

pub(crate) struct FakeSns {
    key: RsaKeyPair,
    origin: String,
    seen: Seen,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeSns {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeSns {
    pub(crate) async fn start() -> Self {
        let key = RsaKeyPair::generate(KeySize::Rsa2048).expect("a key");
        let pkcs8: Pkcs8V1Der<'static> = key.as_der().expect("its PKCS #8");
        let signing = rcgen::KeyPair::try_from(pkcs8.as_ref()).expect("rcgen reads the key");
        let pem = rcgen::CertificateParams::new(vec!["sns.amazonaws.com".to_owned()])
            .expect("params")
            .self_signed(&signing)
            .expect("a certificate")
            .pem();
        let seen = Seen::default();
        let certificate = {
            let seen = seen.clone();
            move || {
                seen.certificates.fetch_add(1, Ordering::SeqCst);
                let pem = pem.clone();
                async move { pem }
            }
        };
        let confirm = {
            let seen = seen.clone();
            move |RawQuery(query): RawQuery| {
                seen.confirmations
                    .lock()
                    .expect("confirmations")
                    .push(query.unwrap_or_default());
                async { "<ConfirmSubscriptionResponse/>" }
            }
        };
        let missing = {
            let seen = seen.clone();
            move || {
                seen.missing.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::NOT_FOUND }
            }
        };
        let unavailable = {
            let seen = seen.clone();
            move || {
                seen.unavailable.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::SERVICE_UNAVAILABLE }
            }
        };
        let app = Router::new()
            .route(CERTIFICATE_PATH, get(certificate))
            .route(MISSING_CERTIFICATE_PATH, get(missing))
            .route(UNAVAILABLE_CERTIFICATE_PATH, get(unavailable))
            .route("/", get(confirm));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let origin = format!("http://{}", listener.local_addr().expect("its address"));
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("the fake serves");
        });
        Self {
            key,
            origin,
            seen,
            task,
        }
    }

    /// The server's keys: this topic, fetched from this fake.
    pub(crate) fn settings(&self) -> MailEventSettings {
        MailEventSettings {
            mail_events_sns_topic_arns: vec![TOPIC.to_owned()],
            sns_test_origin: Some(self.origin.clone()),
            ..MailEventSettings::default()
        }
    }

    /// How often the certificate was fetched.
    pub(crate) fn certificate_fetches(&self) -> usize {
        self.seen.certificates.load(Ordering::SeqCst)
    }

    /// How often the certificate SNS does not have, and the one it cannot give now,
    /// were asked for.
    pub(crate) fn unfetchable_fetches(&self) -> (usize, usize) {
        (
            self.seen.missing.load(Ordering::SeqCst),
            self.seen.unavailable.load(Ordering::SeqCst),
        )
    }

    /// The queries of the confirmations asked for.
    pub(crate) fn confirmations(&self) -> Vec<String> {
        self.seen
            .confirmations
            .lock()
            .expect("confirmations")
            .clone()
    }

    /// Signs `message` as SNS does: its signed members, by their names, then the
    /// signature over them and the URL of the certificate.
    pub(crate) fn sign(&self, mut message: SnsMessage) -> SnsMessage {
        "2".clone_into(&mut message.signature_version);
        message.signing_cert_url = format!("https://sns.us-east-1.amazonaws.com{CERTIFICATE_PATH}");
        let kind = message.kind.as_str();
        let signed: Vec<(&str, &str)> = match message.kind {
            SnsKind::Notification => vec![
                ("Message", &message.message),
                ("MessageId", &message.message_id),
                ("Timestamp", &message.timestamp),
                ("TopicArn", &message.topic_arn),
                ("Type", kind),
            ],
            SnsKind::SubscriptionConfirmation => vec![
                ("Message", &message.message),
                ("MessageId", &message.message_id),
                (
                    "SubscribeURL",
                    message.subscribe_url.as_deref().expect("where to confirm"),
                ),
                ("Timestamp", &message.timestamp),
                ("Token", message.token.as_deref().expect("its token")),
                ("TopicArn", &message.topic_arn),
                ("Type", kind),
            ],
        };
        let mut text = String::new();
        for (name, value) in signed {
            for piece in [name, "\n", value, "\n"] {
                text.push_str(piece);
            }
        }
        let mut signature = vec![0; self.key.public_modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                text.as_bytes(),
                &mut signature,
            )
            .expect("signed");
        message.signature = base64::engine::general_purpose::STANDARD.encode(signature);
        message
    }

    /// A signed notification of SES's `notification`, sent now.
    pub(crate) fn notification(&self, id: &str, notification: &SesNotification) -> SnsMessage {
        self.sign(SnsMessage::unsigned(
            SnsKind::Notification,
            id,
            TOPIC,
            notification.text(),
        ))
    }

    /// A signed confirmation of a subscription to `topic`, with `token`, to be confirmed
    /// at `subscribe_url`, sent now.
    pub(crate) fn confirmation(
        &self,
        topic: &str,
        token: &str,
        subscribe_url: String,
    ) -> SnsMessage {
        let mut message = SnsMessage::unsigned(
            SnsKind::SubscriptionConfirmation,
            "sub-1",
            topic,
            "You have chosen to subscribe.".to_owned(),
        );
        message.unsubscribe_url = None;
        message.subscribe_url = Some(subscribe_url);
        message.token = Some(token.to_owned());
        self.sign(message)
    }
}

/// The types of message SNS posts that the tests send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) enum SnsKind {
    Notification,
    SubscriptionConfirmation,
}

impl SnsKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Notification => "Notification",
            Self::SubscriptionConfirmation => "SubscriptionConfirmation",
        }
    }
}

/// A message SNS posts, by the names SNS gives its members. [`FakeSns::sign`] fills
/// in the last three; a test changes any member after it to send what SNS did not sign.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct SnsMessage {
    #[serde(rename = "Type")]
    pub(crate) kind: SnsKind,
    pub(crate) message_id: String,
    pub(crate) topic_arn: String,
    /// What the message says: of a notification, SES's notification as JSON text.
    pub(crate) message: String,
    pub(crate) timestamp: String,
    #[serde(rename = "SubscribeURL", skip_serializing_if = "Option::is_none")]
    pub(crate) subscribe_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) token: Option<String>,
    #[serde(rename = "UnsubscribeURL", skip_serializing_if = "Option::is_none")]
    pub(crate) unsubscribe_url: Option<String>,
    pub(crate) signature_version: String,
    #[serde(rename = "SigningCertURL")]
    pub(crate) signing_cert_url: String,
    pub(crate) signature: String,
}

impl SnsMessage {
    /// A message of `kind` and `id` of `topic` saying `message`, sent now, not signed.
    fn unsigned(kind: SnsKind, id: &str, topic: &str, message: String) -> Self {
        Self {
            kind,
            message_id: id.to_owned(),
            topic_arn: topic.to_owned(),
            message,
            timestamp: jiff::Timestamp::now().to_string(),
            subscribe_url: None,
            token: None,
            unsubscribe_url: Some(
                "https://sns.us-east-1.amazonaws.com/?Action=Unsubscribe".to_owned(),
            ),
            signature_version: String::new(),
            signing_cert_url: String::new(),
            signature: String::new(),
        }
    }

    /// The message saying `text` in place of a notification of SES; signed as it was,
    /// so no more signed unless [`FakeSns::sign`] signs it again.
    pub(crate) fn carrying(mut self, text: BrokenSesJson) -> Self {
        text.0.clone_into(&mut self.message);
        self
    }
}

impl fmt::Display for SnsMessage {
    /// The message as SNS posts it: its JSON.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).expect("a message of SNS is JSON"))
    }
}

/// JSON text in place of a notification of SES, broken on purpose: what SES would
/// never send, for a test of what the server does with it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BrokenSesJson(pub(crate) &'static str);

/// What SES says in a notification, of the kinds the tests send.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "notificationType")]
pub(crate) enum SesNotification {
    Bounce { bounce: SesBounce, mail: SesMail },
    Complaint { complaint: SesComplaint },
    Delivery { delivery: SesDelivery },
}

impl SesNotification {
    /// The notification as SNS carries it in `Message`: its JSON text.
    pub(crate) fn text(&self) -> String {
        serde_json::to_string(self).expect("a notification of SES is JSON")
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SesBounce {
    bounce_type: String,
    bounce_sub_type: String,
    bounced_recipients: Vec<SesRecipient>,
    timestamp: String,
    feedback_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SesComplaint {
    complained_recipients: Vec<SesRecipient>,
    feedback_id: String,
    complaint_feedback_type: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SesRecipient {
    email_address: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SesMail {
    message_id: String,
}

/// A delivery, of which SES says nothing the server reads.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SesDelivery {}

/// What SES says of a bounce of `bounce_type` of `recipient`, with `feedback_id`.
pub(crate) fn bounce(bounce_type: &str, recipient: &str, feedback_id: &str) -> SesNotification {
    SesNotification::Bounce {
        bounce: SesBounce {
            bounce_type: bounce_type.to_owned(),
            bounce_sub_type: "General".to_owned(),
            bounced_recipients: vec![SesRecipient {
                email_address: recipient.to_owned(),
            }],
            timestamp: jiff::Timestamp::now().to_string(),
            feedback_id: feedback_id.to_owned(),
        },
        mail: SesMail {
            message_id: "message".to_owned(),
        },
    }
}

/// What SES says of a complaint of `recipient`.
pub(crate) fn complaint(recipient: &str, feedback_id: &str) -> SesNotification {
    SesNotification::Complaint {
        complaint: SesComplaint {
            complained_recipients: vec![SesRecipient {
                email_address: recipient.to_owned(),
            }],
            feedback_id: feedback_id.to_owned(),
            complaint_feedback_type: "abuse".to_owned(),
        },
    }
}

/// What SES says of a delivery.
pub(crate) const fn delivery() -> SesNotification {
    SesNotification::Delivery {
        delivery: SesDelivery {},
    }
}

/// The value of `Fvoci-Mail-Event-Signature` of `body` signed at `at` (Unix seconds)
/// with `secret`.
pub(crate) fn relay_signature(secret: &str, at: i64, body: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, format!("{at}.{body}").as_bytes());
    format!("sha256={}", fvoci_model::lower_hex(tag.as_ref()))
}
