//! What the operator of a server answers for besides running it: the pages of its terms
//! (`terms_url`, `privacy_url`), which the web app links to and a registration agrees
//! to, and whether the web app opens Hangul documents (`allow_hwp_viewer`).

use anyhow::bail;
use serde::Deserialize;

use super::security::{is_valid_https, is_valid_uri_tail};

pub(super) const ENV_KEYS: [(&str, super::EnvKind); 3] = [
    ("terms_url", super::EnvKind::Text),
    ("privacy_url", super::EnvKind::Text),
    ("allow_hwp_viewer", super::EnvKind::Flag),
];

/// The keys `terms_url`, `privacy_url` and `allow_hwp_viewer`, flattened into the main
/// configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct LegalSettings {
    /// Where the server's terms of service are read ([`LegalUrl`]); none, or empty, for
    /// none.
    pub terms_url: Option<String>,
    /// Where the server's privacy policy is read ([`LegalUrl`]); none, or empty, for none.
    pub privacy_url: Option<String>,
    /// Whether the web app opens Hangul (HWP, HWPX) documents, in its viewer and its
    /// editor (rhwp). Off, it offers them as downloads only, and never fetches rhwp.
    pub allow_hwp_viewer: bool,
}

impl Default for LegalSettings {
    fn default() -> Self {
        Self {
            terms_url: None,
            privacy_url: None,
            allow_hwp_viewer: true,
        }
    }
}

impl LegalSettings {
    /// Reads the pages of the terms.
    ///
    /// # Errors
    ///
    /// Returns an error naming the key of a page that is no [`LegalUrl`].
    pub(super) fn links(&self) -> anyhow::Result<LegalLinks> {
        Ok(LegalLinks {
            terms: LegalUrl::parse("terms_url", self.terms_url.as_deref())?,
            privacy: LegalUrl::parse("privacy_url", self.privacy_url.as_deref())?,
        })
    }
}

/// The pages of the server's terms that the web app links to, as the check of the
/// configuration read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegalLinks {
    /// The terms of service (`terms_url`).
    pub terms: Option<LegalUrl>,
    /// The privacy policy (`privacy_url`).
    pub privacy: Option<LegalUrl>,
}

/// Where a page of the server's terms is read: an `https://` URL with a host and no
/// user, or a path of the server's own origin that starts with a single `/`.
///
/// It is written with the characters RFC 3986 lets a URI hold and nothing else, so that
/// a browser reads it as it is written: no spaces or control characters, no `\` (which a
/// browser reads as `/`, making `/\host` another site's address), and nothing outside
/// ASCII, which is percent-encoded instead.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LegalUrl(String);

