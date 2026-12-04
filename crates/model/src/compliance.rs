//! Compliance and operator administration wire types (Korean PIPA legal registers,
//! subject rights packages, consent records, and operator actions).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api_token::ApiTokenScope;
use crate::auth::AuthParamError;
use crate::organization::{OrgRole, WorkspaceRole};
use crate::person_name::PersonName;
use crate::refusal::RefusalReason;

/// Maximum length in Unicode scalar values of an operator action `reason`.
pub const OPERATOR_REASON_MAX_CHARS: usize = 500;

/// Maximum length in Unicode scalar values of an operator audit inspection `note`.
pub const OPERATOR_NOTE_MAX_CHARS: usize = 500;

/// Maximum length in Unicode scalar values of a policy version string (`termsVersion` /
/// `privacyVersion`).
pub const POLICY_VERSION_MAX_CHARS: usize = 64;

/// Maximum length in Unicode scalar values of an operator user search query.
pub const OPERATOR_SEARCH_QUERY_MAX_CHARS: usize = 254;

/// Default page size for legal register listings.
pub const OPERATOR_REGISTER_DEFAULT_LIMIT: u32 = 50;

/// Maximum page size for legal register listings.
pub const OPERATOR_REGISTER_MAX_LIMIT: u32 = 200;

/// Maximum results returned by an operator user search.
pub const OPERATOR_SEARCH_MAX_RESULTS: u32 = 50;

/// Validates an operator `reason` field: trimmed non-empty, at most
/// [`OPERATOR_REASON_MAX_CHARS`] characters, and free of control characters.
///
/// # Errors
///
/// Returns an [`AuthParamError`] for `reason` when blank, too long, or containing
/// control characters.
pub fn operator_reason(raw: &str) -> Result<String, AuthParamError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AuthParamError::new(
            "reason",
            RefusalReason::Required,
            "reason is required",
        ));
    }
    if trimmed.chars().count() > OPERATOR_REASON_MAX_CHARS {
        return Err(AuthParamError::new(
            "reason",
            RefusalReason::TooLong,
            format!("reason must be at most {OPERATOR_REASON_MAX_CHARS} characters"),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(AuthParamError::new(
            "reason",
            RefusalReason::InvalidCharacters,
            "reason must not contain control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

/// Validates an optional operator audit inspection `note`: trimmed, at most
/// [`OPERATOR_NOTE_MAX_CHARS`] characters, and free of control characters.
///
/// # Errors
///
/// Returns an [`AuthParamError`] for `note` when too long or containing control
/// characters.
pub fn operator_note(raw: &str) -> Result<String, AuthParamError> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > OPERATOR_NOTE_MAX_CHARS {
        return Err(AuthParamError::new(
            "note",
            RefusalReason::TooLong,
            format!("note must be at most {OPERATOR_NOTE_MAX_CHARS} characters"),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(AuthParamError::new(
            "note",
            RefusalReason::InvalidCharacters,
            "note must not contain control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

/// Validates a policy version string (`termsVersion` or `privacyVersion`): trimmed, at
/// most [`POLICY_VERSION_MAX_CHARS`] characters, and free of control characters. Empty
/// clears the active policy version.
///
/// # Errors
///
/// Returns an [`AuthParamError`] for `field` when too long or containing control
/// characters.
pub fn policy_version(field: &'static str, raw: &str) -> Result<String, AuthParamError> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > POLICY_VERSION_MAX_CHARS {
        return Err(AuthParamError::new(
            field,
            RefusalReason::TooLong,
            format!("{field} must be at most {POLICY_VERSION_MAX_CHARS} characters"),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(AuthParamError::new(
            field,
            RefusalReason::InvalidCharacters,
            format!("{field} must not contain control characters"),
        ));
    }
    Ok(trimmed.to_owned())
}

/// Validates an operator user search query: trimmed non-empty, at most
/// [`OPERATOR_SEARCH_QUERY_MAX_CHARS`] characters, and free of control characters.
///
/// # Errors
///
/// Returns an [`AuthParamError`] for `query` when blank, too long, or containing control
/// characters.
pub fn operator_search_query(raw: &str) -> Result<String, AuthParamError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AuthParamError::new(
            "query",
            RefusalReason::Required,
            "query is required",
        ));
    }
    if trimmed.chars().count() > OPERATOR_SEARCH_QUERY_MAX_CHARS {
        return Err(AuthParamError::new(
            "query",
            RefusalReason::TooLong,
            format!("query must be at most {OPERATOR_SEARCH_QUERY_MAX_CHARS} characters"),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(AuthParamError::new(
            "query",
            RefusalReason::InvalidCharacters,
            "query must not contain control characters",
        ));
    }
    Ok(trimmed.to_owned())
}

/// Error returned when parsing a compliance enum value from storage or input fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {kind} value: {value}")]
pub struct ParseComplianceValueError {
    kind: &'static str,
    value: String,
}

impl ParseComplianceValueError {
    fn new(kind: &'static str, value: &str) -> Self {
        Self {
            kind,
            value: value.to_owned(),
        }
    }
}

/// How a user's consent record was collected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConsentSource {
    /// Collected during self-registration.
    Signup,
    /// Collected when creating an account while accepting an invitation.
    InviteAccept,
    /// Collected through explicit re-consent (`POST /users/me/consent`).
    Reconsent,
}

impl ConsentSource {
    /// Canonical storage and wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Signup => "signup",
            Self::InviteAccept => "invite_accept",
            Self::Reconsent => "reconsent",
        }
    }
}

impl FromStr for ConsentSource {
    type Err = ParseComplianceValueError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "signup" => Ok(Self::Signup),
            "invite_accept" => Ok(Self::InviteAccept),
            "reconsent" => Ok(Self::Reconsent),
            other => Err(ParseComplianceValueError::new("consent source", other)),
        }
    }
}

/// Channel through which an operator action was invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OperatorAuditChannel {
    /// Authenticated administrator over `/api/v1/operator/*` with recent password confirmation.
    WebAdmin,
    /// Local Unix administration socket command.
    UnixSocket,
}

impl OperatorAuditChannel {
    /// Canonical storage and wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WebAdmin => "web_admin",
            Self::UnixSocket => "unix_socket",
        }
    }
}

impl FromStr for OperatorAuditChannel {
    type Err = ParseComplianceValueError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "web_admin" => Ok(Self::WebAdmin),
            "unix_socket" => Ok(Self::UnixSocket),
            other => Err(ParseComplianceValueError::new(
                "operator audit channel",
                other,
            )),
        }
    }
}

