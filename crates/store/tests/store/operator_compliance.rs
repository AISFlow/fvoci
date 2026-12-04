//! Korean PIPA statutory register immutability, automatic legal logging, PII-free
//! destruction ledger, and personal-space exclusion invariants.

use std::time::{SystemTime, UNIX_EPOCH};

use fvoci_model::{
    AdminPrivilegeChannel, Block, BlockType, Container, ContainerKind, ContainerVisibility,
    CourseLimits, InstanceRole, NewCourseMeeting, NewUnit, NewUnitReview, OperatorAuditChannel,
    OperatorAuditOutcome, OrgRole, PrivacyDestructionChannel, PrivacyDestructionKind, UnitKind,
    new_id,
};
use fvoci_store::testing::time_sql;
use fvoci_store::{
    AgeConfirmation, AuditListScope, Erasing, ErasureAudit, ErasureEnd, ErasureInitiator,
    NewAdminPrivilege, NewOperatorAudit, ReconsentInput, RegisterQuery, Signup, SignupStart,
    SuspensionAction, SuspensionOutcome,
};
use serde_json::json;

use crate::common::{self, TestStore};

const DAY_MS: i64 = 86_400_000;

fn wall_now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_millis(),
    )
    .expect("epoch millis fits i64")
}

async fn record_audit_row(
    test: &TestStore,
    actor: &str,
    channel: OperatorAuditChannel,
    reason: &str,
    created_at: i64,
) -> String {
    test.record_operator_audit(&NewOperatorAudit {
        actor_user_id: Some(actor),
        actor_channel: channel,
        client_ip: "127.0.0.1",
        user_agent: "test-agent",
        action: "users_search",
        subject_user_id: None,
        target_org_id: None,
        reason,
        outcome: OperatorAuditOutcome::Succeeded,
        detail: json!({}),
        created_at,
    })
    .await
    .expect("audit recorded")
}

/// Statutory triggers on `operator_audit_log` prevent arbitrary updates and deletions
/// under 731 days (2 years including leap day) while allowing one-time inspection
/// sign-off and post-retention pruning.
#[tokio::test]
async fn operator_audit_log_enforces_immutability_and_one_time_inspection() {
    let test = common::setup().await;
    let admin = common::user(&test, "auditor").await;
    let now = wall_now_ms();

    let audit_id = record_audit_row(
        &test,
        &admin,
        OperatorAuditChannel::WebAdmin,
        "PIPA Art 35 lookup",
        now,
    )
    .await;

    assert!(
        test.execute_unchecked(&format!(
            "UPDATE operator_audit_log SET reason = 'tampered' WHERE id = '{audit_id}'"
        ))
        .await
        .is_err(),
        "tampering with operator_audit_log.reason must be blocked by trigger"
    );
    assert!(
        test.execute_unchecked(&format!(
            "DELETE FROM operator_audit_log WHERE id = '{audit_id}'"
        ))
        .await
        .is_err(),
        "deleting a recent operator_audit_log row (< 731d) must be blocked by trigger"
    );

    // Leap-year boundary: 730 days old is still under 731 days and MUST be blocked.
    let audit_730d = record_audit_row(
        &test,
        &admin,
        OperatorAuditChannel::UnixSocket,
        "730-day boundary check",
        now - 730 * DAY_MS,
    )
    .await;
    assert!(
        test.execute_unchecked(&format!(
            "DELETE FROM operator_audit_log WHERE id = '{audit_730d}'"
        ))
        .await
        .is_err(),
        "deleting a 730-day-old operator_audit_log row (< 731d) must be blocked"
    );

    let inspect_entry = NewOperatorAudit {
        actor_user_id: Some(&admin),
        actor_channel: OperatorAuditChannel::WebAdmin,
        client_ip: "127.0.0.1",
        user_agent: "test-agent",
        action: "inspect_audit_log",
        subject_user_id: None,
        target_org_id: None,
        reason: "Monthly PIPA safety inspection",
        outcome: OperatorAuditOutcome::Succeeded,
        detail: json!({"upToId": audit_id}),
        created_at: now + 1000,
    };
    let inspected = test
        .inspect_operator_audit(&admin, &audit_id, now + 1000, &inspect_entry)
        .await
        .expect("first inspection succeeds");
    assert_eq!(inspected.inspected_count, 2);

    assert!(
        test.execute_unchecked(&format!(
            "UPDATE operator_audit_log SET inspected_at = {} WHERE id = '{audit_id}'",
            time_sql(now + 2000)
        ))
        .await
        .is_err(),
        "overwriting an already-inspected operator_audit_log row must be blocked"
    );

    let old_audit_id = record_audit_row(
        &test,
        &admin,
        OperatorAuditChannel::UnixSocket,
        "historical check",
        now - 732 * DAY_MS,
    )
    .await;
    test.execute_unchecked(&format!(
        "DELETE FROM operator_audit_log WHERE id = '{old_audit_id}'"
    ))
    .await
    .expect("deleting an expired (> 731d) operator_audit_log row is permitted");
    test.teardown().await;
}

