//! What a board's admins may set of a form, checked against the board's properties.

use std::collections::HashSet;

use serde_json::Value;

use super::{
    ASSIGNMENT_OPTIONS_MAX, BoardFormSettings, FORM_ANSWER_MAX_CHARS, FORM_FIELDS_MAX,
    FORM_HELP_MAX_CHARS, FORM_LABEL_MAX_CHARS, FORM_TEXT_MAX_CHARS, FieldCondition, FormField,
    RandomAssignment, is_asked_type,
};
use crate::{
    CardPropertyDefinition, JsonMap, PropertyType, RefusalReason, Refusals,
    clear_values_of_another_kind, validate_card_property_kinds, validate_card_property_values,
};

impl BoardFormSettings {
    /// Checks the settings against `definitions`, the properties of the form's board.
    ///
    /// # Errors
    ///
    /// Returns every member that is refused: a title that is blank or too long, a text
    /// that is too long or holds U+0000, consent required with no text, too many fields,
    /// a field of no property of the board or of one a form does not ask for, a property
    /// asked twice, a condition that is not on an earlier `select` or `checkbox` field
    /// or names no value of it, a value set unasked that is of no such property, is
    /// asked by the form, or does not fit its property, and an assignment that is not of
    /// a `select` property the form neither asks nor sets, or draws from options it has
    /// not.
    pub fn check(&self, definitions: &[CardPropertyDefinition]) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if self.title.trim().is_empty() {
            refused.refuse("title", RefusalReason::Required, "a form has a title");
        }
        let texts = [
            ("title", &self.title, FORM_LABEL_MAX_CHARS),
            ("description", &self.description, FORM_TEXT_MAX_CHARS),
            ("submitLabel", &self.submit_label, FORM_LABEL_MAX_CHARS),
            (
                "thankYouMessage",
                &self.thank_you_message,
                FORM_TEXT_MAX_CHARS,
            ),
            (
                "titleFieldLabel",
                &self.title_field_label,
                FORM_LABEL_MAX_CHARS,
            ),
            ("consentText", &self.consent_text, FORM_TEXT_MAX_CHARS),
        ];
        for (member, text, most) in texts {
            check_text(&mut refused, &format!("/{member}"), text, most);
        }
        if self.consent_required && self.consent_text.trim().is_empty() {
            refused.refuse(
                "consentText",
                RefusalReason::Required,
                "a form that asks for consent says what is agreed to",
            );
        }
        check_fields(&mut refused, &self.fields, definitions);
        let asked: HashSet<&str> = self
            .fields
            .iter()
            .map(|field| field.property_id.as_str())
            .collect();
        check_defaults(&mut refused, &self.default_properties, &asked, definitions);
        if let Some(assignment) = &self.random_assignment {
            let set = |id: &str| asked.contains(id) || self.default_properties.contains_key(id);
            check_assignment(&mut refused, assignment, set, definitions);
        }
        refused.into_result()
    }

    /// The settings with what no longer fits the board's properties `definitions` taken
    /// away, as whoever fills the form in already goes without it ([`PublicBoardForm::of`]
    /// and [`submitted_values`]): a field of a property gone or of a kind a form does not
    /// ask for, or shown on a value its earlier field no longer has; a value set unasked
    /// of such a property, or that no longer fits it; and the options of the assignment
    /// that its `select` property no longer has, or the assignment once none is left or
    /// its property is gone. What is kept passes [`BoardFormSettings::check`] against
    /// `definitions` if the settings passed it when they were stored.
    ///
    /// [`PublicBoardForm::of`]: super::PublicBoardForm::of
    /// [`submitted_values`]: super::submitted_values
    #[must_use]
    pub fn pruned(mut self, definitions: &[CardPropertyDefinition]) -> Self {
        let mut fields: Vec<FormField> = Vec::with_capacity(self.fields.len());
        for field in std::mem::take(&mut self.fields) {
            let asked = asked_definition(definitions, &field.property_id).is_some()
                && !fields
                    .iter()
                    .any(|kept| kept.property_id == field.property_id);
            let shown = field
                .show_when
                .as_ref()
                .is_none_or(|condition| condition_holds_on(condition, &fields, definitions));
            if asked && shown {
                fields.push(field);
            }
        }
        self.fields = fields;
        let asked: HashSet<&str> = self
            .fields
            .iter()
            .map(|field| field.property_id.as_str())
            .collect();
        let defaults = &mut self.default_properties;
        defaults.retain(|id, _| {
            !asked.contains(id.as_str()) && asked_definition(definitions, id).is_some()
        });
        clear_values_of_another_kind(defaults, definitions);
        defaults.retain(|id, value| {
            !value.is_null()
                && asked_definition(definitions, id)
                    .is_some_and(|definition| check_value(definition, value).is_ok())
        });
        let set = |id: &str| asked.contains(id) || self.default_properties.contains_key(id);
        self.random_assignment = self
            .random_assignment
            .take()
            .filter(|assignment| !set(&assignment.property_id))
            .and_then(|assignment| assignment.pruned(definitions));
        self
    }
}

