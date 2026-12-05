//! What the server learns of its outgoing mail after it left: the Amazon SNS topics
//! whose notifications of SES bounces and complaints it takes
//! (`mail_events_sns_topic_arns`), the secret of the events a relay signs for the other
//! providers (`mail_events_secret`), and when bounces for a while suppress an address
//! (`mail_soft_bounce_*`). The secret never appears in diagnostics.

use std::fmt;

use anyhow::bail;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::auth::sealed::SecretKey;

pub(super) const ENV_KEYS: [(&str, super::EnvKind); 4] = [
    ("mail_events_sns_topic_arns", super::EnvKind::List),
    ("mail_events_secret", super::EnvKind::Text),
    ("mail_soft_bounce_threshold", super::EnvKind::Number),
    ("mail_soft_bounce_window_days", super::EnvKind::Number),
];

/// The keys whose values are secrets: a value of the wrong type is refused without the
/// error repeating it.
const SECRET_KEYS: [&str; 1] = ["mail_events_secret"];

/// The fewest characters of `mail_events_secret`: 32, as `openssl rand -hex 16` writes.
pub const MIN_SECRET_CHARS: usize = 32;

/// The most days `mail_soft_bounce_window_days` may be.
pub const MAX_SOFT_BOUNCE_WINDOW_DAYS: u32 = 90;

/// The keys of the events of mail, flattened into the main configuration file.
#[derive(Clone, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct MailEventSettings {
    /// The ARNs of the SNS topics whose notifications are taken
    /// (`arn:aws:sns:us-east-1:123456789012:fvoci-ses`); empty for none.
    pub mail_events_sns_topic_arns: Vec<String>,
    /// The secret of the events a relay signs (HMAC-SHA256); empty for none.
    pub mail_events_secret: String,
    /// How many bounces for a while within the window suppress an address; 0 for never.
    pub mail_soft_bounce_threshold: u32,
    /// How many days the window of those bounces lasts, from the first of them.
    pub mail_soft_bounce_window_days: u32,
    /// Where the requests for an SNS signing certificate and for a subscription's
    /// confirmation go instead of the SNS host their URL names, after that URL was
    /// checked: a loopback server of the tests. Not a configuration file key.
    #[serde(skip)]
    pub sns_test_origin: Option<String>,
}

impl Default for MailEventSettings {
    fn default() -> Self {
        Self {
            mail_events_sns_topic_arns: Vec::new(),
            mail_events_secret: String::new(),
            mail_soft_bounce_threshold: 3,
            mail_soft_bounce_window_days: 7,
            sns_test_origin: None,
        }
    }
}

impl fmt::Debug for MailEventSettings {
    /// Leaves the secret out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailEventSettings")
            .field(
                "mail_events_sns_topic_arns",
                &self.mail_events_sns_topic_arns,
            )
            .field(
                "has_mail_events_secret",
                &!self.mail_events_secret.is_empty(),
            )
            .field(
                "mail_soft_bounce_threshold",
                &self.mail_soft_bounce_threshold,
            )
            .field(
                "mail_soft_bounce_window_days",
                &self.mail_soft_bounce_window_days,
            )
            .finish_non_exhaustive()
    }
}

/// An SNS topic whose notifications are taken, as its ARN names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnsTopic {
    /// The ARN, as configured.
    pub arn: String,
    /// The host of SNS in the topic's region and partition, the one host its signing
    /// certificates and its subscription's confirmation come from
    /// (`sns.us-east-1.amazonaws.com`).
    pub host: String,
}

impl SnsTopic {
    /// Reads an ARN of an SNS topic: `arn:<partition>:sns:<region>:<account>:<name>`.
    /// The partition is `aws`, `aws-cn` or `aws-us-gov`; the account is 12 digits.
    #[must_use]
    pub fn parse(arn: &str) -> Option<Self> {
        let mut parts = arn.split(':');
        let (Some("arn"), Some(partition), Some("sns"), Some(region), Some(account), Some(name)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return None;
        };
        let domain = match partition {
            "aws" | "aws-us-gov" => "amazonaws.com",
            "aws-cn" => "amazonaws.com.cn",
            _ => return None,
        };
        let region_ok = !region.is_empty()
            && region
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        let account_ok = account.len() == 12 && account.chars().all(|c| c.is_ascii_digit());
        let name_ok = (1..=256).contains(&name.len())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        (parts.next().is_none() && region_ok && account_ok && name_ok).then(|| Self {
            arn: arn.to_owned(),
            host: format!("sns.{region}.{domain}"),
        })
    }
}

impl MailEventSettings {
    /// Whether any provider's events are taken: a topic or the secret is configured.
    #[must_use]
    pub fn any(&self) -> bool {
        !self.mail_events_sns_topic_arns.is_empty() || !self.mail_events_secret.is_empty()
    }