/// Statutory triggers on `admin_privilege_log` and `privacy_destruction_log` block all
/// updates and deletions under 1,096 days (3 years including leap day) while allowing
/// post-retention pruning.
#[tokio::test]
async fn privilege_and_destruction_logs_enforce_three_year_immutability() {
    let test = common::setup().await;
    let admin = common::user(&test, "auditor2").await;
    let now = wall_now_ms();

    let priv_recent = new_id();
    test.execute_unchecked(&format!(
        "INSERT INTO admin_privilege_log (id, actor_user_id, actor_channel, target_user_id, \
         granted, reason, client_ip, created_at) VALUES ('{priv_recent}', '{admin}', 'web_admin', \
         '{admin}', true, 'grant test', '127.0.0.1', {})",
        time_sql(now - 1095 * DAY_MS)
    ))
    .await
    .expect("1095d privilege row inserted");
    assert!(
        test.execute_unchecked(&format!(
            "UPDATE admin_privilege_log SET reason = 'edited' WHERE id = '{priv_recent}'"
        ))
        .await
        .is_err(),
        "UPDATE on admin_privilege_log must be blocked"
    );
    assert!(
        test.execute_unchecked(&format!(
            "DELETE FROM admin_privilege_log WHERE id = '{priv_recent}'"
        ))
        .await
        .is_err(),
        "DELETE at 1095d (< 1096d) on admin_privilege_log must be blocked"
    );
    let priv_old = new_id();
    test.execute_unchecked(&format!(
        "INSERT INTO admin_privilege_log (id, actor_user_id, actor_channel, target_user_id, \
         granted, reason, client_ip, created_at) VALUES ('{priv_old}', '{admin}', 'bootstrap', \
         '{admin}', true, 'old bootstrap', '', {})",
        time_sql(now - 1097 * DAY_MS)
    ))
    .await
    .expect("old privilege row inserted");
    test.execute_unchecked(&format!(
        "DELETE FROM admin_privilege_log WHERE id = '{priv_old}'"
    ))
    .await
    .expect("DELETE > 1096d on admin_privilege_log is permitted");

    let dest_recent = new_id();
    test.execute_unchecked(&format!(
        "INSERT INTO privacy_destruction_log (id, subject_ref, kind, actor_channel, \
         actor_user_id, reason, destroyed_items, created_at) VALUES ('{dest_recent}', \
         'sha256:abc', 'account_erased_grace', 'housekeeping', NULL, 'grace_period_expired', \
         '{{\"profile\":true}}', {})",
        time_sql(now - 1095 * DAY_MS)
    ))
    .await
    .expect("1095d destruction row inserted");
    assert!(
        test.execute_unchecked(&format!(
            "UPDATE privacy_destruction_log SET reason = 'edited' WHERE id = '{dest_recent}'"
        ))
        .await
        .is_err(),
        "UPDATE on privacy_destruction_log must be blocked"
    );
    assert!(
        test.execute_unchecked(&format!(
            "DELETE FROM privacy_destruction_log WHERE id = '{dest_recent}'"
        ))
        .await
        .is_err(),
        "DELETE at 1095d (< 1096d) on privacy_destruction_log must be blocked"
    );
    let dest_old = new_id();
    test.execute_unchecked(&format!(
        "INSERT INTO privacy_destruction_log (id, subject_ref, kind, actor_channel, \
         actor_user_id, reason, destroyed_items, created_at) VALUES ('{dest_old}', \
         'sha256:old', 'expired_signup_purged', 'housekeeping', NULL, 'expired_signup_purged', \
         '{{\"signup\":true}}', {})",
        time_sql(now - 1097 * DAY_MS)
    ))
    .await
    .expect("old destruction row inserted");
    test.execute_unchecked(&format!(
        "DELETE FROM privacy_destruction_log WHERE id = '{dest_old}'"
    ))
    .await
    .expect("DELETE > 1096d on privacy_destruction_log is permitted");
    test.teardown().await;
}

