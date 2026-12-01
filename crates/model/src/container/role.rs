//! The roles on a board, [`ContainerRole`], and the least of them that a board gives
//! whoever joins it, [`MinimumRole`].

use serde::{Deserialize, Serialize};

/// A role on a board, from least to most privileged.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
)]
pub enum ContainerRole {
    /// May view the board.
    #[serde(rename = "viewer")]
    Viewer,
    /// May also comment on cards.
    #[serde(rename = "commenter")]
    Commenter,
    /// May also edit cards and properties.
    #[serde(rename = "editor")]
    Editor,
    /// May also manage the board, its members and its sharing.
    #[serde(rename = "admin")]
    Admin,
}

impl ContainerRole {
    /// Every role there is, from least to most privileged.
    pub const ALL: [Self; 4] = [Self::Viewer, Self::Commenter, Self::Editor, Self::Admin];

    /// The wire words in the order of [`Self::ALL`].
    pub const WORDS: &[&str] = &["viewer", "commenter", "editor", "admin"];

    /// Returns the wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Commenter => "commenter",
            Self::Editor => "editor",
            Self::Admin => "admin",
        }
    }
}

impl std::fmt::Display for ContainerRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ContainerRole {
    type Err = crate::organization::UnknownRole;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|role| role.as_str() == text)
            .ok_or_else(|| crate::organization::UnknownRole(text.to_owned()))
    }
}

/// The minimum role of a board: the role a user gets who joins the board, or is added
/// to it by somebody who does not manage its roles.
///
/// A board always has one, and it is never admin: nobody becomes an administrator of a
/// board by joining it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
pub enum MinimumRole {
    /// Whoever joins may view the board.
    #[serde(rename = "viewer")]
    Viewer,
    /// Whoever joins may also comment on cards.
    #[serde(rename = "commenter")]
    Commenter,
    /// Whoever joins may also edit cards and properties. What a new board starts with.
    #[default]
    #[serde(rename = "editor")]
    Editor,
}

impl MinimumRole {
    /// Every minimum role there is.
    pub const ALL: [Self; 3] = [Self::Viewer, Self::Commenter, Self::Editor];

    /// Returns the wire and database form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Commenter => "commenter",
            Self::Editor => "editor",
        }
    }
}

impl From<MinimumRole> for ContainerRole {
    fn from(role: MinimumRole) -> Self {
        match role {
            MinimumRole::Viewer => Self::Viewer,
            MinimumRole::Commenter => Self::Commenter,
            MinimumRole::Editor => Self::Editor,
        }
    }
}
