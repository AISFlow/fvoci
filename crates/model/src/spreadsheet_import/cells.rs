//! The text of a cell read as the value of a property of a type: a box, a number, a
//! day, a web address, an email address, or choices. The same rules decide what a
//! column is inferred as ([`super::infer_column`]) and what a card is given
//! ([`super::plan_cards`]); `contracts/spreadsheet-vectors.json` holds them for the web
//! app's in-memory backend as well.

use std::collections::HashSet;

use crate::card_property::is_email_entry;
use crate::date_value::is_calendar_date;

/// The words of a checked box, in lowercase.
const CHECKED: [&str; 10] = [
    "true", "yes", "y", "1", "o", "예", "완료", "✓", "✔", "checked",
];
/// The words of an unchecked box, in lowercase.
const UNCHECKED: [&str; 9] = [
    "false",
    "no",
    "n",
    "0",
    "x",
    "아니오",
    "아니요",
    "미완료",
    "unchecked",
];

/// Whether `text` says a box is checked (`Some(true)`), unchecked (`Some(false)`), or
/// neither, in any case and around white space.
#[must_use]
pub fn parse_checkbox(text: &str) -> Option<bool> {
    let word = text.trim().to_lowercase();
    if CHECKED.contains(&word.as_str()) {
        Some(true)
    } else if UNCHECKED.contains(&word.as_str()) {
        Some(false)
    } else {
        None
    }
}