impl RandomAssignment {
    /// The assignment with only the options its `select` property still has, each once;
    /// `None` if the property is gone, is no `select`, or has none of them left.
    fn pruned(mut self, definitions: &[CardPropertyDefinition]) -> Option<Self> {
        let definition = definitions.iter().find(|definition| {
            definition.id == self.property_id && definition.property_type == PropertyType::Select
        })?;
        let mut seen: HashSet<String> = HashSet::with_capacity(self.option_ids.len());
        self.option_ids
            .retain(|option| is_value_of(definition, option) && seen.insert(option.clone()));
        (!self.option_ids.is_empty()).then_some(self)
    }
}

/// Refuses `text` at `pointer` if it is longer than `most` characters or holds U+0000.
fn check_text(refused: &mut Refusals, pointer: &str, text: &str, most: usize) {
    if text.chars().count() > most {
        refused.refuse_at(
            pointer,
            RefusalReason::TooLong,
            format!("at most {most} characters"),
        );
    }
    if text.contains('\0') {
        refused.refuse_at(
            pointer,
            RefusalReason::InvalidCharacters,
            "the text holds the character U+0000",
        );
    }
}

/// The property of the board `id` names, if a form may ask for it.
pub(super) fn asked_definition<'d>(
    definitions: &'d [CardPropertyDefinition],
    id: &str,
) -> Option<&'d CardPropertyDefinition> {
    definitions
        .iter()
        .find(|definition| definition.id == id && is_asked_type(definition.property_type))
}

fn check_fields(
    refused: &mut Refusals,
    fields: &[FormField],
    definitions: &[CardPropertyDefinition],
) {
    if fields.len() > FORM_FIELDS_MAX {
        refused.refuse(
            "fields",
            RefusalReason::TooLong,
            format!("a form asks at most {FORM_FIELDS_MAX} properties"),
        );
        return;
    }
    for (index, field) in fields.iter().enumerate() {
        let at = format!("/fields/{index}");
        check_text(
            refused,
            &format!("{at}/label"),
            &field.label,
            FORM_LABEL_MAX_CHARS,
        );
        check_text(
            refused,
            &format!("{at}/helpText"),
            &field.help_text,
            FORM_HELP_MAX_CHARS,
        );
        if asked_definition(definitions, &field.property_id).is_none() {
            refused.refuse_at(
                format!("{at}/propertyId"),
                RefusalReason::Invalid,
                "names no property of the board that a form asks for",
            );
        } else if fields[..index]
            .iter()
            .any(|earlier| earlier.property_id == field.property_id)
        {
            refused.refuse_at(
                format!("{at}/propertyId"),
                RefusalReason::Invalid,
                "the form asks for this property already",
            );
        }
        if let Some(condition) = &field.show_when
            && !condition_holds_on(condition, &fields[..index], definitions)
        {
            refused.refuse_at(
                format!("{at}/showWhen"),
                RefusalReason::Invalid,
                "names a value of an earlier select or checkbox field of the form",
            );
        }
    }
}

/// Whether `condition` names a value of a `select` or `checkbox` field among `earlier`.
fn condition_holds_on(
    condition: &FieldCondition,
    earlier: &[FormField],
    definitions: &[CardPropertyDefinition],
) -> bool {
    if !earlier
        .iter()
        .any(|field| field.property_id == condition.property_id)
    {
        return false;
    }
    asked_definition(definitions, &condition.property_id)
        .is_some_and(|definition| is_value_of(definition, &condition.equals_option_id))
}