async fn setup_founder_and_target(test: &TestStore, now: i64) -> (String, String) {
    let admin1 = common::user(test, "founder_admin").await;
    let admin2 = common::user(test, "target_secret_person").await;
    test.execute_unchecked(&format!(
        "UPDATE users SET is_admin = true WHERE id = '{admin1}'"
    ))
    .await
    .expect("founder is admin");
    test.execute_unchecked(&format!(
        "UPDATE organization_members SET role = '{}' WHERE user_id = '{admin1}'",
        OrgRole::Admin.as_str()
    ))
    .await
    .expect("founder is org admin");
    test.set_user_admin_with_audit(
        &admin2,
        InstanceRole::Administrator,
        &admin1,
        "promoted for PIPA audit",
        "10.0.0.5",
    )
    .await
    .expect("promoted admin2");
    test.record_reconsent(
        &admin2,
        ReconsentInput {
            terms_version: Some("2026-01"),
            privacy_version: Some("2026-01"),
            age_confirmation: AgeConfirmation::Confirmed,
            now,
        },
    )
    .await
    .expect("consent recorded");
    (admin1, admin2)
}

async fn erase_every_org_and_finish(test: &TestStore, actor_id: &str, target_id: &str, now: i64) {
    test.system()
        .begin_account_erasure(target_id, now, Erasing::AtOnce)
        .await
        .expect("erasure started");
    for org_id in test
        .organizations_of_account(target_id)
        .await
        .expect("account orgs")
    {
        test.for_org(&org_id)
            .expect("org handle")
            .erase_account_from_organization(target_id, Erasing::AtOnce)
            .await
            .expect("erased from org");
    }
    let ended = test
        .system()
        .finish_account_erasure_with_audit(
            target_id,
            now + 10,
            ErasureAudit {
                kind: PrivacyDestructionKind::AccountErasedOperator,
                actor_channel: PrivacyDestructionChannel::WebAdmin,
                actor_user_id: Some(actor_id),
                personal_space_destroyed: false,
            },
            None,
        )
        .await
        .expect("erasure finished");
    assert_eq!(ended, ErasureEnd::Erased, "erasure should finish cleanly");
}

/// Admin privilege changes, expired signup purges, and account erasures automatically
/// write immutable legal registers with zero raw PII in `privacy_destruction_log`.
#[tokio::test]
async fn privilege_and_destruction_registers_log_automatically_without_pii() {
    let test = common::setup().await;
    let now = 1_800_000_000_000_i64;
    let (admin1, admin2) = setup_founder_and_target(&test, now).await;

    let mut expired_signup = Signup {
        id: new_id(),
        username: "secret_signup_user".to_owned(),
        email: "secret.signup@example.test".to_owned(),
        custom_name: String::new(),
        password_hash: "hash".to_owned(),
        language: "ko".to_owned(),
        start: SignupStart::Organization("SecretOrg".to_owned()),
        browser_hash: String::new(),
        terms_version: Some("2026-01".to_owned()),
        privacy_version: Some("2026-01".to_owned()),
        age_confirmed: true,
        consented_at: Some(now - 8 * DAY_MS),
        created_at: now - 8 * DAY_MS,
        expires_at: now - DAY_MS,
    };
    test.create_signup(&mut expired_signup, None, now - 8 * DAY_MS, None)
        .await
        .expect("expired signup stored");
    assert_eq!(test.remove_ended_signups(now).await.expect("purged"), 1);

    erase_every_org_and_finish(&test, &admin1, &admin2, now).await;

    let priv_page = test
        .list_admin_privileges(RegisterQuery::default())
        .await
        .expect("privilege log listed");
    assert!(
        priv_page.entries.iter().any(|e| e.target_user_id == admin2
            && e.granted
            && e.actor_channel == AdminPrivilegeChannel::WebAdmin
            && e.client_ip == "10.0.0.5"),
        "grant logged: {:?}",
        priv_page.entries
    );
    assert!(
        priv_page.entries.iter().any(|e| e.target_user_id == admin2
            && !e.granted
            && e.actor_channel == AdminPrivilegeChannel::Erasure),
        "erasure admin revocation logged: {:?}",
        priv_page.entries
    );

    let dest_page = test
        .list_privacy_destructions(RegisterQuery::default())
        .await
        .expect("destruction log listed");
    assert!(dest_page.entries.len() >= 2, "{:?}", dest_page.entries);
    let serialized = serde_json::to_string(&dest_page).expect("json");
    for pii in [
        "secret_signup_user",
        "secret.signup@example.test",
        "target_secret_person",
        "target_secret_person@example.com",
    ] {
        assert!(
            !serialized.contains(pii),
            "PII {pii:?} leaked: {serialized}"
        );
    }
    let erasure_entry = dest_page
        .entries
        .iter()
        .find(|e| e.kind == PrivacyDestructionKind::AccountErasedOperator)
        .expect("operator erasure entry present");
    assert!(erasure_entry.subject_ref.starts_with("sha256:"));
    assert_eq!(erasure_entry.destroyed_items["consents"], json!(1));

    let audit_page = test
        .list_operator_audit(RegisterQuery::default(), AuditListScope::UninspectedOnly)
        .await
        .expect("audit list");
    assert_eq!(audit_page.entries, []);

    let _ = NewAdminPrivilege {
        actor_user_id: Some(&admin1),
        actor_channel: AdminPrivilegeChannel::Bootstrap,
        target_user_id: &admin1,
        change: fvoci_store::PrivilegeChange::Grant,
        reason: "smoke",
        client_ip: "",
        created_at: now,
    };
    test.teardown().await;
}

