//! The handle of an account (its `username`): the name it is @mentioned by, its own in
//! any letter case. An account that chooses none gets one made of its email address:
//! the part before the `@` ([`derive_handle_base`]), as it is or numbered
//! ([`numbered_handles`]), or else with a random number ([`random_handle`]); the store
//! takes the first that nobody has.

use uuid::Uuid;

use crate::auth::{AuthParamError, USERNAME_MAX_LENGTH, is_hidden_in_name};
use crate::refusal::RefusalReason;

/// The handle made of an address that has nothing usable before its `@`.
pub const FALLBACK_HANDLE: &str = "user";

/// The highest number of a numbered handle: `base`, `base-2` … `base-20`.
pub const LAST_NUMBERED_HANDLE: u32 = 20;

/// The numbers of a random handle (`base-1000` … `base-9999`): four digits.
const RANDOM_NUMBERS: std::ops::RangeInclusive<u32> = 1000..=9999;

/// The longest suffix a made handle gets: a `-` and four digits.
const LONGEST_SUFFIX: usize = 5;

/// The longest base of a made handle, in characters (all ASCII): room is left for the
/// longest suffix, so that every candidate is a handle ([`USERNAME_MAX_LENGTH`]).
pub const HANDLE_BASE_MAX_LENGTH: usize = USERNAME_MAX_LENGTH - LONGEST_SUFFIX;

const _: () = assert!(
    LAST_NUMBERED_HANDLE < *RANDOM_NUMBERS.start(),
    "a numbered handle is never one of the random ones"
);

/// The characters a made handle keeps between its letters and digits.
fn is_separator(c: char) -> bool {
    matches!(c, '.' | '_' | '-')
}

/// The base of the handle an account that chose none is given, made of its email
/// address: the part before the `@` without a `+tag`, in lower case, of ASCII letters,
/// digits, `.`, `_` and `-` only (every run of other characters is one `-`), without
/// those separators at either end, and at most [`HANDLE_BASE_MAX_LENGTH`] characters.
/// [`FALLBACK_HANDLE`] where nothing is left.
///
/// `young+test@a.com` and `Young@b.com` both give `young`: who has it is the store's
/// to ask ([`numbered_handles`]).
#[must_use]
pub fn derive_handle_base(email: &str) -> String {
    let local = email.trim().split('@').next().unwrap_or_default();
    let untagged = local.split('+').next().unwrap_or_default();
    let mut base = String::with_capacity(untagged.len());
    let mut in_other_run = false;
    for c in untagged.chars() {
        if c.is_ascii_alphanumeric() || is_separator(c) {
            base.push(c.to_ascii_lowercase());
            in_other_run = false;
        } else if !in_other_run {
            if !base.ends_with('-') {
                base.push('-');
            }
            in_other_run = true;
        }
    }
    let trimmed = base.trim_matches(is_separator);
    // All ASCII: as many bytes as characters, and a cut falls between two.
    let clamped = trimmed
        .get(..HANDLE_BASE_MAX_LENGTH)
        .unwrap_or(trimmed)
        .trim_end_matches(is_separator);
    if clamped.is_empty() {
        FALLBACK_HANDLE.to_owned()
    } else {
        clamped.to_owned()
    }
}

/// The handles tried first for an account whose base is `base`, in order: `base`,
/// `base-2`, `base-3` … `base-20` ([`LAST_NUMBERED_HANDLE`]).
pub fn numbered_handles(base: &str) -> impl Iterator<Item = String> {
    std::iter::once(base.to_owned())
        .chain((2..=LAST_NUMBERED_HANDLE).map(move |number| format!("{base}-{number}")))
}

/// `base` with a random four-digit number (`base-4821`): what is tried once every
/// numbered handle of the base is somebody's.
#[must_use]
pub fn random_handle(base: &str) -> String {
    // The last four bytes of a version 7 UUID are random, whatever its counter.
    let random = Uuid::now_v7().as_bytes()[12..]
        .iter()
        .fold(0u32, |number, byte| (number << 8) | u32::from(*byte));
    let span = RANDOM_NUMBERS.end() - RANDOM_NUMBERS.start() + 1;
    format!("{base}-{}", RANDOM_NUMBERS.start() + random % span)
}

/// The numbered or random handle made of `email` ([`numbered_handles`],
/// [`random_handle`]) that `password` is, compared as a password is with a handle
/// (without the white space around it, in any letter case): `base-` and digits, in lower
/// case. `None` for any other password, which then goes no further. The base itself
/// needs none of this: a password that is the base is refused as it is checked.
#[must_use]
pub fn made_handle_in_password(email: &str, password: &str) -> Option<String> {
    let normalized = password.trim().to_lowercase();
    let base = derive_handle_base(email);
    let number = normalized.strip_prefix(base.as_str())?.strip_prefix('-')?;
    let is_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then_some(normalized)
}

