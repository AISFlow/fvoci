//! Boards and board membership.

mod kind;
mod member;
mod patch;
mod role;

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use kind::{ContainerKind, ContainerKinds, ParseContainerKindError};
pub use member::{ContainerMember, ContainerMemberPatch, MemberRef};
pub use patch::ContainerPatch;
pub use role::{ContainerRole, MinimumRole};

use crate::JsonMap;
use crate::allowlist::holds_nul;
use crate::board_ops::DoneWhen;
use crate::card_property::{
    CardPropertyDefinition, CardPropertyError, PersonProperties, PropertyType,
    validate_card_property_definitions,
};

/// Who may see and join a board.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ContainerVisibility {
    /// Any member of the workspace may find and join the board.
    #[default]
    Open,
    /// Only invited users may access the board.
    Private,
}

impl ContainerVisibility {
    /// Every visibility there is.
    pub const ALL: [Self; 2] = [Self::Open, Self::Private];

    /// Returns the wire and database form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Private => "private",
        }
    }
}

impl std::fmt::Display for ContainerVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error returned when a string names no board visibility.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0:?} is no board visibility")]
pub struct ParseContainerVisibilityError(String);

impl FromStr for ContainerVisibility {
    type Err = ParseContainerVisibilityError;

    /// Reads the wire and database form ([`ContainerVisibility::as_str`]), exactly.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|visibility| visibility.as_str() == text)
            .ok_or_else(|| ParseContainerVisibilityError(text.to_owned()))
    }
}

/// Reasons a [`Container`], or a change of one, is rejected before it is stored.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ContainerError {
    /// The board names no workspace.
    #[error("empty-workspace-id")]
    EmptyWorkspaceId,
    /// A card property definition of the board is malformed.
    #[error(transparent)]
    InvalidCardProperty(#[from] CardPropertyError),
    /// A member of the board holds U+0000, which PostgreSQL cannot store in text or
    /// `jsonb`.
    #[error("the {member} of the board holds the character U+0000")]
    NulCharacter {
        /// The member, as the API names it.
        member: &'static str,
    },
    /// A new order of the card properties names a property twice.
    #[error("the order names each property of the board once: {id:?} is named twice")]
    PropertyNamedTwice {
        /// The property's identifier.
        id: String,
    },
    /// A new order of the card properties names a property the board does not have.
    #[error("the order names the properties of the board: it has no {id:?}")]
    PropertyUnknown {
        /// The identifier the order named.
        id: String,
    },
    /// A new order of the card properties leaves some of the board's properties out.
    #[error("the order names every property of the board: {named} of its {total} are named")]
    PropertiesLeftOut {
        /// How many the order names.
        named: usize,
        /// How many the board has.
        total: usize,
    },
    /// The board is stored as of another kind than it was made as.
    #[error("a {stored} does not become a {asked}: the kind of a board never changes")]
    KindChanges {
        /// The kind it is.
        stored: ContainerKind,
        /// The kind it was to become.
        asked: ContainerKind,
    },
    /// A wiki is stored as a template.
    #[error("a wiki is no template")]
    WikiIsTemplate,
    /// A wiki is stored with card properties.
    #[error("a wiki has no card properties: it holds pages and no cards")]
    WikiHasCardProperties,
    /// A diary is stored as a template.
    #[error("a diary is no template")]
    DiaryIsTemplate,
    /// A diary is stored with card properties.
    #[error("a diary has no card properties: it holds entries and no cards")]
    DiaryHasCardProperties,
    /// A diary is stored as open: there is nobody to open it to.
    #[error("a diary is private: its visibility is `private`")]
    DiaryNotPrivate,
    /// A diary is stored in a workspace that is not of a user's own space.
    #[error("a diary is of a user's own space: no other workspace has one")]
    DiaryOffOwnSpace,
    /// The space would have more diaries than it may, those in the trash not counted.
    #[error("the space would have more than {limit} diaries")]
    TooManyDiaries {
        /// The most diaries a space may have.
        limit: u32,
    },
    /// A course is stored with card properties.
    #[error("a course has no card properties: it holds units and no cards")]
    CourseHasCardProperties,
    /// A trip is stored as a template.
    #[error("a trip is no template")]
    TripIsTemplate,
    /// A trip is stored with card properties.
    #[error("a trip has no card properties: it holds travel plans and no cards")]
    TripHasCardProperties,
    /// `dueDatePropertyId` names no `date` card property of the board.
    #[error("dueDatePropertyId must name a date property of the board")]
    InvalidDueDateProperty,
    /// `doneWhen` names no `select`, `multiSelect` or `checkbox` property, or names an
    /// option not belonging to that property.
    #[error("doneWhen must name a select, multiSelect or checkbox property and its options")]
    InvalidDoneWhen,
}

