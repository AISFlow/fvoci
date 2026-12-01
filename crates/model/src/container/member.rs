//! A user's membership of a board, [`ContainerMember`], and the changes to it.

use serde::{Deserialize, Serialize};

use super::{ContainerRole, MinimumRole};

/// A user's membership of a board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContainerMember {
    /// The identifier of the board.
    #[serde(default)]
    pub container_id: String,
    /// The identifier of the user.
    #[serde(default)]
    pub user_id: String,
    /// The user's role on the board.
    pub role: ContainerRole,
    /// The membership has no directly stored role record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub synthetic: bool,
    /// The highest role inherited from teams; the direct `role` remains unchanged.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::serde_util::non_null"
    )]
    #[schema(nullable = false)]
    pub inherited_role: Option<MinimumRole>,
}

impl ContainerMember {
    /// A direct membership of `user_id` on `container_id` with `role`.
    #[must_use]
    pub fn new(
        container_id: impl Into<String>,
        user_id: impl Into<String>,
        role: ContainerRole,
    ) -> Self {
        Self {
            container_id: container_id.into(),
            user_id: user_id.into(),
            role,
            synthetic: false,
            inherited_role: None,
        }
    }

    /// The effective role the membership grants: the higher of its `role` and any
    /// `inherited_role`.
    #[must_use]
    pub fn effective_role(&self) -> ContainerRole {
        match self.inherited_role {
            Some(inherited) => self.role.max(ContainerRole::from(inherited)),
            None => self.role,
        }
    }

    /// The membership with `role` as its direct role.
    #[must_use]
    pub fn with_role(self, role: ContainerRole) -> Self {
        Self { role, ..self }
    }
}

/// A `(container_id, user_id)` pair naming a person on a board without a role,
/// carried when a membership ends or a group's board reach is rechecked.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberRef {
    /// The identifier of the board.
    pub container_id: String,
    /// The identifier of the user.
    pub user_id: String,
}

impl MemberRef {
    /// Names `user_id` on `container_id`.
    #[must_use]
    pub fn new(container_id: impl Into<String>, user_id: impl Into<String>) -> Self {
        Self {
            container_id: container_id.into(),
            user_id: user_id.into(),
        }
    }
}

/// A change to a member's role on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContainerMemberPatch {
    /// The role the member is to have on the board.
    pub role: ContainerRole,
}
