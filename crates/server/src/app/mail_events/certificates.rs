//! What the server fetches from SNS: its signing certificates, whose keys are kept by
//! their URL (the name of a certificate changes with it), and the confirmation of a
//! subscription. Only URLs [`super::sns`] checked are fetched, over HTTPS, at public
//! addresses only (a host that is an address is refused before any connection, as the
//! resolver never sees it), without proxies or redirects, and a certificate is read up
//! to [`MAX_CERTIFICATE_BYTES`].

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;
use tokio_rustls::rustls::pki_types::CertificateDer;
use tokio_rustls::rustls::pki_types::pem::PemObject as _;

use crate::auth::oidc::fetch::{Addresses, CONNECT_TIMEOUT, CheckedResolver};

/// The most bytes of a certificate's PEM.
const MAX_CERTIFICATE_BYTES: usize = 16 * 1024;

/// How many certificates' keys are kept.
const MAX_KEPT: usize = 16;

/// How long a fetch takes at most, connecting included.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a URL that named no certificate is answered without asking SNS again.
const MISS_KEPT_FOR: Duration = Duration::from_mins(5);

/// A fetch from SNS that gave nothing to go on. Its cause is logged, never answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FetchFailed {
    /// SNS did not answer, or said it could not now (a server's error, 408, 429): the
    /// sender may try again.
    Transient,
    /// What the URL names is no certificate, or not one to take (any other status, no
    /// X.509 certificate in PEM, too long): asking again changes nothing.
    Permanent,
}

/// Up to [`MAX_KEPT`] values by URL; the oldest goes first.
#[derive(Debug)]
struct Kept<V> {
    values: HashMap<String, V>,
    order: VecDeque<String>,
}

impl<V> Default for Kept<V> {
    fn default() -> Self {
        Self {
            values: HashMap::new(),
            order: VecDeque::new(),
        }
    }
}

impl<V> Kept<V> {
    fn get(&self, url: &Url) -> Option<&V> {
        self.values.get(url.as_str())
    }

    fn insert(&mut self, url: &Url, value: V) {
        if !self.values.contains_key(url.as_str()) {
            if self.order.len() >= MAX_KEPT
                && let Some(oldest) = self.order.pop_front()
            {
                self.values.remove(&oldest);
            }
            self.order.push_back(url.as_str().to_owned());
        }
        self.values.insert(url.as_str().to_owned(), value);
    }
}

/// The keys of the certificates fetched, and when each URL that named none was asked.
#[derive(Debug, Default)]
struct Known {
    keys: Kept<Arc<[u8]>>,
    misses: Kept<Instant>,
}

/// The client of SNS and the keys of the certificates fetched with it.
#[derive(Debug)]
pub(super) struct Certificates {
    http: reqwest::Client,
    /// Where the fetches go instead of the host of their URL: a server of the tests.
    test_origin: Option<Url>,
    known: Mutex<Known>,
}

impl Certificates {
    /// A client of SNS; with `test_origin`, one of a loopback server of the tests.
    ///
    /// # Errors
    ///
    /// Returns an error if the TLS backend cannot be set up, or `test_origin` is no URL.
    pub(super) fn new(test_origin: Option<&str>) -> anyhow::Result<Self> {
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(FETCH_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT);
        let (http, test_origin) = match test_origin {
            None => (
                builder
                    .https_only(true)
                    .dns_resolver(Arc::new(CheckedResolver::new(Addresses::PublicOnly)))
                    .build()?,
                None,
            ),
            Some(origin) => (builder.build()?, Some(Url::parse(origin)?)),
        };
        Ok(Self {
            http,
            test_origin,
            known: Mutex::new(Known::default()),
        })
    }

    /// Where a checked `url` is fetched from.
    fn target(&self, url: &Url) -> Url {
        let Some(origin) = &self.test_origin else {
            return url.clone();
        };
        let mut target = origin.clone();
        target.set_path(url.path());
        target.set_query(url.query());
        target
    }

