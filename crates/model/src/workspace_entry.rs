//! What the web reads of a workspace as its member enters it (`getWorkspaceEntry`): the
//! people, the sidebar and the containers, in one answer.

use serde::{Deserialize, Serialize};

use crate::{CategoryContainers, Container, User};

/// A workspace as its member enters it: what `getWorkspaceUsers` (without a search),
/// `getCategories` and the list of each kind of container answer, read together.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEntry {
    /// The people the member sees there, as `getWorkspaceUsers` lists them.
    pub users: Vec<User>,
    /// The member's categories with the containers filed in each, as `getCategories`
    /// has them.
    pub categories: Vec<CategoryContainers>,
    /// The boards, the wikis, the diaries, the courses and the trips the member lists,
    /// in that order of kinds, and those of a kind as its own list orders them.
    pub containers: Vec<Container>,
}