/// Operator overview, operator user search, and `PersonalDataPackage` strictly exclude
/// personal spaces (`kind = 'personal'`), diaries, and customer content.
#[tokio::test]
async fn operator_queries_and_package_exclude_personal_spaces() {
    let test = common::setup().await;
    let now = 1_850_000_000_000_i64;
    let user_id = common::user(&test, "kim_subject").await;

    let all_workspaces = test
        .workspaces_of_user(&user_id, fvoci_store::Making::with_password())
        .await
        .expect("workspaces");
    let personal_ws = all_workspaces
        .iter()
        .find(|w| w.kind == fvoci_model::OrgKind::Personal)
        .expect("user has a personal space");
    let personal_org_id = personal_ws.org_id.clone();
    let personal_ws_id = personal_ws.id.clone();
    test.execute_unchecked(&format!(
        "UPDATE organizations SET name = 'PRIVATE_PERSONAL_SPACE' WHERE id = '{personal_org_id}'"
    ))
    .await
    .expect("label personal org");
    test.execute_unchecked(&format!(
        "UPDATE workspaces SET name = 'PRIVATE_DIARY_WS' WHERE id = '{personal_ws_id}'"
    ))
    .await
    .expect("label personal ws");

    let overview = test.operator_overview().await.expect("overview");
    assert_eq!(overview.shared_organization_count, 1);

    let search = test
        .operator_search_users("KIM_SUBJECT", 20)
        .await
        .expect("search by username");
    assert_eq!(search.len(), 1);
    let search_json = serde_json::to_string(&search).expect("json");
    assert!(!search_json.contains(&personal_org_id), "{search_json}");
    assert!(
        !search_json.contains("PRIVATE_PERSONAL_SPACE"),
        "{search_json}"
    );

    let by_id = test
        .operator_search_users(&user_id, 20)
        .await
        .expect("search by UUID");
    assert_eq!(by_id.len(), 1);
    let nul_results = test
        .operator_search_users("kim\0", 20)
        .await
        .expect("NUL search safe");
    assert_eq!(nul_results, []);

    let package = test
        .personal_data_package(&user_id, now)
        .await
        .expect("package");
    let pkg_json = serde_json::to_string(&package).expect("json");
    assert!(!pkg_json.contains(&personal_org_id), "{pkg_json}");
    assert!(!pkg_json.contains(&personal_ws_id), "{pkg_json}");
    assert!(!pkg_json.contains("PRIVATE_PERSONAL_SPACE"), "{pkg_json}");
    assert!(!pkg_json.contains("PRIVATE_DIARY_WS"), "{pkg_json}");
    assert_eq!(package.organizations.len(), 1);
    assert_eq!(package.organizations[0].id, test.org_id);
    test.teardown().await;
}

