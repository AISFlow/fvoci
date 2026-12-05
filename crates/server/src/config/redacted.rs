//! The [`Debug`] forms of the configuration, which leave out what may be a secret: the
//! secret key of the S3 backend, the database connection, and all of a webhook's URL but
//! its origin.

use reqwest::Url;

use super::{Configuration, S3Config};

/// The webhooks as [`Debug`] shows them: the origin of each. The rest of a URL is often
/// its secret (a chat service's incoming webhook is reached by its path alone), and a
/// user's name and password may be in it.
struct Webhooks<'a>(&'a [String]);

impl std::fmt::Debug for Webhooks<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|hook| {
                Url::parse(hook).map_or_else(
                    |_| "(not a URL)".to_owned(),
                    |url| format!("{}/…", url.origin().ascii_serialization()),
                )
            }))
            .finish()
    }
}

impl std::fmt::Debug for S3Config {
    /// Leaves out the secret key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("access_key_id", &self.access_key_id)
            .field("bucket", &self.bucket)
            .field("key_prefix", &self.key_prefix)
            .field("region", &self.region)
            .field("endpoint", &self.endpoint)
            .field("https", &self.https)
            .field("server_side_encryption", &self.server_side_encryption)
            .field("timeout_ms", &self.timeout_ms)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Configuration {
    /// Leaves out the database connection, which may hold a password, and all of a
    /// webhook's URL but its origin.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Configuration")
            .field("smtp", &self.smtp)
            .field("mail", &self.mail)
            .field("mail_events", &self.mail_events)
            .field("search", &self.search)
            .field("wiki", &self.wiki)
            .field("legal", &self.legal)
            .field("ai", &self.ai)
            .field("geo", &self.geo)
            .field("server_url", &self.server_url)
            .field("port", &self.port)
            .field("database_kind", &self.database_kind)
            .field("database_max_connections", &self.database_max_connections)
            .field("serve_https", &self.serve_https)
            .field("web_app_path", &self.web_app_path)
            .field("file_storage", &self.file_storage)
            .field("file_storage_s3", &self.file_storage_s3)
            .field("file_storage_path", &self.file_storage_path)
            .field("max_file_bytes", &self.max_file_bytes)
            .field("max_org_storage_bytes", &self.max_org_storage_bytes)
            .field(
                "block_change_webhooks",
                &Webhooks(&self.block_change_webhooks),
            )
            .field("allowed_origins", &self.allowed_origins)
            .field("session_idle_days", &self.session_idle_days)
            .field("session_max_days", &self.session_max_days)
            .field("listen_loopback_only", &self.listen_loopback_only)
            .field("serve_admin_socket", &self.serve_admin_socket)
            .field("admin_socket_path", &self.admin_socket_path)
            .field("allow_public_links", &self.allow_public_links)
            .field("feature_flags", &self.feature_flags)
            .field("name_display", &self.name_display)
            .field("show_email_addresses", &self.show_email_addresses)
            .field(
                "oidc_allow_private_addresses",
                &self.oidc_allow_private_addresses,
            )
            .field("oidc_extra_ca_file", &self.oidc_extra_ca_file)
            .field("oidc_former_provider_days", &self.oidc_former_provider_days)
            .field("secret_key", &self.secret_key)
            .field("org_creation", &self.org_creation)
            .field("server_lock_wait_seconds", &self.server_lock_wait_seconds)
            .field("websocket_ping_seconds", &self.websocket_ping_seconds)
            .field(
                "public_link_connections_per_container",
                &self.public_link_connections_per_container,
            )
            .field(
                "public_link_connections_per_address",
                &self.public_link_connections_per_address,
            )
            .field("compress_responses", &self.compress_responses)
            .field("security_contact", &self.security_contact)
            .field("max_request_bytes", &self.max_request_bytes)
            .field("trash_retention_days", &self.trash_retention_days)
            .field("upload_part_bytes", &self.upload_part_bytes)
            .field("tmp_path", &self.tmp_path)
            .field("max_pending_upload_bytes", &self.max_pending_upload_bytes)
            .field("max_import_bytes", &self.max_import_bytes)
            .field("max_comment_versions", &self.max_comment_versions)
            .field("max_file_versions", &self.max_file_versions)
            .field("max_concurrent_exports", &self.max_concurrent_exports)
            .field("export_stall_seconds", &self.export_stall_seconds)
            .field("max_concurrent_imports", &self.max_concurrent_imports)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("login_pair_free_failures", &self.login_pair_free_failures)
            .field(
                "login_pair_base_delay_seconds",
                &self.login_pair_base_delay_seconds,
            )
            .field(
                "login_pair_max_delay_seconds",
                &self.login_pair_max_delay_seconds,
            )
            .field(
                "login_account_max_failures",
                &self.login_account_max_failures,
            )
            .field(
                "login_account_lock_seconds",
                &self.login_account_lock_seconds,
            )
            .field(
                "login_address_attempts_per_minute",
                &self.login_address_attempts_per_minute,
            )
            .field("password_hash_concurrency", &self.password_hash_concurrency)
            .field("password_hash_queue", &self.password_hash_queue)
            .field(
                "password_hash_queue_seconds",
                &self.password_hash_queue_seconds,
            )
            .field("collab", &self.collab)
            .field("unread", &self.unread)
            .finish_non_exhaustive()
    }
}
