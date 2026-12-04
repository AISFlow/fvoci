//! Request bodies for Trip Tab 4: pre-departure tasks, packing items, and emergency contacts.

use serde::{Deserialize, Serialize};

use super::records::TripPackingScope;
use super::validation::{
    TRIP_MAX_NOTE_CHARS, TRIP_MAX_SHORT_CHARS, TRIP_MAX_TITLE_CHARS, check_opt_date,
    check_required_text, check_sort_order, check_text, default_weight,
};
use crate::refusal::{RefusalReason, Refusals};

/// Body for `POST .../tasks`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripTask {
    /// Task title.
    pub title: String,
    /// Optional category.
    #[serde(default)]
    pub category: String,
    /// Optional due date (`YYYY-MM-DD`).
    #[serde(default)]
    pub due_date: Option<String>,
    /// Optional assignee traveler ID.
    #[serde(default)]
    pub assignee_traveler_id: Option<String>,
    /// Initial completion state.
    #[serde(default)]
    pub done: bool,
    /// Optional notes.
    #[serde(default)]
    pub notes: String,
    /// Optional sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl NewTripTask {
    /// Validates a new task.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_required_text(&mut refused, "title", &self.title, TRIP_MAX_TITLE_CHARS);
        check_text(
            &mut refused,
            "category",
            &self.category,
            TRIP_MAX_SHORT_CHARS,
        );
        check_opt_date(&mut refused, "dueDate", self.due_date.as_deref());
        check_text(&mut refused, "notes", &self.notes, TRIP_MAX_NOTE_CHARS);
        if let Some(id) = &self.assignee_traveler_id
            && !crate::is_id(id)
        {
            refused.refuse(
                "assigneeTravelerId",
                RefusalReason::InvalidFormat,
                "assigneeTravelerId must be a valid identifier",
            );
        }
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `PATCH .../tasks/{taskId}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripTaskPatch {
    /// Updated title.
    #[serde(default)]
    pub title: Option<String>,
    /// Updated category.
    #[serde(default)]
    pub category: Option<String>,
    /// Updated due date (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub due_date: Option<Option<String>>,
    /// Updated assignee (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub assignee_traveler_id: Option<Option<String>>,
    /// Updated completion flag.
    #[serde(default)]
    pub done: Option<bool>,
    /// Updated notes.
    #[serde(default)]
    pub notes: Option<String>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl TripTaskPatch {
    /// Validates patched task fields.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(title) = &self.title {
            check_required_text(&mut refused, "title", title, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(cat) = &self.category {
            check_text(&mut refused, "category", cat, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(due) = &self.due_date {
            check_opt_date(&mut refused, "dueDate", due.as_deref());
        }
        if let Some(notes) = &self.notes {
            check_text(&mut refused, "notes", notes, TRIP_MAX_NOTE_CHARS);
        }
        if let Some(Some(id)) = &self.assignee_traveler_id
            && !crate::is_id(id)
        {
            refused.refuse(
                "assigneeTravelerId",
                RefusalReason::InvalidFormat,
                "assigneeTravelerId must be a valid identifier",
            );
        }
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `POST .../packing`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripPackingItem {
    /// Packing item title.
    pub title: String,
    /// Optional category.
    #[serde(default)]
    pub category: String,
    /// Shared vs personal scope.
    #[serde(default)]
    pub scope: TripPackingScope,
    /// Optional assigned traveler ID.
    #[serde(default)]
    pub assignee_traveler_id: Option<String>,
    /// Quantity (`>= 1`, defaults to 1).
    #[serde(default = "default_weight")]
    pub quantity: i32,
    /// Whether already packed.
    #[serde(default)]
    pub packed: bool,
    /// Optional notes.
    #[serde(default)]
    pub notes: String,
    /// Optional sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl NewTripPackingItem {
    /// Validates a new packing checklist item.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_required_text(&mut refused, "title", &self.title, TRIP_MAX_TITLE_CHARS);
        check_text(
            &mut refused,
            "category",
            &self.category,
            TRIP_MAX_SHORT_CHARS,
        );
        if !(1..=9999).contains(&self.quantity) {
            refused.refuse(
                "quantity",
                RefusalReason::Invalid,
                "quantity must be between 1 and 9999",
            );
        }
        check_text(&mut refused, "notes", &self.notes, TRIP_MAX_NOTE_CHARS);
        if let Some(id) = &self.assignee_traveler_id
            && !crate::is_id(id)
        {
            refused.refuse(
                "assigneeTravelerId",
                RefusalReason::InvalidFormat,
                "assigneeTravelerId must be a valid identifier",
            );
        }
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `PATCH .../packing/{itemId}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripPackingItemPatch {
    /// Updated title.
    #[serde(default)]
    pub title: Option<String>,
    /// Updated category.
    #[serde(default)]
    pub category: Option<String>,
    /// Updated scope.
    #[serde(default)]
    pub scope: Option<TripPackingScope>,
    /// Updated assignee (`Some(None)` clears).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::nullable_patch"
    )]
    #[schema(value_type = Option<String>)]
    pub assignee_traveler_id: Option<Option<String>>,
    /// Updated quantity.
    #[serde(default)]
    pub quantity: Option<i32>,
    /// Updated packed flag.
    #[serde(default)]
    pub packed: Option<bool>,
    /// Updated notes.
    #[serde(default)]
    pub notes: Option<String>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl TripPackingItemPatch {
    /// Validates patched packing item fields.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(title) = &self.title {
            check_required_text(&mut refused, "title", title, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(cat) = &self.category {
            check_text(&mut refused, "category", cat, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(qty) = self.quantity
            && !(1..=9999).contains(&qty)
        {
            refused.refuse(
                "quantity",
                RefusalReason::Invalid,
                "quantity must be between 1 and 9999",
            );
        }
        if let Some(notes) = &self.notes {
            check_text(&mut refused, "notes", notes, TRIP_MAX_NOTE_CHARS);
        }
        if let Some(Some(id)) = &self.assignee_traveler_id
            && !crate::is_id(id)
        {
            refused.refuse(
                "assigneeTravelerId",
                RefusalReason::InvalidFormat,
                "assigneeTravelerId must be a valid identifier",
            );
        }
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `POST .../contacts`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewTripContact {
    /// Contact name.
    pub name: String,
    /// Role or label.
    #[serde(default)]
    pub role_or_label: String,
    /// Phone number.
    #[serde(default)]
    pub phone: String,
    /// Email address.
    #[serde(default)]
    pub email: String,
    /// Address text.
    #[serde(default)]
    pub address: String,
    /// Notes.
    #[serde(default)]
    pub notes: String,
    /// Highlights missing contact details that must be filled in.
    #[serde(default)]
    pub needs_input: bool,
    /// Optional sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl NewTripContact {
    /// Validates a new emergency contact.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        check_required_text(&mut refused, "name", &self.name, TRIP_MAX_TITLE_CHARS);
        check_text(
            &mut refused,
            "roleOrLabel",
            &self.role_or_label,
            TRIP_MAX_SHORT_CHARS,
        );
        check_text(&mut refused, "phone", &self.phone, TRIP_MAX_SHORT_CHARS);
        check_text(&mut refused, "email", &self.email, TRIP_MAX_SHORT_CHARS);
        check_text(&mut refused, "address", &self.address, TRIP_MAX_NOTE_CHARS);
        check_text(&mut refused, "notes", &self.notes, TRIP_MAX_NOTE_CHARS);
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}

/// Body for `PATCH .../contacts/{contactId}`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripContactPatch {
    /// Updated name.
    #[serde(default)]
    pub name: Option<String>,
    /// Updated role or label.
    #[serde(default)]
    pub role_or_label: Option<String>,
    /// Updated phone number.
    #[serde(default)]
    pub phone: Option<String>,
    /// Updated email address.
    #[serde(default)]
    pub email: Option<String>,
    /// Updated address.
    #[serde(default)]
    pub address: Option<String>,
    /// Updated notes.
    #[serde(default)]
    pub notes: Option<String>,
    /// Updated `needsInput` flag.
    #[serde(default)]
    pub needs_input: Option<bool>,
    /// Updated sort order.
    #[serde(default)]
    pub sort_order: Option<i32>,
}

impl TripContactPatch {
    /// Validates patched emergency contact fields.
    ///
    /// # Errors
    ///
    /// Returns [`Refusals`] when any supplied field is invalid.
    pub fn validate(&self) -> Result<(), Refusals> {
        let mut refused = Refusals::new();
        if let Some(name) = &self.name {
            check_required_text(&mut refused, "name", name, TRIP_MAX_TITLE_CHARS);
        }
        if let Some(role) = &self.role_or_label {
            check_text(&mut refused, "roleOrLabel", role, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(phone) = &self.phone {
            check_text(&mut refused, "phone", phone, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(email) = &self.email {
            check_text(&mut refused, "email", email, TRIP_MAX_SHORT_CHARS);
        }
        if let Some(address) = &self.address {
            check_text(&mut refused, "address", address, TRIP_MAX_NOTE_CHARS);
        }
        if let Some(notes) = &self.notes {
            check_text(&mut refused, "notes", notes, TRIP_MAX_NOTE_CHARS);
        }
        check_sort_order(&mut refused, self.sort_order);
        refused.into_result()
    }
}