async fn insert_bare_user(test: &TestStore, username: &str, now: i64) -> String {
    let id = new_id();
    let ts = time_sql(now);
    test.execute_unchecked(&format!(
        "INSERT INTO users (id, username, email, password_hash, created_at, updated_at) \
         VALUES ('{id}', '{username}', '{username}@example.test', 'hash', {ts}, {ts})"
    ))
    .await
    .expect("bare user inserted");
    id
}

/// `user_consent_log` blocks arbitrary `UPDATE` and active-user `DELETE` via DB triggers
/// while permitting cleanup during account erasure and `ON DELETE CASCADE`; statutory log
/// foreign keys (`ON DELETE RESTRICT`) prevent deleting referenced operator user rows.
#[tokio::test]
async fn user_consent_log_immutability_and_on_delete_restrict() {
    let test = common::setup().await;
    let now = wall_now_ms();
    let (admin, target) = setup_founder_and_target(&test, now).await;

    assert!(
        test.execute_unchecked(&format!(
            "UPDATE user_consent_log SET terms_version = 'tampered' WHERE user_id = '{target}'"
        ))
        .await
        .is_err(),
        "UPDATE on user_consent_log must be blocked by trigger"
    );
    assert!(
        test.execute_unchecked(&format!(
            "DELETE FROM user_consent_log WHERE user_id = '{target}'"
        ))
        .await
        .is_err(),
        "DELETE on user_consent_log for an active user must be blocked by trigger"
    );

    // Account erasure sets erase_started_at before deleting user_consent_log and succeeds.
    erase_every_org_and_finish(&test, &admin, &target, now).await;

    // A standalone user with consent rows and no statutory log FK references can be removed
    // via ON DELETE CASCADE without tripping the consent trigger.
    let cascade_user = insert_bare_user(&test, "cascade_consent_user", now).await;
    test.record_reconsent(
        &cascade_user,
        ReconsentInput {
            terms_version: Some("2026-01"),
            privacy_version: Some("2026-01"),
            age_confirmation: AgeConfirmation::Confirmed,
            now,
        },
    )
    .await
    .expect("consent recorded for cascade user");
    test.execute_unchecked(&format!("DELETE FROM users WHERE id = '{cascade_user}'"))
        .await
        .expect("ON DELETE CASCADE on user_consent_log succeeds when parent user is deleted");
    test.teardown().await;
}

/// Foreign keys on `admin_privilege_log`, `operator_audit_log`, and `privacy_destruction_log`
/// use `ON DELETE RESTRICT`, preventing deletion of referenced operator user rows.
#[tokio::test]
async fn statutory_logs_enforce_on_delete_restrict() {
    let test = common::setup().await;
    let now = wall_now_ms();
    let priv_actor = insert_bare_user(&test, "priv_actor_restrict", now).await;
    let audit_actor = insert_bare_user(&test, "audit_actor_restrict", now).await;
    let inspector = insert_bare_user(&test, "inspector_restrict", now).await;
    let dest_actor = insert_bare_user(&test, "dest_actor_restrict", now).await;
    let priv_id = new_id();
    test.execute_unchecked(&format!(
        "INSERT INTO admin_privilege_log (id, actor_user_id, actor_channel, target_user_id, \
         granted, reason, client_ip, created_at) VALUES ('{priv_id}', '{priv_actor}', \
         'web_admin', '{priv_actor}', true, 'restrict check', '127.0.0.1', {})",
        time_sql(now)
    ))
    .await
    .expect("privilege row inserted");
    let audit_id = record_audit_row(
        &test,
        &audit_actor,
        OperatorAuditChannel::WebAdmin,
        "restrict check",
        now,
    )
    .await;
    test.inspect_operator_audit(
        &inspector,
        &audit_id,
        now + 1000,
        &NewOperatorAudit {
            actor_user_id: Some(&inspector),
            actor_channel: OperatorAuditChannel::WebAdmin,
            client_ip: "127.0.0.1",
            user_agent: "test",
            action: "inspect_audit_log",
            subject_user_id: None,
            target_org_id: None,
            reason: "monthly inspection",
            outcome: OperatorAuditOutcome::Succeeded,
            detail: json!({"upToId": audit_id}),
            created_at: now + 1000,
        },
    )
    .await
    .expect("inspected");
    let dest_id = new_id();
    test.execute_unchecked(&format!(
        "INSERT INTO privacy_destruction_log (id, subject_ref, kind, actor_channel, \
         actor_user_id, reason, destroyed_items, created_at) VALUES ('{dest_id}', \
         'sha256:restrict', 'account_erased_operator', 'web_admin', '{dest_actor}', \
         'operator_erasure', '{{}}', {})",
        time_sql(now)
    ))
    .await
    .expect("destruction row inserted");

    for (label, uid) in [
        ("admin_privilege_log.actor_user_id", &priv_actor),
        ("operator_audit_log.actor_user_id", &audit_actor),
        ("operator_audit_log.inspected_by", &inspector),
        ("privacy_destruction_log.actor_user_id", &dest_actor),
    ] {
        assert!(
            test.execute_unchecked(&format!("DELETE FROM users WHERE id = '{uid}'"))
                .await
                .is_err(),
            "ON DELETE RESTRICT must reject deleting user referenced by {label}"
        );
    }
    test.teardown().await;
}

