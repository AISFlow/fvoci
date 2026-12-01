//! What the people of an organization are given beyond its boards: whom they see of
//! each other and how, who administers the organization, who reads the audit log of a
//! workspace.

use fvoci_model::WorkspaceRole;

use super::{
    GUEST, MEMBER, ORG_ADMIN_IN_WORKSPACE, ORG_ADMIN_JOINED, ORG_ADMIN_ONLY, OUTSIDE_GUEST,
    REMOVED, STRANGER, WORKSPACE_ADMIN,
};

#[test]
fn a_guest_sees_of_the_people_who_is_on_its_boards() {
    use fvoci_store::Reach;
    assert_eq!(
        super::super::people_reach(WorkspaceRole::Guest),
        Reach::SharedContainers
    );
    assert_eq!(
        super::super::people_reach(WorkspaceRole::Member),
        Reach::Workspace
    );
    assert_eq!(
        super::super::people_reach(WorkspaceRole::Admin),
        Reach::Workspace
    );
}

/// Who sees whom: whoever works in the workspace its members, a guest the members it
/// shares a board with; who left is seen by name only, where they wrote on a board the
/// seer reads, and a role left on a board shows nobody. `(case, seer, person, among
/// people, by name)`.
#[test]
fn who_sees_whom_of_the_people() {
    use fvoci_store::Looking;

    use super::super::{Person, sees_person};
    const MEMBER: WorkspaceRole = WorkspaceRole::Member;
    const GUEST: WorkspaceRole = WorkspaceRole::Guest;
    let member = |shares_a_container, wrote_where_seer_reads| Person::Member {
        shares_a_container,
        wrote_where_seer_reads,
    };
    let outside = |wrote_where_seer_reads| Person::Outside {
        wrote_where_seer_reads,
    };
    let rows = [
        ("oneself", MEMBER, Person::Themselves, true, true),
        ("a guest itself", GUEST, Person::Themselves, true, true),
        (
            "a member of the workspace",
            MEMBER,
            member(false, false),
            true,
            true,
        ),
        (
            "an admin sees the members",
            WorkspaceRole::Admin,
            member(false, false),
            true,
            true,
        ),
        (
            "a guest: a member it shares no board with",
            GUEST,
            member(false, false),
            false,
            false,
        ),
        (
            "a guest: a member on its board",
            GUEST,
            member(true, false),
            true,
            true,
        ),
        (
            "a guest: a member who wrote on its board",
            GUEST,
            member(false, true),
            false,
            true,
        ),
        // A role left on a board after leaving the workspace shows nobody: the
        // person is outside, and the role is no fact of the rule.
        (
            "who left, with a role left on a board",
            MEMBER,
            outside(false),
            false,
            false,
        ),
        (
            "who left and wrote on a board read",
            MEMBER,
            outside(true),
            false,
            true,
        ),
        (
            "who left and wrote, to a guest who reads it",
            GUEST,
            outside(true),
            false,
            true,
        ),
        (
            "who left and wrote nothing the guest reads",
            GUEST,
            outside(false),
            false,
            false,
        ),
    ];
    for (case, seer, person, among, by_name) in rows {
        assert_eq!(
            (
                sees_person(seer, person, Looking::AmongPeople),
                sees_person(seer, person, Looking::ByName)
            ),
            (among, by_name),
            "{case}"
        );
    }
}

/// An organization's administrator, and nobody else, takes the routes of the
/// organization; it gives nothing on a board (the rows above).
#[test]
fn who_administers_the_organization() {
    let rows = [
        ("an org admin outside every workspace", ORG_ADMIN_ONLY, true),
        ("an org admin in a workspace", ORG_ADMIN_IN_WORKSPACE, true),
        (
            "an org admin who joined a workspace",
            ORG_ADMIN_JOINED,
            true,
        ),
        ("a workspace admin", WORKSPACE_ADMIN, false),
        ("a member", MEMBER, false),
        ("a stranger", STRANGER, false),
    ];
    for (case, actor, administers) in rows {
        assert_eq!(actor.administers_the_organization(), administers, "{case}");
    }
}

/// Who reads the audit log of a workspace: whoever works there, its administrators and
/// members, an administrator of the organization who joined it among them. A guest
/// does not, nor does whoever is no member, an administrator of the organization who
/// did not join it among them. `(case, what the user is in the workspace, reads)`.
#[test]
fn who_reads_the_audit_log_of_a_workspace() {
    use super::super::reads_the_audit_log;
    let rows = [
        ("its administrator", WORKSPACE_ADMIN, true),
        ("an org admin who joined it", ORG_ADMIN_JOINED, true),
        ("a member", MEMBER, true),
        ("an org admin who is a member", ORG_ADMIN_IN_WORKSPACE, true),
        ("a guest of the organization", GUEST, false),
        ("a guest from outside", OUTSIDE_GUEST, false),
        ("an org admin who did not join it", ORG_ADMIN_ONLY, false),
        ("who was removed", REMOVED, false),
        ("a stranger", STRANGER, false),
    ];
    for (case, actor, reads) in rows {
        assert_eq!(reads_the_audit_log(actor.workspace), reads, "{case}");
    }
}