/// Outcome of an operator action recorded in `operator_audit_log`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OperatorAuditOutcome {
    /// The operation completed successfully.
    Succeeded,
    /// The operation was refused by authorization, validation, or policy checks.
    Refused,
    /// The operation failed due to an internal or dependency error.
    Failed,
}

impl OperatorAuditOutcome {
    /// Canonical storage and wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }
}

impl FromStr for OperatorAuditOutcome {
    type Err = ParseComplianceValueError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "succeeded" => Ok(Self::Succeeded),
            "refused" => Ok(Self::Refused),
            "failed" => Ok(Self::Failed),
            other => Err(ParseComplianceValueError::new(
                "operator audit outcome",
                other,
            )),
        }
    }
}

/// Channel through which instance administrator privileges were granted or revoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AdminPrivilegeChannel {
    /// First-user instance bootstrap.
    Bootstrap,
    /// Instance administrator web API (`PUT /users/{userId}/admin`).
    WebAdmin,
    /// Local Unix administration socket (`make_admin`).
    UnixSocket,
    /// Automatic privilege revocation during administrator account erasure.
    Erasure,
}

impl AdminPrivilegeChannel {
    /// Canonical storage and wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bootstrap => "bootstrap",
            Self::WebAdmin => "web_admin",
            Self::UnixSocket => "unix_socket",
            Self::Erasure => "erasure",
        }
    }
}

impl FromStr for AdminPrivilegeChannel {
    type Err = ParseComplianceValueError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "bootstrap" => Ok(Self::Bootstrap),
            "web_admin" => Ok(Self::WebAdmin),
            "unix_socket" => Ok(Self::UnixSocket),
            "erasure" => Ok(Self::Erasure),
            other => Err(ParseComplianceValueError::new(
                "admin privilege channel",
                other,
            )),
        }
    }
}

/// Kind of personal data destruction event recorded in `privacy_destruction_log`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyDestructionKind {
    /// Scheduled erasure after the 30-day account deletion grace period expired.
    AccountErasedGrace,
    /// Immediate account erasure triggered by an operator.
    AccountErasedOperator,
    /// Cleanup of an unconfirmed registration whose expiration passed.
    ExpiredSignupPurged,
}

impl PrivacyDestructionKind {
    /// Canonical storage and wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AccountErasedGrace => "account_erased_grace",
            Self::AccountErasedOperator => "account_erased_operator",
            Self::ExpiredSignupPurged => "expired_signup_purged",
        }
    }
}

