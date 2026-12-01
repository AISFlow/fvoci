//! The table of how one enters the room of a card's body that is edited together.

use fvoci_model::ContainerRole;

use super::super::ContainerScope::{InvitedOnly, OpenTemplate, OpenToRead};
use super::super::{Actor, ContainerFacts, ContainerScope, DocMode, Grant, doc_mode, grant};
use super::{GUEST, MEMBER, ORG_ADMIN_ONLY, REMOVED, STRANGER, WORKSPACE_ADMIN};

/// How one enters the room of a card's body that is edited together: writing for who
/// may change the board's cards, reading for who reads the board, and not at all for
/// anybody else. `(case, who, scope, role on the board, mode)`.
const ROOM_ROWS: &[RoomRow] = &[
    room(
        "an admin writes",
        MEMBER,
        InvitedOnly,
        Some(ContainerRole::Admin),
        WRITE,
    ),
    room(
        "an editor writes",
        MEMBER,
        InvitedOnly,
        Some(ContainerRole::Editor),
        WRITE,
    ),
    room(
        "a commenter reads",
        MEMBER,
        InvitedOnly,
        Some(ContainerRole::Commenter),
        READ,
    ),
    room(
        "a viewer reads",
        MEMBER,
        InvitedOnly,
        Some(ContainerRole::Viewer),
        READ,
    ),
    room(
        "an invited guest who edits writes",
        GUEST,
        InvitedOnly,
        Some(ContainerRole::Editor),
        WRITE,
    ),
    room(
        "an invited guest who views reads",
        GUEST,
        InvitedOnly,
        Some(ContainerRole::Viewer),
        READ,
    ),
    room(
        "an editor of an open template writes",
        MEMBER,
        OpenTemplate,
        Some(ContainerRole::Editor),
        WRITE,
    ),
    room(
        "whoever works there reads an open template",
        MEMBER,
        OpenTemplate,
        None,
        READ,
    ),
    // Whoever works in the workspace reads an open board in its rooms without joining.
    room(
        "a member who has not joined reads",
        MEMBER,
        OpenToRead,
        None,
        READ,
    ),
    room(
        "a member: no invited-only board",
        MEMBER,
        InvitedOnly,
        None,
        None,
    ),
    room("a guest who was not invited", GUEST, OpenToRead, None, None),
    // To manage a board is not to read it.
    room(
        "a workspace admin who only manages",
        WORKSPACE_ADMIN,
        InvitedOnly,
        None,
        None,
    ),
    room(
        "an organization's admin outside the workspace",
        ORG_ADMIN_ONLY,
        OpenToRead,
        None,
        None,
    ),
    // A role left on a board after leaving the workspace opens nothing.
    room(
        "who left the workspace, with a role left",
        REMOVED,
        InvitedOnly,
        Some(ContainerRole::Admin),
        None,
    ),
    room("a stranger", STRANGER, OpenToRead, None, None),
    room(
        "a stranger with a stored role",
        STRANGER,
        InvitedOnly,
        Some(ContainerRole::Editor),
        None,
    ),
];

/// One case: who, on what board, with which role there, enters the room how.
struct RoomRow {
    case: &'static str,
    actor: Actor,
    scope: ContainerScope,
    role: Option<ContainerRole>,
    mode: Option<DocMode>,
}

const fn room(
    case: &'static str,
    actor: Actor,
    scope: ContainerScope,
    role: Option<ContainerRole>,
    mode: Option<DocMode>,
) -> RoomRow {
    RoomRow {
        case,
        actor,
        scope,
        role,
        mode,
    }
}

const READ: Option<DocMode> = Some(DocMode::Read);
const WRITE: Option<DocMode> = Some(DocMode::Write);

#[test]
fn who_enters_the_room_of_a_body_and_how() {
    for row in ROOM_ROWS {
        let facts = ContainerFacts {
            team_role: None,
            scope: row.scope,
            role: row.role,
        };
        assert_eq!(doc_mode(grant(row.actor, facts)), row.mode, "{}", row.case);
    }
    assert_eq!(doc_mode(Grant::NONE), None, "no grant, as a read token is");
}
