//! The sessions, personal API tokens and links of shared boards a request was found
//! to stand for, kept for the requests that come after ([`crate::app::stamped`]).
//!
//! A session and a token are kept with the stamp of their account's credentials, a
//! link with that of who may see what in its organization and of the account whose
//! own space it is in. Only what opens something is kept; keys are SHA-256 digests,
//! and [`std::fmt::Debug`] says nothing of them, so no credential reaches a log.

use std::fmt;

use fvoci_model::Session;
use fvoci_store::{LiveApiToken, ReadSet, SharedContainer, Stamp, Store};
use sha2::{Digest as _, Sha256};

use crate::app::stamped::{Limits, MaxAge, Reuse, Stamped};

/// The caches of [`super::Authenticator`], shared by its clones: 8 MiB of the 32 MiB
/// the caches of a server hold at most.
pub(super) struct AuthCache {
    sessions: Stamped<String, Session>,
    api_tokens: Stamped<String, LiveApiToken>,
    shared: Stamped<[u8; 32], SharedContainer>,
    /// The greatest age of these reads, and of the server's other caches
    /// ([`crate::app::stamped`]).
    max_age: MaxAge,
}

impl Default for AuthCache {
    fn default() -> Self {
        let max_age = MaxAge::default();
        Self {
            sessions: Stamped::new(
                Limits {
                    entries: 16_384,
                    bytes: 4 << 20,
                },
                max_age.clone(),
            ),
            api_tokens: Stamped::new(
                Limits {
                    entries: 8_192,
                    bytes: 2 << 20,
                },
                max_age.clone(),
            ),
            shared: Stamped::new(
                Limits {
                    entries: 8_192,
                    bytes: 2 << 20,
                },
                max_age.clone(),
            ),
            max_age,
        }
    }
}

impl fmt::Debug for AuthCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthCache").finish_non_exhaustive()
    }
}

impl AuthCache {
    /// The greatest age of this server's cached reads, which its other caches share.
    pub(super) fn max_age(&self) -> &MaxAge {
        &self.max_age
    }

    /// The session kept under `digest`, if `reuse` allows and it is current.
    pub(super) fn session(&self, store: &Store, reuse: Reuse, digest: &str) -> Option<Session> {
        reuse
            .allows()
            .then(|| self.sessions.get(store, digest))
            .flatten()
    }

    /// Keeps the session read after `fence`, if `reuse` allows and the store stamps it.
    pub(super) fn keep_session(
        &self,
        store: &Store,
        reuse: Reuse,
        fence: fvoci_store::Fence,
        digest: String,
        session: &Session,
    ) {
        let Some(stamp) = stamp_of(store, reuse, fence, &session.user_id) else {
            return;
        };
        let heap = digest.len()
            + session.id.len()
            + session.user_id.len()
            + session.user_agent.len()
            + session.login.as_ref().map_or(0, |login| {
                login.provider_id.len()
                    + login.org_id.len()
                    + login.issuer.len()
                    + login.subject.as_ref().map_or(0, String::len)
            });
        self.sessions
            .insert(store, digest, session.clone(), stamp, heap);
    }

    /// Moves the kept session's last use on to `at`: what the store wrote, which moves
    /// no revision ([`fvoci_store::Store::touch_session`]).
    pub(super) fn session_used(&self, digest: &str, at: i64) {
        self.sessions.update(digest, |session| {
            session.last_used_at = session.last_used_at.max(at);
        });
    }

    /// The token kept under `digest`, if `reuse` allows and it is current.
    pub(super) fn api_token(
        &self,
        store: &Store,
        reuse: Reuse,
        digest: &str,
    ) -> Option<LiveApiToken> {
        reuse
            .allows()
            .then(|| self.api_tokens.get(store, digest))
            .flatten()
    }

    /// Keeps the token read after `fence`, if `reuse` allows and the store stamps it.
    pub(super) fn keep_api_token(
        &self,
        store: &Store,
        reuse: Reuse,
        fence: fvoci_store::Fence,
        digest: String,
        token: &LiveApiToken,
    ) {
        let Some(stamp) = stamp_of(store, reuse, fence, &token.user_id) else {
            return;
        };
        let heap = digest.len()
            + token.id.len()
            + token.user_id.len()
            + token.name.len()
            + token.origin_provider_id.as_ref().map_or(0, String::len);
        self.api_tokens
            .insert(store, digest, token.clone(), stamp, heap);
    }

    /// Moves the kept token's last use on to `at` (`Store::record_api_token_use`).
    pub(super) fn api_token_used(&self, digest: &str, at: i64) {
        self.api_tokens.update(digest, |token| {
            token.last_used_at = Some(token.last_used_at.map_or(at, |last| last.max(at)));
        });
    }

    /// The board or wiki kept for the link of `container_id` and `read_token`.
    pub(super) fn shared(
        &self,
        store: &Store,
        reuse: Reuse,
        container_id: &str,
        read_token: &str,
    ) -> Option<SharedContainer> {
        if !reuse.allows() {
            return None;
        }
        self.shared
            .get(store, &shared_token_digest(container_id, read_token))
    }

    /// Keeps what the link opens, read after `fence`: current while nothing changes who
    /// may see what in its organization, nor the account whose own space it is in.
    pub(super) fn keep_shared(
        &self,
        store: &Store,
        reuse: Reuse,
        fence: fvoci_store::Fence,
        (container_id, read_token): (&str, &str),
        shared: &SharedContainer,
    ) {
        if !reuse.allows() {
            return;
        }
        let reads = ReadSet {
            access: Some(&shared.org_id),
            account: (!shared.owner_id.is_empty()).then_some(shared.owner_id.as_str()),
            boards: None,
        };
        let Some(stamp) = store.stamp(fence, reads) else {
            return;
        };
        let heap = shared.org_id.len() + shared.owner_id.len();
        self.shared.insert(
            store,
            shared_token_digest(container_id, read_token),
            shared.clone(),
            stamp,
            heap,
        );
    }
}

/// The stamp of the credentials of `account` read after `fence`, where `reuse` allows.
fn stamp_of(
    store: &Store,
    reuse: Reuse,
    fence: fvoci_store::Fence,
    account: &str,
) -> Option<Stamp> {
    if !reuse.allows() {
        return None;
    }
    store.stamp(
        fence,
        ReadSet {
            account: Some(account),
            ..ReadSet::default()
        },
    )
}

/// Length-prefixed SHA-256 digest of `(container_id, read_token)` so raw read tokens are
/// never stored in cache keys or diagnostics and distinct pairs cannot collide by framing.
fn shared_token_digest(container_id: &str, read_token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    let container_len = u64::try_from(container_id.len()).unwrap_or(u64::MAX);
    hasher.update(container_len.to_le_bytes());
    hasher.update(container_id.as_bytes());
    let token_len = u64::try_from(read_token.len()).unwrap_or(u64::MAX);
    hasher.update(token_len.to_le_bytes());
    hasher.update(read_token.as_bytes());
    hasher.finalize().into()
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AuthCache>();
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_token_digest_is_domain_separated_and_debug_is_redacted() {
        assert_ne!(
            shared_token_digest("ab", "c"),
            shared_token_digest("a", "bc"),
            "length prefix prevents concatenation ambiguity"
        );
        assert_eq!(
            shared_token_digest("board-1", "secret-token"),
            shared_token_digest("board-1", "secret-token"),
            "digest is deterministic"
        );
        let cache = AuthCache::default();
        let debug = format!("{cache:?}");
        assert_eq!(debug, "AuthCache { .. }", "cache debug hides internal keys");
    }
}