/// Persisted erasure initiator metadata survives a crash between `begin_account_erasure`
/// and `finish_account_erasure`, so default housekeeping recovery still logs the original
/// operator erasure kind, channel, actor, and canonical reason code.
#[tokio::test]
async fn erasure_crash_recovery_preserves_operator_initiator() {
    let test = common::setup().await;
    let now = 1_820_000_000_000_i64;
    let (admin, target) = setup_founder_and_target(&test, now).await;

    let initiator = ErasureInitiator::operator_web(&admin);
    test.system()
        .begin_account_erasure_with_initiator(&target, now, Erasing::AtOnce, &initiator)
        .await
        .expect("erasure started with initiator");
    assert_eq!(
        test.system()
            .erasure_initiator(&target)
            .await
            .expect("initiator read"),
        Some(initiator),
    );

    for org_id in test
        .organizations_of_account(&target)
        .await
        .expect("account orgs")
    {
        test.for_org(&org_id)
            .expect("org handle")
            .erase_account_from_organization(&target, Erasing::AtOnce)
            .await
            .expect("erased from org");
    }

    // Simulate housekeeping recovery calling finish_account_erasure with default grace audit.
    let ended = test
        .system()
        .finish_account_erasure(&target, now + 50)
        .await
        .expect("recovery finish");
    assert_eq!(ended, ErasureEnd::Erased);

    let dest = test
        .list_privacy_destructions(RegisterQuery::default())
        .await
        .expect("destructions");
    let entry = dest
        .entries
        .iter()
        .find(|e| e.kind == PrivacyDestructionKind::AccountErasedOperator)
        .expect("recovered erasure keeps AccountErasedOperator kind");
    assert_eq!(entry.actor_channel, PrivacyDestructionChannel::WebAdmin);
    assert_eq!(entry.actor_user_id.as_deref(), Some(admin.as_str()));
    assert_eq!(entry.reason, "operator_erasure");
    test.teardown().await;
}

/// If the atomic `operator_audit_log` insert fails (e.g., blank reason violating DB CHECK),
/// the surrounding operator mutation rolls back cleanly so no unaudited mutation commits.
#[tokio::test]
async fn atomic_operator_mutation_rolls_back_when_audit_insert_fails() {
    let test = common::setup().await;
    let now = 1_830_000_000_000_i64;
    let admin = common::user(&test, "atomic_admin").await;
    let target = common::user(&test, "atomic_target").await;
    test.execute_unchecked(&format!(
        "UPDATE users SET is_admin = true WHERE id = '{admin}'"
    ))
    .await
    .expect("admin set");

    let broken_audit = NewOperatorAudit {
        actor_user_id: Some(&admin),
        actor_channel: OperatorAuditChannel::WebAdmin,
        client_ip: "127.0.0.1",
        user_agent: "test",
        action: "suspend_processing",
        subject_user_id: Some(&target),
        target_org_id: None,
        reason: "",
        outcome: OperatorAuditOutcome::Succeeded,
        detail: json!({}),
        created_at: now,
    };
    assert!(
        test.operator_set_processing_suspended(
            &target,
            SuspensionAction::Suspend {
                reason: "valid suspend reason",
            },
            now,
            Some(&broken_audit),
        )
        .await
        .is_err(),
        "invalid audit entry must abort transaction"
    );
    assert!(
        !test
            .is_processing_suspended(&target)
            .await
            .expect("suspension status"),
        "target suspension must roll back when audit insert fails"
    );

    assert!(
        test.update_instance_policies("2099-01", "2099-01", now, Some(&broken_audit))
            .await
            .is_err(),
        "invalid audit entry must abort policy update"
    );
    let policies = test.instance_policies().await.expect("policies");
    assert_eq!(policies.terms_version, "", "policy update rolled back");
    test.teardown().await;
}

