//! What Amazon SES says in the message of an SNS notification: a bounce or a complaint,
//! whether it comes as a notification of the identity (`notificationType`) or as an
//! event of a configuration set (`eventType`)
//! (<https://docs.aws.amazon.com/ses/latest/dg/notification-contents.html>,
//! <https://docs.aws.amazon.com/ses/latest/dg/event-publishing-retrieving-sns-contents.html>).
//! Anything else (a delivery, an open) says nothing to the suppression list.

use fvoci_store::MailEventKind;
use serde::Deserialize;

/// The most recipients one event names: SES sends to fifty at most.
pub(super) const MAX_RECIPIENTS: usize = 100;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notification {
    /// `notificationType`, as an identity's notifications say it.
    #[serde(default, rename = "notificationType")]
    of_identity: Option<String>,
    /// `eventType`, as a configuration set's event destination says it.
    #[serde(default, rename = "eventType")]
    of_configuration_set: Option<String>,
    #[serde(default)]
    bounce: Option<Bounce>,
    #[serde(default)]
    complaint: Option<Complaint>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bounce {
    #[serde(rename = "bounceType")]
    kind: String,
    bounced_recipients: Vec<Recipient>,
    #[serde(default)]
    feedback_id: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Complaint {
    complained_recipients: Vec<Recipient>,
    #[serde(default)]
    feedback_id: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default, rename = "complaintFeedbackType")]
    feedback_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Recipient {
    email_address: String,
}

/// A bounce or a complaint SES reported.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct SesEvent {
    pub(super) kind: MailEventKind,
    /// The recipients' addresses, as SES wrote them.
    pub(super) recipients: Vec<String>,
    /// SES's identifier of the bounce or the complaint: the same in every notification
    /// of it, whichever topic carries it.
    pub(super) feedback_id: Option<String>,
    /// When it happened, as SES wrote it.
    pub(super) timestamp: Option<String>,
}

/// What a notification's message says.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Read {
    /// A bounce or a complaint.
    Event(SesEvent),
    /// Something else, such as a delivery or a complaint that is no complaint
    /// (`not-spam`).
    Other,
    /// No notification of SES, or one that names more than [`MAX_RECIPIENTS`].
    Malformed,
}

/// Reads the message of a notification.
pub(super) fn read(message: &str) -> Read {
    let Ok(notification) = serde_json::from_str::<Notification>(message) else {
        return Read::Malformed;
    };
    let Some(kind) = notification
        .of_identity
        .as_deref()
        .or(notification.of_configuration_set.as_deref())
    else {
        return Read::Malformed;
    };
    let event = match (kind, notification.bounce, notification.complaint) {
        ("Bounce", Some(bounce), _) => SesEvent {
            // An undetermined bounce is counted as one for a while: SES could not tell.
            kind: if bounce.kind == "Permanent" {
                MailEventKind::HardBounce
            } else {
                MailEventKind::SoftBounce
            },
            recipients: addresses(bounce.bounced_recipients),
            feedback_id: bounce.feedback_id,
            timestamp: bounce.timestamp,
        },
        ("Complaint", _, Some(complaint)) => {
            if complaint.feedback_type.as_deref() == Some("not-spam") {
                return Read::Other;
            }
            SesEvent {
                kind: MailEventKind::Complaint,
                recipients: addresses(complaint.complained_recipients),
                feedback_id: complaint.feedback_id,
                timestamp: complaint.timestamp,
            }
        }
        ("Bounce" | "Complaint", _, _) => return Read::Malformed,
        _ => return Read::Other,
    };
    if event.recipients.is_empty() || event.recipients.len() > MAX_RECIPIENTS {
        return Read::Malformed;
    }
    Read::Event(event)
}

fn addresses(recipients: Vec<Recipient>) -> Vec<String> {
    recipients
        .into_iter()
        .map(|recipient| address_of(&recipient.email_address).to_owned())
        .collect()
}

/// The address in `text`: between `<` and `>` if it has them (`"Name" <a@b>`), the
/// whole of it trimmed otherwise.
pub(super) fn address_of(text: &str) -> &str {
    let text = text.trim();
    match (text.rfind('<'), text.rfind('>')) {
        (Some(open), Some(close)) if open < close => text[open + 1..close].trim(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_permanent_bounce_is_hard_and_any_other_is_for_a_while() {
        let message = r#"{"notificationType":"Bounce","bounce":{"bounceType":"Permanent",
            "bounceSubType":"General","bouncedRecipients":[{"emailAddress":"a@example.test"},
            {"emailAddress":"\"B\" <b@example.test>"}],"timestamp":"2026-12-05T00:00:00.000Z",
            "feedbackId":"0100-feedback"},"mail":{"messageId":"m"}}"#;
        assert_eq!(
            read(message),
            Read::Event(SesEvent {
                kind: MailEventKind::HardBounce,
                recipients: vec!["a@example.test".to_owned(), "b@example.test".to_owned()],
                feedback_id: Some("0100-feedback".to_owned()),
                timestamp: Some("2026-12-05T00:00:00.000Z".to_owned()),
            })
        );
        for bounce_type in ["Transient", "Undetermined"] {
            let message = format!(
                r#"{{"eventType":"Bounce","bounce":{{"bounceType":"{bounce_type}",
                "bouncedRecipients":[{{"emailAddress":"a@example.test"}}]}}}}"#
            );
            let Read::Event(event) = read(&message) else {
                panic!("{bounce_type} is read");
            };
            assert_eq!(event.kind, MailEventKind::SoftBounce, "{bounce_type}");
        }
    }

    #[test]
    fn complaints_suppress_but_not_spam_and_deliveries_say_nothing() {
        let complaint = r#"{"notificationType":"Complaint","complaint":{
            "complainedRecipients":[{"emailAddress":"a@example.test"}],"feedbackId":"f"}}"#;
        assert!(matches!(
            read(complaint),
            Read::Event(SesEvent {
                kind: MailEventKind::Complaint,
                ..
            })
        ));
        let not_spam = r#"{"notificationType":"Complaint","complaint":{
            "complainedRecipients":[{"emailAddress":"a@example.test"}],
            "complaintFeedbackType":"not-spam"}}"#;
        assert_eq!(read(not_spam), Read::Other);
        assert_eq!(
            read(r#"{"notificationType":"Delivery","delivery":{}}"#),
            Read::Other
        );
        assert_eq!(read(r#"{"eventType":"Open","open":{}}"#), Read::Other);
    }

    #[test]
    fn what_is_no_notification_of_ses_is_malformed() {
        for message in [
            "",
            "[]",
            "{}",
            r#"{"notificationType":"Bounce"}"#,
            r#"{"notificationType":"Bounce","bounce":{"bounceType":"Permanent","bouncedRecipients":[]}}"#,
        ] {
            assert_eq!(read(message), Read::Malformed, "{message}");
        }
        let many: Vec<String> = (0..=MAX_RECIPIENTS)
            .map(|n| format!(r#"{{"emailAddress":"p{n}@example.test"}}"#))
            .collect();
        let message = format!(
            r#"{{"notificationType":"Bounce","bounce":{{"bounceType":"Permanent","bouncedRecipients":[{}]}}}}"#,
            many.join(",")
        );
        assert_eq!(read(&message), Read::Malformed);
    }
}