impl LegalUrl {
    /// Reads the setting `key`; none, or an empty text, is no page.
    ///
    /// # Errors
    ///
    /// Returns an error naming `key` if the text is not such an address.
    pub fn parse(key: &str, raw: Option<&str>) -> anyhow::Result<Option<Self>> {
        let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
            return Ok(None);
        };
        let valid = match raw.strip_prefix("https://") {
            Some(rest) => is_valid_https(rest),
            // `//host` is another site's address, at the scheme of the page it is on.
            None => raw.starts_with('/') && !raw.starts_with("//") && is_valid_uri_tail(raw),
        };
        if !valid {
            bail!(
                "{key} {raw:?} must be an https:// URL or a path of the server's own origin \
                 that starts with a single /, such as \"https://example.com/terms\" or \
                 \"/terms\", written with the characters of a URL only: no spaces, control \
                 characters or backslashes, and anything else percent-encoded"
            );
        }
        Ok(Some(Self(raw.to_owned())))
    }

    /// The address as it was written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "terms_url";

    #[test]
    fn none_or_empty_is_no_page() {
        assert_eq!(LegalUrl::parse(KEY, None).expect("none"), None);
        assert_eq!(LegalUrl::parse(KEY, Some("")).expect("empty"), None);
        assert_eq!(
            LegalSettings::default().links().expect("the defaults"),
            LegalLinks::default(),
            "no page unless one is set"
        );
        assert!(LegalSettings::default().allow_hwp_viewer, "on unless set");
    }

    #[test]
    fn an_https_url_or_a_path_of_the_origin_is_taken_as_written() {
        for raw in [
            "https://fvoci.com/terms",
            "https://fvoci.com",
            "https://legal.fvoci.com:8443/privacy?lang=ko#section-2",
            "https://[2001:db8::1]/terms",
            "https://fvoci.com/%EC%95%BD%EA%B4%80",
            "/terms",
            "/",
            "/legal/privacy.html?v=2#retention",
        ] {
            let read = LegalUrl::parse(KEY, Some(raw))
                .unwrap_or_else(|error| panic!("{raw:?} is taken: {error}"))
                .expect("a page");
            assert_eq!(read.as_str(), raw, "as written");
        }
    }

    /// Every address that would lead elsewhere than it says, run script, or be read by
    /// a browser otherwise than it is written is refused, with the key named.
    #[test]
    fn what_could_lead_elsewhere_or_run_is_refused() {
        for raw in [
            // Other schemes, and the right one in other letters.
            "http://fvoci.com/terms",
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
            "file:///etc/passwd",
            "mailto:legal@fvoci.com",
            "HTTPS://fvoci.com/terms",
            "Https://fvoci.com/terms",
            "https:fvoci.com/terms",
            "https:/fvoci.com/terms",
            // No host, a user before it, or a host that is none.
            "https://",
            "https:///terms",
            "https://user@evil.example/terms",
            "https://:secret@evil.example/terms",
            "https://user:secret@evil.example/terms",
            "https://fvoci.com@evil.example/terms",
            "https://fvoci.com:0/terms",
            "https://999.999.999.999/terms",
            // Another site at the page's own scheme, also through a backslash.
            "//evil.example/terms",
            "///evil.example",
            "/\\evil.example",
            "\\\\evil.example",
            "https://evil.example\\@fvoci.com/",
            "/terms\\..\\admin",
            // Neither a URL nor a path.
            "terms",
            "fvoci.com/terms",
            "./terms",
            "../terms",
            "?terms",
            "#terms",
            // White space and control characters anywhere.
            " ",
            " /terms",
            "/terms ",
            " https://fvoci.com/terms",
            "https://fvoci.com/terms ",
            "/te rms",
            "/terms\t",
            "/terms\n",
            "/terms\r\nSet-Cookie: a=b",
            "https://fvoci.com/\u{0}",
            "/terms\u{7f}",
            "/terms\u{a0}",
            "/terms\u{3000}",
            "/terms\u{2028}",
            "/terms\u{200b}",
            "/terms\u{202e}",
            // Characters a URI does not hold, and a bad escape.
            "/약관",
            "https://예시.한국/terms",
            "/terms\"onmouseover=\"alert(1)",
            "/terms'><script>",
            "/<script>alert(1)</script>",
            "/terms`",
            "/terms{x}",
            "/terms|x",
            "/terms^",
            "/terms%",
            "/terms%ZZ",
            "/terms%4",
        ] {
            let refused = LegalUrl::parse(KEY, Some(raw))
                .expect_err(&format!("{raw:?} is refused"))
                .to_string();
            assert!(
                refused.contains(KEY),
                "names the key for {raw:?}: {refused}"
            );
        }
    }

    #[test]
    fn the_key_of_a_page_refused_is_the_one_named() {
        let settings = LegalSettings {
            terms_url: Some("/terms".to_owned()),
            privacy_url: Some("http://fvoci.com/privacy".to_owned()),
            allow_hwp_viewer: false,
        };
        let refused = settings.links().expect_err("the privacy page").to_string();
        assert!(refused.contains("privacy_url"), "{refused}");
        assert!(!refused.contains("terms_url"), "{refused}");
    }
}
