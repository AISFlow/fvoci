//! What a request is let into, kept for the requests that come after
//! ([`super::stamped`]): who a user is in a workspace, whether a token reaches one, and
//! what a user may do on a board.
//!
//! - A workspace entry is current while nothing changes who may see what in its
//!   organization and the user's credentials stand.
//! - A token's reach, while nothing changes who may see what in the organization and
//!   its owner's credentials stand.
//! - A board is kept once, shared by everyone who reads it, and what each user may do
//!   there apart: both while nothing changes who may see what in its organization and
//!   no board of it is written.
//!
//! Only what lets in is kept: a board that is not there for the user and one that does
//! not exist are read alike, from the store, every time. Each cache holds so many
//! entries and so many bytes at most; the wall holds 24 MiB in all.

use std::fmt;
use std::sync::Arc;

use fvoci_model::{Container, ContainerMember, ContainerRole};
use fvoci_store::{Fence, ReadSet, Store, StoreError, TokenReach, WorkspaceAccess};
use uuid::Uuid;

use super::stamped::{Limits, MaxAge, Reuse, Stamped};
use crate::permissions::{Actor, Grant};

/// What a user may do on a board, as it was decided: all of [`super::ContainerAccess`]
/// but the board.
#[derive(Debug, Clone)]
pub(super) struct Decision {
    pub(super) actor: Actor,
    pub(super) member: Option<ContainerMember>,
    pub(super) team_role: Option<ContainerRole>,
    pub(super) grant: Grant,
}

/// The caches of what a request is let into.
pub(super) struct RequestWall {
    /// A handle of no organization: the directory finds the organization of a
    /// workspace by itself.
    unscoped_store: Store,
    /// `(user, workspace)`: the entry, and where the revisions stood before it was read.
    workspaces: Stamped<(Uuid, Uuid), (WorkspaceAccess, Fence)>,
    /// `(organization, token, workspace)`.
    token_reaches: Stamped<(Uuid, Uuid, Uuid), TokenReach>,
    /// `(organization, board)`.
    containers: Stamped<(Uuid, Uuid), Arc<Container>>,
    /// `(organization, user, board)`.
    decisions: Stamped<(Uuid, Uuid, Uuid), Decision>,
}

impl fmt::Debug for RequestWall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestWall").finish_non_exhaustive()
    }
}

fn id(text: &str) -> Option<Uuid> {
    Uuid::try_parse(text).ok()
}

impl RequestWall {
    /// A wall of reads of `unscoped_store`, a handle of no organization, kept no longer
    /// than `max_age`.
    pub(super) fn new(unscoped_store: Store, max_age: MaxAge) -> Self {
        let limits = |entries, bytes| Limits { entries, bytes };
        Self {
            unscoped_store,
            workspaces: Stamped::new(limits(16_384, 4 << 20), max_age.clone()),
            token_reaches: Stamped::new(limits(8_192, 2 << 20), max_age.clone()),
            containers: Stamped::new(limits(8_192, 16 << 20), max_age.clone()),
            decisions: Stamped::new(limits(16_384, 2 << 20), max_age),
        }
    }

    /// What the user is in the workspace (`Store::resolve_workspace`), and where the
    /// revisions stood before it was read: as last read, where `reuse` allows and that
    /// read is current.
    ///
    /// # Errors
    ///
    /// Returns the store's error.
    pub(super) async fn resolve_workspace(
        &self,
        reuse: Reuse,
        user_id: &str,
        workspace_id: &str,
    ) -> Result<(Option<WorkspaceAccess>, Fence), StoreError> {
        let store = &self.unscoped_store;
        let key = id(user_id).zip(id(workspace_id));
        if reuse.allows()
            && let Some(key) = key
            && let Some((access, fence)) = self.workspaces.get(store, &key)
        {
            return Ok((Some(access), fence));
        }
        let fence = store.fence();
        let found = store.resolve_workspace(user_id, workspace_id).await?;
        if reuse.allows()
            && let (Some(key), Some(access)) = (key, &found)
            && let Some(stamp) = store.stamp(
                fence,
                ReadSet {
                    access: Some(&access.org_id),
                    account: Some(user_id),
                    boards: None,
                },
            )
        {
            let heap = access.org_id.len();
            self.workspaces
                .insert(store, key, (access.clone(), fence), stamp, heap);
        }
        Ok((found, fence))
    }

