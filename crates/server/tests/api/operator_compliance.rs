//! End-to-end integration tests for Korean PIPA compliance endpoints:
//! - `/api/v1/operator/*` dual-auth (`is_admin` + `confirmPassword`), mandatory `reason`,
//!   automatic `operator_audit_log`, monthly inspection sign-off, and 0% customer/personal-space/diary leakage
//! - Processing suspension (`403 processing_suspended`) across REST, API tokens, MCP, and `WebSocket` connections
//!   while preserving data subject rights (`getMe`, `getMyPersonalData`, `reconsent`, `deletion`, `logout`)
//! - Instance policy versions, consent capture on signup/invite/re-consent, and PII-free destruction ledger.

use fvoci_model::{ContainerVisibility, InstanceRole, IssuedApiToken, UserWorkspace};
use fvoci_store::{Erasing, ErasureInitiator, SignupLookup};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::common::{Client, PASSWORD, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer};
use crate::email_verification::{
    SIGNUP_PASSWORD, complete_elsewhere, link_token, registration, verifying,
};
use crate::fake_oidc::{FakeProvider, Person};
use crate::fake_smtp::FakeSmtp;
use crate::notifications::{OWNER, board_with_owner, card_with, give, mentioning};
use crate::oidc::{Browser, org_of, server_for, set_provider};

/// Confirms the session's password (`POST /users/me/password/confirm`) and returns a
/// client carrying the rotated session token.
async fn confirm_password(ts: &TestServer, client: &Client) -> Client {
    let confirmed = client
        .post("/users/me/password/confirm", &json!({"password": PASSWORD}))
        .await;
    confirmed.check_no_content();
    let cookie = confirmed
        .session_cookie()
        .expect("password confirmation rotates the session cookie");
    ts.client_with_token(&cookie)
}

/// Every `/api/v1/operator/*` endpoint requires BOTH `users.is_admin == true` AND recent
/// `POST /users/me/password/confirm` step-up; missing/blank `reason` is refused with 400 and logged.
#[tokio::test]
async fn operator_endpoints_require_admin_step_up_and_non_empty_reason() {
    let ts = Setup::native().start().await.init_basic().await;

    let user2_confirmed = confirm_password(&ts, &ts.client2).await;
    let non_admin = user2_confirmed.get("/operator/overview").await;
    non_admin.check_forbidden();
    assert_eq!(non_admin.error_reason(), "admin_required");

    let no_step_up = ts.client.get("/operator/overview").await;
    no_step_up.check_forbidden();
    assert_eq!(no_step_up.error_reason(), "password_confirmation_required");

    let search_no_step_up = ts
        .client
        .post(
            "/operator/users/search",
            &json!({"query": "user2", "reason": "check"}),
        )
        .await;
    search_no_step_up.check_forbidden();
    assert_eq!(
        search_no_step_up.error_reason(),
        "password_confirmation_required"
    );

    let operator = confirm_password(&ts, &ts.client).await;
    let overview: Value = operator.get("/operator/overview").await.ok_json();
    assert_eq!(overview["activeUserCount"], json!(2));
    assert_eq!(overview["sharedOrganizationCount"], json!(1));

    let bad_search = operator
        .post(
            "/operator/users/search",
            &json!({"query": "user2", "reason": "   "}),
        )
        .await;
    bad_search.check_bad_request();

    let audit: Value = operator.get("/operator/registers/audit").await.ok_json();
    let entries = audit["entries"].as_array().expect("audit entries array");
    assert!(
        entries
            .iter()
            .any(|e| e["action"] == "users_search" && e["outcome"] == "refused"),
        "refused blank-reason attempt must be logged: {audit}"
    );
    ts.teardown().await;
}

/// Seeds shared board content and a private diary entry in `user2`'s personal space,
/// returning `(personal_org_id, personal_ws_id)`.
async fn seed_board_and_personal_diary(ts: &TestServer) -> (String, String) {
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    ts.client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "CUSTOMER_CARD_SECRET_777"}),
        )
        .await
        .check_created();

    let workspaces: Vec<UserWorkspace> = ts.client2.get("/users/me/workspaces").await.ok_json();
    let personal_ws = workspaces
        .iter()
        .find(|w| w.kind == fvoci_model::OrgKind::Personal)
        .expect("user2 has a personal space");
    let diary: Value = ts
        .client2
        .post(
            &format!("/w/{}/diaries", personal_ws.id),
            &json!({"title": "SECRET_DIARY_TITLE_999"}),
        )
        .await
        .created_json();
    let diary_id = diary["id"].as_str().expect("diary id");
    ts.client2
        .post(
            &format!("/w/{}/diaries/{diary_id}/entries", personal_ws.id),
            &json!({"date": "2026-12-01", "place": "SECRET_DIARY_ENTRY_999"}),
        )
        .await
        .check_created();
    (personal_ws.org_id.clone(), personal_ws.id.clone())
}

fn assert_no_private_leak(label: &str, text: &str, personal_org: &str, personal_ws: &str) {
    for secret in [
        personal_org,
        personal_ws,
        "SECRET_DIARY_TITLE_999",
        "SECRET_DIARY_ENTRY_999",
        "CUSTOMER_CARD_SECRET_777",
    ] {
        assert!(!text.contains(secret), "{label} leaked {secret}: {text}");
    }
}