    /// The public key (`SubjectPublicKeyInfo`, DER) of the certificate at `url`. A URL
    /// that named none is not asked again for [`MISS_KEPT_FOR`].
    pub(super) async fn key(&self, url: &Url) -> Result<Arc<[u8]>, FetchFailed> {
        {
            let known = self.known();
            if let Some(key) = known.keys.get(url) {
                return Ok(Arc::clone(key));
            }
            if known
                .misses
                .get(url)
                .is_some_and(|at| at.elapsed() < MISS_KEPT_FOR)
            {
                return Err(FetchFailed::Permanent);
            }
        }
        let read = self.read(url).await.and_then(|pem| {
            let unreadable = |cause: &dyn std::fmt::Display| {
                tracing::warn!(%cause, "the signing certificate of SNS is no X.509 certificate in PEM");
                FetchFailed::Permanent
            };
            let certificate =
                CertificateDer::from_pem_slice(&pem).map_err(|error| unreadable(&error))?;
            subject_public_key_info(&certificate)
                .map(Arc::from)
                .map_err(|error| unreadable(&error))
        });
        let mut known = self.known();
        match &read {
            Ok(key) => known.keys.insert(url, Arc::clone(key)),
            Err(FetchFailed::Permanent) => known.misses.insert(url, Instant::now()),
            Err(FetchFailed::Transient) => {}
        }
        read
    }

    /// Confirms a subscription at its checked `url`.
    pub(super) async fn confirm(&self, url: &Url) -> Result<(), FetchFailed> {
        self.read(url).await.map(drop)
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known.lock().expect("the keys of SNS")
    }

    /// The body of a `GET` of `url` that answered 2xx, up to [`MAX_CERTIFICATE_BYTES`].
    async fn read(&self, url: &Url) -> Result<Vec<u8>, FetchFailed> {
        let failed = |what: &str, cause: &dyn std::fmt::Display, failure| {
            tracing::warn!(host = url.host_str(), %cause, "a fetch from SNS failed: {what}");
            failure
        };
        // A host named by an address would be connected to as it is, without the
        // resolver that keeps the fetches to public addresses.
        if self.test_origin.is_none() && url.domain().is_none() {
            return Err(failed("an address", &url.as_str(), FetchFailed::Permanent));
        }
        let mut response = self
            .http
            .get(self.target(url))
            .send()
            .await
            .map_err(|error| failed("no answer", &error, FetchFailed::Transient))?;
        let status = response.status();
        if !status.is_success() {
            return Err(failed(
                "its status",
                &status,
                status_failure(status.as_u16()),
            ));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| failed("its body", &error, FetchFailed::Transient))?
        {
            if body.len() + chunk.len() > MAX_CERTIFICATE_BYTES {
                return Err(failed(
                    "too long",
                    &MAX_CERTIFICATE_BYTES,
                    FetchFailed::Permanent,
                ));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

/// What an answer of `status`, no success, says of asking again: SNS's own error (5xx),
/// a timeout (408) and a limit (429) pass; anything else names no certificate to take.
const fn status_failure(status: u16) -> FetchFailed {
    match status {
        408 | 429 | 500..=599 => FetchFailed::Transient,
        _ => FetchFailed::Permanent,
    }
}

/// The `SubjectPublicKeyInfo` of an X.509 certificate, whole (its own tag and length
/// included). The key itself is read by the verification.
///
/// # Errors
///
/// Returns the parser's error if `certificate` is no X.509 certificate.
pub(super) fn subject_public_key_info(
    certificate: &CertificateDer<'_>,
) -> Result<Vec<u8>, webpki::Error> {
    let parsed = webpki::EndEntityCert::try_from(certificate)?;
    Ok(parsed.subject_public_key_info().as_ref().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_a_certificate_is_its_subject_public_key_info() {
        let key = rcgen::KeyPair::generate().expect("a key");
        let certificate = rcgen::CertificateParams::new(vec!["sns.amazonaws.com".to_owned()])
            .expect("params")
            .self_signed(&key)
            .expect("a certificate");
        let read = subject_public_key_info(certificate.der()).expect("its key");
        assert_eq!(read, rcgen::PublicKeyData::subject_public_key_info(&key));
    }

    #[tokio::test]
    async fn an_address_is_refused_before_any_connection() {
        let certificates = Certificates::new(None).expect("a client");
        for url in [
            "https://127.0.0.1:9/SimpleNotificationService-a.pem",
            "https://[::1]:9/SimpleNotificationService-a.pem",
            "https://0x7f.1:9/SimpleNotificationService-a.pem",
        ] {
            let url = Url::parse(url).expect("a URL");
            assert_eq!(
                certificates.key(&url).await,
                Err(FetchFailed::Permanent),
                "{url}"
            );
            assert_eq!(
                certificates.confirm(&url).await,
                Err(FetchFailed::Permanent),
                "{url}"
            );
        }
    }
}
