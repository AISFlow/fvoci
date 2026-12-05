//! What of its organization an [`App`] handle reaches, and as whom: the organization
//! of its store, the workspace a request names, the kinds of board it may reach, and
//! the agent it writes for.

use std::sync::Arc;

use fvoci_model::{ContainerKinds, OrgKind};
use fvoci_store::Tenant;

use super::{App, Reuse};

/// What of its organization a handle reaches, and as whom: narrowed as a request enters
/// ([`App::in_workspace`], [`App::reaching`], [`App::capped_to`]), never widened.
#[derive(Debug, Clone)]
pub(super) struct Reach {
    /// The workspace a request names in its path ([`App::in_workspace`]): what is of
    /// another workspace is not there for this handle. `None` reaches every workspace
    /// of the organization.
    pub(super) workspace: Option<Arc<str>>,
    /// Who the request's user was found to be in the workspace it entered
    /// ([`App::in_workspace_with_actor`]), which [`App::actor`] does not ask again
    /// (`1.2.1`).
    pub(super) known_actor: Option<Arc<KnownActor>>,
    /// The kinds of board this handle reaches ([`App::reaching`]): a board of another
    /// kind is not there for it, nor what is on one.
    pub(super) kinds: ContainerKinds,
    /// The most [`App::kinds`] may be, whatever an operation asks to reach
    /// ([`App::capped_to`]): every kind for a person, and none of a diary for an agent
    /// by a token. It goes with the handle wherever it is scoped.
    pub(super) allowed_kinds: ContainerKinds,
    /// The token an agent writes blocks through with this handle ([`App::writing_for`]);
    /// `None` for a person. Only the writes of blocks are told of as the agent's
    /// (`App::store_telling`): what the rooms of bodies write later is their editors'.
    pub(super) agent: Option<Arc<crate::auth::api_token::Delegation>>,
    /// Whether what this handle's request is let into may be answered from what an
    /// earlier request read ([`App::reusing_cached_reads`]): never, unless said.
    pub(super) reuse: Reuse,
}

/// Who a request's user was found to be in the workspace it entered, and where the
/// revisions of the store stood before that was read: what a board's access decided
/// with it may be kept as current from ([`App::container_access`]).
#[derive(Debug)]
pub(super) struct KnownActor {
    pub(super) user_id: String,
    pub(super) workspace_id: String,
    pub(super) actor: crate::permissions::Actor,
    pub(super) read_after: fvoci_store::Fence,
}

impl Reach {
    /// All of the organization, for nobody in particular: a handle no request entered.
    pub(super) fn everything() -> Self {
        Self {
            workspace: None,
            known_actor: None,
            kinds: ContainerKinds::EVERY,
            allowed_kinds: ContainerKinds::EVERY,
            agent: None,
            reuse: Reuse::Never,
        }
    }

    /// The same, in another organization: no workspace of this one, and nobody found in
    /// one; the kinds it may reach and the agent that writes go along.
    fn elsewhere(&self) -> Self {
        Self {
            workspace: None,
            known_actor: None,
            ..self.clone()
        }
    }

    /// The same, in `workspace_id` alone, where `known_actor` is who was found there.
    fn in_workspace(&self, workspace_id: &str, known_actor: Option<KnownActor>) -> Self {
        Self {
            workspace: Some(Arc::from(workspace_id)),
            known_actor: known_actor.map(Arc::new),
            ..self.clone()
        }
    }

    /// Reaching containers of `kinds` alone, of those it may.
    fn reaching(&mut self, kinds: ContainerKinds) {
        self.kinds = kinds.intersection(self.allowed_kinds);
    }

    /// Never reaching more than `kinds`, whatever it is narrowed to after.
    fn capped_to(&mut self, kinds: ContainerKinds) {
        self.allowed_kinds = self.allowed_kinds.intersection(kinds);
        self.kinds = self.kinds.intersection(kinds);
    }
}

impl App {
    /// Names the organization this handle reaches on the span of the request being
    /// served (`request_log::log_request`), so that its lines from here on carry it:
    /// called where a request enters its organization.
    pub(crate) fn note_organization(&self) {
        if let Some(org_id) = self.store.tenant().org_id() {
            note_org_id(&org_id);
        }
    }

    /// The same server, reaching the rows of `tenant`: of the organization a request
    /// names, of the system organization that holds the built-in templates, or of all
    /// ([`Tenant::System`], for the work the server does on nobody's behalf).
    #[must_use]
    pub fn scoped(&self, tenant: Tenant) -> Self {
        let store = self.store.scoped(tenant);
        // The hub is the same, with the same connections; what it asks about the
        // boards, to know whom a change is told to, it asks as this handle reaches them.
        let mut ws = self.ws.clone();
        ws.audience = self.ws.audience.with_store(store.clone());
        Self {
            inner: Arc::clone(&self.inner),
            ws,
            store,
            reach: self.reach.elsewhere(),
            org_kind: Arc::new(tokio::sync::OnceCell::new()),
        }
    }

