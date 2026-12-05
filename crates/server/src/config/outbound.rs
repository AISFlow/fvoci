//! The settings of a service the server calls with its keys and with what people
//! wrote: its address, checked and shown one way for every such service, and its
//! secrets, which the file must give as text.

use anyhow::{anyhow, bail};
use serde_json::{Map, Value};

use super::mail::loopback_address;

/// `raw`, the value of `key`, as the address of such a service: `https://host[:port]`,
/// or plain `http` to a loopback address written as one (a name is resolved by
/// whatever the system asks), with no path, query or credentials. Returns it without
/// its trailing slash, and whether it is a loopback address.
pub(super) fn checked_address(key: &str, raw: &str) -> anyhow::Result<(String, bool)> {
    let refused = || {
        anyhow!(
            "{key} must be https://host[:port] (http only to a loopback address such as \
             127.0.0.1), without a path, a query or credentials"
        )
    };
    let url = reqwest::Url::parse(raw).map_err(|_| refused())?;
    let loopback = loopback_address(&url).is_some();
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return Err(refused());
    }
    Ok((url.as_str().trim_end_matches('/').to_owned(), loopback))
}

/// Such an address as `Debug` shows it: not at all if it carries credentials, which
/// [`checked_address`] refuses only later.
pub(super) fn shown_address(url: &str) -> &str {
    match reqwest::Url::parse(url) {
        Ok(parsed) if !parsed.username().is_empty() || parsed.password().is_some() => "<hidden>",
        _ if url.contains('@') => "<hidden>",
        _ => url,
    }
}

/// Checks that the secrets `names`, where the file has them, are text: the error of a
/// value of another type would repeat it.
pub(super) fn check_secrets_are_text(
    keys: &Map<String, Value>,
    names: &[&str],
) -> anyhow::Result<()> {
    match names
        .iter()
        .find(|name| keys.get(**name).is_some_and(|value| !value.is_string()))
    {
        Some(name) => bail!("{name} must be a string"),
        None => Ok(()),
    }
}
