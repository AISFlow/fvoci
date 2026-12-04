//! Types for pending registrations (`signups`).

use fvoci_model::{PersonName, User};

use crate::db::{FromRow, Row};
use crate::error::StoreError;

/// A registration whose email address is not confirmed yet.
#[derive(Clone, PartialEq, Eq)]
pub struct Signup {
    /// The account's identifier once it is confirmed.
    pub id: String,
    /// The login name the account will have.
    pub username: String,
    /// The address to be confirmed.
    pub email: String,
    /// The name the person wrote to be shown by (`PersonName::custom_name`); empty for
    /// none.
    pub custom_name: String,
    /// An Argon2id PHC string.
    pub password_hash: String,
    /// The language tag of the screen it was made from, for its mail.
    pub language: String,
    /// What it starts once it is confirmed.
    pub start: SignupStart,
    /// The digest of the secret kept by the cookie of the browser it was made from;
    /// empty for one made before browsers were told apart.
    pub browser_hash: String,
    /// When it was made.
    pub created_at: i64,
    /// When it ends unconfirmed, and is removed.
    pub expires_at: i64,
    /// Terms of service version accepted when registering, if any.
    pub terms_version: Option<String>,
    /// Privacy policy version accepted when registering, if any.
    pub privacy_version: Option<String>,
    /// When consent was recorded on signup, if any.
    pub consented_at: Option<i64>,
    /// Whether 14+ age confirmation was explicitly asserted on signup.
    pub age_confirmed: bool,
}

impl std::fmt::Debug for Signup {
    /// Leaves out the address and the password hash.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signup")
            .field("id", &self.id)
            .field("start", &self.start)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl Signup {
    /// The account it becomes, not stored yet.
    #[must_use]
    pub fn to_account(&self) -> User {
        User {
            id: self.id.clone(),
            username: self.username.clone(),
            email: self.email.clone(),
            name: PersonName {
                custom_name: self.custom_name.clone(),
                ..PersonName::default()
            },
            password_hash: self.password_hash.clone(),
            terms_version: self.terms_version.clone(),
            terms_accepted_at: self.terms_version.as_ref().and(self.consented_at),
            privacy_version: self.privacy_version.clone(),
            privacy_accepted_at: self.privacy_version.as_ref().and(self.consented_at),
            age_confirmed_at: self.age_confirmed.then_some(self.consented_at).flatten(),
            ..User::default()
        }
    }
}

/// What a registration starts once it is confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignupStart {
    /// An organization of this name, with its first workspace of the same name.
    Organization(String),
    /// Nothing besides the account's own space: a registration of its own that names
    /// no organization. Stored as one whose organization has the empty name, which no
    /// organization has.
    Alone,
    /// The link of an invitation it was made by, which counts it as a use: in what it
    /// lets in once the registration is confirmed, and given back if it is not.
    Invitation {
        /// The link.
        id: String,
        /// Its organization.
        org_id: String,
    },
}

/// How a registration is found to be confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Proof<'a> {
    /// By the digest of the link of its mail, while the link is live.
    Link(&'a str),
    /// By the server's operator, by its user name, in any letter case.
    Operator(&'a str),
    /// By the server's operator, bound directly to the pending signup's exact identifier.
    OperatorSignupId(&'a str),
}

/// What a login names a registration by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignupLookup<'a> {
    /// Its user name, in any letter case.
    Username(&'a str),
    /// Its address, in any letter case.
    Email(&'a str),
}

/// A confirmed registration: the account it became, and where it was let in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    /// The account, as it was stored.
    pub user: User,
    /// The organization it started or joined; its own space if it did neither.
    pub org_id: String,
    /// The workspace the account first sees.
    pub workspace_id: String,
    /// For a guest's link: the board it was let onto.
    pub container_id: Option<String>,
    /// What the account was let into.
    pub start: Started,
}

/// What a confirmed registration's account was let into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// The organization it started, which it administers.
    Organization,
    /// Its own space alone.
    Alone,
    /// The organization of the link it was made by.
    Invited,
}

impl FromRow for Signup {
    fn from_row(row: &Row) -> Result<Self, StoreError> {
        Ok(Signup {
            id: row.id(0)?,
            username: row.text(1)?,
            email: row.text(2)?,
            custom_name: row.text(3)?,
            password_hash: row.text(4)?,
            language: row.text(5)?,
            start: match row.id(9)? {
                invitation_id if invitation_id.is_empty() => match row.text(6)? {
                    name if name.is_empty() => SignupStart::Alone,
                    name => SignupStart::Organization(name),
                },
                invitation_id => SignupStart::Invitation {
                    id: invitation_id,
                    org_id: row.id(10)?,
                },
            },
            browser_hash: row.opt_text(11)?.unwrap_or_default(),
            created_at: row.time(7)?,
            expires_at: row.time(8)?,
            terms_version: row.opt_text(12)?,
            privacy_version: row.opt_text(13)?,
            consented_at: row.opt_time(14)?,
            age_confirmed: row.bool(15)?,
        })
    }
}
