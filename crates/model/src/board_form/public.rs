//! A form as whoever holds its address reads and sends it.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::settings_check::{asked_definition, check_value, is_value_of};
use super::{
    BoardFormSettings, FORM_NOTE_MAX_CHARS, FieldCondition, consent_digest, is_asked_type,
};
use crate::block::BLOCK_TITLE_MAX_CHARS;
use crate::{
    Body, Card, CardPropertyDefinition, JsonMap, PropertyOption, PropertyType, RefusalReason,
    Refusals, clear_values_of_another_kind,
};

/// A form as whoever holds its address reads it: what it asks and says, and nothing of
/// the board, its organization or its people, nor what the form sets unasked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicBoardForm {
    /// The form's title.
    pub title: String,
    /// What is shown under the title.
    pub description: String,
    /// The label of the field that is the card's title; empty, the client's own.
    pub title_field_label: String,
    /// The label of the button that sends it; empty, the client's own.
    pub submit_label: String,
    /// What is shown once it was sent; empty, the client's own.
    pub thank_you_message: String,
    /// Whether it is not sent without agreeing to `consentText`.
    pub consent_required: bool,
    /// What is agreed to.
    pub consent_text: String,
    /// The digest of `consentText` (the SHA-256 of its UTF-8 bytes in lowercase
    /// hexadecimal), while consent is required: a submission sends it back as
    /// `consentDigest`, naming the words it agrees to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_digest: Option<String>,
    /// The fields, in order: of each, only what fills it in.
    pub fields: Vec<PublicFormField>,
}

/// A field of a [`PublicBoardForm`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicFormField {
    /// What the answer is sent under, in `values`.
    pub property_id: String,
    /// What the field is called.
    pub label: String,
    /// What is shown under it.
    pub help_text: String,
    /// Whether the form is not sent without it while it is shown.
    pub required: bool,
    /// What kind of answer it takes.
    #[serde(rename = "type")]
    pub property_type: PropertyType,
    /// The options of a `select` or `multiSelect` field; empty for any other.
    pub options: Vec<PropertyOption>,
    /// When it is shown; left out, always.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_when: Option<FieldCondition>,
}

/// What whoever fills a form in sends.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormSubmission {
    /// The card's title; not blank.
    #[serde(default)]
    pub title: String,
    /// A note, the card's body: plain text, each line a paragraph.
    #[serde(default)]
    pub note: String,
    /// The answers, by the `propertyId` of their field.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub values: JsonMap,
    /// Whether the consent text was agreed to.
    #[serde(default)]
    pub consent_accepted: bool,
    /// The `consentDigest` of the form as it was read: the words agreed to. Required
    /// where the form asks for consent; a consent to other words is refused (409,
    /// `consent_changed`).
    #[serde(default)]
    pub consent_digest: Option<String>,
}

/// What sending a form answers: that it was taken, and nothing of the card it made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormSubmitted {
    /// Always true.
    pub submitted: bool,
    /// What to show; empty, the client's own.
    pub thank_you_message: String,
}

impl PublicBoardForm {
    /// The form of `settings` as its board's properties `definitions` are now: a field
    /// whose property is gone or became of a kind a form does not ask for is left out,
    /// and so is one shown only on a value that its earlier field no longer has.
    #[must_use]
    pub fn of(settings: &BoardFormSettings, definitions: &[CardPropertyDefinition]) -> Self {
        let mut fields: Vec<PublicFormField> = Vec::with_capacity(settings.fields.len());
        for field in &settings.fields {
            let Some(definition) = asked_definition(definitions, &field.property_id) else {
                continue;
            };
            if let Some(condition) = &field.show_when {
                let holds = fields.iter().any(|earlier| {
                    earlier.property_id == condition.property_id
                        && asked_definition(definitions, &earlier.property_id)
                            .is_some_and(|def| is_value_of(def, &condition.equals_option_id))
                });
                if !holds {
                    continue;
                }
            }
            let chooses = matches!(
                definition.property_type,
                PropertyType::Select | PropertyType::MultiSelect
            );
            fields.push(PublicFormField {
                property_id: field.property_id.clone(),
                label: if field.label.trim().is_empty() {
                    definition.name.clone()
                } else {
                    field.label.clone()
                },
                help_text: field.help_text.clone(),
                required: field.required,
                property_type: definition.property_type,
                options: if chooses {
                    definition.options.clone()
                } else {
                    Vec::new()
                },
                show_when: field.show_when.clone(),
            });
        }
        Self {
            title: settings.title.clone(),
            description: settings.description.clone(),
            title_field_label: settings.title_field_label.clone(),
            submit_label: settings.submit_label.clone(),
            thank_you_message: settings.thank_you_message.clone(),
            consent_required: settings.consent_required,
            consent_text: settings.consent_text.clone(),
            consent_digest: settings
                .consent_required
                .then(|| consent_digest(&settings.consent_text)),
            fields,
        }
    }