    /// The topics of `mail_events_sns_topic_arns`.
    ///
    /// # Errors
    ///
    /// Returns an error naming the key for an ARN that is no SNS topic's.
    pub fn topics(&self) -> anyhow::Result<Vec<SnsTopic>> {
        self.mail_events_sns_topic_arns
            .iter()
            .map(|arn| {
                SnsTopic::parse(arn).ok_or_else(|| {
                    anyhow::anyhow!(
                        "mail_events_sns_topic_arns has {arn:?}, which is no ARN of an SNS \
                         topic (arn:aws:sns:<region>:<account>:<name>)"
                    )
                })
            })
            .collect()
    }

    /// How long the window of bounces for a while lasts, in milliseconds.
    #[must_use]
    pub fn soft_bounce_window_millis(&self) -> i64 {
        i64::from(self.mail_soft_bounce_window_days).saturating_mul(24 * 60 * 60 * 1000)
    }

    /// Checks the keys, and that the server has the key the addresses are digested
    /// with when any provider's events are taken.
    ///
    /// # Errors
    ///
    /// Returns an error naming the key at fault; never the secret's value or length.
    pub fn check(&self, secret_key: Option<&SecretKey>) -> anyhow::Result<()> {
        self.topics()?;
        let secret = &self.mail_events_secret;
        if !secret.is_empty()
            && (secret.chars().count() < MIN_SECRET_CHARS
                || !secret.chars().all(|c| c.is_ascii_graphic()))
        {
            bail!(
                "mail_events_secret must be at least {MIN_SECRET_CHARS} printable ASCII \
                 characters without spaces"
            );
        }
        if !(1..=MAX_SOFT_BOUNCE_WINDOW_DAYS).contains(&self.mail_soft_bounce_window_days) {
            bail!(
                "mail_soft_bounce_window_days must be 1 to {MAX_SOFT_BOUNCE_WINDOW_DAYS}, not {}",
                self.mail_soft_bounce_window_days
            );
        }
        if self.any() && secret_key.is_none() {
            bail!(
                "mail_events_sns_topic_arns or mail_events_secret is set, but the server has \
                 no FVOCI_SECRET_KEY to keep the suppression list with"
            );
        }
        Ok(())
    }
}

/// Checks that the secret, if the file has it, is text: the error of a value of another
/// type would repeat it.
pub(super) fn check_secrets_are_text(keys: &Map<String, Value>) -> anyhow::Result<()> {
    for key in SECRET_KEYS {
        match keys.get(key) {
            None | Some(Value::String(_)) => {}
            Some(_) => bail!("{key} must be a string"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_arn_names_the_sns_host_of_its_region_and_partition() {
        let topic = SnsTopic::parse("arn:aws:sns:us-east-1:123456789012:fvoci-ses").expect("ok");
        assert_eq!(topic.host, "sns.us-east-1.amazonaws.com");
        let china = SnsTopic::parse("arn:aws-cn:sns:cn-north-1:123456789012:t.fifo").expect("ok");
        assert_eq!(china.host, "sns.cn-north-1.amazonaws.com.cn");
        for wrong in [
            "",
            "arn:aws:sqs:us-east-1:123456789012:q",
            "arn:aws:sns:us-east-1:12345678901:t",
            "arn:aws:sns:US-EAST-1:123456789012:t",
            "arn:aws:sns:us-east-1.evil.example:123456789012:t",
            "arn:other:sns:us-east-1:123456789012:t",
            "arn:aws:sns:us-east-1:123456789012:t:extra",
            "arn:aws:sns:us-east-1:123456789012:a/b",
        ] {
            assert!(SnsTopic::parse(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn the_keys_are_checked_and_the_secret_is_never_repeated() {
        let key =
            SecretKey::from_base64(&format!("{}=", "A".repeat(43))).expect("a key of 32 bytes");
        let (with, without) = (Some(&key), None);
        let mut settings = MailEventSettings::default();
        settings
            .check(without)
            .expect("nothing configured needs no key");
        settings.mail_events_secret = "short-secret-value".to_owned();
        let error = settings.check(with).expect_err("too short").to_string();
        assert!(!error.contains("short-secret-value"), "{error}");
        settings.mail_events_secret = "s".repeat(MIN_SECRET_CHARS);
        settings.check(with).expect("long enough");
        let error = settings.check(without).expect_err("no key").to_string();
        assert!(error.contains("FVOCI_SECRET_KEY"), "{error}");
        settings.mail_soft_bounce_window_days = 0;
        assert!(settings.check(with).is_err());
        settings.mail_soft_bounce_window_days = 7;
        settings.mail_events_sns_topic_arns = vec!["arn:aws:sns:x".to_owned()];
        assert!(settings.check(with).is_err());
        let shown = format!("{settings:?}");
        assert!(!shown.contains(&"s".repeat(MIN_SECRET_CHARS)), "{shown}");
    }
}