impl FromStr for PrivacyDestructionKind {
    type Err = ParseComplianceValueError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "account_erased_grace" => Ok(Self::AccountErasedGrace),
            "account_erased_operator" => Ok(Self::AccountErasedOperator),
            "expired_signup_purged" => Ok(Self::ExpiredSignupPurged),
            other => Err(ParseComplianceValueError::new(
                "privacy destruction kind",
                other,
            )),
        }
    }
}

/// Channel through which a personal data destruction event occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyDestructionChannel {
    /// Automated background housekeeping.
    Housekeeping,
    /// SaaS operator web API.
    WebAdmin,
    /// Local Unix administration socket.
    UnixSocket,
}

impl PrivacyDestructionChannel {
    /// Canonical storage and wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Housekeeping => "housekeeping",
            Self::WebAdmin => "web_admin",
            Self::UnixSocket => "unix_socket",
        }
    }
}

impl FromStr for PrivacyDestructionChannel {
    type Err = ParseComplianceValueError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "housekeeping" => Ok(Self::Housekeeping),
            "web_admin" => Ok(Self::WebAdmin),
            "unix_socket" => Ok(Self::UnixSocket),
            other => Err(ParseComplianceValueError::new(
                "privacy destruction channel",
                other,
            )),
        }
    }
}

/// Request to record re-consent to the currently active terms of service and privacy policy.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ReconsentRequest {
    /// Whether the user agrees to the currently active terms of service.
    pub accepted_terms: bool,
    /// Whether the user agrees to the currently active privacy policy.
    pub accepted_privacy: bool,
    /// Whether the user confirms being at least 14 years old.
    pub confirmed_age: bool,
}

/// A recorded consent event in `user_consent_log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConsentRecord {
    /// Identifier of the consent record.
    pub id: String,
    /// Terms of service version accepted at the time; empty if unversioned.
    pub terms_version: String,
    /// Privacy policy version accepted at the time; empty if unversioned.
    pub privacy_version: String,
    /// Whether the 14+ age confirmation was recorded.
    pub age_confirmed: bool,
    /// How the consent was collected.
    pub source: ConsentSource,
    /// When the consent was recorded, in milliseconds since the Unix epoch.
    pub created_at: i64,
}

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
}

/// Active instance-level policy versions stored in `instance`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorPolicies {
    /// Active terms of service version tag; empty if unversioned.
    pub terms_version: String,
    /// Active privacy policy version tag; empty if unversioned.
    pub privacy_version: String,
    /// When policy versions were last updated, in milliseconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_updated_at: Option<i64>,
}

/// Request to update active instance-level policy versions.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorPoliciesRequest {
    /// New terms of service version tag (max 64 chars; empty clears it).
    pub terms_version: String,
    /// New privacy policy version tag (max 64 chars; empty clears it).
    pub privacy_version: String,
    /// Mandatory operator reason recorded in `operator_audit_log` (1-500 chars).
    pub reason: String,
}

/// SaaS operator compliance overview (metadata counts and policy versions only; excludes
/// personal spaces and customer content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorOverview {
    /// Active, non-deleted accounts.
    pub active_user_count: i64,
    /// Active accounts currently under processing suspension.
    pub suspended_user_count: i64,
    /// Accounts awaiting end of grace period before erasure.
    pub pending_deletion_user_count: i64,
    /// Active shared organizations (excludes system and personal spaces).
    pub shared_organization_count: i64,
    /// Entries in `operator_audit_log` awaiting monthly inspection sign-off.
    pub uninspected_audit_count: i64,
    /// Most recent audit inspection timestamp, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_audit_inspected_at: Option<i64>,
    /// Active terms of service version tag; empty if unversioned.
    pub terms_version: String,
    /// Active privacy policy version tag; empty if unversioned.
    pub privacy_version: String,
    /// When policy versions were last updated, if ever.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_updated_at: Option<i64>,
}

/// Request carrying a mandatory operator reason (1-500 chars after trimming).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorReasonRequest {
    /// Mandatory operator reason recorded in `operator_audit_log` (1-500 chars).
    pub reason: String,
}

/// Request to search data subject accounts via `POST /api/v1/operator/users/search`.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorUserSearchRequest {
    /// Account identifier, username, email address, or display name substring (1-254 chars).
    pub query: String,
    /// Mandatory operator reason recorded in `operator_audit_log` (1-500 chars).
    pub reason: String,
}