/// Whether `raw`, a `username` sent with a new account, chooses a handle: anything but
/// nothing or plain spaces. White space a handle may not hold (a line break, a tab, a
/// line or paragraph separator) is no blank but a choice, which [`handle`] refuses:
/// were it read as none, it would pass by every rule of a handle, its length too.
#[must_use]
pub fn chooses_handle(raw: &str) -> bool {
    !raw.trim().is_empty() || has_refused_character(raw)
}

/// Whether `raw` holds a character no handle has: `@` (a handle is no address), a
/// control character, or one that shows nothing, breaks a line or turns the text around.
fn has_refused_character(raw: &str) -> bool {
    raw.contains('@') || raw.chars().any(is_hidden_in_name)
}

/// Reads a handle a person chooses (`username`): without the white space around it,
/// not blank, at most [`USERNAME_MAX_LENGTH`] characters, and without `@` (a handle is
/// no address), control characters, or characters that show nothing, break a line or
/// turn the text around. Returns the handle to store.
///
/// # Errors
///
/// Returns an [`AuthParamError`] for `username`: [`RefusalReason::InvalidCharacters`] for
/// a character it may not have, before all else (a line break is such a character, even
/// where nothing else is sent), [`RefusalReason::Required`] if it is blank, and
/// [`RefusalReason::TooLong`] if it is longer.
pub fn handle(raw: &str) -> Result<String, AuthParamError> {
    if has_refused_character(raw) {
        return Err(AuthParamError::new(
            "username",
            RefusalReason::InvalidCharacters,
            "username must not contain '@' or control characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AuthParamError::new(
            "username",
            RefusalReason::Required,
            "username is required",
        ));
    }
    if trimmed.chars().count() > USERNAME_MAX_LENGTH {
        return Err(AuthParamError::new(
            "username",
            RefusalReason::TooLong,
            format!("username must be at most {USERNAME_MAX_LENGTH} characters"),
        ));
    }
    Ok(trimmed.to_owned())
}