/// `text` as the value of a number property, if it is a finite number: a sign, digits
/// grouped by commas in threes or not at all, a decimal part, an exponent. The value
/// has no commas and no `+`, and a digit before its point (`.5` is `0.5`).
#[must_use]
pub fn parse_number(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
        None => (unsigned, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let whole = plain_whole(whole)?;
    if let Some(fraction) = fraction
        && (fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    if whole.is_empty() && fraction.is_none() {
        return None;
    }
    if let Some(exponent) = exponent {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
    }
    let mut value = String::with_capacity(trimmed.len() + 1);
    if negative {
        value.push('-');
    }
    value.push_str(if whole.is_empty() { "0" } else { &whole });
    if let Some(fraction) = fraction {
        value.push('.');
        value.push_str(fraction);
    }
    if let Some(exponent) = exponent {
        value.push('e');
        value.push_str(exponent);
    }
    let finite = value.parse::<f64>().is_ok_and(f64::is_finite);
    finite.then_some(value)
}

/// The digits of the whole part of a number without its commas: digits alone, or
/// grouped by commas in threes after one to three digits. `None` for anything else.
fn plain_whole(whole: &str) -> Option<String> {
    if !whole.contains(',') {
        return whole
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| whole.to_owned());
    }
    let mut groups = whole.split(',');
    let first = groups.next()?;
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut digits = first.to_owned();
    for group in groups {
        if group.len() != 3 || !group.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.push_str(group);
    }
    Some(digits)
}

/// `text` as a calendar day (`YYYY-MM-DD`), if it names one: `2026-03-05`,
/// `2026.03.05`, `2026/3/5`, `2026. 3. 5.`, or `2026년 3월 5일`, one separator
/// throughout; with a time after it left out, where it is a time: after `T` in ISO 8601
/// (`2026-03-05T14:30:00Z`), or after white space, of 24 hours or of a half day
/// (`2026-03-05 14:30`, `2026-03-05 2:30 PM`, `2026. 3. 5. 오후 2:30`).
#[must_use]
pub fn parse_day(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let (year, rest) = take_digits(trimmed, 4, 4)?;
    let ([month, day], rest) = if rest.starts_with(['년', ' ']) && trimmed.contains('년') {
        korean_month_day(rest)?
    } else {
        separated_month_day(rest)?
    };
    if !(1..=9999).contains(&year) || !trailing_is_time_or_end(rest) {
        return None;
    }
    let formatted = format!("{year:04}-{month:02}-{day:02}");
    is_calendar_date(&formatted).then_some(formatted)
}

/// The number the ASCII digits at the start of `text` make, `least..=most` of them, and
/// what follows them.
fn take_digits(text: &str, least: usize, most: usize) -> Option<(u32, &str)> {
    let length = text.bytes().take_while(u8::is_ascii_digit).count();
    if !(least..=most).contains(&length) {
        return None;
    }
    let (digits, rest) = text.split_at(length);
    Some((digits.parse().ok()?, rest))
}

/// The month and day after a year of `2026-03-05`, `2026/3/5`, `2026.3.5` or
/// `2026. 3. 5.`: the same separator before each (a dot may have one space after it),
/// and a dot after the day where the separator is one.
fn separated_month_day(rest: &str) -> Option<([u32; 2], &str)> {
    let separator = rest
        .chars()
        .next()
        .filter(|c| matches!(c, '-' | '/' | '.'))?;
    // A dot may be followed by one space (`2026. 3. 5.`); each separator is the first's.
    let lead = if separator == '.' && rest[1..].starts_with(' ') {
        ". "
    } else {
        &rest[..1]
    };
    let (month, rest) = take_digits(rest.strip_prefix(lead)?, 1, 2)?;
    let (day, mut rest) = take_digits(rest.strip_prefix(lead)?, 1, 2)?;
    if separator == '.' {
        rest = rest.strip_prefix('.').unwrap_or(rest);
    }
    Some(([month, day], rest))
}

/// The month and day after a year of `2026년 3월 5일`, white space around each part
/// let be, `일` left out or not.
fn korean_month_day(rest: &str) -> Option<([u32; 2], &str)> {
    let rest = rest.trim_start().strip_prefix('년')?.trim_start();
    let (month, rest) = take_digits(rest, 1, 2)?;
    let rest = rest.trim_start().strip_prefix('월')?.trim_start();
    let (day, rest) = take_digits(rest, 1, 2)?;
    let trimmed = rest.trim_start();
    Some(([month, day], trimmed.strip_prefix('일').unwrap_or(rest)))
}

/// Whether what follows a day's text is nothing; after `T`, a time of ISO 8601
/// (`14:30`, `14:30:00.5Z`, `14:30+09:00`); or after white space, a time of 24 hours
/// (`14:30`, `9:05:30`) or of a half day (`2:30 PM`, `오후 2:30`).
fn trailing_is_time_or_end(rest: &str) -> bool {
    if rest.trim().is_empty() {
        return true;
    }
    if let Some(time) = rest.strip_prefix('T') {
        return iso_time(time);
    }
    rest.starts_with(char::is_whitespace) && clock_time(rest.trim())
}

/// Whether `text` is a time of ISO 8601: `HH:MM`, seconds and their fraction if any,
/// then `Z` or an offset if any.
fn iso_time(text: &str) -> bool {
    let Some((hours, minutes, rest)) = hours_and_minutes(text, 2) else {
        return false;
    };
    let rest = seconds_after(rest).unwrap_or(rest);
    let zone_ok = match rest.chars().next() {
        None => true,
        Some('Z' | 'z') => rest.len() == 1,
        Some('+' | '-') => {
            let zone = rest[1..].replace(':', "");
            zone.len() == 4
                && zone.bytes().all(|byte| byte.is_ascii_digit())
                && zone[..2].parse::<u32>().is_ok_and(|hours| hours <= 23)
                && zone[2..].parse::<u32>().is_ok_and(|minutes| minutes <= 59)
        }
        Some(_) => false,
    };
    hours <= 23 && minutes <= 59 && zone_ok
}

/// Whether `text` is a time of a clock: of 24 hours, or of a half day with `AM`/`PM`
/// after it or `오전`/`오후` before it (any case, one space between or none).
fn clock_time(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let (half_day, time) = if let Some(time) = lower
        .strip_prefix("오전")
        .or_else(|| lower.strip_prefix("오후"))
    {
        (true, time.trim_start())
    } else if let Some(time) = lower
        .strip_suffix("am")
        .or_else(|| lower.strip_suffix("pm"))
    {
        (true, time.trim_end())
    } else {
        (false, lower.as_str())
    };
    let Some((hours, minutes, rest)) = hours_and_minutes(time, 1) else {
        return false;
    };
    let rest = seconds_after(rest).unwrap_or(rest);
    let hours_ok = if half_day {
        (1..=12).contains(&hours)
    } else {
        hours <= 23
    };
    rest.is_empty() && hours_ok && minutes <= 59
}

/// The hours (`least` or two digits) and minutes (two digits) at the start of `text`,
/// between a colon, and what follows them.
fn hours_and_minutes(text: &str, least: usize) -> Option<(u32, u32, &str)> {
    let (hours, rest) = take_digits(text, least, 2)?;
    let (minutes, rest) = take_digits(rest.strip_prefix(':')?, 2, 2)?;
    Some((hours, minutes, rest))
}

/// What follows `:SS` (up to 59) and a fraction of it, if `text` starts with them.
fn seconds_after(text: &str) -> Option<&str> {
    let (seconds, rest) = take_digits(text.strip_prefix(':')?, 2, 2)?;
    if seconds > 59 {
        return None;
    }
    Some(rest.strip_prefix('.').map_or(rest, |fraction| {
        fraction.trim_start_matches(|c: char| c.is_ascii_digit())
    }))
}

/// Whether `text` is a web address: `http://` or `https://`, something after it, and no
/// white space.
#[must_use]
pub fn is_web_address(text: &str) -> bool {
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|rest| !rest.is_empty()) && !trimmed.chars().any(char::is_whitespace)
}

/// Whether `text` is an email address: `local@domain.tld`, as an email property takes.
#[must_use]
pub fn is_email_address(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty() && is_email_entry(trimmed)
}

/// The choices a cell of a `multiSelect` column names: what is between its commas and
/// semicolons, without white space around it, each once, in order.
#[must_use]
pub fn split_choices(text: &str) -> Vec<String> {
    choices_of(text).map(str::to_owned).collect()
}

/// The choices of [`split_choices`] as they are found, so that who wants the first few
/// reads no further: in time linear in the text, each choice remembered once.
pub(super) fn choices_of(text: &str) -> impl Iterator<Item = &str> {
    let mut seen = HashSet::new();
    text.split([',', ';', '\n'])
        .map(str::trim)
        .filter(move |choice| !choice.is_empty() && seen.insert(*choice))
}
