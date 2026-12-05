//! What a personal data package holds (PIPA Article 35, and the portability it gives):
//! the account, its identities, sessions, tokens, consents and places, and where its
//! data came from (Article 20). Never credentials, password hashes, personal spaces,
//! diaries, or the content of an organization's workspaces.

use serde::{Deserialize, Serialize};

use crate::api_token::ApiTokenScope;
use crate::collection_source::CollectionNotice;
use crate::compliance::ConsentRecord;
use crate::organization::{OrgRole, WorkspaceRole};
use crate::person_name::PersonName;

/// Account metadata inside a personal data disclosure/portability package (never includes
/// credentials, password hashes, or customer workspace content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataAccount {
    /// Account identifier.
    pub id: String,
    /// Login name.
    pub username: String,
    /// Email address; empty if none.
    pub email: String,
    /// When the email address was verified, in milliseconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email_verified_at: Option<i64>,
    /// Display name shown to others.
    pub display_name: String,
    /// Structured person name fields.
    #[serde(flatten)]
    pub name: PersonName,
    /// Whether the account administers the instance.
    pub is_admin: bool,
    /// Account creation timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// Last modification timestamp in milliseconds since the Unix epoch.
    pub updated_at: i64,
    /// When the account was deactivated or scheduled for deletion, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<i64>,
    /// When the grace period ends for scheduled deletion, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delete_after: Option<i64>,
    /// Version of terms of service accepted, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms_version: Option<String>,
    /// When terms of service were accepted, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms_accepted_at: Option<i64>,
    /// Version of privacy policy accepted, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy_version: Option<String>,
    /// When the privacy policy was accepted, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy_accepted_at: Option<i64>,
    /// When 14+ age confirmation was recorded, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_confirmed_at: Option<i64>,
    /// When processing was suspended under PIPA Article 37, if currently suspended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_suspended_at: Option<i64>,
}

/// Connected OpenID Connect identity metadata in a personal data package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataIdentity {
    /// Provider issuer URL.
    pub issuer: String,
    /// Subject identifier from the provider.
    pub subject: String,
    /// Email address associated with the identity.
    pub email: String,
    /// When the identity was linked, in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// Active session metadata in a personal data package (excludes token hashes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataSession {
    /// Session identifier.
    pub id: String,
    /// Client `User-Agent` recorded when the session was created.
    pub user_agent: String,
    /// When the session was created, in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// When the session was last seen in use, in milliseconds since the Unix epoch.
    pub last_used_at: i64,
    /// Absolute session expiration time, in milliseconds since the Unix epoch.
    pub expires_at: i64,
    /// Organization identifier of the OIDC login provider, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_org_id: Option<String>,
    /// Issuer URL of the OIDC login provider, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_issuer: Option<String>,
}

/// Personal API token metadata in a personal data package (excludes token hashes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataApiToken {
    /// Token identifier.
    pub id: String,
    /// Label chosen by the user.
    pub name: String,
    /// Non-secret prefix used to identify the token.
    pub token_prefix: String,
    /// Token access scope.
    pub scope: ApiTokenScope,
    /// When the token was created, in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// When the token was last used, if ever.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
    /// When the token expires, in milliseconds since the Unix epoch.
    pub expires_at: i64,
    /// When the token was revoked, if revoked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<i64>,
}

/// Shared organization membership in a personal data package (excludes personal spaces).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataOrganization {
    /// Shared organization identifier.
    pub id: String,
    /// Shared organization name.
    pub name: String,
    /// Member role in the shared organization.
    pub role: OrgRole,
    /// When membership began, in milliseconds since the Unix epoch.
    pub joined_at: i64,
}

/// Shared workspace membership in a personal data package (excludes personal spaces and
/// diaries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataWorkspace {
    /// Workspace identifier.
    pub id: String,
    /// Owning shared organization identifier.
    pub org_id: String,
    /// Workspace display name.
    pub name: String,
    /// Role in the workspace.
    pub role: WorkspaceRole,
    /// When membership began, in milliseconds since the Unix epoch.
    pub joined_at: i64,
}

/// Personal data disclosure and portability package (PIPA Article 35). Contains account
/// metadata, identities, session metadata, API token metadata, consent history, and shared
/// organization/workspace memberships only. Never exposes personal spaces, diaries, or
/// customer workspace content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonalDataPackage {
    /// Timestamp when this package was generated, in milliseconds since the Unix epoch.
    pub exported_at: i64,
    /// Account metadata and consent/suspension state.
    pub account: PersonalDataAccount,
    /// Linked OpenID Connect identities.
    pub identities: Vec<PersonalDataIdentity>,
    /// Active session metadata without secret hashes.
    pub sessions: Vec<PersonalDataSession>,
    /// Personal API token metadata without secret hashes.
    pub api_tokens: Vec<PersonalDataApiToken>,
    /// Recorded consent and re-consent history, newest first.
    pub consents: Vec<ConsentRecord>,
    /// Shared organizations the account belongs to (excludes personal spaces).
    pub organizations: Vec<PersonalDataOrganization>,
    /// Shared workspaces the account belongs to (excludes personal spaces).
    pub workspaces: Vec<PersonalDataWorkspace>,
    /// Where the account's data came from, and how to have its processing stopped
    /// (PIPA Articles 20 and 37).
    pub collection_notice: CollectionNotice,
}
