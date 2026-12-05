//! The server configuration: a JSON file, `FVOCI_*` environment variables, and a few
//! command-line overrides.
//!
//! A key of the file matches a setting only when it is written exactly as the setting
//! is named. Keys that no setting reads are named, without their values, in a warning
//! when the server starts ([`Configuration::check`]).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, bail};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value};

/// The prefix of the environment variables that override configuration keys.
pub const ENV_PREFIX: &str = "FVOCI_";

/// The `database_kind` the server runs on, and its default: PostgreSQL, 17 to 19.
pub const DATABASE_KIND: &str = "postgres";

/// The default of `max_request_bytes`: 12 MiB. The largest block the model accepts, a
/// title of 16,383 characters and fields of 800,000, takes up to about 3.3 MB as UTF-8,
/// and a card's body up to 8 MiB with it, so every single valid block fits. Requests of
/// the web app that write no body measured below 1 kB.
pub const DEFAULT_MAX_REQUEST_BYTES: u64 = 12 * 1024 * 1024;

pub mod ai;
mod check;
pub mod collab;
mod defaults;
mod environment;
pub mod geo;
mod keys;
pub mod legal;
pub mod mail;
pub mod mail_events;
mod oidc_trust;
mod outbound;
mod redacted;
mod scrapes;
pub mod search;
mod secret_key;
mod security;
mod settings;
pub mod smtp;
mod trusted_proxies;
mod upload_limits;
pub mod wiki;

use environment::{ENV_KEYS, EnvKind, env_value};
pub use legal::{LegalLinks, LegalUrl, NoticeProvision};
pub use scrapes::{MetricsAddress, MetricsHost, MetricsToken};
pub use secret_key::{ENV_ONLY, SECRET_KEY_ENV};
pub use security::SecurityContact;
pub use settings::{OrgCreation, ServerUrl, Settings};
pub use trusted_proxies::TrustedProxies;

use crate::auth::sealed::SecretKey;

/// The keys of an object of the configuration file that no setting reads, by name.
/// Their values are not kept: one may be a secret.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnreadKeys(Vec<String>);

impl<'de> Deserialize<'de> for UnreadKeys {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(UnreadKeysVisitor)
    }
}

/// Reads the keys of a map in order, and passes over their values.
struct UnreadKeysVisitor;

impl<'de> serde::de::Visitor<'de> for UnreadKeysVisitor {
    type Value = UnreadKeys;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the keys of an object")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<UnreadKeys, A::Error> {
        let mut keys = Vec::new();
        while let Some((key, IgnoredAny)) = map.next_entry::<String, IgnoredAny>()? {
            keys.push(key);
        }
        keys.sort_unstable();
        Ok(UnreadKeys(keys))
    }
}

/// The settings of the S3 file backend, the object `file_storage_s3`.
#[derive(Clone, Default, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct S3Config {
    /// The access key; empty to use the environment's credentials.
    pub access_key_id: String,
    /// The secret of the access key; empty with an empty access key.
    pub secret_access_key: String,
    /// The bucket files are stored in.
    pub bucket: String,
    /// A prefix put before every object key.
    pub key_prefix: String,
    /// The region of the bucket.
    pub region: String,
    /// The endpoint host, with port if needed; empty for AWS.
    pub endpoint: String,
    /// Whether to talk to the endpoint over TLS.
    pub https: bool,
    /// Whether to ask for server-side encryption of stored objects.
    pub server_side_encryption: bool,
    /// The request timeout in milliseconds; zero for the default.
    pub timeout_ms: i64,
    /// The keys of the object that no setting reads. Last: it takes what the others
    /// leave.
    #[serde(flatten)]
    #[cfg_attr(test, serde(skip_serializing))]
    pub unread: UnreadKeys,
}

