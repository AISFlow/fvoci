//! Public intake forms of a board: an address whose holder, with no account, sends a
//! card to the board.
//!
//! A form asks for a card's title and for some of the board's properties
//! ([`FormField`]), each of a kind that names nobody and nothing of the board
//! ([`ASKED_TYPES`]). A field may be shown only when an earlier choice was made
//! ([`FieldCondition`]); a field that is not shown is not required, and what is sent for
//! it is dropped. The board's admins also set what every card the form makes gets
//! unasked ([`BoardFormSettings::default_properties`]) and, optionally, one option of a
//! choice drawn for each card ([`RandomAssignment`]): neither is told to whoever fills
//! the form in ([`PublicBoardForm`]).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{JsonMap, PropertyType};

mod assignment;
mod consent;
mod public;
mod settings_check;

pub use assignment::pick_index;
pub use consent::{
    CONSENT_DIGEST_CHARS, ConsentChanged, ConsentGiven, FormConsentRecord, consent_digest,
};
pub use public::{
    FormSubmission, FormSubmitted, PublicBoardForm, PublicFormField, submitted_values,
};

/// The most fields a form asks.
pub const FORM_FIELDS_MAX: usize = 50;

/// The most forms a board has.
pub const FORMS_PER_BOARD: usize = 20;

/// The most characters of a form's title, of a field's label, of the label of its
/// button and of its title field.
pub const FORM_LABEL_MAX_CHARS: usize = 200;

/// The most characters of a form's description, its consent text and the message shown
/// once it was sent.
pub const FORM_TEXT_MAX_CHARS: usize = 4000;

/// The most characters of the help shown under a field.
pub const FORM_HELP_MAX_CHARS: usize = 1000;

/// The most characters of an answer that is text, and of a value the form sets unasked.
pub const FORM_ANSWER_MAX_CHARS: usize = 5000;

/// The most characters of the note sent with a card, its body.
pub const FORM_NOTE_MAX_CHARS: usize = 10_000;

/// The most options a random assignment draws from.
pub const ASSIGNMENT_OPTIONS_MAX: usize = 50;

/// The kinds of property a form asks for: none names a person, a card or a file of the
/// board, and none is a value the server keeps by itself.
pub const ASKED_TYPES: [PropertyType; 9] = [
    PropertyType::Text,
    PropertyType::Number,
    PropertyType::Select,
    PropertyType::MultiSelect,
    PropertyType::Date,
    PropertyType::Checkbox,
    PropertyType::Url,
    PropertyType::Email,
    PropertyType::Phone,
];

/// Whether a form may ask for, or set, a property of this kind ([`ASKED_TYPES`]).
#[must_use]
pub fn is_asked_type(kind: PropertyType) -> bool {
    ASKED_TYPES.contains(&kind)
}

/// When a field is shown: while an earlier field of the form, a `select` or a
/// `checkbox`, has this value.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldCondition {
    /// The property of the earlier field.
    pub property_id: String,
    /// The option of the `select` it must have, or `"true"` (checked) or `"false"`
    /// (not checked) for a `checkbox`.
    pub equals_option_id: String,
}

/// A property of the board that a form asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormField {
    /// The property, one of the board's of a kind a form asks for ([`ASKED_TYPES`]).
    pub property_id: String,
    /// What the field is called on the form; empty, the property's name.
    #[serde(default)]
    pub label: String,
    /// What is shown under the field.
    #[serde(default)]
    pub help_text: String,
    /// Whether the form is not sent without it, while it is shown.
    #[serde(default)]
    pub required: bool,
    /// When the field is shown; left out, always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_when: Option<FieldCondition>,
}

/// How a [`RandomAssignment`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AssignmentStrategy {
    /// Each option as likely as another, whatever was drawn before.
    #[default]
    Uniform,
    /// One of the options drawn the fewest times by the form so far, each of those as
    /// likely as another: the groups stay within one card of each other.
    Balanced,
}

/// An option of a `select` property that the server draws for every card a form makes,
/// from a source of secrets: the group a respondent is put in, which they are not told.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RandomAssignment {
    /// The `select` property the drawn option is set on.
    pub property_id: String,
    /// The options drawn from, each once.
    pub option_ids: Vec<String>,
    /// How they are drawn. Left out, `uniform`.
    #[serde(default)]
    pub strategy: AssignmentStrategy,
}