/// Operator user search, operator personal-data package, and self-service personal-data
/// export NEVER expose personal spaces, diary titles/entries, or customer board content.
#[tokio::test]
async fn operator_and_self_packages_never_leak_personal_space_or_customer_content() {
    let ts = Setup::native().start().await.init_basic().await;
    let user2_id = ts.client2.me().await.id;
    let (personal_org, personal_ws) = seed_board_and_personal_diary(&ts).await;
    let operator = confirm_password(&ts, &ts.client).await;

    let search: Value = operator
        .post(
            "/operator/users/search",
            &json!({"query": "user2", "reason": "PIPA Art 35 lookup"}),
        )
        .await
        .ok_json();
    assert_no_private_leak(
        "operator search",
        &search.to_string(),
        &personal_org,
        &personal_ws,
    );

    let op_pkg: Value = operator
        .post(
            &format!("/operator/users/{user2_id}/personal-data-package"),
            &json!({"reason": "PIPA Art 35 data subject access request"}),
        )
        .await
        .ok_json();
    assert_no_private_leak(
        "operator package",
        &op_pkg.to_string(),
        &personal_org,
        &personal_ws,
    );
    assert_eq!(op_pkg["account"]["id"], json!(user2_id));
    assert_eq!(op_pkg["organizations"].as_array().map(Vec::len), Some(1));

    let self_pkg: Value = ts.client2.get("/users/me/personal-data").await.ok_json();
    assert_no_private_leak(
        "self package",
        &self_pkg.to_string(),
        &personal_org,
        &personal_ws,
    );

    let uninspected: Value = operator
        .get("/operator/registers/audit?uninspectedOnly=true")
        .await
        .ok_json();
    let newest_id = uninspected["entries"][0]["id"]
        .as_str()
        .expect("newest uninspected audit entry id")
        .to_owned();
    let inspected: Value = operator
        .post(
            "/operator/registers/audit/inspect",
            &json!({"upToId": newest_id, "note": "Monthly inspection sign-off"}),
        )
        .await
        .ok_json();
    assert!(
        inspected["inspectedCount"].as_u64().unwrap_or(0) >= 2,
        "at least search + package inspected: {inspected}"
    );
    let after_inspect: Value = operator.get("/operator/registers/audit").await.ok_json();
    assert!(
        after_inspect["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|e| e["action"] == "inspect_audit_log"
                && e["reason"] == "Monthly inspection sign-off"),
        "custom inspection note must be stored on inspect_audit_log entry: {after_inspect}"
    );
    // Unknown field ("reason") on inspect request must be rejected with 400 (deny_unknown_fields).
    operator
        .post(
            "/operator/registers/audit/inspect",
            &json!({"upToId": newest_id, "reason": "wrong field name"}),
        )
        .await
        .check_bad_request();
    ts.teardown().await;
}

async fn assert_suspended_subject_boundaries(
    fresh: &Client,
    token_client: &Client,
    board_id: &str,
) {
    fresh.get("/users/me/personal-data").await.check_ok();
    fresh.get("/users/me/deletion").await.check_ok();
    fresh
        .post("/users/me/consent", &json!({"confirmedAge": true}))
        .await
        .check_ok();

    for blocked in [
        fresh.get("/users/me/workspaces").await,
        fresh.get(&format!("{TEST_WS}/containers/{board_id}")).await,
        token_client.get(&format!("{TEST_WS}/boards")).await,
        token_client
            .post(
                "/mcp",
                &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}),
            )
            .await,
    ] {
        blocked.check_forbidden();
        assert_eq!(
            blocked.error_reason(),
            "processing_suspended",
            "suspended user must receive processing_suspended"
        );
    }

    let ws_handshake = fresh.try_connect_websocket(&[]).await;
    assert_eq!(
        ws_handshake.expect_err("WS blocked while suspended"),
        StatusCode::FORBIDDEN,
        "suspended user WS handshake must be 403"
    );
    fresh.post("/logout", &json!({})).await.check_no_content();
}

