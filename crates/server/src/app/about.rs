//! What the server tells about itself: the configuration the web app reads, and what
//! `ping` answers.

use fvoci_model::ClientConfig;
use serde::Serialize;

use super::App;
use crate::config::LegalUrl;
use crate::error::AppError;

/// What `ping` reports about the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerMetadata {
    /// The version of the server, the one the contract's `info.version` gives too.
    pub version: String,
    /// The commit the server was built from; empty unless set at build time.
    pub commit: String,
    /// The build date; empty unless set at build time.
    pub build_date: String,
    /// The version string of the PostgreSQL the server runs on.
    pub db_version: String,
}

impl App {
    /// The part of the configuration the web app needs.
    pub fn client_config(&self) -> ClientConfig {
        let config = self.config();
        let limits = self.limits();
        let legal = self.settings().legal();
        let link = |url: Option<&LegalUrl>| url.map(|url| url.as_str().to_owned());
        ClientConfig {
            allow_public_links: config.allow_public_links,
            name_display: config.name_display.clone(),
            feature_flags: config.feature_flags.clone(),
            max_file_bytes: i64::try_from(limits.largest_file.get()).unwrap_or(i64::MAX),
            max_import_bytes: i64::try_from(limits.largest_import.get()).unwrap_or(i64::MAX),
            trash_retention_days: config.trash_retention_days,
            // Every server searches bodies: on its search server, or on its database
            // where none is configured. One that cannot hold the index answers 503.
            search_enabled: true,
            terms_url: link(legal.terms.as_ref()),
            privacy_url: link(legal.privacy.as_ref()),
            terms_version: String::new(),
            privacy_version: String::new(),
            allow_hwp_viewer: config.legal.allow_hwp_viewer,
        }
    }

    /// The client configuration including the currently active `termsVersion` and
    /// `privacyVersion` stored on the instance row.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the active policy versions cannot be read.
    pub async fn current_client_config(&self) -> Result<ClientConfig, AppError> {
        let mut config = self.client_config();
        let policies = self.store().instance_policies().await?;
        config.terms_version = policies.terms_version;
        config.privacy_version = policies.privacy_version;
        Ok(config)
    }

    /// What `ping` reports.
    pub async fn server_metadata(&self) -> ServerMetadata {
        let db_version = match self.store().db_version().await {
            Ok(version) => version,
            Err(error) => {
                tracing::error!(%error, "error checking database version");
                String::new()
            }
        };
        ServerMetadata {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            commit: option_env!("FVOCI_BUILD_HASH")
                .unwrap_or_default()
                .to_owned(),
            build_date: option_env!("FVOCI_BUILD_DATE")
                .unwrap_or_default()
                .to_owned(),
            db_version,
        }
    }
}
