//! Messages of SNS recorded with `openssl` (a key of the tests' own, whose certificate
//! is `testdata/sns-test-certificate.pem`; the key itself was thrown away): SHA-1 for
//! `SignatureVersion` 1, SHA-256 for 2. Each verifies as it was recorded, and nothing
//! changed in it does.

use tokio_rustls::rustls::pki_types::CertificateDer;
use tokio_rustls::rustls::pki_types::pem::PemObject as _;

use super::certificates::subject_public_key_info;
use super::ses::{self, Read};
use super::sns::{self, Envelope, Kind};
use crate::config::mail_events::SnsTopic;
use fvoci_store::MailEventKind;

const CERTIFICATE: &str = include_str!("testdata/sns-test-certificate.pem");
const V1_BOUNCE: &str = include_str!("testdata/sns-v1-bounce.json");
const V2_COMPLAINT: &str = include_str!("testdata/sns-v2-complaint.json");
const V1_SUBSCRIPTION: &str = include_str!("testdata/sns-v1-subscription.json");

fn key() -> Vec<u8> {
    let certificate = CertificateDer::from_pem_slice(CERTIFICATE.as_bytes()).expect("a PEM");
    subject_public_key_info(&certificate).expect("its key")
}

fn envelope(text: &str) -> Envelope {
    serde_json::from_str(text).expect("an envelope")
}

fn topic() -> SnsTopic {
    SnsTopic::parse("arn:aws:sns:us-east-1:123456789012:fvoci-ses").expect("a topic")
}

#[test]
fn recorded_messages_of_either_version_verify() {
    let key = key();
    for (text, version, kind) in [
        (V1_BOUNCE, "1", Kind::Notification),
        (V2_COMPLAINT, "2", Kind::Notification),
        (V1_SUBSCRIPTION, "1", Kind::SubscriptionConfirmation),
    ] {
        let envelope = envelope(text);
        assert_eq!(envelope.signature_version, version);
        assert_eq!(envelope.kind(), Some(kind));
        assert!(envelope.is_signed_by(&key), "{}", envelope.message_id);
        assert!(
            sns::certificate_url(&envelope.signing_cert_url, &topic()).is_some(),
            "{}",
            envelope.signing_cert_url
        );
    }
}

#[test]
fn nothing_changed_in_a_recorded_message_verifies() {
    let key = key();
    let changes: [fn(&mut Envelope); 9] = [
        |e| e.message.push(' '),
        |e| e.message_id.push('0'),
        |e| e.topic_arn = "arn:aws:sns:us-east-1:123456789012:other".to_owned(),
        |e| e.timestamp = "2026-12-05T01:02:05.000Z".to_owned(),
        |e| e.subject = Some(String::new()),
        |e| e.kind = "SubscriptionConfirmation".to_owned(),
        |e| e.signature_version = "2".to_owned(),
        |e| e.signature_version = "3".to_owned(),
        |e| e.signature = e.signature.replacen('A', "B", 1),
    ];
    for (place, alter) in changes.iter().enumerate() {
        let mut altered = envelope(V1_BOUNCE);
        alter(&mut altered);
        assert!(!altered.is_signed_by(&key), "change {place}");
    }
    let mut no_subject = envelope(V2_COMPLAINT);
    no_subject.subject = None;
    assert!(!no_subject.is_signed_by(&key), "the subject is signed");
    let mut token = envelope(V1_SUBSCRIPTION);
    token.token = token.token.map(|token| token.replace('2', "3"));
    assert!(!token.is_signed_by(&key), "the token is signed");
    let other = rcgen::KeyPair::generate().expect("a key");
    let other = rcgen::PublicKeyData::subject_public_key_info(&other);
    assert!(!envelope(V1_BOUNCE).is_signed_by(&other), "another key");
    assert!(!envelope(V1_BOUNCE).is_signed_by(b"no key"), "no key");
}

#[test]
fn the_recorded_messages_say_what_ses_said() {
    let Read::Event(bounce) = ses::read(&envelope(V1_BOUNCE).message) else {
        panic!("a bounce");
    };
    assert_eq!(bounce.kind, MailEventKind::HardBounce);
    assert_eq!(bounce.recipients, ["bounce@simulator.amazonses.com"]);
    assert_eq!(
        bounce.feedback_id.as_deref(),
        Some("010001930a0b0c0d-feedback-000000")
    );
    let Read::Event(complaint) = ses::read(&envelope(V2_COMPLAINT).message) else {
        panic!("a complaint");
    };
    assert_eq!(complaint.kind, MailEventKind::Complaint);
    assert_eq!(complaint.recipients, ["complaint@simulator.amazonses.com"]);
    let subscription = envelope(V1_SUBSCRIPTION);
    let url = sns::subscribe_url(
        subscription.subscribe_url.as_deref().expect("a URL"),
        &topic(),
        subscription.token.as_deref().expect("a token"),
    );
    assert!(url.is_some());
}