/// Suspending processing under PIPA Article 37 ends active sessions and blocks workspace/container
/// REST, personal API tokens, MCP, and `WebSocket` connections with `403 processing_suspended`, while still
/// allowing data-subject rights (`getMe`, `getMyPersonalData`, `reconsent`, `deletion`, `logout`).
#[tokio::test]
async fn processing_suspension_blocks_work_and_preserves_subject_rights() {
    let ts = Setup::native().start().await.init_basic().await;
    let user2_id = ts.client2.me().await.id;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;

    let issued: IssuedApiToken = ts
        .client2
        .post(
            "/users/me/api-tokens",
            &json!({
                "name": "mcp-agent",
                "scope": "write",
                "workspaceIds": [TEST_WORKSPACE_ID]
            }),
        )
        .await
        .created_json();
    let token_client = ts.client_with_token(&issued.token);
    token_client
        .get(&format!("{TEST_WS}/boards"))
        .await
        .check_ok();

    let operator = confirm_password(&ts, &ts.client).await;
    let suspended: Value = operator
        .post(
            &format!("/operator/users/{user2_id}/suspension"),
            &json!({"suspended": true, "reason": "PIPA Art 37 suspension request"}),
        )
        .await
        .ok_json();
    assert!(suspended["processingSuspendedAt"].is_i64(), "{suspended}");
    ts.client2.get("/users/me").await.check_unauthorized();

    let fresh = ts.login("user2", PASSWORD).await;
    let me: Value = fresh.get("/users/me").await.ok_json();
    assert!(me["processingSuspendedAt"].is_i64(), "{me}");
    let other_view: Value = operator
        .get(&format!("{TEST_WS}/users/{user2_id}"))
        .await
        .ok_json();
    assert!(
        other_view.get("processingSuspendedAt").is_none(),
        "{other_view}"
    );

    assert_suspended_subject_boundaries(&fresh, &token_client, &board.id).await;

    let resumed: Value = operator
        .post(
            &format!("/operator/users/{user2_id}/suspension"),
            &json!({"suspended": false, "reason": "PIPA Art 37 suspension lifted"}),
        )
        .await
        .ok_json();
    assert!(resumed.get("processingSuspendedAt").is_none(), "{resumed}");

    let restored = ts.login("user2", PASSWORD).await;
    restored.get("/users/me/workspaces").await.check_ok();
    token_client
        .get(&format!("{TEST_WS}/boards"))
        .await
        .check_ok();
    ts.teardown().await;
}

/// Updating instance policy versions exposes them in `GET /client-config`, requires
/// consent on new invitations, and records consent history on both invite-accept and re-consent.
#[tokio::test]
async fn policy_versions_enforce_consent_and_record_history() {
    let ts = Setup::native().start().await.init_basic().await;
    let operator = confirm_password(&ts, &ts.client).await;

    let updated: Value = operator
        .put(
            "/operator/policies",
            &json!({
                "termsVersion": "2026-06",
                "privacyVersion": "2026-06",
                "reason": "Publish Korean PIPA 2026 policy revision"
            }),
        )
        .await
        .ok_json();
    assert_eq!(updated["termsVersion"], json!("2026-06"));
    assert_eq!(updated["privacyVersion"], json!("2026-06"));
    assert!(updated["policyUpdatedAt"].is_i64());

    let cfg: Value = ts.anonymous().get("/client-config").await.ok_json();
    assert_eq!(cfg["termsVersion"], json!("2026-06"));
    assert_eq!(cfg["privacyVersion"], json!("2026-06"));

    let invite_token = ts.member_link().await;
    ts.anonymous()
        .post(
            "/invitations/accept",
            &json!({
                "token": invite_token,
                "account": {"username": "consent_user", "email": "consent@sample.com", "password": PASSWORD}
            }),
        )
        .await
        .check_bad_request();

    ts.anonymous()
        .post(
            "/invitations/accept",
            &json!({
                "token": invite_token,
                "account": {
                    "username": "consent_user",
                    "email": "consent@sample.com",
                    "password": PASSWORD,
                    "acceptedTerms": true,
                    "acceptedPrivacy": true,
                    "confirmedAge": true
                }
            }),
        )
        .await
        .check_ok();

    let newcomer = ts.login("consent_user", PASSWORD).await;
    let me: Value = newcomer.get("/users/me").await.ok_json();
    assert_eq!(me["termsVersion"], json!("2026-06"));
    assert_eq!(me["privacyVersion"], json!("2026-06"));
    assert!(
        me["termsAcceptedAt"].is_i64()
            && me["privacyAcceptedAt"].is_i64()
            && me["ageConfirmedAt"].is_i64()
    );
    let pkg: Value = newcomer.get("/users/me/personal-data").await.ok_json();
    assert_eq!(pkg["consents"][0]["source"], json!("invite_accept"));

    let reconsented: Value = ts
        .client2
        .post(
            "/users/me/consent",
            &json!({"acceptedTerms": true, "acceptedPrivacy": true, "confirmedAge": true}),
        )
        .await
        .ok_json();
    assert_eq!(reconsented["termsVersion"], json!("2026-06"));
    assert_eq!(reconsented["privacyVersion"], json!("2026-06"));
    let pkg2: Value = ts.client2.get("/users/me/personal-data").await.ok_json();
    assert_eq!(pkg2["consents"][0]["source"], json!("reconsent"));
    let consent_count_before = pkg2["consents"].as_array().expect("consents").len();

    // Idempotent re-consent with the exact same active versions must not append a duplicate row.
    ts.client2
        .post(
            "/users/me/consent",
            &json!({"acceptedTerms": true, "acceptedPrivacy": true, "confirmedAge": true}),
        )
        .await
        .check_ok();
    let pkg2_again: Value = ts.client2.get("/users/me/personal-data").await.ok_json();
    assert_eq!(
        pkg2_again["consents"].as_array().expect("consents").len(),
        consent_count_before,
        "identical re-consent must be idempotent without duplicating user_consent_log rows"
    );
    ts.teardown().await;
}