async fn seed_due_card(test: &TestStore, admin: &str, learner: &str, now: i64) {
    let assignee_prop = new_id();
    let due_prop = new_id();
    let mut board = Container {
        id: new_id(),
        workspace_id: test.workspace_id.clone(),
        visibility: ContainerVisibility::Open,
        kind: ContainerKind::Board,
        title: "Due Board".to_owned(),
        card_properties: vec![
            fvoci_model::CardPropertyDefinition::new(
                assignee_prop.clone(),
                "Assignee",
                fvoci_model::PropertyType::Person,
            ),
            fvoci_model::CardPropertyDefinition::new(
                due_prop.clone(),
                "Due",
                fvoci_model::PropertyType::Date,
            ),
        ],
        due_date_property_id: Some(due_prop.clone()),
        ..Container::default()
    };
    test.insert_container_with_admin(&mut board, admin)
        .await
        .expect("board");
    let mut card = Block {
        id: new_id(),
        container_id: board.id.clone(),
        block_type: BlockType::Card,
        title: "Due Card".to_owned(),
        created_at: now,
        updated_at: now,
        ..Block::default()
    };
    test.insert_block(&mut card, admin).await.expect("card");
    let mut updated_props = fvoci_model::JsonMap::new();
    updated_props.insert(assignee_prop, json!(learner));
    updated_props.insert(due_prop, json!({"from": "2026-11-20"}));
    test.patch_block(
        &card.id,
        &fvoci_model::BlockPatch {
            property_changes: fvoci_model::PropertyChanges {
                updated: updated_props,
                deleted: Vec::new(),
            },
            ..fvoci_model::BlockPatch::default()
        },
        admin,
    )
    .await
    .expect("card assigned with due date");
}

async fn seed_course_review_and_meeting(test: &TestStore, admin: &str, learner: &str, now: i64) {
    let mut course = Container {
        id: new_id(),
        workspace_id: test.workspace_id.clone(),
        visibility: ContainerVisibility::Private,
        kind: ContainerKind::Course,
        title: "Suspended Course".to_owned(),
        ..Container::default()
    };
    test.insert_container_with_admin(&mut course, admin)
        .await
        .expect("course");
    test.save_member(&fvoci_model::ContainerMember::new(
        course.id.clone(),
        learner.to_owned(),
        fvoci_model::ContainerRole::Viewer,
    ))
    .await
    .expect("enroll learner");
    let unit = test
        .create_unit(
            &course.id,
            &NewUnit {
                kind: UnitKind::Unit,
                title: "Chapter 1".to_owned(),
                ..NewUnit::default()
            },
            CourseLimits::DEFAULT,
            admin,
        )
        .await
        .expect("unit")
        .first;
    test.schedule_unit_review(
        &course.id,
        &unit.id,
        learner,
        &NewUnitReview {
            scheduled_date: "2026-11-20".to_owned(),
            interval_days: 1,
        },
        None,
    )
    .await
    .expect("review");
    let meeting_req = NewCourseMeeting {
        title: "Upcoming Session".to_owned(),
        starts_at: now + 3_600_000,
        location: String::new(),
        unit_ids: Vec::new(),
        presenter_id: None,
        host_id: None,
        notes: String::new(),
    }
    .check_request()
    .expect("valid meeting");
    test.create_course_meeting(&course.id, &meeting_req)
        .await
        .expect("meeting");
}

