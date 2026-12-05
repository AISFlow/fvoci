//! The validators of answers a client keeps and asks about again (RFC 9110 §8.8.3):
//! strong entity tags made from what the answer is of, and `If-None-Match` compared
//! with them (§13.1.2).

use axum::http::HeaderMap;
use axum::http::header::IF_NONE_MATCH;
use sha2::{Digest as _, Sha256};

/// A strong quoted entity tag: the SHA-256 digest of `parts` in lowercase hexadecimal.
/// Each part is taken with its length, so that no two lists of parts make one tag
/// by running together (`["ab", "c"]` and `["a", "bc"]` differ).
pub(super) fn strong(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(u64::try_from(part.len()).unwrap_or(u64::MAX).to_le_bytes());
        hasher.update(part);
    }
    quoted(&hasher.finalize())
}

/// A strong entity tag of `digest`: its bytes in lowercase hexadecimal, quoted.
pub(super) fn quoted(digest: &[u8]) -> String {
    format!("\"{}\"", fvoci_model::lower_hex(digest))
}

/// Whether the request's `If-None-Match` names `current_etag` (or is `*`), compared
/// weakly as RFC 9110 §13.1.2 asks: a `W/` before a tag is not looked at.
pub(super) fn if_none_match_matches(headers: &HeaderMap, current_etag: &str) -> bool {
    headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .any(|value| names(value.as_bytes(), current_etag.as_bytes()))
}

/// Whether the field value `list` is `*`, or a list of entity tags one of which is
/// `tag`, with or without a `W/`. It is read as bytes, tag by tag: a tag's quotes hold
/// any byte but a quote (RFC 9110 §8.8.3: `obs-text`, and commas, included). What is
/// no tag is passed over to the next comma.
fn names(list: &[u8], tag: &[u8]) -> bool {
    if list.trim_ascii() == b"*" {
        return true;
    }
    let mut rest = list;
    loop {
        let element = rest.trim_ascii_start();
        let opaque = element.strip_prefix(b"W/").unwrap_or(element);
        let closing = opaque
            .strip_prefix(b"\"")
            .and_then(|inside| inside.iter().position(|&byte| byte == b'"'));
        // A quoted tag runs to its closing quote, over any comma it holds.
        let after = match closing {
            Some(at) if &opaque[..at + 2] == tag => return true,
            Some(at) => &opaque[at + 2..],
            None => opaque,
        };
        match after.iter().position(|&byte| byte == b',') {
            Some(comma) => rest = &after[comma + 1..],
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn a_tag_is_quoted_lowercase_hex_and_keeps_its_parts_apart() {
        let tag = strong(&[b"ab", b"c"]);
        assert_eq!(tag.len(), 66);
        assert!(tag.starts_with('"') && tag.ends_with('"'));
        assert!(
            tag[1..65]
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
        assert_ne!(tag, strong(&[b"a", b"bc"]));
        assert_eq!(tag, strong(&[b"ab", b"c"]));
    }

    #[test]
    fn if_none_match_is_compared_weakly_in_a_list_or_as_any() {
        let tag = strong(&[b"x"]);
        let asked = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(IF_NONE_MATCH, HeaderValue::from_str(value).unwrap());
            if_none_match_matches(&headers, &tag)
        };
        assert!(asked(&tag));
        assert!(asked(&format!("W/{tag}")));
        assert!(asked(&format!("\"other\", {tag}")));
        assert!(asked("*"));
        assert!(!asked("\"other\""));
        assert!(!if_none_match_matches(&HeaderMap::new(), &tag));
    }

    #[test]
    fn if_none_match_is_read_as_bytes_tag_by_tag() {
        let tag = strong(&[b"x"]);
        let asked = |value: &[u8]| {
            let mut headers = HeaderMap::new();
            headers.insert(IF_NONE_MATCH, HeaderValue::from_bytes(value).unwrap());
            if_none_match_matches(&headers, &tag)
        };
        let after = |first: &[u8]| [first, b", ", tag.as_bytes()].concat();
        // `obs-text` in another tag, which is no `str`.
        assert!(asked(&after(b"\"\x80\"")));
        assert!(asked(&after(b"W/\"caf\xc3\xa9\xff\"")));
        // A comma inside another tag's quotes; elements that are empty or no tag.
        assert!(asked(&after(b"\"a,b\"")));
        assert!(asked(&after(b", ,junk")));
        assert!(!asked(b"\"\x80\""));
        let quoted_inside = [b"\"x, ".as_slice(), &tag.as_bytes()[1..]].concat();
        assert!(!asked(&quoted_inside));
    }
}