/// The consent given while accepting the link a mailed guest link made for an address is
/// recorded as given on the invitation's page, as it is for a link for anyone: where the
/// consent was collected is one thing, and where the address came from (an invitation,
/// here; the person's own word, for a link for anyone) another.
#[tokio::test]
async fn a_consent_given_through_a_mailed_link_is_recorded_at_the_invitation() {
    let smtp = FakeSmtp::start_on(0).await;
    let ts = Setup::native()
        .smtp(smtp.settings())
        .start()
        .await
        .init_basic()
        .await;
    let operator = confirm_password(&ts, &ts.client).await;
    operator
        .put(
            "/operator/policies",
            &json!({"termsVersion": "2026-06", "privacyVersion": "2026-06", "reason": "publish"}),
        )
        .await
        .check_ok();
    // The operator's session is the one its password confirmation rotated.
    let workspace = crate::common::ROOT_WORKSPACE_ID;
    let board: fvoci_model::Container = operator
        .post(
            &format!("/w/{workspace}/boards"),
            &fvoci_model::Container {
                workspace_id: workspace.to_owned(),
                visibility: ContainerVisibility::Open,
                ..fvoci_model::Container::default()
            },
        )
        .await
        .created_json();
    let links = format!("/w/{workspace}/invitations");
    let link: fvoci_model::Invitation = operator
        .post(
            &links,
            &json!({"role": "guest", "containerId": board.id, "containerRole": "viewer"}),
        )
        .await
        .created_json();
    operator
        .post(
            &format!("{links}/mail"),
            &json!({"token": link.token, "recipients": ["mailed@sample.com"]}),
        )
        .await
        .check_no_content();
    let token = crate::invitation_mail::invite_tokens(&smtp.received(1).await[0]).remove(0);
    ts.anonymous()
        .post(
            "/invitations/accept",
            &json!({
                "token": token,
                "account": {
                    "username": "mailed_user",
                    "email": "mailed@sample.com",
                    "password": PASSWORD,
                    "acceptedTerms": true,
                    "acceptedPrivacy": true,
                    "confirmedAge": true
                }
            }),
        )
        .await
        .check_ok();

    let mailed = ts.login("mailed_user", PASSWORD).await;
    let pkg: Value = mailed.get("/users/me/personal-data").await.ok_json();
    assert_eq!(
        pkg["consents"][0]["source"],
        json!("invite_accept"),
        "{pkg}"
    );
    assert_eq!(
        pkg["collectionNotice"]["sources"][0]["kind"],
        json!("invitation"),
        "{pkg}"
    );
    ts.teardown().await;
    smtp.stop().await;
}

/// Operator verify-email, immediate erasure, privilege register (audited), and PII-free
/// destruction register (never copies free-form operator reason containing PII).
#[tokio::test]
async fn operator_verify_email_and_erasure_write_statutory_registers() {
    let ts = Setup::native().start().await.init_basic().await;
    let user2_id = ts.client2.me().await.id;
    let operator = confirm_password(&ts, &ts.client).await;

    operator
        .post(
            &format!("/operator/users/{user2_id}/verify-email"),
            &json!({"reason": "Support manual email confirmation"}),
        )
        .await
        .check_no_content();
    let reason_with_pii = "PIPA Art 36 erasure for victim.secret@example.org per ticket #42";
    operator
        .post(
            &format!("/operator/users/{user2_id}/erase"),
            &json!({"reason": reason_with_pii}),
        )
        .await
        .check_no_content();

    let destructions: Value = operator
        .get("/operator/registers/destructions")
        .await
        .ok_json();
    let dest_text = destructions.to_string();
    for forbidden in [
        "user2",
        "user2@sample.com",
        "victim.secret@example.org",
        "ticket #42",
    ] {
        assert!(
            !dest_text.contains(forbidden),
            "destruction register leaked {forbidden:?}: {dest_text}"
        );
    }
    let entries = destructions["entries"].as_array().expect("entries");
    assert!(
        entries.iter().any(|e| {
            e["kind"] == "account_erased_operator"
                && e["actorChannel"] == "web_admin"
                && e["reason"] == "operator_erasure"
                && e["subjectRef"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("sha256:"))
        }),
        "expected operator erasure entry with fixed canonical reason: {destructions}"
    );

    let privileges: Value = operator
        .get("/operator/registers/privileges")
        .await
        .ok_json();
    let priv_entries = privileges["entries"].as_array().expect("privilege entries");
    assert!(
        priv_entries
            .iter()
            .any(|e| e["actorChannel"] == "bootstrap" && e["granted"] == json!(true)),
        "expected bootstrap privilege grant: {privileges}"
    );

    // Operator audit log keeps the free-form justification AND records list_privilege_register.
    let audit: Value = operator.get("/operator/registers/audit").await.ok_json();
    let audit_entries = audit["entries"].as_array().expect("audit entries");
    assert!(
        audit_entries
            .iter()
            .any(|e| e["action"] == "erase_account" && e["reason"] == reason_with_pii),
        "operator_audit_log keeps operator justification: {audit}"
    );
    assert!(
        audit_entries
            .iter()
            .any(|e| e["action"] == "list_privilege_register" && e["outcome"] == "succeeded"),
        "GET /operator/registers/privileges must write list_privilege_register audit: {audit}"
    );
    ts.teardown().await;
}

