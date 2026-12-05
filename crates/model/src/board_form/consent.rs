//! What whoever fills a form in agrees to: the form's consent text, named by its
//! digest ([`consent_digest`]). The form tells the digest with the text
//! ([`super::PublicBoardForm::consent_digest`]) and the submission sends it back
//! ([`FormSubmission::consent_digest`]): a consent is taken only to the words the form
//! has when the card is stored, and what was agreed to is kept with the card
//! ([`ConsentGiven`]).
//!
//! The digest names the words, not a version of the form: a text changed and then
//! changed back is the text that was agreed to, and a consent to it is taken again.

use serde::Serialize;

use super::{BoardFormSettings, FormSubmission};
use crate::sha256_hex;

/// The number of hexadecimal digits of a [`consent_digest`].
pub const CONSENT_DIGEST_CHARS: usize = 64;

/// The digest of a consent text: the SHA-256 of the bytes of `text` (UTF-8, as it is
/// stored), in lowercase hexadecimal.
#[must_use]
pub fn consent_digest(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

/// What a submission agreed to: the consent text of the form as it was when the card
/// was stored, and its digest, which the submission sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentGiven {
    /// The digest of `text` ([`consent_digest`]).
    pub digest: String,
    /// The words agreed to.
    pub text: String,
}

/// What a card a form made was sent agreeing to, as the board's admins read it with
/// the card: which words, by their digest and as they were, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormConsentRecord {
    /// The card.
    pub card_id: String,
    /// The form it was sent through; none once the form is deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form_id: Option<String>,
    /// The digest of the words agreed to ([`consent_digest`]), as the form told it and
    /// the submission sent it back.
    pub consent_digest: String,
    /// The words agreed to, as the form had them when the card was stored.
    pub consent_text: String,
    /// When the card was stored with the consent, in milliseconds since the Unix epoch.
    pub accepted_at: i64,
}

/// A submission's consent is to other words than the form asks to agree to now: the
/// text changed since the form was read, the form asks for consent where it did not,
/// or the submission names no words at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the consent text of the form changed since it was read")]
pub struct ConsentChanged;