/// The server configuration.
///
/// The name of each setting is its key in the configuration file. `docs/configuration.md`
/// documents every key, and a test holds the two together.
#[derive(Clone, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate key of the configuration file"
)]
pub struct Configuration {
    /// The public URL of the server. Its path is the base path the web app is served under.
    pub server_url: String,
    /// The port to listen on.
    pub port: u16,
    /// The database kind: `postgres`, the one fvoci runs on (PostgreSQL 17 to 19).
    pub database_kind: String,
    /// The database connection: a PostgreSQL URL.
    pub database_connection: String,
    /// Maximum connections in the server's database pool: 20 unless set. At least 1.
    pub database_max_connections: u32,
    /// How many times to try to reach the database at startup.
    pub database_connect_attempts: u32,
    /// How long a server that starts waits for the lock of the server of its database,
    /// which another process holds, before it refuses to start, in seconds.
    pub server_lock_wait_seconds: u64,
    /// Whether to serve HTTPS, with `./cert/cert.pem` and `./cert/key.pem`.
    pub serve_https: bool,
    /// The directory holding the web app: `index.html` and `static/`.
    pub web_app_path: String,
    /// The file backend: `local` or `s3`.
    pub file_storage: String,
    /// The settings of the `s3` file backend.
    pub file_storage_s3: S3Config,
    /// The directory of the `local` file backend.
    pub file_storage_path: String,
    /// The largest accepted upload in bytes: 100 MiB unless set. At least 1, and at most
    /// what an upload in parts carries (`upload_part_bytes` × 10,000).
    pub max_file_bytes: i64,
    /// Cumulative stored file and retained file-version byte ceiling for one organization:
    /// 50 GiB unless set. At least `max_file_bytes`.
    pub max_org_storage_bytes: u64,
    /// Where the Prometheus metrics are served, as `host:port`; empty for none. A
    /// listener of their own, apart from the API's ([`Configuration::metrics_listen_address`]).
    pub metrics_address: String,
    /// The bearer token a scrape of the metrics must send; empty for none. Never
    /// written by `Debug` ([`Configuration::metrics_scrape_token`]).
    pub metrics_token: String,
    /// URLs that receive a POST with every changed block.
    pub block_change_webhooks: Vec<String>,
    /// Further origins whose pages may send requests that change something and open
    /// websocket connections, next to the origin of `server_url`. For development,
    /// where the web app is served by a tool of its own on another port.
    pub allowed_origins: Vec<String>,
    /// How many days a session may go unused before it ends: 1 to 1,000,000.
    pub session_idle_days: u32,
    /// How many days after signing in a session ends, however much it is used: 1 to
    /// 1,000,000.
    pub session_max_days: u32,
    /// Whether to listen on the loopback interface only.
    pub listen_loopback_only: bool,
    /// Whether to serve the administration API on a Unix socket.
    pub serve_admin_socket: bool,
    /// The path of the administration socket.
    pub admin_socket_path: String,
    /// Whether boards and wikis may be shared publicly through a read token.
    pub allow_public_links: bool,
    /// Feature flags handed to the web app.
    pub feature_flags: BTreeMap<String, String>,
    /// How the web app displays other users' names.
    pub name_display: String,
    /// Whether user lists include email addresses.
    pub show_email_addresses: bool,
    /// Whether the providers of the organizations may be reached at addresses that are
    /// not public (loopback, private networks): for an installation whose provider is
    /// on its own network. Off, such a provider is neither stored nor signed in
    /// through.
    pub oidc_allow_private_addresses: bool,
    /// A PEM file of additional certificate authorities trusted by the OIDC client.
    /// Empty to use only the system roots. Loaded when the client starts.
    pub oidc_extra_ca_file: String,
    /// How many days the provider an organization moves away from (another issuer) is
    /// kept, for its people to carry their accounts over to the new one: 0 to 1,000,000.
    /// Zero keeps none. An organization's limit: read through `App::limits`.
    pub oidc_former_provider_days: u32,
    /// The key the server seals what it keeps secret in the database with: the client
    /// secrets of the providers. Read from `FVOCI_SECRET_KEY` only, never from the
    /// file, and never written by `Debug`. Without it no provider can be stored.
    #[serde(skip)]
    pub secret_key: Option<SecretKey>,
    /// Certificates (DER) that the client of the providers trusts besides the
    /// system's. Not a configuration file key: the tests set it for a provider of
    /// their own, as they set `skip_template_init`.
    #[serde(skip)]
    pub oidc_extra_root_certificates: Vec<Vec<u8>>,
    /// Whether the server holds one organization (`first_user_only`) or takes in
    /// several (`open`). `open` needs PostgreSQL, and a database role that the wall
    /// between organizations holds.
    pub org_creation: String,
    /// How often the server pings each websocket, in seconds: 1 to
    /// [`MAX_WEBSOCKET_PING_SECONDS`]. Keeps proxies and CDNs from closing idle
    /// connections, and a page whose timers are stopped within the quiet limit of a
    /// connection.
    pub websocket_ping_seconds: u64,
    /// How many connections may read one shared board by its public link at once:
    /// following its blocks by the link's read token, or visiting it with that token.
    /// One more is not taken, and is not counted among the board's anonymous readers.
    pub public_link_connections_per_container: u32,
    /// How many of a board's connections by its public link may come from one address
    /// (an IPv6 address counted by its /64), within `public_link_connections_per_container`.
    pub public_link_connections_per_address: u32,
    /// Whether the JSON answers of the API are compressed (gzip, brotli or zstd, as the
    /// client's `Accept-Encoding` asks). On unless set: a proxy in front that compresses
    /// itself can have it off.
    pub compress_responses: bool,
    /// The contact URI published in `/.well-known/security.txt` (`mailto:`, `https://`,
    /// or `tel:` per RFC 9116); empty disables the endpoint (404).
    pub security_contact: String,
    /// The largest body, in bytes, of a request to an API route that takes JSON. A
    /// larger one is refused with 413. It does not apply to file uploads, which are
    /// limited to one part (`upload_part_bytes`) as they are read, nor to the parts of
    /// uploads, limited to their size, nor to archive imports, which have no limit on
    /// the request yet.
    pub max_request_bytes: u64,
    /// How many days a deleted board or block stays in the trash, where it can be
    /// restored from, before it is removed for good: 1 to 1,000,000.
    pub trash_retention_days: u32,
    /// The size in bytes of every part of an upload in parts but the last. At least 5 MiB,
    /// the smallest part an S3 multipart upload takes.
    pub upload_part_bytes: u64,
    /// The directory of the server's temporary files: the parts of uploads that are not
    /// complete yet. Empty for `.tmp` under `file_storage_path`. Not the system's temporary
    /// directory, which may be held in memory.
    pub tmp_path: String,
    /// The most bytes all open uploads in parts of the server may hold back at once:
    /// the sum of their declared sizes.
    pub max_pending_upload_bytes: u64,
    /// The largest archive an import takes, in bytes: 256 MiB unless set. At least 1,
    /// and at most what an upload in parts carries (`upload_part_bytes` × 10,000).
    pub max_import_bytes: u64,
    /// How many earlier versions of a comment's body the server keeps: the first one,
    /// with which the comment was posted, and the newest. At least 1.
    pub max_comment_versions: u32,
    /// How many versions of a file the server keeps, the newest: the bytes the file has
    /// and those it had before it was written anew. At least 1.
    pub max_file_versions: u32,
    /// How many exports (`exportContainerArchive`, `exportWorkspaceArchive`) the server runs at
    /// once; a user runs one at a time. An export runs until its archive is sent. At
    /// least 1.
    pub max_concurrent_exports: u32,
    /// How long, in seconds, an export's download may send nothing before it is given
    /// up: its place among the exports and its temporary file are given back, and the
    /// connection is broken. At least 1.
    pub export_stall_seconds: u64,
    /// How many imports (`importArchive`) the server runs at once; a user runs one at a
    /// time. At least 1.
    pub max_concurrent_imports: u32,
    /// The addresses, and address ranges such as `10.0.0.0/8`, of the reverse proxies
    /// in front of the server. A request from one of them is taken to come from the
    /// address the proxy names in `X-Forwarded-For`; that header is believed from
    /// nobody else. Empty if clients reach the server directly.
    pub trusted_proxies: Vec<String>,
    /// How many failed logins in a row an address has for free at one account before it
    /// is made to wait.
    pub login_pair_free_failures: u32,
    /// The wait, in seconds, after the first failed login that is not free. It doubles
    /// with each further failure.
    pub login_pair_base_delay_seconds: u64,
    /// The longest wait of an address at one account, in seconds.
    pub login_pair_max_delay_seconds: u64,
    /// How many failed logins in a row, from anywhere, lock an account.
    pub login_account_max_failures: u32,
    /// How long an account stays locked, in seconds.
    pub login_account_lock_seconds: u64,
    /// How many logins and registrations one address may attempt per minute, one at a
    /// time. Zero for no limit by address, as for a server whose users all come from
    /// one address and no trusted proxy tells them apart.
    pub login_address_attempts_per_minute: u32,
    /// How many passwords are hashed or checked at a time. One hash takes 19 MiB and
    /// some milliseconds of a processor.
    pub password_hash_concurrency: u32,
    /// How many requests may wait for their turn to have a password hashed.
    pub password_hash_queue: u32,
    /// How long a request waits for that turn before it is told to try again, in
    /// seconds.
    pub password_hash_queue_seconds: u64,
    /// The keys of editing a body together and its version limits.
    #[serde(flatten)]
    pub collab: collab::CollabSettings,
    /// SMTP transport settings and the limits of all mail; an empty host disables
    /// outgoing mail unless `mail_transport` names a provider.
    #[serde(flatten)]
    pub smtp: smtp::SmtpSettings,
    /// The way mail leaves (`mail_transport`) and the keys of the providers' APIs.
    #[serde(flatten)]
    pub mail: mail::MailSettings,
    /// What the server learns of its mail after it left (`mail_events_*`,
    /// `mail_soft_bounce_*`).
    #[serde(flatten)]
    pub mail_events: mail_events::MailEventSettings,
    /// The keys `search_*` (the search server of the bodies).
    #[serde(flatten)]
    pub search: search::SearchSettings,
    /// The keys `wiki_*` (the limits of a wiki's tree).
    #[serde(flatten)]
    pub wiki: wiki::WikiSettings,
    /// The pages of the server's terms, and whether the web app opens Hangul documents.
    #[serde(flatten)]
    pub legal: legal::LegalSettings,
    /// The keys `anthropic_*` and `ai_*` (the AI assistant).
    #[serde(flatten)]
    pub ai: ai::AiSettings,
    /// The keys `google_maps_*`, `google_*_api_url`, and `geo_*` (Trip geo proxy).
    #[serde(flatten)]
    pub geo: geo::GeoSettings,
    /// Whether to skip importing the built-in templates at startup. Not a configuration
    /// file key; the test harness sets it so a server that does not need templates
    /// starts quickly.
    #[serde(skip)]
    pub skip_template_init: bool,
    /// Whether the websockets go unpinged, whatever `websocket_ping_seconds` says. Not a
    /// configuration file key; the test harness sets it where pings would only be noise,
    /// as it sets `skip_template_init`.
    #[serde(skip)]
    pub skip_websocket_pings: bool,
    /// Whether whom to tell of a change is worked off only when it is called
    /// (`app::tend_notifications`), and no task does it every second. Not a
    /// configuration file key: the tests set it, to say when people are told, as they
    /// set `upkeep_by_hand` of the search.
    #[serde(skip)]
    pub notifications_by_hand: bool,
    /// Whether `block_change_webhooks` may reach loopback/private addresses over plain
    /// HTTP. Not a configuration file key: integration tests set it for local mock
    /// webhook receivers.
    #[serde(skip)]
    pub webhook_allow_private_addresses: bool,
    /// The keys of the file that no setting reads. Last: it takes what the others,
    /// the flattened ones among them, leave.
    #[serde(flatten)]
    #[cfg_attr(test, serde(skip_serializing))]
    pub unread: UnreadKeys,
}

