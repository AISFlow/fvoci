//! Data subject personal data package queries (`PersonalDataPackage`).
//!
//! Strictly excludes personal spaces (`o.kind = 'personal'`), diaries, and customer
//! workspace content (boards, wikis, courses, blocks, comments, files).

use fvoci_model::{
    ApiTokenScope, CollectionNotice, ConsentRecord, ConsentSource, OrgRole, PersonalDataAccount,
    PersonalDataApiToken, PersonalDataIdentity, PersonalDataOrganization, PersonalDataPackage,
    PersonalDataSession, PersonalDataWorkspace, SuspensionLaw, SuspensionRight, WorkspaceRole,
};

use crate::db::{Id, Scope, Time};
use crate::error::StoreError;
use crate::person_names;

/// Upper bound on rows fetched per collection in [`PersonalDataPackage`] so one export
/// never triggers unbounded memory growth.
const PACKAGE_SECTION_LIMIT: i64 = 1_000;

pub(super) async fn read_package(
    scope: &mut Scope<'_>,
    user_id: &str,
    now: i64,
) -> Result<PersonalDataPackage, StoreError> {
    let account = read_account(scope, user_id).await?;
    let identities = read_identities(scope, user_id).await?;
    let sessions = read_sessions(scope, user_id, now).await?;
    let api_tokens = read_api_tokens(scope, user_id).await?;
    let consents = read_consents(scope, user_id).await?;
    let organizations = read_shared_organizations(scope, user_id).await?;
    let workspaces = read_shared_workspaces(scope, user_id).await?;
    // Where the policy is read is the server's to say (`privacy_url`).
    let collection_notice = CollectionNotice {
        sources: crate::account_origin::read_sources(scope, user_id).await?,
        suspension_right: SuspensionRight {
            law: SuspensionLaw::PipaArticle37,
            privacy_url: None,
            suspended_at: account.processing_suspended_at,
        },
    };
    Ok(PersonalDataPackage {
        exported_at: now,
        account,
        identities,
        sessions,
        api_tokens,
        consents,
        organizations,
        workspaces,
        collection_notice,
    })
}

async fn read_account(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<PersonalDataAccount, StoreError> {
    let mut sql = scope.sql(concat!(
        "SELECT id, username, email, email_verified_at, display_name, is_admin, \
         created_at, updated_at, deleted_at, delete_after, terms_version, terms_accepted_at, \
         privacy_version, privacy_accepted_at, age_confirmed_at, processing_suspended_at, ",
        person_names::name_columns!(),
        " FROM users WHERE erased_at IS NULL AND id = "
    ));
    sql.bind(Id(user_id));
    let Some(row) = scope.fetch_optional(sql).await? else {
        return Err(StoreError::not_found("user"));
    };
    Ok(PersonalDataAccount {
        id: row.id(0)?,
        username: row.text(1)?,
        email: row.text(2)?,
        email_verified_at: row.opt_time(3)?,
        display_name: row.text(4)?,
        is_admin: row.bool(5)?,
        created_at: row.time(6)?,
        updated_at: row.time(7)?,
        deleted_at: row.opt_time(8)?,
        delete_after: row.opt_time(9)?,
        terms_version: row.opt_text(10)?,
        terms_accepted_at: row.opt_time(11)?,
        privacy_version: row.opt_text(12)?,
        privacy_accepted_at: row.opt_time(13)?,
        age_confirmed_at: row.opt_time(14)?,
        processing_suspended_at: row.opt_time(15)?,
        name: person_names::name_from_row(&row, 16)?,
    })
}

async fn read_identities(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<PersonalDataIdentity>, StoreError> {
    let mut sql = scope
        .sql("SELECT issuer, subject, email, created_at FROM user_identities WHERE user_id = ");
    sql.bind(Id(user_id)).push_bind(
        " ORDER BY created_at ASC, issuer ASC, subject ASC LIMIT ",
        PACKAGE_SECTION_LIMIT,
    );
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            Ok(PersonalDataIdentity {
                issuer: row.text(0)?,
                subject: row.text(1)?,
                email: row.text(2)?,
                created_at: row.time(3)?,
            })
        })
        .collect()
}

async fn read_sessions(
    scope: &mut Scope<'_>,
    user_id: &str,
    now: i64,
) -> Result<Vec<PersonalDataSession>, StoreError> {
    let mut sql = scope.sql(
        "SELECT id, user_agent, created_at, last_used_at, expires_at, login_org_id, login_issuer \
         FROM sessions WHERE user_id = ",
    );
    sql.bind(Id(user_id))
        .push_bind(" AND expires_at > ", Time(now))
        .push_bind(
            " ORDER BY created_at DESC, id DESC LIMIT ",
            PACKAGE_SECTION_LIMIT,
        );
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            let login_org_id = row.id(5)?;
            Ok(PersonalDataSession {
                id: row.id(0)?,
                user_agent: row.text(1)?,
                created_at: row.time(2)?,
                last_used_at: row.time(3)?,
                expires_at: row.time(4)?,
                login_org_id: (!login_org_id.is_empty()).then_some(login_org_id),
                login_issuer: row.opt_text(6)?,
            })
        })
        .collect()
}