    /// The answers of `submission` that become the card's values: those of the fields
    /// it shows, by property, each checked against its field. A field that is not shown
    /// is not required, and what was sent for it is dropped.
    ///
    /// # Errors
    ///
    /// Returns every member that is refused: a blank or overlong title, an overlong note,
    /// consent not given where it is required, an answer under a property the form does
    /// not ask for, a required field left empty, a choice its field does not offer
    /// ([`RefusalReason::UnknownOption`]), and an answer that does not fit its field.
    pub fn answers(&self, submission: &FormSubmission) -> Result<JsonMap, Refusals> {
        let mut refused = Refusals::new();
        check_title_and_note(&mut refused, submission);
        if self.consent_required && !submission.consent_accepted {
            refused.refuse(
                "consentAccepted",
                RefusalReason::Required,
                "the form is not sent without consent",
            );
        }
        for id in submission.values.keys() {
            if !self.fields.iter().any(|field| field.property_id == *id) {
                refused.refuse_within(
                    "values",
                    id,
                    RefusalReason::Unknown,
                    "the form asks for no such property",
                );
            }
        }
        let mut shown: Vec<bool> = Vec::with_capacity(self.fields.len());
        let mut answers = JsonMap::new();
        for (index, field) in self.fields.iter().enumerate() {
            let visible = field.show_when.as_ref().is_none_or(|condition| {
                self.fields[..index]
                    .iter()
                    .zip(&shown)
                    .any(|(earlier, &earlier_shown)| {
                        earlier_shown
                            && earlier.property_id == condition.property_id
                            && answer_is(
                                earlier.property_type,
                                submission.values.get(&earlier.property_id),
                                condition,
                            )
                    })
            });
            shown.push(visible);
            if !visible {
                continue;
            }
            let answer = submission
                .values
                .get(&field.property_id)
                .filter(|value| !is_blank(field.property_type, value));
            match answer {
                None if field.required => refused.refuse_within(
                    "values",
                    &field.property_id,
                    RefusalReason::Required,
                    "the form is not sent without this answer",
                ),
                None => {}
                Some(value) if field.offers_none_of(value) => refused.refuse_within(
                    "values",
                    &field.property_id,
                    RefusalReason::UnknownOption,
                    "the question does not offer this choice",
                ),
                Some(value) => match field.checked(value) {
                    Ok(value) => {
                        answers.insert(field.property_id.clone(), value);
                    }
                    Err(detail) => refused.refuse_within(
                        "values",
                        &field.property_id,
                        RefusalReason::Invalid,
                        detail,
                    ),
                },
            }
        }
        refused.into_result().map(|()| answers)
    }
}

impl FormSubmission {
    /// The card this submission to a form of `settings` makes on a board whose
    /// properties are `definitions`, `card` as its identifier, board and times: titled
    /// as it says, with the answers to the questions the form shows
    /// ([`PublicBoardForm::answers`]), the values the form sets unasked
    /// ([`submitted_values`]), and the note as its body.
    ///
    /// # Errors
    ///
    /// Returns what [`PublicBoardForm::answers`] refuses, then a note that is no body.
    pub fn card(
        &self,
        settings: &BoardFormSettings,
        definitions: &[CardPropertyDefinition],
        card: Card,
    ) -> Result<Card, Refusals> {
        let answers = PublicBoardForm::of(settings, definitions).answers(self)?;
        Ok(Card {
            title: self.title.trim().to_owned(),
            properties: submitted_values(answers, &settings.default_properties, definitions),
            body: self.note_body()?,
            ..card
        })
    }

    /// The note as the body of a card: a paragraph for each of its lines, with no marks;
    /// `None` for a note of nothing but white space.
    fn note_body(&self) -> Result<Option<Body>, Refusals> {
        if self.note.trim().is_empty() {
            return Ok(None);
        }
        let paragraphs: Vec<Value> = self
            .note
            .lines()
            .map(|line| match line {
                "" => json!({"type": "paragraph"}),
                text => json!({"type": "paragraph", "content": [{"type": "text", "text": text}]}),
            })
            .collect();
        Body::parse(json!({"type": "doc", "content": paragraphs})).map_err(|error| {
            let mut refused = Refusals::new();
            refused.refuse("note", RefusalReason::Invalid, error.to_string());
            refused
        })
    }
}