/// A board: a set of blocks and the property definitions of its cards.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    /// The board's identifier.
    #[serde(default)]
    pub id: String,
    /// The identifier of the workspace the board belongs to.
    #[serde(default)]
    pub workspace_id: String,
    /// The identifier of the user who created the board; empty for a built-in template,
    /// which no user made.
    #[serde(default)]
    pub created_by: String,
    /// The identifier of the user who last modified the board.
    #[serde(default)]
    pub modified_by: String,
    /// Whether the board is open or private.
    pub visibility: ContainerVisibility,
    /// What the board is for: `board` for cards, `wiki` for pages, `diary` for the
    /// entries of its days, `course` for chapters and units. It is what the board was
    /// made as and never changes; a board decoded without it is a `board`. A wiki, a
    /// diary and a course are no template and have no card properties, and the
    /// operations that are about cards answer for them as for a board that is not there.
    /// A diary is private (`visibility` `private`) besides, and is only in the workspace
    /// of a user's own space ("Diaries").
    #[serde(default)]
    pub kind: ContainerKind,
    /// The role a user gets who joins the board, or is added by somebody who does not
    /// manage its roles. Never empty and never admin.
    #[serde(default)]
    pub minimum_role: MinimumRole,
    /// The board's title. No text of a board (this, `description`, `icon`, and the
    /// strings and member names of `properties` and `cardProperties`) holds U+0000:
    /// 400 naming the member.
    #[serde(default)]
    pub title: String,
    /// The board's description.
    #[serde(default)]
    pub description: String,
    /// The board's icon, usually one emoji.
    #[serde(default)]
    pub icon: String,
    /// Whether the description is shown in the interface.
    #[serde(default)]
    pub show_description: bool,
    /// Whether the board is a template.
    #[serde(default)]
    pub is_template: bool,
    /// Whether the board is one of the templates the server ships with. They are
    /// offered to every workspace and nobody can change them. The server decides this:
    /// what a client sends here is ignored.
    #[serde(default)]
    pub is_builtin: bool,
    /// The version of the built-in template this board came from.
    #[serde(default)]
    pub template_version: i64,
    /// Free-form properties of the board itself.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub properties: JsonMap,
    /// The property definitions of the board's cards, in display order.
    #[serde(default)]
    pub card_properties: Vec<CardPropertyDefinition>,
    /// Optional identifier of the `date` property used as the board's due date in
    /// `'Today'` and `due_soon` notifications. When absent, the board's first `date`
    /// property is inferred automatically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date_property_id: Option<String>,
    /// Optional completion rule marking which cards on this board are finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<DoneWhen>,
    /// Creation time in milliseconds since the Unix epoch.
    #[serde(default)]
    pub created_at: i64,
    /// Last modification time in milliseconds since the Unix epoch.
    #[serde(default)]
    pub updated_at: i64,
    /// Deletion time in milliseconds since the Unix epoch; absent while not deleted.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::positive_millis"
    )]
    #[schema(nullable = false)]
    pub deleted_at: Option<i64>,
}

