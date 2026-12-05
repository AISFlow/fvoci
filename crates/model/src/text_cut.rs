//! Text cut to a length, and the name of an attached file as one line: one way each,
//! for every place that shows or sends a bounded piece of text.

/// The most bytes of UTF-8 an attached file's name keeps as [`attachment_name`] makes it.
pub const MAX_ATTACHMENT_NAME_BYTES: usize = 255;

/// The first `most` characters of `text`, or all of it.
#[must_use]
pub fn first_chars(text: &str, most: usize) -> &str {
    text.char_indices()
        .nth(most)
        .map_or(text, |(end, _)| &text[..end])
}

/// The first `most` characters of `text`, with `…` after them when there were more.
#[must_use]
pub fn ellipsized(text: &str, most: usize) -> String {
    let shown = first_chars(text, most);
    if shown.len() < text.len() {
        format!("{shown}…")
    } else {
        text.to_owned()
    }
}

/// The name of an attached file as one line: no NUL or control characters, each run
/// of white space one space (none at the start), and at most
/// [`MAX_ATTACHMENT_NAME_BYTES`] bytes, cut between characters.
#[must_use]
pub fn attachment_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_ATTACHMENT_NAME_BYTES));
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch == '\0' {
            continue;
        }
        if ch.is_control() || ch.is_whitespace() {
            pending_space |= !out.is_empty();
            continue;
        }
        let space = usize::from(pending_space);
        if out.len() + space + ch.len_utf8() > MAX_ATTACHMENT_NAME_BYTES {
            break;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_keeps_whole_characters_and_says_so() {
        assert_eq!(first_chars("가나다", 2), "가나");
        assert_eq!(first_chars("ab", 5), "ab");
        assert_eq!(ellipsized("가나다", 2), "가나…");
        assert_eq!(ellipsized("가나", 2), "가나");
    }

    #[test]
    fn an_attachment_name_is_one_bounded_line() {
        assert_eq!(attachment_name("\u{0}  a\n\tb\r\n"), "a b");
        let long = "가".repeat(100);
        let name = attachment_name(&long);
        assert_eq!(name.len(), 255);
        assert!(long.starts_with(&name));
    }
}