impl fmt::Debug for OperatorUserSearchRequest {
    /// Redacts the search query to keep PII out of debug logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorUserSearchRequest")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

/// Shared organization membership summary shown in operator user search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorUserOrganization {
    /// Shared organization identifier.
    pub org_id: String,
    /// Shared organization name.
    pub name: String,
    /// Role in the shared organization.
    pub role: OrgRole,
}

/// Account metadata summary returned by operator user search (never exposes personal
/// spaces, diaries, or customer workspace content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorUserSummary {
    /// Account identifier.
    pub id: String,
    /// Login name.
    pub username: String,
    /// Email address.
    pub email: String,
    /// Display name.
    pub display_name: String,
    /// Whether the account administers the instance.
    pub is_admin: bool,
    /// When the email address was verified, if verified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email_verified_at: Option<i64>,
    /// Account creation timestamp in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// When the account was deactivated or scheduled for deletion, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<i64>,
    /// When scheduled account deletion becomes eligible for erasure, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delete_after: Option<i64>,
    /// When processing was suspended under PIPA Article 37, if currently suspended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_suspended_at: Option<i64>,
    /// Reason recorded when processing was suspended, if currently suspended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_suspended_reason: Option<String>,
    /// Accepted terms of service version, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms_version: Option<String>,
    /// Accepted privacy policy version, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy_version: Option<String>,
    /// Shared organizations the account belongs to (excludes personal spaces).
    pub shared_organizations: Vec<OperatorUserOrganization>,
}

/// Response of `POST /api/v1/operator/users/search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorUserSearchResponse {
    /// Matching non-erased accounts with shared organization memberships only.
    pub users: Vec<OperatorUserSummary>,
}

/// Request to suspend or resume personal data processing for an account (PIPA Article 37).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorSuspensionRequest {
    /// `true` to suspend processing and end active sessions/WebSockets; `false` to resume.
    pub suspended: bool,
    /// Mandatory operator reason recorded in `operator_audit_log` (1-500 chars).
    pub reason: String,
}

/// Resulting processing suspension state of an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorSuspensionResult {
    /// Target account identifier.
    pub user_id: String,
    /// When processing was suspended, or omitted when active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_suspended_at: Option<i64>,
    /// Reason recorded for suspension, or omitted when active.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processing_suspended_reason: Option<String>,
}

/// Entry from the `operator_audit_log` legal register (2-year retention).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorAuditEntry {
    /// Record identifier.
    pub id: String,
    /// Operator account identifier, if performed over `web_admin`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_user_id: Option<String>,
    /// Channel used to perform the action.
    pub actor_channel: OperatorAuditChannel,
    /// Client IP address recorded for the action; empty on Unix socket.
    pub client_ip: String,
    /// Client `User-Agent` recorded for the action; empty on Unix socket.
    pub user_agent: String,
    /// Action name.
    pub action: String,
    /// Target data subject account identifier, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_user_id: Option<String>,
    /// Target shared organization identifier, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_org_id: Option<String>,
    /// Recorded operator reason.
    pub reason: String,
    /// Outcome of the action.
    pub outcome: OperatorAuditOutcome,
    /// Non-PII structured detail object.
    pub detail: Value,
    /// When the entry was recorded, in milliseconds since the Unix epoch.
    pub created_at: i64,
    /// When this entry was signed off during monthly inspection, if inspected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspected_at: Option<i64>,
    /// Operator who signed off the inspection, if inspected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspected_by: Option<String>,
}

/// One page of `operator_audit_log` entries, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorAuditPage {
    /// Entries in descending `(createdAt, id)` order.
    pub entries: Vec<OperatorAuditEntry>,
    /// Cursor identifier to pass as `before` for the next page, if more entries remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_before: Option<String>,
}

/// Request to sign off monthly inspection of `operator_audit_log` entries up to `upToId`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorAuditInspectRequest {
    /// Identifier of the newest uninspected audit entry covered by this sign-off.
    pub up_to_id: String,
    /// Optional inspection note recorded in the resulting audit sign-off entry (max 500 chars).
    pub note: String,
}

/// Result of an `operator_audit_log` inspection sign-off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OperatorAuditInspectResult {
    /// Number of previously uninspected entries marked inspected.
    pub inspected_count: u64,
    /// Timestamp recorded on the inspected entries, in milliseconds since the Unix epoch.
    pub inspected_at: i64,
}