/// Local Unix administration socket commands write `unix_socket` entries into
/// `operator_audit_log` (and `admin_privilege_log` for `make_admin`), and web operator
/// `release-sso` logs to `operator_audit_log`.
#[cfg(unix)]
#[tokio::test]
async fn unix_socket_and_release_sso_write_statutory_audit_registers() {
    let socket = crate::admin::socket::socket_path();
    let ts = Setup::native()
        .admin_socket(&socket)
        .start()
        .await
        .init_basic()
        .await;
    let user2_id = ts.client2.me().await.id;
    let workspaces: Vec<UserWorkspace> = ts.client.get("/users/me/workspaces").await.ok_json();
    let shared_org_id = workspaces
        .iter()
        .find(|w| w.kind == fvoci_model::OrgKind::Shared)
        .expect("shared org")
        .org_id
        .clone();

    let res = crate::admin::socket::socket_request(
        &socket,
        "POST",
        "/api/v1/admin/users/user2/admin",
        "",
    )
    .await;
    res.check_no_content();

    let operator = confirm_password(&ts, &ts.client).await;
    operator
        .post(
            &format!("/operator/orgs/{shared_org_id}/release-sso"),
            &json!({"reason": "Emergency IdP outage recovery"}),
        )
        .await
        .check_no_content();

    let audit: Value = operator.get("/operator/registers/audit").await.ok_json();
    let audit_entries = audit["entries"].as_array().expect("audit entries");
    assert!(
        audit_entries
            .iter()
            .any(|e| e["actorChannel"] == "unix_socket"
                && e["action"] == "make_admin"
                && e["outcome"] == "succeeded"),
        "unix socket make_admin logged: {audit}"
    );
    assert!(
        audit_entries
            .iter()
            .any(|e| e["actorChannel"] == "web_admin"
                && e["action"] == "release_sso"
                && e["targetOrgId"] == json!(shared_org_id)
                && e["outcome"] == "succeeded"),
        "web operator release_sso logged: {audit}"
    );

    let privs: Value = operator
        .get("/operator/registers/privileges")
        .await
        .ok_json();
    let priv_entries = privs["entries"].as_array().expect("privilege entries");
    assert!(
        priv_entries
            .iter()
            .any(|e| e["actorChannel"] == "unix_socket"
                && e["targetUserId"] == json!(user2_id)
                && e["granted"] == json!(true)),
        "unix socket admin privilege grant logged: {privs}"
    );
    ts.teardown().await;
}

/// Suspending the sole active unsuspended instance administrator is refused with
/// `409 Conflict` (`reason = "last_admin"`) and audited as `refused`; once a second active
/// unsuspended administrator exists, suspending one succeeds while suspending the last
/// remaining unsuspended administrator is still refused.
#[tokio::test]
async fn sole_instance_admin_suspension_refused_until_second_active_admin_exists() {
    let ts = Setup::native().start().await.init_basic().await;
    let admin1_id = ts.client.me().await.id;
    let user2_id = ts.client2.me().await.id;
    let operator1 = confirm_password(&ts, &ts.client).await;

    let self_suspend = operator1
        .post(
            &format!("/operator/users/{admin1_id}/suspension"),
            &json!({"suspended": true, "reason": "Attempt sole admin lockout"}),
        )
        .await;
    self_suspend.check_status(StatusCode::CONFLICT);
    assert_eq!(self_suspend.error_reason(), "last_admin");

    let audit: Value = operator1.get("/operator/registers/audit").await.ok_json();
    assert!(
        audit["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|e| e["action"] == "suspend_processing"
                && e["outcome"] == "refused"
                && e["subjectUserId"] == json!(admin1_id)),
        "refused sole-admin suspension must be audited: {audit}"
    );

    // Promote user2 to instance administrator.
    ts.app
        .store()
        .set_user_admin_with_audit(
            &user2_id,
            InstanceRole::Administrator,
            &admin1_id,
            "add backup admin",
            "127.0.0.1",
        )
        .await
        .expect("promote user2");

    // Suspending user2 succeeds because admin1 remains active and unsuspended.
    operator1
        .post(
            &format!("/operator/users/{user2_id}/suspension"),
            &json!({"suspended": true, "reason": "Suspend backup admin"}),
        )
        .await
        .check_ok();

    // While user2 is suspended, admin1 is again the last active unsuspended admin.
    let still_last = operator1
        .post(
            &format!("/operator/users/{admin1_id}/suspension"),
            &json!({"suspended": true, "reason": "Still sole active admin"}),
        )
        .await;
    still_last.check_status(StatusCode::CONFLICT);
    assert_eq!(still_last.error_reason(), "last_admin");

    // Resume user2; now user2 can suspend admin1 cleanly.
    operator1
        .post(
            &format!("/operator/users/{user2_id}/suspension"),
            &json!({"suspended": false, "reason": "Resume backup admin"}),
        )
        .await
        .check_ok();
    let user2_fresh = ts.login("user2", PASSWORD).await;
    let operator2 = confirm_password(&ts, &user2_fresh).await;
    operator2
        .post(
            &format!("/operator/users/{admin1_id}/suspension"),
            &json!({"suspended": true, "reason": "Suspend admin1 while admin2 active"}),
        )
        .await
        .check_ok();
    ts.teardown().await;
}