    /// The same handle, whose writes of blocks are those of the agent of `delegation`:
    /// whom they name is told of them as the agent's, the token's owner as well where
    /// the token asks for that.
    #[must_use]
    pub(crate) fn writing_for(mut self, delegation: &crate::auth::api_token::Delegation) -> Self {
        self.reach.agent = Some(Arc::new(delegation.clone()));
        self
    }

    /// Records the immutable kind of this handle's organization so later checks
    /// ([`App::tell_webhooks`]) do not query it again.
    #[must_use]
    pub(super) fn with_org_kind(mut self, kind: OrgKind) -> Self {
        self.org_kind = Arc::new(tokio::sync::OnceCell::new_with(Some(kind)));
        self
    }

    /// The same handle, reaching boards of `kinds` only: for an operation that is about
    /// what a board holds (cards, views) or about what a wiki holds (pages), to which a
    /// container of the other kind is one that is not there. A handle reaches both kinds
    /// until it is narrowed: what is the same for a board and a wiki (who is on it, its
    /// files, the rooms of its bodies) is asked of both.
    ///
    /// What it reaches stays within what it may ([`App::capped_to`]): asked for more, it
    /// reaches that much.
    #[must_use]
    pub fn reaching(mut self, kinds: ContainerKinds) -> Self {
        self.reach.reaching(kinds);
        self
    }

    /// The kinds of board this handle reaches ([`App::reaching`]).
    #[must_use]
    pub fn kinds(&self) -> ContainerKinds {
        self.reach.kinds
    }

    /// The same handle, never reaching more than `kinds`, however it is narrowed or
    /// scoped after: for an agent, which reaches no diary.
    #[must_use]
    pub fn capped_to(mut self, kinds: ContainerKinds) -> Self {
        self.reach.capped_to(kinds);
        self
    }

    /// The most this handle may reach ([`App::capped_to`]): what an operation that is
    /// about every kind of container reaches.
    #[must_use]
    pub fn allowed_kinds(&self) -> ContainerKinds {
        self.reach.allowed_kinds
    }

    /// The same handle, for a request that names the workspace in its path: a board of
    /// another workspace, and what is on it, is not there for it ([`App::container_access`]),
    /// but for the built-in templates, which are every workspace's.
    #[must_use]
    pub fn in_workspace(&self, workspace_id: &str) -> Self {
        Self {
            reach: self.reach.in_workspace(workspace_id, None),
            ..self.clone()
        }
    }

    /// [`App::in_workspace`], remembering the caller's verified [`crate::permissions::Actor`]
    /// in `workspace_id`, read after `read_after`, so subsequent checks in the same
    /// request do not re-query `resolve_workspace` (`1.2.1`).
    #[must_use]
    pub(crate) fn in_workspace_with_actor(
        &self,
        workspace_id: &str,
        user_id: &str,
        (actor, read_after): (crate::permissions::Actor, fvoci_store::Fence),
    ) -> Self {
        let known = KnownActor {
            user_id: user_id.to_owned(),
            workspace_id: workspace_id.to_owned(),
            actor,
            read_after,
        };
        Self {
            reach: self.reach.in_workspace(workspace_id, Some(known)),
            ..self.clone()
        }
    }

    /// Whether what is of `workspace_id` is there for this handle: always, unless the
    /// handle is for one workspace ([`App::in_workspace`]) and that is another.
    #[must_use]
    pub fn reaches_workspace(&self, workspace_id: &str) -> bool {
        self.reach
            .workspace
            .as_deref()
            .is_none_or(|ours| ours == workspace_id)
    }

    /// Whether the board is there for this handle: one of a kind it reaches
    /// ([`App::reaching`]) that is a built-in template or of a workspace it reaches
    /// ([`App::reaches_workspace`]). The one place that says so: every way to a board, to
    /// what is on it and to what is stored for it asks here, or reads a list of the
    /// handle's kinds.
    #[must_use]
    pub fn reaches_container(&self, container: &fvoci_model::Container) -> bool {
        self.reach.kinds.holds(container.kind)
            && (container.is_builtin || self.reaches_workspace(&container.workspace_id))
    }
}

/// Names `org_id` on the span of the request being served, as
/// [`App::note_organization`] does, for a read that learns it without entering it.
pub(super) fn note_org_id(org_id: &str) {
    tracing::Span::current().record("org_id", tracing::field::display(org_id));
}