/// Entry from the `admin_privilege_log` legal register (3-year retention).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminPrivilegeEntry {
    /// Record identifier.
    pub id: String,
    /// Actor account identifier, if performed by an administrator account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_user_id: Option<String>,
    /// Channel through which the privilege changed.
    pub actor_channel: AdminPrivilegeChannel,
    /// Target account identifier whose privilege changed.
    pub target_user_id: String,
    /// `true` if administrator privilege was granted; `false` if revoked.
    pub granted: bool,
    /// Recorded reason for the privilege change.
    pub reason: String,
    /// Client IP address, if performed over HTTP.
    pub client_ip: String,
    /// When the change occurred, in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// One page of `admin_privilege_log` entries, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminPrivilegePage {
    /// Entries in descending `(createdAt, id)` order.
    pub entries: Vec<AdminPrivilegeEntry>,
    /// Cursor identifier to pass as `before` for the next page, if more entries remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_before: Option<String>,
}

/// Entry from the `privacy_destruction_log` legal register (3-year retention, 0% PII).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyDestructionEntry {
    /// Record identifier.
    pub id: String,
    /// Irreversible reference digest (`sha256:<hex>`), never raw email, username, or user ID.
    pub subject_ref: String,
    /// Destruction trigger kind.
    pub kind: PrivacyDestructionKind,
    /// Channel through which destruction occurred.
    pub actor_channel: PrivacyDestructionChannel,
    /// Operator account identifier, if triggered via `web_admin`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_user_id: Option<String>,
    /// Recorded reason for destruction.
    pub reason: String,
    /// Counts and categories of destroyed items without personal data.
    pub destroyed_items: Value,
    /// When destruction occurred, in milliseconds since the Unix epoch.
    pub created_at: i64,
}

/// One page of `privacy_destruction_log` entries, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyDestructionPage {
    /// Entries in descending `(createdAt, id)` order.
    pub entries: Vec<PrivacyDestructionEntry>,
    /// Cursor identifier to pass as `before` for the next page, if more entries remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_before: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_reason_trims_and_enforces_bounds() {
        assert_eq!(
            operator_reason("  PIPA Art. 35 request #12  ").expect("valid reason"),
            "PIPA Art. 35 request #12"
        );
        assert_eq!(
            operator_reason("   ").expect_err("blank").reason(),
            RefusalReason::Required
        );
        let too_long = "가".repeat(OPERATOR_REASON_MAX_CHARS + 1);
        assert_eq!(
            operator_reason(&too_long).expect_err("too long").reason(),
            RefusalReason::TooLong
        );
        assert_eq!(
            operator_reason("bad\0reason")
                .expect_err("control char")
                .reason(),
            RefusalReason::InvalidCharacters
        );
    }

    #[test]
    fn compliance_enums_round_trip() {
        for source in [
            ConsentSource::Signup,
            ConsentSource::InviteAccept,
            ConsentSource::Reconsent,
        ] {
            assert_eq!(source.as_str().parse::<ConsentSource>(), Ok(source));
        }
        for channel in [
            OperatorAuditChannel::WebAdmin,
            OperatorAuditChannel::UnixSocket,
        ] {
            assert_eq!(
                channel.as_str().parse::<OperatorAuditChannel>(),
                Ok(channel)
            );
        }
        for outcome in [
            OperatorAuditOutcome::Succeeded,
            OperatorAuditOutcome::Refused,
            OperatorAuditOutcome::Failed,
        ] {
            assert_eq!(
                outcome.as_str().parse::<OperatorAuditOutcome>(),
                Ok(outcome)
            );
        }
        for channel in [
            AdminPrivilegeChannel::Bootstrap,
            AdminPrivilegeChannel::WebAdmin,
            AdminPrivilegeChannel::UnixSocket,
            AdminPrivilegeChannel::Erasure,
        ] {
            assert_eq!(
                channel.as_str().parse::<AdminPrivilegeChannel>(),
                Ok(channel)
            );
        }
        for kind in [
            PrivacyDestructionKind::AccountErasedGrace,
            PrivacyDestructionKind::AccountErasedOperator,
            PrivacyDestructionKind::ExpiredSignupPurged,
        ] {
            assert_eq!(kind.as_str().parse::<PrivacyDestructionKind>(), Ok(kind));
        }
        for channel in [
            PrivacyDestructionChannel::Housekeeping,
            PrivacyDestructionChannel::WebAdmin,
            PrivacyDestructionChannel::UnixSocket,
        ] {
            assert_eq!(
                channel.as_str().parse::<PrivacyDestructionChannel>(),
                Ok(channel)
            );
        }
    }
}