impl FormSubmission {
    /// What the submission agrees to on a form of `settings`: nothing where the form
    /// asks for no consent, or where consent is not given (which
    /// [`super::PublicBoardForm::answers`] refuses), and the form's words where it is
    /// given to them.
    ///
    /// # Errors
    ///
    /// Returns [`ConsentChanged`] where the form asks for consent and the submission's
    /// `consentDigest` is not the digest of the form's consent text: missing, or of
    /// other words. Consent not given is no change: the form as the visitor read it
    /// asked for the words they did not agree to.
    pub fn consent_to(
        &self,
        settings: &BoardFormSettings,
    ) -> Result<Option<ConsentGiven>, ConsentChanged> {
        if !settings.consent_required {
            return Ok(None);
        }
        let digest = consent_digest(&settings.consent_text);
        if self.consent_digest.as_deref() != Some(digest.as_str()) {
            return Err(ConsentChanged);
        }
        Ok(self.consent_accepted.then(|| ConsentGiven {
            digest,
            text: settings.consent_text.clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        CardPropertyDefinition, JsonMap, PropertyColor, PropertyOption, PropertyType,
        PublicBoardForm, RefusalReason,
    };

    fn asking_consent(text: &str) -> BoardFormSettings {
        BoardFormSettings {
            title: "Report".to_owned(),
            consent_required: true,
            consent_text: text.to_owned(),
            ..BoardFormSettings::default()
        }
    }

    /// A submission agreeing to the words of `digest`, if it names any.
    fn agreeing(digest: Option<&str>) -> FormSubmission {
        FormSubmission {
            title: "Broken".to_owned(),
            consent_accepted: true,
            consent_digest: digest.map(str::to_owned),
            ..FormSubmission::default()
        }
    }

    /// The answers `kind` to Kind and `tags` to Tags.
    fn chosen(kind: &str, tags: &[&str]) -> JsonMap {
        JsonMap::from_iter([
            ("kind".to_owned(), json!(kind)),
            ("tags".to_owned(), json!(tags)),
        ])
    }

    /// A submission naming the words of `digest`, if any, without agreeing to them.
    fn declining(digest: Option<&str>) -> FormSubmission {
        FormSubmission {
            consent_accepted: false,
            ..agreeing(digest)
        }
    }

    #[test]
    fn the_digest_is_the_sha256_of_the_bytes_in_lowercase_hexadecimal() {
        assert_eq!(
            consent_digest(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            consent_digest("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let korean = consent_digest("동의합니다");
        assert_eq!(korean.len(), CONSENT_DIGEST_CHARS);
        assert!(korean.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
        assert_ne!(
            consent_digest("I agree"),
            consent_digest("I agree "),
            "every byte counts"
        );
    }

    #[test]
    fn a_form_tells_the_digest_only_while_it_asks_for_consent() {
        let asking = PublicBoardForm::of(&asking_consent("I agree"), &[]);
        assert_eq!(asking.consent_digest, Some(consent_digest("I agree")));
        let told = serde_json::to_value(&asking).expect("a form");
        assert_eq!(told["consentDigest"], json!(consent_digest("I agree")));

        let mut not_asking = asking_consent("I agree");
        not_asking.consent_required = false;
        let form = PublicBoardForm::of(&not_asking, &[]);
        assert_eq!(form.consent_digest, None);
        let told = serde_json::to_value(&form).expect("a form");
        assert!(told.get("consentDigest").is_none(), "{told}");
    }

    #[test]
    fn consent_is_taken_to_the_words_the_form_has_and_to_no_others() {
        let settings = asking_consent("I agree");
        let digest = consent_digest("I agree");
        assert_eq!(
            agreeing(Some(&digest)).consent_to(&settings),
            Ok(Some(ConsentGiven {
                digest: digest.clone(),
                text: "I agree".to_owned(),
            }))
        );
        assert_eq!(
            declining(Some(&digest)).consent_to(&settings),
            Ok(None),
            "not given, which the answers refuse"
        );
        let older = consent_digest("I agreed");
        assert_eq!(
            agreeing(Some(&older)).consent_to(&settings),
            Err(ConsentChanged)
        );
        assert_eq!(agreeing(None).consent_to(&settings), Err(ConsentChanged));
        assert_eq!(
            declining(None).consent_to(&settings),
            Err(ConsentChanged),
            "the form asks for consent where it did not when it was read"
        );
        let upper = digest.to_uppercase();
        assert_eq!(
            agreeing(Some(&upper)).consent_to(&settings),
            Err(ConsentChanged)
        );
    }

    #[test]
    fn a_form_that_asks_for_no_consent_takes_none_whatever_is_sent() {
        let mut settings = asking_consent("I agree");
        settings.consent_required = false;
        for submission in [agreeing(Some("anything")), declining(None), agreeing(None)] {
            assert_eq!(submission.consent_to(&settings), Ok(None));
        }
    }

    #[test]
    fn a_choice_the_question_no_longer_offers_is_refused_as_such() {
        let mut kind = CardPropertyDefinition::new("kind", "Kind", PropertyType::Select);
        kind.options = vec![PropertyOption::new("idea", "Idea", PropertyColor::Default)];
        let mut tags = CardPropertyDefinition::new("tags", "Tags", PropertyType::MultiSelect);
        tags.options = vec![PropertyOption::new("red", "Red", PropertyColor::Default)];
        let mut settings = asking_consent("I agree");
        settings.consent_required = false;
        settings.fields = ["kind", "tags"]
            .into_iter()
            .map(|id| super::super::FormField {
                property_id: id.to_owned(),
                ..super::super::FormField::default()
            })
            .collect();
        let form = PublicBoardForm::of(&settings, &[kind, tags]);
        let mut submission = declining(None);
        submission.values = chosen("bug", &["red", "blue"]);
        let refused = form.answers(&submission).expect_err("refused");
        let found: Vec<(String, RefusalReason)> = refused
            .iter()
            .map(|refusal| (refusal.pointer.clone(), refusal.reason))
            .collect();
        assert_eq!(
            found,
            [
                ("/values/kind".to_owned(), RefusalReason::UnknownOption),
                ("/values/tags".to_owned(), RefusalReason::UnknownOption),
            ]
        );
        submission.values = chosen("idea", &["red"]);
        assert!(form.answers(&submission).is_ok(), "the choices it offers");
    }
}