/// Whether `value` is an option of a `select` property, or a state of a `checkbox`.
pub(super) fn is_value_of(definition: &CardPropertyDefinition, value: &str) -> bool {
    match definition.property_type {
        PropertyType::Select => definition.options.iter().any(|option| option.id == value),
        PropertyType::Checkbox => matches!(value, "true" | "false"),
        _ => false,
    }
}

fn check_defaults(
    refused: &mut Refusals,
    defaults: &JsonMap,
    asked: &HashSet<&str>,
    definitions: &[CardPropertyDefinition],
) {
    for (id, value) in defaults {
        let Some(definition) = asked_definition(definitions, id) else {
            refused.refuse_within(
                "defaultProperties",
                id,
                RefusalReason::Invalid,
                "names no property of the board that a form sets",
            );
            continue;
        };
        if asked.contains(id.as_str()) {
            refused.refuse_within(
                "defaultProperties",
                id,
                RefusalReason::Invalid,
                "the form asks for this property",
            );
        } else if let Err(detail) = check_value(definition, value) {
            refused.refuse_within("defaultProperties", id, RefusalReason::Invalid, detail);
        }
    }
}

/// Checks `value` as the value of `definition`: its shape, its kind, and that no text of
/// it is longer than an answer may be or holds U+0000. A text and a phone number are a
/// text or nothing (`null`), never a list, and no choice of a `multiSelect` is empty.
///
/// # Errors
///
/// Returns what is wrong with it, in English.
pub(super) fn check_value(
    definition: &CardPropertyDefinition,
    value: &Value,
) -> Result<(), String> {
    let texts: Vec<&str> = match value {
        Value::String(text) => vec![text],
        Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if texts
        .iter()
        .any(|text| text.chars().count() > FORM_ANSWER_MAX_CHARS)
    {
        return Err(format!("at most {FORM_ANSWER_MAX_CHARS} characters"));
    }
    if holds_nul(value) {
        return Err("the value holds the character U+0000".to_owned());
    }
    match definition.property_type {
        PropertyType::Text | PropertyType::Phone if !(value.is_string() || value.is_null()) => {
            return Err("a text".to_owned());
        }
        PropertyType::MultiSelect
            if value
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item == "")) =>
        {
            return Err("a list of the property's option IDs".to_owned());
        }
        _ => {}
    }
    let mut one = JsonMap::new();
    one.insert(definition.id.clone(), value.clone());
    validate_card_property_values(&one)
        .and_then(|()| validate_card_property_kinds(&one, std::slice::from_ref(definition)))
        .map_err(|error| error.to_string())
}

fn check_assignment(
    refused: &mut Refusals,
    assignment: &RandomAssignment,
    set_otherwise: impl Fn(&str) -> bool,
    definitions: &[CardPropertyDefinition],
) {
    let definition = definitions.iter().find(|definition| {
        definition.id == assignment.property_id && definition.property_type == PropertyType::Select
    });
    let Some(definition) = definition else {
        refused.refuse_at(
            "/randomAssignment/propertyId",
            RefusalReason::Invalid,
            "names no select property of the board",
        );
        return;
    };
    if set_otherwise(&assignment.property_id) {
        refused.refuse_at(
            "/randomAssignment/propertyId",
            RefusalReason::Invalid,
            "the form asks for or sets this property already",
        );
    }
    let options = &assignment.option_ids;
    if options.is_empty() {
        refused.refuse_at(
            "/randomAssignment/optionIds",
            RefusalReason::Required,
            "an assignment draws from at least one option",
        );
    } else if options.len() > ASSIGNMENT_OPTIONS_MAX {
        refused.refuse_at(
            "/randomAssignment/optionIds",
            RefusalReason::TooLong,
            format!("an assignment draws from at most {ASSIGNMENT_OPTIONS_MAX} options"),
        );
    }
    for (index, option) in options.iter().enumerate() {
        if !is_value_of(definition, option) || options[..index].contains(option) {
            refused.refuse_at(
                format!("/randomAssignment/optionIds/{index}"),
                RefusalReason::Invalid,
                "names an option of the property, once",
            );
        }
    }
}

/// Whether a text of `value`, or a name of a member of it, holds the character U+0000.
fn holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(holds_nul),
        Value::Object(members) => members
            .iter()
            .any(|(name, member)| name.contains('\0') || holds_nul(member)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}
