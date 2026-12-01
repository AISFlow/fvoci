//! An organization's settings of the AI assistant: off until an administrator sets
//! them, set by an administrator alone, recorded without the key, and the
//! organization's alone.

use fvoci_model::{AuditAction, OrgRole};
use fvoci_store::{
    ApiKeyChange, AuditPlace, OrgAiChange, OrgAiSettings, Paging, StoreError, Tenant,
};

use crate::common::{self, TestStore};

/// A user of the test's organization with the role in it.
async fn member(test: &TestStore, username: &str, role: OrgRole) -> String {
    let user_id = common::user(test, username).await;
    test.execute_unchecked(&format!(
        "UPDATE organization_members SET role = '{}' WHERE user_id = '{user_id}'",
        role.as_str()
    ))
    .await
    .expect("the user has the role in the organization");
    user_id
}

/// The records of the organization's settings of the assistant, as their `detail`.
async fn ai_records(test: &TestStore) -> Vec<String> {
    let every = Paging {
        page: 0,
        per_page: std::num::NonZeroU32::new(1000).expect("a page size"),
    };
    test.audit_records(AuditPlace::Organization, every)
        .await
        .expect("the organization's records")
        .into_iter()
        .filter(|record| record.action == AuditAction::OrgAiUpdated)
        .map(|record| record.detail.unwrap_or_default())
        .collect()
}

fn with_key(sealed: &str) -> OrgAiChange {
    OrgAiChange {
        enabled: true,
        model: "claude-opus-5-5".to_owned(),
        api_key: ApiKeyChange::Set {
            sealed: sealed.to_owned(),
            hint: "…wxyz".to_owned(),
        },
    }
}

#[tokio::test]
async fn an_organization_has_the_assistant_off_until_it_is_set() {
    let test = common::setup().await;
    let settings = test.org_ai_settings().await.expect("read");
    assert_eq!(settings, OrgAiSettings::default());
    assert!(!settings.enabled, "off by default");
    assert_eq!(settings.sealed_api_key, None);
}

#[tokio::test]
async fn an_administrator_sets_the_assistant_and_the_log_names_what_changed_alone() {
    let test = common::setup().await;
    let admin = member(&test, "admin", OrgRole::Admin).await;

    let stored = test
        .put_org_ai_settings(&with_key("v1.sealed-text"), &admin)
        .await
        .expect("stored");
    assert!(stored.enabled);
    assert_eq!(stored.model, "claude-opus-5-5");
    assert_eq!(stored.sealed_api_key.as_deref(), Some("v1.sealed-text"));
    assert_eq!(stored.key_hint, "…wxyz");
    assert_eq!(stored.updated_by.as_deref(), Some(admin.as_str()));
    assert_eq!(test.org_ai_settings().await.expect("read"), stored);

    // The key stays when it is not given, and a change that changes nothing writes no
    // record.
    let keep = OrgAiChange {
        api_key: ApiKeyChange::Keep,
        ..with_key("")
    };
    let kept = test
        .put_org_ai_settings(&keep, &admin)
        .await
        .expect("stored");
    assert_eq!(kept.sealed_api_key.as_deref(), Some("v1.sealed-text"));
    let cleared = OrgAiChange {
        enabled: false,
        model: String::new(),
        api_key: ApiKeyChange::Clear,
    };
    let cleared = test
        .put_org_ai_settings(&cleared, &admin)
        .await
        .expect("stored");
    assert_eq!(cleared.sealed_api_key, None);
    assert_eq!(cleared.key_hint, "", "no hint without a key");

    let records = ai_records(&test).await;
    assert_eq!(records.len(), 2, "one record for each change: {records:?}");
    assert!(
        records.contains(&"enabled,model,key_set".to_owned()),
        "{records:?}"
    );
    assert!(
        records.contains(&"enabled,model,key_cleared".to_owned()),
        "{records:?}"
    );
    for detail in &records {
        assert!(
            !detail.contains("sealed") && !detail.contains("wxyz"),
            "{detail}"
        );
    }
}

#[tokio::test]
async fn a_member_who_administers_nothing_sets_nothing() {
    let test = common::setup().await;
    let member = member(&test, "member", OrgRole::Member).await;
    let refused = test.put_org_ai_settings(&with_key("v1.x"), &member).await;
    assert!(
        matches!(refused, Err(StoreError::NotFound { .. })),
        "{refused:?}"
    );
    assert_eq!(
        test.org_ai_settings().await.expect("read"),
        OrgAiSettings::default()
    );
    assert_eq!(ai_records(&test).await, Vec::<String>::new());
}

#[tokio::test]
async fn the_settings_of_one_organization_are_not_another_ones() {
    if common::db_type() != fvoci_store::DbType::Postgres {
        return;
    }
    let test = common::setup().await;
    let admin = member(&test, "admin", OrgRole::Admin).await;
    test.put_org_ai_settings(&with_key("v1.ours"), &admin)
        .await
        .expect("stored");
    let (other_org, _) = common::organization(&test.scoped(Tenant::Unset), "the other").await;
    let theirs = test.for_org(&other_org).expect("an identifier");
    assert_eq!(
        theirs.org_ai_settings().await.expect("read"),
        OrgAiSettings::default(),
        "the other organization sees none of ours"
    );
    let refused = theirs
        .put_org_ai_settings(&with_key("v1.theirs"), &admin)
        .await;
    assert!(refused.is_err(), "our administrator administers theirs not");
    assert_eq!(
        test.org_ai_settings()
            .await
            .expect("read")
            .sealed_api_key
            .as_deref(),
        Some("v1.ours")
    );
}
