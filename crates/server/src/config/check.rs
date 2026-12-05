//! [`Configuration::check`]: what the server refuses to start with, what it warns of,
//! and the [`Settings`] it reads from the rest.

use anyhow::bail;

use super::{
    Configuration, DATABASE_KIND, MAX_WEBSOCKET_PING_SECONDS, OrgCreation, ServerUrl, Settings,
    TrustedProxies, settings,
};

/// The most days a setting that is a number of days may have: a million, some 2,700
/// years, which keeps a time counted from now by them well inside what a `timestamptz`
/// holds.
const MOST_DAYS: u64 = 1_000_000;

impl Configuration {
    /// Checks that the configuration only asks for what this server supports, and reads
    /// the settings that are text into what they name.
    ///
    /// Returns the [`Settings`] and the warnings: keys of the file that no setting reads,
    /// and settings that are accepted but work against each other.
    ///
    /// # Errors
    ///
    /// Returns an error naming the first setting this server cannot honor: a
    /// `database_kind` other than `postgres` ([`Configuration::check_database_kind`]),
    /// an unknown `org_creation`, a metrics address that is no `host:port`, a
    /// `server_url` that is no URL, port 0, a limit of zero, a number of days over a
    /// million, a ping period out of its range, an unknown file backend, or a page of the
    /// terms that is no [`LegalUrl`](super::LegalUrl).
    pub fn check(self) -> anyhow::Result<(Settings, Vec<String>)> {
        self.check_database_kind()?;
        let org_creation: OrgCreation = self.org_creation.parse()?;
        // Zero would listen on any free port, not on one the operator can name.
        if self.port == 0 {
            bail!("port must be 1 to 65535, not 0");
        }
        if self.database_max_connections == 0 {
            bail!("database_max_connections must be at least 1");
        }
        // Zero does not mean "no limit": a server that takes bodies of any size is not
        // something to end up with by leaving a number out.
        if self.max_request_bytes == 0 {
            bail!("max_request_bytes must be a positive number of bytes, not 0");
        }
        if !(1..=MAX_WEBSOCKET_PING_SECONDS).contains(&self.websocket_ping_seconds) {
            bail!(
                "websocket_ping_seconds must be 1 to {MAX_WEBSOCKET_PING_SECONDS}, not {}",
                self.websocket_ping_seconds
            );
        }
        // The session cookie and the check of where a request comes from both follow
        // from this address.
        let origins = crate::auth::token::Origins::new(&self.server_url, &self.allowed_origins)
            .map_err(anyhow::Error::msg)?;
        let server_url: ServerUrl = self.server_url.parse()?;
        let trusted_proxies =
            TrustedProxies::parse(&self.trusted_proxies).map_err(anyhow::Error::msg)?;
        self.check_login_limits()?;
        self.check_days()?;
        let largest = self.check_upload_limits()?;
        self.smtp.check()?;
        self.mail.check(&self.smtp)?;
        self.mail_events.check(self.secret_key.as_ref())?;
        self.search.server()?;
        self.ai.service()?;
        self.geo.service()?;
        self.wiki.check()?;
        self.metrics_listen_address()?;
        self.check_metrics_token()?;
        self.security_contact()?;
        let legal = self.legal.links()?;
        if !["local", "s3"].contains(&self.file_storage.as_str()) {
            bail!(
                "file_storage {:?} is not supported; use \"local\" or \"s3\"",
                self.file_storage
            );
        }

        let warnings = self.warnings();
        let read = settings::Read {
            org_creation,
            server_url,
            origins,
            trusted_proxies,
            largest_file: largest.file,
            largest_import: largest.import,
            legal,
        };
        Ok((Settings::new(self, read), warnings))
    }

    /// Refuses a `database_kind` other than `postgres`, before anything is opened: fvoci
    /// runs on PostgreSQL 17 to 19 alone. `sqlite`, the kind the server ran on before, is
    /// refused with what to do instead; no tool carries an SQLite database over.
    ///
    /// # Errors
    ///
    /// Returns a one-line error that names the kind, why it is refused and what to set.
    pub fn check_database_kind(&self) -> anyhow::Result<()> {
        match self.database_kind.as_str() {
            DATABASE_KIND => Ok(()),
            // The one mention of SQLite the server keeps: the kind it no longer runs on,
            // refused by name so that an old configuration says what to change.
            "sqlite" => bail!(
                "database_kind \"sqlite\" is no longer supported: fvoci runs on PostgreSQL \
                 17 to 19 only, and no tool carries an SQLite database over; set \
                 database_kind = \"postgres\" and database_connection to a PostgreSQL URL \
                 (docker/compose.yaml runs one with `docker compose up`)"
            ),
            other => bail!(
                "database_kind {other:?} is not supported: set database_kind = \"postgres\" \
                 and database_connection to the URL of a PostgreSQL 17 to 19"
            ),
        }
    }