const MILLIS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

/// The smallest part an S3 multipart upload takes, and so the smallest part size.
pub const MIN_UPLOAD_PART_BYTES: u64 = 5 * 1024 * 1024;

/// The largest part an S3 multipart upload takes, and so the largest part size.
pub const MAX_UPLOAD_PART_BYTES: u64 = 5 * 1024 * 1024 * 1024;

/// The longest period of the websockets' pings, in seconds: a Ping must come back
/// within the quiet limit of a connection (90 seconds, `contracts/websocket.md` 3) with
/// a margin for a slow network (30 seconds).
pub const MAX_WEBSOCKET_PING_SECONDS: u64 = 59;

/// The object of the file whose keys are settings too, each named `<object>.<key>`.
const NESTED: &str = "file_storage_s3";

/// The environment variable of a key: [`ENV_PREFIX`] and the key in capitals, a dot as
/// `_`.
fn env_name(key: &str) -> String {
    format!("{ENV_PREFIX}{}", key.to_uppercase().replace('.', "_"))
}

/// Sets a key in the file's keys, a key of `file_storage_s3` named
/// `file_storage_s3.<key>` (which [`Configuration::parse`] has made an object).
fn set_value(keys: &mut Map<String, Value>, key: &str, value: Value) {
    match key.split_once('.') {
        Some((outer, inner)) => {
            if let Some(Value::Object(outer)) = keys.get_mut(outer) {
                outer.insert(inner.to_owned(), value);
            }
        }
        None => {
            keys.insert(key.to_owned(), value);
        }
    }
}

