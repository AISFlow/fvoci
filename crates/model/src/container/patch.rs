//! A partial update of a board, [`ContainerPatch`], and how applying it keeps the due
//! date and the completion rule in step with the card properties.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{Container, ContainerVisibility, MinimumRole};
use crate::JsonMap;
use crate::board_ops::DoneWhen;
use crate::card_property::{
    CardPropertyDefinition, CardPropertyError, PropertyType, validate_card_property_definitions,
};

/// A partial update of a `Container`. Absent members leave the board unchanged.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct ContainerPatch {
    /// The new board visibility.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<ContainerVisibility>,
    /// The new minimum role.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_role: Option<MinimumRole>,
    /// The new title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The new description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The new icon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Whether the description is shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_description: Option<bool>,
    /// Board properties to set.
    #[schema(value_type = Object)]
    pub updated_properties: JsonMap,
    /// Keys of board properties to remove.
    pub deleted_properties: Vec<String>,
    /// Card property definitions to add or replace, matched by their `id`.
    pub updated_card_properties: Vec<CardPropertyDefinition>,
    /// Identifiers of card property definitions to remove.
    pub deleted_card_properties: Vec<String>,
    /// Optional change to `dueDatePropertyId`: omitted keeps it, `null` or `""` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub due_date_property_id: Option<Option<String>>,
    /// Optional change to `doneWhen`: omitted keeps it, `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<DoneWhen>)]
    pub done_when: Option<Option<DoneWhen>>,
}

impl ContainerPatch {
    /// Checks the card property definitions the patch sets. Applying the patch would
    /// drop a definition without an `id` silently; a client that sends one is told.
    ///
    /// # Errors
    ///
    /// Returns the error of [`validate_card_property_definitions`].
    pub fn validate(&self) -> Result<(), CardPropertyError> {
        validate_card_property_definitions(&self.updated_card_properties)
    }

    /// Applies the patch to `container`.
    ///
    /// Card properties keep their existing order; replaced definitions stay in place and
    /// new ones are appended. Deletions are applied before updates, so a definition listed
    /// in both is kept with its updated value, and then appears twice: once at its old
    /// position and once at the end. Whenever the patch touches card properties, existing
    /// definitions with an empty `id` are dropped.
    pub fn apply(&self, container: &mut Container) {
        if let Some(visibility) = self.visibility {
            container.visibility = visibility;
        }
        if let Some(title) = &self.title {
            container.title.clone_from(title);
        }
        if let Some(minimum_role) = self.minimum_role {
            container.minimum_role = minimum_role;
        }
        if let Some(description) = &self.description {
            container.description.clone_from(description);
        }
        if let Some(icon) = &self.icon {
            container.icon.clone_from(icon);
        }
        if let Some(show_description) = self.show_description {
            container.show_description = show_description;
        }
        for (key, value) in &self.updated_properties {
            container.properties.insert(key.clone(), value.clone());
        }
        for key in &self.deleted_properties {
            container.properties.remove(key);
        }
        if !self.updated_card_properties.is_empty() || !self.deleted_card_properties.is_empty() {
            self.apply_card_properties(container);
        }
        if let Some(next_due) = &self.due_date_property_id {
            container.due_date_property_id = next_due.clone().filter(|s| !s.is_empty());
        }
        if let Some(next_done) = &self.done_when {
            container.done_when.clone_from(next_done);
        }
        reconcile_due_and_done(container);
    }

    fn apply_card_properties(&self, container: &mut Container) {
        let mut order: Vec<String> = Vec::new();
        let mut by_id: HashMap<String, CardPropertyDefinition> = HashMap::new();
        for property in std::mem::take(&mut container.card_properties) {
            if !property.id.is_empty() {
                order.push(property.id.clone());
                by_id.insert(property.id.clone(), property);
            }
        }
        for id in &self.deleted_card_properties {
            by_id.remove(id);
        }
        for property in &self.updated_card_properties {
            if !property.id.is_empty() {
                if !by_id.contains_key(&property.id) {
                    order.push(property.id.clone());
                }
                by_id.insert(property.id.clone(), property.clone());
            }
        }
        // An identifier can be in `order` twice if the patch deletes it and adds it back.
        // Emit each definition once, at its first position, to avoid duplicate property IDs.
        let mut emitted = HashSet::new();
        container.card_properties = order
            .iter()
            .filter(|id| emitted.insert(id.as_str()))
            .filter_map(|id| by_id.get(id).cloned())
            .collect();
    }
}

fn reconcile_due_and_done(container: &mut Container) {
    if let Some(due_id) = &container.due_date_property_id
        && !container
            .card_properties
            .iter()
            .any(|p| p.id == *due_id && p.property_type == PropertyType::Date)
    {
        container.due_date_property_id = None;
    }
    if let Some(done) = &mut container.done_when {
        let Some(prop) = container
            .card_properties
            .iter()
            .find(|p| p.id == done.property_id)
        else {
            container.done_when = None;
            return;
        };
        match prop.property_type {
            PropertyType::Checkbox => done.option_ids.clear(),
            PropertyType::Select | PropertyType::MultiSelect => {
                done.option_ids
                    .retain(|id| prop.options.iter().any(|opt| opt.id == *id));
                if done.option_ids.is_empty() {
                    container.done_when = None;
                }
            }
            _ => container.done_when = None,
        }
    }
}