/// Reads the `username` member of a change of account (`patchMe`): a string that
/// [`handle`] reads.
///
/// # Errors
///
/// Returns an [`AuthParamError`] for `username`: [`RefusalReason::Invalid`] for what is no
/// string, and what [`handle`] returns for a string it refuses.
pub fn handle_member(value: &serde_json::Value) -> Result<String, AuthParamError> {
    match value {
        serde_json::Value::String(raw) => handle(raw),
        _ => Err(AuthParamError::new(
            "username",
            RefusalReason::Invalid,
            "username must be a string",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_is_the_part_before_the_at_in_lower_case() {
        assert_eq!(derive_handle_base("young@companyA.com"), "young");
        assert_eq!(derive_handle_base("  Young.Kim@b.test "), "young.kim");
        assert_eq!(derive_handle_base("ada_l-1@y.z"), "ada_l-1");
    }

    #[test]
    fn a_tag_after_a_plus_is_left_out() {
        assert_eq!(derive_handle_base("young+test@a.com"), "young");
        assert_eq!(derive_handle_base("young+a+b@a.com"), "young");
        assert_eq!(derive_handle_base("+tag@a.com"), FALLBACK_HANDLE);
    }

    #[test]
    fn a_run_of_other_characters_is_one_dash_and_none_at_either_end() {
        assert_eq!(derive_handle_base("a%b$c@x.test"), "a-b-c");
        assert_eq!(derive_handle_base("a%$#b@x.test"), "a-b");
        assert_eq!(derive_handle_base("a-%b@x.test"), "a-b");
        assert_eq!(derive_handle_base("kim한글@x.test"), "kim");
        assert_eq!(derive_handle_base("한글kim@x.test"), "kim");
        assert_eq!(derive_handle_base("a한b@x.test"), "a-b");
        assert_eq!(derive_handle_base("._-young-._@x.test"), "young");
    }

    #[test]
    fn nothing_usable_is_the_fallback() {
        for email in ["", "@x.test", "한글@x.test", "._-@x.test", "!#$%@x.test"] {
            assert_eq!(derive_handle_base(email), FALLBACK_HANDLE, "{email:?}");
        }
    }

    #[test]
    fn a_long_base_leaves_room_for_every_suffix() {
        let local = "a".repeat(200);
        let base = derive_handle_base(&format!("{local}@x.test"));
        assert_eq!(base.len(), HANDLE_BASE_MAX_LENGTH);
        let longest = format!("{base}-9999");
        assert_eq!(longest.chars().count(), USERNAME_MAX_LENGTH);
        assert_eq!(handle(&longest), Ok(longest.clone()));
        // A cut that falls just after a separator leaves none at the end.
        let dotted = format!("{}.b", "a".repeat(HANDLE_BASE_MAX_LENGTH - 1));
        let base = derive_handle_base(&format!("{dotted}@x.test"));
        assert_eq!(base, "a".repeat(HANDLE_BASE_MAX_LENGTH - 1));
    }

    #[test]
    fn every_made_handle_is_one_a_person_could_choose() {
        for email in ["young@a.test", "x%y@z.test", "@z.test", &"q".repeat(80)] {
            let base = derive_handle_base(email);
            for candidate in numbered_handles(&base).chain([random_handle(&base)]) {
                assert_eq!(handle(&candidate), Ok(candidate.clone()), "{email:?}");
            }
        }
    }

    #[test]
    fn the_numbered_handles_run_from_the_base_to_twenty() {
        let all: Vec<String> = numbered_handles("young").collect();
        assert_eq!(all.len(), 20);
        assert_eq!(all[0], "young");
        assert_eq!(all[1], "young-2");
        assert_eq!(all[19], "young-20");
    }

    #[test]
    fn a_random_handle_has_four_digits() {
        for _ in 0..200 {
            let made = random_handle("young");
            let number: u32 = made
                .strip_prefix("young-")
                .and_then(|digits| digits.parse().ok())
                .expect("young- and a number");
            assert!(RANDOM_NUMBERS.contains(&number), "{made}");
        }
    }

    #[test]
    fn a_handle_member_is_a_string() {
        assert_eq!(
            handle_member(&serde_json::json!(" ada ")),
            Ok("ada".to_owned())
        );
        for other in [
            serde_json::json!(null),
            serde_json::json!(7),
            serde_json::json!([]),
        ] {
            assert_eq!(
                handle_member(&other).map_err(|error| error.reason()),
                Err(RefusalReason::Invalid),
                "{other}"
            );
        }
    }

    #[test]
    fn a_chosen_handle_is_trimmed_and_refused_by_its_rules() {
        assert_eq!(handle("  ada  "), Ok("ada".to_owned()));
        assert_eq!(handle("한글 이름"), Ok("한글 이름".to_owned()));
        let refused = |raw: &str| handle(raw).map_err(|error| error.reason());
        assert_eq!(refused("   "), Err(RefusalReason::Required));
        assert_eq!(refused("a@b"), Err(RefusalReason::InvalidCharacters));
        assert_eq!(refused("a\u{200B}b"), Err(RefusalReason::InvalidCharacters));
        assert_eq!(refused("a\nb"), Err(RefusalReason::InvalidCharacters));
        assert_eq!(refused(&"x".repeat(65)), Err(RefusalReason::TooLong));
        assert_eq!(handle(&"x".repeat(64)).map(|h| h.len()), Ok(64));
    }

    #[test]
    fn a_password_that_is_a_made_handle_is_told_and_no_other() {
        let email = "Alexander+work@two.test";
        assert_eq!(
            made_handle_in_password(email, " Alexander-2 "),
            Some("alexander-2".to_owned())
        );
        assert_eq!(
            made_handle_in_password(email, "alexander-4821"),
            Some("alexander-4821".to_owned())
        );
        for other in [
            "alexander",
            "alexander-",
            "alexander-2x",
            "alexander-two",
            "xalexander-2",
            "alex-2",
            "Pa$$word-2",
            "",
        ] {
            assert_eq!(made_handle_in_password(email, other), None, "{other:?}");
        }
        assert_eq!(
            made_handle_in_password("%%@x.test", "user-3"),
            Some("user-3".to_owned()),
            "the fallback's too"
        );
    }

    /// White space a handle may not hold is refused for its characters, not read as
    /// blank, wherever it stands and however long it runs.
    #[test]
    fn white_space_a_handle_may_not_hold_is_a_refused_choice() {
        let long = "\n".repeat(100);
        for raw in [
            "\n", "\r\n", "\t", " \n ", "\u{0085}", "\u{2028}", "\u{2029}", "\u{000B}", "\u{000C}",
            " \t\n ", &long,
        ] {
            assert!(chooses_handle(raw), "{raw:?}");
            assert_eq!(
                handle(raw).map_err(|error| error.reason()),
                Err(RefusalReason::InvalidCharacters),
                "{raw:?}"
            );
        }
        for blank in ["", " ", "   "] {
            assert!(!chooses_handle(blank), "{blank:?}");
        }
        assert!(chooses_handle("@"));
    }
}