/// Whether a configuration value says nothing: what an empty template leaves.
fn is_unset(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::String(text) => text.is_empty(),
        Value::Number(number) => number.as_i64() == Some(0),
        Value::Array(items) => items.is_empty(),
        Value::Bool(true) | Value::Object(_) => false,
    }
}

/// `org_creation`: the server has one organization.
pub const ORG_CREATION_FIRST_USER_ONLY: &str = "first_user_only";
/// `org_creation`: the server takes in several organizations.
pub const ORG_CREATION_OPEN: &str = "open";

impl Configuration {
    /// Whether the server sends mail: `mail_transport` names a way, or `smtp_host` is
    /// set.
    pub fn mail_enabled(&self) -> bool {
        self.mail.enabled(&self.smtp)
    }

    /// Reads the configuration file at `path` and applies environment overrides from the
    /// process environment.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read, is not a JSON object, holds a value
    /// of the wrong type, or an environment override cannot be parsed.
    pub fn read(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading the configuration file {}", path.display()))?;
        Self::parse(&text, |name| std::env::var(name).ok())
            .with_context(|| format!("in the configuration file {}", path.display()))
    }

    /// Decodes configuration JSON, with environment variables looked up through `env`.
    ///
    /// # Errors
    ///
    /// Returns an error if `text` is not a JSON object, gives a key twice, holds a value
    /// of the wrong type, or an environment override cannot be parsed.
    pub fn parse(text: &str, env: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let Value::Object(mut keys) =
            serde_json::from_str(text).context("the file is not valid JSON")?
        else {
            bail!("the configuration must be a JSON object");
        };
        // Which of two values of a key would win is the order of the text: a key given
        // twice is refused, by its name alone (its value may be a secret, such as the
        // token of the metrics).
        keys::check_each_once(text)?;
        match keys.get(NESTED) {
            Some(Value::Object(_)) => {}
            None | Some(Value::Null) => {
                keys.insert(NESTED.to_owned(), Value::Object(Map::new()));
            }
            Some(_) => bail!("{NESTED} must be a JSON object"),
        }

        for (key, kind) in ENV_KEYS
            .into_iter()
            .chain(collab::ENV_KEYS)
            .chain(smtp::ENV_KEYS)
            .chain(mail::ENV_KEYS)
            .chain(mail_events::ENV_KEYS)
            .chain(search::ENV_KEYS)
            .chain(wiki::ENV_KEYS)
            .chain(legal::ENV_KEYS)
            .chain(ai::ENV_KEYS)
            .chain(geo::ENV_KEYS)
        {
            let name = env_name(key);
            if let Some(text) = env(&name)
                && !scrapes::is_unset_token(key, &text)
            {
                set_value(&mut keys, key, env_value(&name, &text, kind)?);
            }
        }

        scrapes::check_token_is_text(&keys)?;
        smtp::check_password_is_text(&keys)?;
        let secrets = [
            mail::SECRET_KEYS.as_slice(),
            &mail_events::SECRET_KEYS,
            &search::SECRET_KEYS,
            &ai::SECRET_KEYS,
            &geo::SECRET_KEYS,
        ];
        outbound::check_secrets_are_text(&keys, &secrets.concat())?;
        let secret_key = secret_key::read(&keys, &env, is_unset)?;
        let mut config: Self = serde_json::from_value(Value::Object(keys))
            .context("a key has a value of the wrong type")?;
        config.secret_key = secret_key;
        Ok(config)
    }