/// What a board's admins set of a form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardFormSettings {
    /// The form's title, shown at its head; not empty.
    #[serde(default)]
    pub title: String,
    /// What is shown under the title.
    #[serde(default)]
    pub description: String,
    /// Whether the form takes cards. Left out when it is made, true.
    #[serde(default = "taking_cards")]
    pub enabled: bool,
    /// The label of the button that sends the form; empty, the client's own.
    #[serde(default)]
    pub submit_label: String,
    /// What is shown once the form was sent; empty, the client's own.
    #[serde(default)]
    pub thank_you_message: String,
    /// The label of the field that is the card's title; empty, the client's own.
    #[serde(default)]
    pub title_field_label: String,
    /// The properties asked for, in the order the form shows them.
    #[serde(default)]
    pub fields: Vec<FormField>,
    /// What every card the form makes gets unasked: values of properties of the kinds a
    /// form asks for, none of which the form asks. Never shown to whoever fills it in.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub default_properties: JsonMap,
    /// Whether the form is not sent without agreeing to `consentText`.
    #[serde(default)]
    pub consent_required: bool,
    /// What is agreed to; not empty while `consentRequired`.
    #[serde(default)]
    pub consent_text: String,
    /// The option drawn for every card; left out or `null`, none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub random_assignment: Option<RandomAssignment>,
}

fn taking_cards() -> bool {
    true
}

impl Default for BoardFormSettings {
    fn default() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            enabled: taking_cards(),
            submit_label: String::new(),
            thank_you_message: String::new(),
            title_field_label: String::new(),
            fields: Vec::new(),
            default_properties: JsonMap::new(),
            consent_required: false,
            consent_text: String::new(),
            random_assignment: None,
        }
    }
}

/// A change of a form's [`BoardFormSettings`]: each member that is sent replaces what
/// the form had, and `randomAssignment: null` takes the assignment away.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoardFormPatch {
    /// The new title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The new description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the form takes cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The new label of the button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submit_label: Option<String>,
    /// The new message shown once it was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thank_you_message: Option<String>,
    /// The new label of the title field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_field_label: Option<String>,
    /// The new fields, all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FormField>>,
    /// The new values set unasked, all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub default_properties: Option<JsonMap>,
    /// Whether agreeing is required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_required: Option<bool>,
    /// The new text agreed to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_text: Option<String>,
    /// The new assignment; `null` for none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<RandomAssignment>)]
    pub random_assignment: Option<Option<RandomAssignment>>,
}

impl BoardFormSettings {
    /// The settings with what `patch` sends in place of what they had.
    #[must_use]
    pub fn patched(self, patch: BoardFormPatch) -> Self {
        Self {
            title: patch.title.unwrap_or(self.title),
            description: patch.description.unwrap_or(self.description),
            enabled: patch.enabled.unwrap_or(self.enabled),
            submit_label: patch.submit_label.unwrap_or(self.submit_label),
            thank_you_message: patch.thank_you_message.unwrap_or(self.thank_you_message),
            title_field_label: patch.title_field_label.unwrap_or(self.title_field_label),
            fields: patch.fields.unwrap_or(self.fields),
            default_properties: patch.default_properties.unwrap_or(self.default_properties),
            consent_required: patch.consent_required.unwrap_or(self.consent_required),
            consent_text: patch.consent_text.unwrap_or(self.consent_text),
            random_assignment: patch.random_assignment.unwrap_or(self.random_assignment),
        }
    }
}

/// A form as the admins of its board read it.
#[derive(Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardForm {
    /// The form's identifier.
    pub id: String,
    /// The board the form sends cards to.
    pub board_id: String,
    /// The secret of the form's address (`/forms/{token}`): whoever holds it sends cards.
    /// The server makes it.
    pub token: String,
    /// What the admins set.
    #[serde(flatten)]
    pub settings: BoardFormSettings,
    /// How many cards each option of the assignment was drawn for, by option.
    #[schema(value_type = Object)]
    pub assignment_counts: BTreeMap<String, u64>,
    /// How many cards the form made.
    pub submission_count: u64,
    /// Who made the form; empty once their account is gone.
    pub created_by: String,
    /// When the form was made, in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// When its settings or its token last changed, in milliseconds since the Unix epoch.
    pub updated_at: i64,
}

impl fmt::Debug for BoardForm {
    /// Leaves out the token.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoardForm")
            .field("id", &self.id)
            .field("board_id", &self.board_id)
            .field("settings", &self.settings)
            .field("submission_count", &self.submission_count)
            .field("updated_at", &self.updated_at)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