impl Container {
    /// Puts the card properties into the order of their identifiers in `order`, which
    /// must name each of them exactly once.
    ///
    /// # Errors
    ///
    /// Returns [`ContainerError::PropertyNamedTwice`], [`ContainerError::PropertyUnknown`] or
    /// [`ContainerError::PropertiesLeftOut`], and changes nothing, if `order` names one twice,
    /// names one the board does not have, or leaves one out.
    pub fn reorder_card_properties(&mut self, order: &[String]) -> Result<(), ContainerError> {
        let known: HashSet<&str> = self
            .card_properties
            .iter()
            .map(|property| property.id.as_str())
            .collect();
        let mut rank = HashMap::with_capacity(order.len());
        for (at, id) in order.iter().enumerate() {
            if !known.contains(id.as_str()) {
                return Err(ContainerError::PropertyUnknown { id: id.clone() });
            }
            if rank.insert(id.as_str(), at).is_some() {
                return Err(ContainerError::PropertyNamedTwice { id: id.clone() });
            }
        }
        // Each named once and each known: the order is the board's when it names as many
        // as the board has (a stored board's identifiers are its own and distinct).
        if rank.len() != self.card_properties.len() {
            return Err(ContainerError::PropertiesLeftOut {
                named: rank.len(),
                total: self.card_properties.len(),
            });
        }
        self.card_properties
            .sort_by_key(|property| rank.get(property.id.as_str()).copied());
        Ok(())
    }

    /// The board as it goes to whoever reads it by its link, signed in or not: no
    /// `createdBy` or `modifiedBy`. The blocks go so by [`Block::hide_people`].
    ///
    /// [`Block::hide_people`]: crate::Block::hide_people
    pub fn hide_people(&mut self) {
        self.created_by.clear();
        self.modified_by.clear();
    }

    /// The properties of the board's cards whose values name users.
    #[must_use]
    pub fn person_properties(&self) -> PersonProperties {
        PersonProperties::of(&self.card_properties)
    }

    /// Returns the effective `date` property identifier used as this board's due date:
    /// `due_date_property_id` when it names a `date` property on the board, or else the
    /// first `date` property in `card_properties`.
    #[must_use]
    pub fn effective_due_date_property_id(&self) -> Option<&str> {
        due_date_property_of(&self.card_properties, self.due_date_property_id.as_deref())
    }

    /// Checks that the board may be stored.
    ///
    /// # Errors
    ///
    /// Returns [`ContainerError::EmptyWorkspaceId`] if the board names no workspace, or
    /// [`ContainerError::InvalidCardProperty`] if a card property definition is malformed.
    pub fn validate(&self) -> Result<(), ContainerError> {
        if self.workspace_id.is_empty() {
            return Err(ContainerError::EmptyWorkspaceId);
        }
        self.validate_card_properties()?;
        Ok(())
    }

    /// Checks what every board that is stored must be, wherever it came from: its card
    /// property definitions are well-formed, none of its texts (`title`,
    /// `description`, `icon`, and the strings and member names of `properties` and
    /// `cardProperties`) holds U+0000, a wiki and a diary are no template and have no
    /// card properties, and a diary is private.
    ///
    /// # Errors
    ///
    /// Returns [`ContainerError::InvalidCardProperty`], [`ContainerError::NulCharacter`],
    /// or what the kind refuses: [`ContainerError::WikiIsTemplate`],
    /// [`ContainerError::WikiHasCardProperties`], [`ContainerError::DiaryIsTemplate`],
    /// [`ContainerError::DiaryHasCardProperties`] or [`ContainerError::DiaryNotPrivate`].
    pub fn check_storable(&self) -> Result<(), ContainerError> {
        self.validate_card_properties()?;
        let (is_template, has_card_properties) = match self.kind {
            ContainerKind::Board => (None, None),
            ContainerKind::Wiki => (
                Some(ContainerError::WikiIsTemplate),
                Some(ContainerError::WikiHasCardProperties),
            ),
            ContainerKind::Diary => (
                Some(ContainerError::DiaryIsTemplate),
                Some(ContainerError::DiaryHasCardProperties),
            ),
            ContainerKind::Course => (None, Some(ContainerError::CourseHasCardProperties)),
            ContainerKind::Trip => (
                Some(ContainerError::TripIsTemplate),
                Some(ContainerError::TripHasCardProperties),
            ),
        };
        if let Some(refused) = is_template.filter(|_| self.is_template) {
            return Err(refused);
        }
        if let Some(refused) = has_card_properties.filter(|_| !self.card_properties.is_empty()) {
            return Err(refused);
        }
        if self.kind == ContainerKind::Diary && self.visibility != ContainerVisibility::Private {
            return Err(ContainerError::DiaryNotPrivate);
        }
        self.check_due_and_done()?;
        let texts = [
            ("title", self.title.contains('\0')),
            ("description", self.description.contains('\0')),
            ("icon", self.icon.contains('\0')),
            (
                "properties",
                self.properties
                    .iter()
                    .any(|(name, value)| name.contains('\0') || holds_nul(value)),
            ),
            (
                "cardProperties",
                self.card_properties
                    .iter()
                    .any(CardPropertyDefinition::holds_nul),
            ),
            (
                "dueDatePropertyId",
                self.due_date_property_id
                    .as_ref()
                    .is_some_and(|id| id.contains('\0')),
            ),
            (
                "doneWhen",
                self.done_when.as_ref().is_some_and(DoneWhen::holds_nul),
            ),
        ];
        match texts.into_iter().find(|(_, holds)| *holds) {
            Some((member, _)) => Err(ContainerError::NulCharacter { member }),
            None => Ok(()),
        }
    }