/// Suspended accounts (`processing_suspended_at IS NOT NULL`) are excluded from due-soon
/// card candidates, due unit-review notification scans, and upcoming course meeting alerts.
#[tokio::test]
async fn suspended_user_excluded_from_background_notification_queries() {
    let test = common::setup().await;
    let now = 1_840_000_000_000_i64;
    let admin = common::user(&test, "bg_admin").await;
    let learner = common::user(&test, "bg_learner").await;
    common::works_in(&test, &test.workspace_id, &admin).await;
    common::works_in(&test, &test.workspace_id, &learner).await;
    test.execute_unchecked(&format!(
        "UPDATE users SET is_admin = true WHERE id = '{admin}'"
    ))
    .await
    .expect("admin");

    seed_due_card(&test, &admin, &learner, now).await;
    seed_course_review_and_meeting(&test, &admin, &learner, now).await;

    // Before suspension: due card and due review both include learner.
    let due_cards_before = test
        .system()
        .due_soon_card_candidates(None, "2026-11-24", None, 50)
        .await
        .expect("due cards before");
    assert!(due_cards_before.iter().any(|c| c.user_id == learner));
    let due_reviews_before = test
        .system()
        .due_unnotified_reviews("2026-11-24", None, 50)
        .await
        .expect("due reviews before");
    assert!(due_reviews_before.iter().any(|r| r.user_id == learner));

    // Suspend learner: all three background scans must exclude learner.
    let outcome = test
        .operator_set_processing_suspended(
            &learner,
            SuspensionAction::Suspend {
                reason: "PIPA Art 37 suspension",
            },
            now,
            None,
        )
        .await
        .expect("suspended");
    assert!(matches!(outcome, SuspensionOutcome::Applied(_)));

    let due_cards_after = test
        .system()
        .due_soon_card_candidates(None, "2026-11-24", None, 50)
        .await
        .expect("due cards after");
    assert!(
        !due_cards_after.iter().any(|c| c.user_id == learner),
        "suspended learner excluded from due_soon_card_candidates"
    );
    let due_reviews_after = test
        .system()
        .due_unnotified_reviews("2026-11-24", None, 50)
        .await
        .expect("due reviews after");
    assert!(
        !due_reviews_after.iter().any(|r| r.user_id == learner),
        "suspended learner excluded from due_unnotified_reviews"
    );
    let notified = test
        .system()
        .notify_upcoming_meetings(now, 24 * 60 * 60 * 1000)
        .await
        .expect("meeting notify");
    assert!(
        !notified.iter().any(|m| m.recipient_id == learner),
        "suspended learner excluded from notify_upcoming_meetings: {notified:?}"
    );
    assert!(
        notified.iter().any(|m| m.recipient_id == admin),
        "unsuspended admin still notified of upcoming meeting: {notified:?}"
    );
    test.teardown().await;
}

/// `privacy_destruction_log.reason` is locked by a SQL `CHECK` constraint to the three
/// canonical PII-free reason codes.
#[tokio::test]
async fn privacy_destruction_log_reason_check_rejects_arbitrary_values() {
    let test = common::setup().await;
    let now = time_sql(wall_now_ms());

    let invalid_id = new_id();
    let rejected = test
        .execute_unchecked(&format!(
            "INSERT INTO privacy_destruction_log \
             (id, subject_ref, kind, actor_channel, actor_user_id, reason, destroyed_items, created_at) \
             VALUES ('{invalid_id}', 'sha256:bad', 'account_erased_operator', 'web_admin', NULL, \
             'arbitrary freeform PII text', '{{}}', {now})"
        ))
        .await;
    assert!(
        rejected.is_err(),
        "non-canonical privacy_destruction_log.reason must be rejected by SQL CHECK constraint"
    );

    for (kind, channel, reason) in [
        (
            "account_erased_grace",
            "housekeeping",
            "grace_period_expired",
        ),
        ("account_erased_operator", "web_admin", "operator_erasure"),
        (
            "expired_signup_purged",
            "housekeeping",
            "expired_signup_purged",
        ),
    ] {
        let valid_id = new_id();
        test.execute_unchecked(&format!(
            "INSERT INTO privacy_destruction_log \
             (id, subject_ref, kind, actor_channel, actor_user_id, reason, destroyed_items, created_at) \
             VALUES ('{valid_id}', 'sha256:{reason}', '{kind}', '{channel}', NULL, '{reason}', '{{}}', {now})"
        ))
        .await
        .unwrap_or_else(|error| panic!("canonical reason {reason} should succeed: {error}"));
    }

    test.teardown().await;
}
