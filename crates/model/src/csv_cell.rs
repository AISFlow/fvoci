//! What a spreadsheet would run as a formula of a cell of a CSV file, and the text it is
//! written as so that it is read as text: the rule of the server's `board.csv` and of the
//! web's CSV of a view (`apps/web/src/lib/logic/csv.ts`), which give every text the same
//! cell (`contracts/csv-vectors.json`).
//!
//! Anyone who may write on a board writes what a reader then opens in a spreadsheet. A
//! text that starts with a tab or a carriage return is guarded as it is. Any other text
//! is read as a spreadsheet may read it: decomposed to its compatibility forms (NFKD,
//! which makes `＝` `=`, `﹢` `+` and `≠` `=` with a combining mark), past what a
//! spreadsheet passes by before a formula (white space, controls and the invisible marks
//! of the category `Cf`). If it then starts with `=`, `+`, `-` or `@` and is no plain
//! number (`-5`, `+3.5`, `1e3`), it is guarded: written after an apostrophe, which the
//! spreadsheet shows as text.

use std::borrow::Cow;

use unicode_normalization::UnicodeNormalization as _;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory as _};

/// Whether a spreadsheet could run `text` as a formula, as the module says it is read.
#[must_use]
pub fn runs_as_formula(text: &str) -> bool {
    if text.starts_with(['\t', '\r']) {
        return true;
    }
    let head: String = text
        .nfkd()
        .skip_while(|&character| is_passed_by(character))
        .collect();
    head.starts_with(['=', '+', '-', '@']) && !is_plain_number(&head)
}

/// `text` as a cell holds it: after an apostrophe where a spreadsheet would run it as a
/// formula ([`runs_as_formula`]), as it is otherwise. The quoting of the file's format
/// comes after.
#[must_use]
pub fn guarded_csv_text(text: &str) -> Cow<'_, str> {
    if runs_as_formula(text) {
        Cow::Owned(format!("'{text}"))
    } else {
        Cow::Borrowed(text)
    }
}

/// What a spreadsheet passes by before a formula: what the web's `[\s\p{Cc}\p{Cf}]`
/// matches. Its `\s` is the property `White_Space` and U+FEFF, which is of `Cf`.
fn is_passed_by(character: char) -> bool {
    character.is_whitespace()
        || character.is_control()
        || character.general_category() == GeneralCategory::Format
}

/// Whether `text` is a number as a spreadsheet reads one, with its sign: what the web's
/// `/^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?$/i` matches, of ASCII digits.
fn is_plain_number(text: &str) -> bool {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let whole = digits(unsigned);
    let rest = &unsigned[whole..];
    let rest = match rest.strip_prefix('.') {
        // `\d+\.?\d*`: digits, then a point and any digits.
        Some(after) if whole > 0 => &after[digits(after)..],
        // `\.\d+`: a point and at least one digit.
        Some(after) if digits(after) > 0 => &after[digits(after)..],
        // `\d+` without a point.
        None if whole > 0 => rest,
        // No digit before the point, nor after it.
        Some(_) | None => return false,
    };
    match rest.strip_prefix(['e', 'E']) {
        None => rest.is_empty(),
        Some(exponent) => {
            let exponent = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
            !exponent.is_empty() && digits(exponent) == exponent.len()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{guarded_csv_text, is_plain_number, runs_as_formula};

    #[test]
    fn a_plain_number_is_what_the_web_reads_as_one() {
        for text in [
            "5", "-5", "+3.5", "1.", ".5", "-.5", "1e3", "1E-3", "+1e400",
        ] {
            assert!(is_plain_number(text), "{text:?}");
        }
        for text in [
            "", "-", "+", ".", "--5", "+-5", "1e", "1e+", "e3", "1.2.3", "1x",
        ] {
            assert!(!is_plain_number(text), "{text:?}");
        }
    }

    #[test]
    fn a_guarded_text_is_written_after_an_apostrophe() {
        assert_eq!(guarded_csv_text("=1+1"), "'=1+1");
        assert_eq!(guarded_csv_text("plain"), "plain");
        assert!(runs_as_formula("\t1"), "a leading tab, whatever follows");
    }
}