fn check_title_and_note(refused: &mut Refusals, submission: &FormSubmission) {
    let texts = [
        ("title", &submission.title, BLOCK_TITLE_MAX_CHARS),
        ("note", &submission.note, FORM_NOTE_MAX_CHARS),
    ];
    for (member, text, most) in texts {
        if text.chars().count() > most {
            refused.refuse(
                member,
                RefusalReason::TooLong,
                format!("at most {most} characters"),
            );
        }
        if text.contains('\0') {
            refused.refuse(
                member,
                RefusalReason::InvalidCharacters,
                "the text holds the character U+0000",
            );
        }
    }
    if submission.title.trim().is_empty() {
        refused.refuse("title", RefusalReason::Required, "the card has a title");
    }
}

/// Whether the answer of an earlier field is what `condition` waits for: the option of
/// a `select`, or the state of a `checkbox` (one not sent is not checked).
fn answer_is(kind: PropertyType, answer: Option<&Value>, condition: &FieldCondition) -> bool {
    let text = answer.and_then(Value::as_str).unwrap_or_default();
    match (kind, condition.equals_option_id.as_str()) {
        (PropertyType::Checkbox, "false") => text != "true",
        (_, wanted) => text == wanted,
    }
}

/// Whether an answer says nothing: `null`, an empty text, a `multiSelect` with no choice,
/// or a checkbox that is not checked. A list is the answer of a `multiSelect` alone: an
/// empty one to a question of another kind is no answer of its kind, and is refused
/// ([`check_value`]) rather than taken as none.
fn is_blank(kind: PropertyType, value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => {
            text.trim().is_empty() || (kind == PropertyType::Checkbox && text == "false")
        }
        Value::Array(items) => kind == PropertyType::MultiSelect && items.is_empty(),
        _ => false,
    }
}

impl PublicFormField {
    /// Whether `value`, an answer of the shape of a choice, names an option the
    /// question does not offer: a text of a `select`, or a text of the list of a
    /// `multiSelect`. An answer of another shape, or an empty text, is no choice
    /// ([`check_value`]).
    fn offers_none_of(&self, value: &Value) -> bool {
        let offered = |id: &str| id.is_empty() || self.options.iter().any(|option| option.id == id);
        match (self.property_type, value) {
            (PropertyType::Select, Value::String(id)) => !offered(id),
            (PropertyType::MultiSelect, Value::Array(items)) => items
                .iter()
                .any(|item| item.as_str().is_some_and(|id| !offered(id))),
            _ => false,
        }
    }

    /// The answer `value` as the card keeps it: a list of choices without one twice.
    fn checked(&self, value: &Value) -> Result<Value, String> {
        let definition = CardPropertyDefinition {
            id: self.property_id.clone(),
            name: self.label.clone(),
            property_type: self.property_type,
            options: self.options.clone(),
        };
        check_value(&definition, value)?;
        Ok(match value {
            Value::Array(items) => {
                let mut seen: HashSet<&str> = HashSet::with_capacity(items.len());
                Value::Array(
                    items
                        .iter()
                        .filter(|item| item.as_str().is_none_or(|text| seen.insert(text)))
                        .cloned()
                        .collect(),
                )
            }
            other => other.clone(),
        })
    }
}

/// The values of the card a form makes: `answers`, over which the values the form sets
/// unasked (`defaults`) are laid, those of them that still fit the board's properties
/// `definitions`. A value set unasked always wins over an answer under its property.
#[must_use]
pub fn submitted_values(
    mut answers: JsonMap,
    defaults: &JsonMap,
    definitions: &[CardPropertyDefinition],
) -> JsonMap {
    let mut kept: JsonMap = defaults
        .iter()
        .filter(|(id, _)| {
            definitions
                .iter()
                .any(|def| def.id == **id && is_asked_type(def.property_type))
        })
        .map(|(id, value)| (id.clone(), value.clone()))
        .collect();
    clear_values_of_another_kind(&mut kept, definitions);
    for (id, value) in kept {
        if !value.is_null() {
            answers.insert(id, value);
        }
    }
    answers
}