    fn check_due_and_done(&self) -> Result<(), ContainerError> {
        if self.kind != ContainerKind::Board {
            if self.due_date_property_id.is_some() {
                return Err(ContainerError::InvalidDueDateProperty);
            }
            if self.done_when.is_some() {
                return Err(ContainerError::InvalidDoneWhen);
            }
            return Ok(());
        }
        if let Some(due_id) = &self.due_date_property_id
            && !self
                .card_properties
                .iter()
                .any(|p| p.id == *due_id && p.property_type == PropertyType::Date)
        {
            return Err(ContainerError::InvalidDueDateProperty);
        }
        if let Some(done) = &self.done_when {
            let Some(prop) = self
                .card_properties
                .iter()
                .find(|p| p.id == done.property_id)
            else {
                return Err(ContainerError::InvalidDoneWhen);
            };
            match prop.property_type {
                PropertyType::Checkbox => {
                    if !done.option_ids.is_empty() {
                        return Err(ContainerError::InvalidDoneWhen);
                    }
                }
                PropertyType::Select | PropertyType::MultiSelect => {
                    if done.option_ids.is_empty()
                        || !done
                            .option_ids
                            .iter()
                            .all(|id| prop.options.iter().any(|opt| opt.id == *id))
                    {
                        return Err(ContainerError::InvalidDoneWhen);
                    }
                }
                _ => return Err(ContainerError::InvalidDoneWhen),
            }
        }
        Ok(())
    }

    /// Checks the card property definitions of the board alone, for where a board is
    /// stored that came no way that checks the rest.
    ///
    /// # Errors
    ///
    /// Returns the error of [`validate_card_property_definitions`].
    pub fn validate_card_properties(&self) -> Result<(), CardPropertyError> {
        validate_card_property_definitions(&self.card_properties)
    }
}

/// The board member that a board search matches against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContainerSearchField {
    /// Match the search term against board titles.
    Title,
    /// Match the search term against the names of card properties.
    PropertyName,
}

/// Error returned when a string names no board search field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("invalid board search field")]
pub struct ParseContainerSearchFieldError;

impl FromStr for ContainerSearchField {
    type Err = ParseContainerSearchFieldError;

    fn from_str(field: &str) -> Result<Self, Self::Err> {
        match field {
            "title" => Ok(Self::Title),
            "property_name" => Ok(Self::PropertyName),
            _ => Err(ParseContainerSearchFieldError),
        }
    }
}

/// The `date` property a board of the card properties `card_properties` takes as its
/// due date ([`Container::effective_due_date_property_id`]): `named` when it names a
/// `date` property of them, or else their first `date` property.
#[must_use]
pub fn due_date_property_of<'a>(
    card_properties: &'a [CardPropertyDefinition],
    named: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(explicit) = named
        && card_properties
            .iter()
            .any(|p| p.id == explicit && p.property_type == PropertyType::Date)
    {
        return Some(explicit);
    }
    card_properties
        .iter()
        .find(|p| !p.id.is_empty() && p.property_type == PropertyType::Date)
        .map(|p| p.id.as_str())
}