    /// Whether the token of `owner_id` reaches the workspace, asked of `org_store`'s
    /// organization (`Store::api_token_reach`): as last read, where `reuse` allows and
    /// that read is current.
    ///
    /// # Errors
    ///
    /// Returns the store's error.
    pub(super) async fn api_token_reach(
        &self,
        org_store: &Store,
        reuse: Reuse,
        (owner_id, token_id): (&str, &str),
        workspace_id: &str,
    ) -> Result<Option<TokenReach>, StoreError> {
        let org_id = org_store.tenant().org_id();
        let key = org_id
            .as_deref()
            .and_then(id)
            .zip(id(token_id))
            .zip(id(workspace_id))
            .map(|((org, token), workspace)| (org, token, workspace));
        if reuse.allows()
            && let Some(key) = key
            && let Some(reach) = self.token_reaches.get(org_store, &key)
        {
            return Ok(Some(reach));
        }
        let fence = org_store.fence();
        let found = org_store.api_token_reach(token_id, workspace_id).await?;
        if reuse.allows()
            && let (Some(key), Some(reach)) = (key, found)
            && let Some(stamp) = org_store.stamp(
                fence,
                ReadSet {
                    access: org_id.as_deref(),
                    account: Some(owner_id),
                    boards: None,
                },
            )
        {
            self.token_reaches.insert(org_store, key, reach, stamp, 0);
        }
        Ok(found)
    }

    /// The board and what the user may do on it, as last decided in `org_store`'s
    /// organization, if both are current together and `reuse` allows: the decision is
    /// current still once the board is looked up, so that no decision read before a
    /// write of who may see what is paired with a board kept after it.
    pub(super) fn container(
        &self,
        org_store: &Store,
        reuse: Reuse,
        user_id: &str,
        container_id: &str,
    ) -> Option<(Arc<Container>, Decision)> {
        if !reuse.allows() {
            return None;
        }
        let org = org_store.tenant().org_id().as_deref().and_then(id)?;
        let (user, container) = id(user_id).zip(id(container_id))?;
        let (decision, board) =
            self.decisions
                .get_together(org_store, &(org, user, container), || {
                    self.containers.get(org_store, &(org, container))
                })?;
        Some((board, decision))
    }

    /// Keeps a board and what the user may do on it: read after `read`, by an actor read
    /// after `actor_read`. Kept only if no write of who may see what in the organization,
    /// nor of its boards, was under way since either: then the actor, the board and the
    /// facts were all as the store holds them now.
    pub(super) fn keep_container(
        &self,
        org_store: &Store,
        reuse: Reuse,
        (read, actor_read): (Fence, Fence),
        (user_id, container): (&str, &Container),
        decision: Decision,
    ) {
        if !reuse.allows() {
            return;
        }
        let org_id = org_store.tenant().org_id();
        let Some(org) = org_id.as_deref().and_then(id) else {
            return;
        };
        let Some((user, board)) = id(user_id).zip(id(&container.id)) else {
            return;
        };
        let access = ReadSet {
            access: org_id.as_deref(),
            account: None,
            boards: None,
        };
        let reads = ReadSet {
            boards: org_id.as_deref(),
            ..access
        };
        // The decision rests on the actor's read too: its age counts from the earlier.
        let (Some(stamp), Some(_)) = (
            org_store.stamp(read.aged_from(actor_read), reads),
            org_store.stamp(actor_read, access),
        ) else {
            return;
        };
        if self.containers.get(org_store, &(org, board)).is_none() {
            // What the board takes to hold, near enough: what it is as JSON.
            let heap = serde_json::to_vec(container).map_or(usize::MAX, |json| json.len());
            self.containers.insert(
                org_store,
                (org, board),
                Arc::new(container.clone()),
                stamp,
                heap,
            );
        }
        let heap = decision
            .member
            .as_ref()
            .map_or(0, |member| member.container_id.len() + member.user_id.len());
        self.decisions
            .insert(org_store, (org, user, board), decision, stamp, heap);
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<RequestWall>();
};