async fn read_api_tokens(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<PersonalDataApiToken>, StoreError> {
    let mut sql = scope.sql(
        "SELECT id, name, token_prefix, scope, created_at, last_used_at, expires_at, revoked_at \
         FROM api_tokens WHERE user_id = ",
    );
    sql.bind(Id(user_id)).push_bind(
        " ORDER BY created_at DESC, id DESC LIMIT ",
        PACKAGE_SECTION_LIMIT,
    );
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            let parsed_scope =
                row.text(3)?
                    .parse::<ApiTokenScope>()
                    .map_err(|error| StoreError::Corrupt {
                        column: "scope",
                        reason: error.to_string(),
                    })?;
            Ok(PersonalDataApiToken {
                id: row.id(0)?,
                name: row.text(1)?,
                token_prefix: row.text(2)?,
                scope: parsed_scope,
                created_at: row.time(4)?,
                last_used_at: row.opt_time(5)?,
                expires_at: row.time(6)?,
                revoked_at: row.opt_time(7)?,
            })
        })
        .collect()
}

async fn read_consents(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<ConsentRecord>, StoreError> {
    let mut sql = scope.sql(
        "SELECT id, terms_version, privacy_version, age_confirmed, source, created_at \
         FROM user_consent_log WHERE user_id = ",
    );
    sql.bind(Id(user_id)).push_bind(
        " ORDER BY created_at DESC, id DESC LIMIT ",
        PACKAGE_SECTION_LIMIT,
    );
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            let source =
                row.text(4)?
                    .parse::<ConsentSource>()
                    .map_err(|error| StoreError::Corrupt {
                        column: "source",
                        reason: error.to_string(),
                    })?;
            Ok(ConsentRecord {
                id: row.id(0)?,
                terms_version: row.text(1)?,
                privacy_version: row.text(2)?,
                age_confirmed: row.bool(3)?,
                source,
                created_at: row.time(5)?,
            })
        })
        .collect()
}

async fn read_shared_organizations(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<PersonalDataOrganization>, StoreError> {
    let mut sql = scope.sql(
        "SELECT o.id, o.name, om.role, om.created_at \
         FROM organization_members AS om \
         JOIN organizations AS o ON o.id = om.org_id \
         WHERE om.user_id = ",
    );
    sql.bind(Id(user_id))
        .push_bind(" AND o.kind = 'shared' AND o.is_system = ", false)
        .push_bind(
            " AND o.deleted_at IS NULL ORDER BY om.created_at ASC, o.id ASC LIMIT ",
            PACKAGE_SECTION_LIMIT,
        );
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            let role = row
                .text(2)?
                .parse::<OrgRole>()
                .map_err(|error| StoreError::Corrupt {
                    column: "role",
                    reason: error.to_string(),
                })?;
            Ok(PersonalDataOrganization {
                id: row.id(0)?,
                name: row.text(1)?,
                role,
                joined_at: row.time(3)?,
            })
        })
        .collect()
}

async fn read_shared_workspaces(
    scope: &mut Scope<'_>,
    user_id: &str,
) -> Result<Vec<PersonalDataWorkspace>, StoreError> {
    let mut sql = scope.sql(
        "SELECT w.id, w.org_id, w.name, wm.role, wm.created_at \
         FROM workspace_members AS wm \
         JOIN workspaces AS w ON w.id = wm.workspace_id \
         JOIN organizations AS o ON o.id = w.org_id \
         WHERE wm.user_id = ",
    );
    sql.bind(Id(user_id))
        .push(&scope.same_organization(&[("wm", "w")]))
        .push_bind(" AND o.kind = 'shared' AND o.is_system = ", false)
        .push_bind(
            " AND o.deleted_at IS NULL AND w.deleted_at IS NULL \
               ORDER BY wm.created_at ASC, w.id ASC LIMIT ",
            PACKAGE_SECTION_LIMIT,
        );
    scope
        .fetch_all(sql)
        .await?
        .iter()
        .map(|row| {
            let role =
                row.text(3)?
                    .parse::<WorkspaceRole>()
                    .map_err(|error| StoreError::Corrupt {
                        column: "role",
                        reason: error.to_string(),
                    })?;
            Ok(PersonalDataWorkspace {
                id: row.id(0)?,
                org_id: row.id(1)?,
                name: row.text(2)?,
                role,
                joined_at: row.time(4)?,
            })
        })
        .collect()
}