/// Processing suspension (PIPA Article 37) blocks authenticated `POST /auth/oidc/start`
/// account linking with `403 processing_suspended` and suppresses background notification
/// delivery/auto-watch while suspended.
#[tokio::test]
async fn suspended_user_blocked_on_oidc_start_and_notifications() {
    let fake = FakeProvider::start().await;
    let ts = server_for(&fake).await;
    let org_id = org_of(&ts).await;
    set_provider(&ts, &org_id, &fake).await;
    let user2_id = ts.client2.me().await.id;

    let board = board_with_owner(&ts, ContainerVisibility::Open).await;
    give(&ts, &board.id, &user2_id, "editor").await;

    let operator = confirm_password(&ts, &ts.client).await;
    operator
        .post(
            &format!("/operator/users/{user2_id}/suspension"),
            &json!({"suspended": true, "reason": "PIPA Art 37 suspension"}),
        )
        .await
        .check_ok();

    // Suspended user logs in to get a fresh session cookie and attempts OIDC link start.
    let login = ts
        .anonymous()
        .post(
            "/login",
            &json!({"email": "user2@sample.com", "password": PASSWORD}),
        )
        .await;
    login.check_no_content();
    let cookie = login.session_cookie().expect("session cookie");
    let oidc_start = Client::send(
        ts.anonymous()
            .request(Method::POST, &format!("/auth/oidc/start?org={org_id}"))
            .header("Cookie", format!("fvoci_session={cookie}"))
            .json(&json!({"linkPassword": PASSWORD})),
    )
    .await;
    oidc_start.check_forbidden();
    assert_eq!(oidc_start.error_reason(), "processing_suspended");

    // While user2 is suspended, user1 mentions and assigns user2 on a card, and notifications tend.
    let card = card_with(&operator, &board.id, &mentioning(&[&user2_id])).await;
    operator
        .patch(
            &format!("{TEST_WS}/cards/{}", card.id),
            &json!({"updatedProperties": { OWNER: user2_id }}),
        )
        .await
        .check_ok();
    fvoci_server::app::tend_notifications(&ts.app).await;

    // Resume user2 and verify zero notifications were queued/delivered during suspension.
    operator
        .post(
            &format!("/operator/users/{user2_id}/suspension"),
            &json!({"suspended": false, "reason": "Lift suspension"}),
        )
        .await
        .check_ok();
    let resumed = ts.login("user2", PASSWORD).await;
    let notifs: Vec<Value> = resumed.get("/notifications").await.ok_json();
    assert!(
        notifs.is_empty(),
        "suspended user must not receive notifications while suspended: {notifs:?}"
    );
    ts.teardown().await;
    fake.stop();
}

/// Pending email-verification signup persists `age_confirmed` explicitly so signing up with
/// `acceptedTerms: true, confirmedAge: false` (when age confirmation is optional) preserves
/// `ageConfirmedAt == None` and `user_consent_log.age_confirmed == false` after confirmation.
#[tokio::test]
async fn email_verification_signup_preserves_false_age_confirmed() {
    let smtp = FakeSmtp::start_on(0).await;
    let th = verifying(&smtp).await;

    let mut req = registration("age_opt_user", "en");
    req["acceptedTerms"] = json!(true);
    req["acceptedPrivacy"] = json!(true);
    req["confirmedAge"] = json!(false);
    th.anonymous()
        .post("/register", &req)
        .await
        .check_status(StatusCode::ACCEPTED);

    let token = link_token(&smtp.received(1).await[0]);
    let confirmed = complete_elsewhere(&th, &token, SIGNUP_PASSWORD).await;
    confirmed.check_ok();
    let client = th.client_with_token(&confirmed.session_cookie().expect("session"));

    let me: Value = client.get("/users/me").await.ok_json();
    assert!(me["termsAcceptedAt"].is_i64(), "terms recorded: {me}");
    assert!(me["privacyAcceptedAt"].is_i64(), "privacy recorded: {me}");
    assert!(
        me.get("ageConfirmedAt").is_none(),
        "ageConfirmedAt must NOT be fabricated when confirmedAge=false: {me}"
    );

    let pkg: Value = client.get("/users/me/personal-data").await.ok_json();
    assert_eq!(
        pkg["consents"][0]["ageConfirmed"],
        json!(false),
        "user_consent_log.age_confirmed must be false: {pkg}"
    );
    th.teardown().await;
    smtp.stop().await;
}

/// If the server crashes after `begin_account_erasure_with_initiator` for an operator
/// erasure, housekeeping recovery (`App::erase_due_accounts`) preserves the persisted
/// operator kind, channel, actor, and canonical reason in `privacy_destruction_log`.
#[tokio::test]
async fn operator_erasure_crash_recovery_preserves_initiator_in_destruction_register() {
    let ts = Setup::native().start().await.init_basic().await;
    let admin_id = ts.client.me().await.id;
    let user2_id = ts.client2.me().await.id;
    let now = fvoci_server::auth::now_millis();

    let initiator = ErasureInitiator::operator_web(&admin_id);
    ts.app
        .store()
        .system()
        .begin_account_erasure_with_initiator(&user2_id, now, Erasing::AtOnce, &initiator)
        .await
        .expect("begin erasure persisted initiator");

    // Simulate process restart + housekeeping recovery without in-memory operator context.
    ts.app.erase_due_accounts().await;

    let operator = confirm_password(&ts, &ts.client).await;
    let destructions: Value = operator
        .get("/operator/registers/destructions")
        .await
        .ok_json();
    let entries = destructions["entries"].as_array().expect("entries");
    assert!(
        entries.iter().any(|e| {
            e["kind"] == "account_erased_operator"
                && e["actorChannel"] == "web_admin"
                && e["actorUserId"] == json!(admin_id)
                && e["reason"] == "operator_erasure"
        }),
        "crash recovery must preserve operator erasure initiator: {destructions}"
    );
    ts.teardown().await;
}