    /// The warning of the keys of the file that no setting reads, if it has any: their
    /// names, each quoted as a string is (a key may hold a line break), never their
    /// values, which may be secrets.
    #[must_use]
    pub fn unread_keys_warning(&self) -> Option<String> {
        let unread = self.unread_keys();
        (!unread.is_empty()).then(|| {
            let names: Vec<String> = unread.iter().map(|key| format!("{key:?}")).collect();
            format!(
                "the configuration file has keys that no setting reads: {}",
                names.join(", ")
            )
        })
    }

    /// The keys of the file that no setting reads, by name: a key of `file_storage_s3`
    /// as `file_storage_s3.<key>`.
    #[must_use]
    pub fn unread_keys(&self) -> Vec<String> {
        let nested = self
            .file_storage_s3
            .unread
            .0
            .iter()
            .map(|key| format!("{NESTED}.{key}"));
        self.unread.0.iter().cloned().chain(nested).collect()
    }

    /// How long a session may go unused before it ends, in milliseconds.
    pub fn session_idle_millis(&self) -> i64 {
        i64::from(self.session_idle_days).saturating_mul(MILLIS_PER_DAY)
    }

    /// How long after signing in a session ends, in milliseconds.
    pub fn session_max_millis(&self) -> i64 {
        i64::from(self.session_max_days).saturating_mul(MILLIS_PER_DAY)
    }