    /// The warnings of a configuration that is accepted: keys of the file that no
    /// setting reads, and settings that work against each other.
    fn warnings(&self) -> Vec<String> {
        let mut warnings: Vec<String> = self.unread_keys_warning().into_iter().collect();
        warnings.extend(self.legal.notice_warning());
        // Reached over HTTPS without ending TLS itself: something in front of the server
        // does, and every request arrives from its address. Unless the server is told
        // which address that is, all clients are one client to the login limits (one
        // that guesses holds everybody up) and to the readers of a public link (one
        // address's share of a board is all a board takes).
        if self.server_url.starts_with("https://")
            && !self.serve_https
            && self.trusted_proxies.is_empty()
        {
            warnings.push(
                "server_url is https but the server does not end TLS itself (serve_https is \
                 off) and trusted_proxies is empty: behind a reverse proxy every client is \
                 seen at the proxy's address, and the login limits and the readers of a \
                 public link (public_link_connections_per_address) then count all clients \
                 as one; set trusted_proxies to the proxy's addresses"
                    .to_owned(),
            );
        }
        if !self.metrics_token.is_empty() && self.metrics_address.is_empty() {
            warnings.push(
                "metrics_token is set but metrics_address is empty: no metrics are served"
                    .to_owned(),
            );
        }
        if self.metrics_token.is_empty()
            && let Ok(Some(address)) = self.metrics_listen_address()
            && !address.is_loopback()
        {
            warnings.push(
                "metrics_address is not a loopback address and metrics_token is empty: \
                 anyone who reaches the metrics listener can read server metrics without \
                 authentication; set metrics_token or bind metrics_address to 127.0.0.1 / [::1]"
                    .to_owned(),
            );
        }
        let is_plain_http = self
            .server_url
            .trim()
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"));
        if is_plain_http
            && self.allowed_origins.iter().any(|origin| {
                origin
                    .trim()
                    .get(..8)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
            })
        {
            warnings.push(
                "server_url is http:// while allowed_origins includes an https:// origin: \
                 session cookies will be issued without the Secure attribute or __Host- prefix; \
                 set server_url to https:// when browsers reach the server over HTTPS"
                    .to_owned(),
            );
        }
        warnings
    }

    /// Checks the settings that are numbers of days: each is at most [`MOST_DAYS`], and
    /// those that cannot be none are at least one.
    fn check_days(&self) -> anyhow::Result<()> {
        // Zero would end every session as it starts.
        if self.session_idle_days == 0 || self.session_max_days == 0 {
            bail!("session_idle_days and session_max_days must be at least 1");
        }
        // Zero would empty the trash as it fills: deleting could not be undone.
        if self.trash_retention_days == 0 {
            bail!("trash_retention_days must be at least 1");
        }
        // Each is counted from now, forward or back, into a time a database keeps: a
        // `timestamptz` holds none after 294276 AD nor before 4714 BC, and a time past
        // either is refused, so that more days would turn every sign-in or clean-up
        // away.
        for (name, days) in [
            ("session_idle_days", self.session_idle_days),
            ("session_max_days", self.session_max_days),
            ("trash_retention_days", self.trash_retention_days),
            ("oidc_former_provider_days", self.oidc_former_provider_days),
        ] {
            if u64::from(days) > MOST_DAYS {
                bail!("{name} must not be more than {MOST_DAYS} (some 2,700 years), not {days}");
            }
        }
        Ok(())
    }

    /// Checks the settings of the login limits and of the queue of password work.
    fn check_login_limits(&self) -> anyhow::Result<()> {
        // A wait of nothing is no wait, an account that locks at no failure is always
        // locked, and nobody's password is checked by a queue without a place.
        for (name, value) in [
            (
                "login_pair_base_delay_seconds",
                self.login_pair_base_delay_seconds,
            ),
            (
                "login_pair_max_delay_seconds",
                self.login_pair_max_delay_seconds,
            ),
            (
                "login_account_lock_seconds",
                self.login_account_lock_seconds,
            ),
            (
                "login_account_max_failures",
                u64::from(self.login_account_max_failures),
            ),
            (
                "password_hash_concurrency",
                u64::from(self.password_hash_concurrency),
            ),
            (
                "password_hash_queue_seconds",
                self.password_hash_queue_seconds,
            ),
        ] {
            if value == 0 {
                bail!("{name} must be at least 1");
            }
        }
        // A wait is a time on the clock: one that is longer than this means "for ever",
        // and that is not what a number of seconds should be made to say.
        let longest = crate::auth::limiter::LONGEST_WAIT.as_secs();
        for (name, seconds) in [
            (
                "login_pair_base_delay_seconds",
                self.login_pair_base_delay_seconds,
            ),
            (
                "login_pair_max_delay_seconds",
                self.login_pair_max_delay_seconds,
            ),
            (
                "login_account_lock_seconds",
                self.login_account_lock_seconds,
            ),
        ] {
            if seconds > longest {
                bail!("{name} must not be more than {longest} (ten years)");
            }
        }
        if self.login_pair_max_delay_seconds < self.login_pair_base_delay_seconds {
            bail!(
                "login_pair_max_delay_seconds must not be less than login_pair_base_delay_seconds"
            );
        }
        Ok(())
    }
}