async fn bootstrap_verifying_operator_with_invite(
    th: &TestServer,
    smtp: &FakeSmtp,
) -> (Client, String) {
    th.anonymous()
        .post("/register", &registration("op_ada", "en"))
        .await
        .check_status(StatusCode::ACCEPTED);
    let ada_token = link_token(&smtp.received(1).await[0]);
    let ada_confirmed = complete_elsewhere(th, &ada_token, SIGNUP_PASSWORD).await;
    ada_confirmed.check_ok();
    let ada = th.client_with_token(&ada_confirmed.session_cookie().expect("ada session"));
    let ws_id = ada_confirmed.value()["workspaceId"]
        .as_str()
        .expect("workspaceId")
        .to_owned();
    let invite: fvoci_model::Invitation = ada
        .post(
            &format!("/w/{ws_id}/invitations"),
            &json!({"role": "member"}),
        )
        .await
        .created_json();
    let step_up = ada
        .post(
            "/users/me/password/confirm",
            &json!({"password": SIGNUP_PASSWORD}),
        )
        .await;
    step_up.check_no_content();
    let operator = th.client_with_token(&step_up.session_cookie().expect("rotated cookie"));
    (operator, invite.token.expect("invite token"))
}

async fn accept_pending_invite(
    th: &TestServer,
    smtp: &FakeSmtp,
    invite_token: &str,
    username: &str,
    email: &str,
    expected_mail_count: usize,
) -> fvoci_store::Signup {
    th.anonymous()
        .post(
            "/invitations/accept",
            &json!({
                "token": invite_token,
                "account": {
                    "username": username,
                    "email": email,
                    "password": SIGNUP_PASSWORD,
                }
            }),
        )
        .await
        .check_status(StatusCode::ACCEPTED);
    smtp.received(expected_mail_count).await;
    let now = fvoci_server::auth::now_millis();
    th.app
        .store()
        .live_signup(SignupLookup::Username(username), now)
        .await
        .expect("lookup pending signup")
        .expect("pending signup exists")
}

/// `POST /operator/users/{id}/verify-email` binds pending signup confirmation directly to
/// exact `signup_id` (preventing username-reuse hijack when a signup is replaced under a
/// different ID) and records the newly created account's `user_id` in `operator_audit_log`.
#[tokio::test]
async fn operator_verify_email_binds_pending_signup_by_exact_id() {
    let smtp = FakeSmtp::start_on(0).await;
    let th = verifying(&smtp).await;
    let (operator, invite_token) = bootstrap_verifying_operator_with_invite(&th, &smtp).await;

    let signup_a = accept_pending_invite(
        &th,
        &smtp,
        &invite_token,
        "bob_pending",
        "bob1@example.test",
        2,
    )
    .await;
    // Expire signup_a and let a new registrant take the username under a different signup ID.
    th.app
        .store()
        .system()
        .execute_unchecked(&format!(
            "UPDATE signups SET expires_at = {} WHERE id = '{}'",
            fvoci_store::testing::time_sql(1),
            signup_a.id
        ))
        .await
        .expect("expire signup a");
    let signup_b = accept_pending_invite(
        &th,
        &smtp,
        &invite_token,
        "bob_pending",
        "bob2@example.test",
        3,
    )
    .await;
    assert_ne!(signup_a.id, signup_b.id, "replaced signup gets a new ID");
    let now = fvoci_server::auth::now_millis();

    // Confirming with stale signup_a.id MUST return 404 and leave signup_b unconfirmed.
    operator
        .post(
            &format!("/operator/users/{}/verify-email", signup_a.id),
            &json!({"reason": "Confirm stale signup ID"}),
        )
        .await
        .check_not_found();
    assert!(
        th.app
            .store()
            .live_signup(SignupLookup::Username("bob_pending"), now)
            .await
            .expect("lookup b still waiting")
            .is_some_and(|s| s.id == signup_b.id),
        "signup_b must remain untouched when stale signup_a.id is requested"
    );
    assert!(
        th.app
            .store()
            .get_user_by_username("bob_pending")
            .await
            .is_err_and(|e| e.is_not_found()),
        "no user created from stale signup ID"
    );

    // Confirming with exact signup_b.id succeeds and records the created user_id in audit log.
    operator
        .post(
            &format!("/operator/users/{}/verify-email", signup_b.id),
            &json!({"reason": "Confirm exact pending signup"}),
        )
        .await
        .check_no_content();
    let created_user = th
        .app
        .store()
        .get_user_by_username("bob_pending")
        .await
        .expect("bob_pending created");
    assert_eq!(created_user.email, "bob2@example.test");

    let audit: Value = operator.get("/operator/registers/audit").await.ok_json();
    assert!(
        audit["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|e| e["action"] == "verify_email"
                && e["outcome"] == "succeeded"
                && e["subjectUserId"] == json!(created_user.id)),
        "operator_audit_log must bind subjectUserId to created account ID: {audit}"
    );
    th.teardown().await;
    smtp.stop().await;
}