    /// How long the provider an organization moves away from is kept.
    pub fn oidc_former_provider_kept(&self) -> std::time::Duration {
        std::time::Duration::from_hours(u64::from(self.oidc_former_provider_days) * 24)
    }

    /// How long a deleted board or block stays in the trash, in milliseconds.
    pub fn trash_retention_millis(&self) -> i64 {
        i64::from(self.trash_retention_days).saturating_mul(MILLIS_PER_DAY)
    }

    /// The directory of the server's temporary files: `tmp_path`, or `.tmp` under
    /// `file_storage_path`.
    pub fn tmp_dir(&self) -> std::path::PathBuf {
        if self.tmp_path.is_empty() {
            std::path::Path::new(&self.file_storage_path).join(".tmp")
        } else {
            std::path::PathBuf::from(&self.tmp_path)
        }
    }

    /// How long an export's download may send nothing before it is given up
    /// (`export_stall_seconds`).
    pub fn export_stall(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.export_stall_seconds)
    }

    /// How long a start waits for the lock of the server (`server_lock_wait_seconds`).
    pub fn server_lock_wait(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.server_lock_wait_seconds)
    }

    /// The contact URI for `/.well-known/security.txt`, or `None` if unset.
    ///
    /// # Errors
    ///
    /// Returns an error if `security_contact` is non-empty and not a valid `mailto:`,
    /// `https://`, or `tel:` URI (RFC 9116).
    pub fn security_contact(&self) -> anyhow::Result<Option<SecurityContact>> {
        SecurityContact::parse(&self.security_contact)
    }
}

#[cfg(test)]
mod tests;