/// When `admin2` is processing-suspended (`processing_suspended_at IS NOT NULL`), `admin1`
/// is the sole active instance administrator: self-demotion (`PUT /users/{admin1}/admin`),
/// self-deletion (`POST /users/me/deletion`), and self-erasure
/// (`POST /operator/users/{admin1}/erase`) must all fail with `409 last_admin`, whereas
/// demoting or erasing the suspended `admin2` succeeds.
#[tokio::test]
async fn suspended_second_admin_blocks_active_admin_demotion_deletion_and_erasure() {
    let ts = Setup::native().start().await.init_basic().await;
    let admin1 = ts.client.me().await;
    let admin2 = ts.client2.me().await;

    // Promote user2 to instance administrator, then suspend user2 via web operator.
    ts.client
        .put(
            &format!("/users/{}/admin", admin2.id),
            &json!({"isAdmin": true}),
        )
        .await
        .check_ok();
    let operator = confirm_password(&ts, &ts.client).await;
    operator
        .post(
            &format!("/operator/users/{}/suspension", admin2.id),
            &json!({"suspended": true, "reason": "PIPA Art 37 suspension"}),
        )
        .await
        .check_ok();

    // admin1 cannot demote self, self-delete, or self-erase while admin2 is suspended.
    let demote_self = operator
        .put(
            &format!("/users/{}/admin", admin1.id),
            &json!({"isAdmin": false}),
        )
        .await;
    demote_self.check_status(StatusCode::CONFLICT);
    assert_eq!(demote_self.error_reason(), "last_admin");

    let delete_self = operator
        .post(
            "/users/me/deletion",
            &json!({"username": admin1.username, "password": PASSWORD}),
        )
        .await;
    delete_self.check_status(StatusCode::CONFLICT);
    assert_eq!(delete_self.error_reason(), "last_admin");

    let erase_self = operator
        .post(
            &format!("/operator/users/{}/erase", admin1.id),
            &json!({"reason": "Attempt self erasure while second admin is suspended"}),
        )
        .await;
    erase_self.check_status(StatusCode::CONFLICT);
    assert_eq!(erase_self.error_reason(), "last_admin");

    // Demoting the suspended admin2 succeeds because admin1 remains an active admin.
    operator
        .put(
            &format!("/users/{}/admin", admin2.id),
            &json!({"isAdmin": false}),
        )
        .await
        .check_ok();

    // Re-grant admin to admin2 (while suspended) and erase admin2: succeeds because admin1 is active.
    operator
        .put(
            &format!("/users/{}/admin", admin2.id),
            &json!({"isAdmin": true}),
        )
        .await
        .check_ok();
    operator
        .post(
            &format!("/operator/users/{}/erase", admin2.id),
            &json!({"reason": "Erase suspended second admin"}),
        )
        .await
        .check_no_content();

    ts.teardown().await;
}

/// A processing-suspended OIDC user can still sign in through an organization's provider
/// to access data-subject rights (`GET /users/me/personal-data`, `POST /users/me/deletion`),
/// without being auto-joined back into that organization.
#[tokio::test]
async fn suspended_oidc_user_can_sign_in_for_data_rights_without_auto_join() {
    let fake = FakeProvider::start().await;
    let ts = server_for(&fake).await;
    let org_id = org_of(&ts).await;
    set_provider(&ts, &org_id, &fake).await;

    // Sign in as a new OIDC-only user into the organization (auto_join = true).
    fake.sign_in_as(Person::new("oidc-suspended-sub", "oidc_susp@example.com"));
    let browser = Browser::new(&ts, &fake);
    let initial_token = browser.sign_in(&org_id).await.token().to_owned();
    let oidc_user = ts.client_with_token(&initial_token).me().await;

    // Remove the user from the organization so they have no membership there, then suspend them.
    ts.client
        .delete(&format!("/org/{org_id}/members/{}", oidc_user.id))
        .await
        .check_no_content();
    let operator = confirm_password(&ts, &ts.client).await;
    operator
        .post(
            &format!("/operator/users/{}/suspension", oidc_user.id),
            &json!({"suspended": true, "reason": "PIPA Art 37 suspension"}),
        )
        .await
        .check_ok();

    // Sign in again through the organization's OIDC provider (auto_join = true).
    let resumed_token = browser.sign_in(&org_id).await.token().to_owned();
    let suspended_client = ts.client_with_token(&resumed_token);

    // Data-subject personal-data inspection succeeds.
    suspended_client
        .get("/users/me/personal-data")
        .await
        .check_ok();

    // Suspended user must NOT have been auto-joined back into the organization.
    let role_in_org = ts
        .app
        .store()
        .org_role_of_user(&oidc_user.id, &org_id)
        .await
        .expect("org_role_of_user");
    assert!(
        role_in_org.is_none(),
        "suspended OIDC user must not auto-join org: {role_in_org:?}"
    );

    // Self-deletion also remains accessible to the suspended OIDC user.
    suspended_client
        .post(
            "/users/me/deletion",
            &json!({"username": oidc_user.username, "password": ""}),
        )
        .await
        .check_ok();

    ts.teardown().await;
}
