//! RFC 5545 iCalendar (`.ics`) serialization with UTF-8-safe 75-octet folding, CRLF line
//! endings, text escaping, and CRLF-injection defense.

use std::fmt::Write as _;

use fvoci_model::{add_days, is_calendar_date};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// Maximum content-line length in UTF-8 octets excluding CRLF (RFC 5545 Section 3.1).
pub(crate) const ICS_LINE_LIMIT_OCTETS: usize = 75;

/// Default duration of a timed deadline or study meeting event (1 hour).
pub(crate) const TIMED_EVENT_DURATION_MILLIS: i64 = 60 * 60 * 1_000;

/// When an event starts and ends on the calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CalendarEventTime {
    /// Whole-day calendar date (`YYYY-MM-DD`); serialized with exclusive next-day `DTEND`.
    AllDay { date: String },
    /// Point-in-time event in UTC milliseconds (`start_millis < end_millis`).
    Timed { start_millis: i64, end_millis: i64 },
}

/// One normalized calendar event ready to be serialized as an RFC 5545 `VEVENT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CalendarEvent {
    /// Globally unique, stable event identifier (`<kind>-<id>@fvoci`).
    pub(crate) uid: String,
    /// Unescaped summary text.
    pub(crate) summary: String,
    /// Optional unescaped description text.
    pub(crate) description: Option<String>,
    /// Optional unescaped location text.
    pub(crate) location: Option<String>,
    /// Static RFC 5545 `CATEGORIES` value (e.g. `CARD`, `COURSE,MEETING`, `REVIEW`).
    pub(crate) categories: &'static str,
    /// Start and end timing.
    pub(crate) time: CalendarEventTime,
    /// Optional RFC 5545 `RRULE` value (without the `RRULE:` prefix), emitted for
    /// due-anchored recurring cards due on a date (`Recurrence::to_rrule`).
    pub(crate) rrule: Option<String>,
    /// Last modification time in milliseconds since the Unix epoch.
    pub(crate) updated_at: i64,
    /// UTC milliseconds used for deterministic ordering and prioritizing upcoming items.
    pub(crate) sort_key_millis: i64,
}

/// Returns whether `event` is upcoming: an all-day event is upcoming while its calendar
/// date is on or after `today_date`, and a timed event is upcoming while its timestamp is
/// at or after `now_millis`.
fn is_upcoming(event: &CalendarEvent, now_millis: i64, today_date: &str) -> bool {
    match &event.time {
        CalendarEventTime::AllDay { date } => date.as_str() >= today_date,
        CalendarEventTime::Timed { .. } => event.sort_key_millis >= now_millis,
    }
}

/// Prioritizes upcoming events (soonest first) ahead of past events (most recent first),
/// truncates to `limit`, and sorts the retained items in ascending chronological order
/// (`sort_key_millis`, then `uid`).
pub(crate) fn prioritize_and_cap(
    events: &mut Vec<CalendarEvent>,
    now_millis: i64,
    today_date: &str,
    limit: usize,
) {
    events.sort_by(|a, b| {
        let a_future = is_upcoming(a, now_millis, today_date);
        let b_future = is_upcoming(b, now_millis, today_date);
        match (a_future, b_future) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (true, true) => a
                .sort_key_millis
                .cmp(&b.sort_key_millis)
                .then_with(|| a.uid.cmp(&b.uid)),
            (false, false) => b
                .sort_key_millis
                .cmp(&a.sort_key_millis)
                .then_with(|| a.uid.cmp(&b.uid)),
        }
    });
    events.truncate(limit);
    events.sort_by(|a, b| {
        a.sort_key_millis
            .cmp(&b.sort_key_millis)
            .then_with(|| a.uid.cmp(&b.uid))
    });
}

/// Renders a complete RFC 5545 `VCALENDAR` document with CRLF line endings and 75-octet
/// line folding.
pub(crate) fn render_calendar(
    calendar_name: &str,
    now_millis: i64,
    events: &[CalendarEvent],
) -> String {
    let mut out = String::with_capacity(256 + events.len() * 256);
    push_folded_line(&mut out, "BEGIN:VCALENDAR");
    push_folded_line(&mut out, "VERSION:2.0");
    push_folded_line(&mut out, "PRODID:-//fvoci//Calendar Feed//EN");
    push_folded_line(&mut out, "CALSCALE:GREGORIAN");
    push_folded_line(&mut out, "METHOD:PUBLISH");
    let escaped_name = escape_text(calendar_name);
    push_folded_line(&mut out, &format!("X-WR-CALNAME:{escaped_name}"));
    push_folded_line(&mut out, "REFRESH-INTERVAL;VALUE=DURATION:PT1H");
    push_folded_line(&mut out, "X-PUBLISHED-TTL:PT1H");

    let dtstamp = format_utc_datetime(now_millis).unwrap_or_else(|| "19700101T000000Z".to_owned());
    for event in events {
        push_event(&mut out, &dtstamp, event);
    }

    push_folded_line(&mut out, "END:VCALENDAR");
    out
}

/// Converts a `YYYY-MM-DD` calendar date to UTC midnight epoch milliseconds for sorting.
pub(crate) fn date_midnight_utc_millis(date: &str) -> Option<i64> {
    if !is_calendar_date(date) {
        return None;
    }
    let parsed: Date = date.parse().ok()?;
    let ts = TimeZone::UTC.to_timestamp(parsed.at(0, 0, 0, 0)).ok()?;
    Some(ts.as_millisecond())
}

/// Escapes an RFC 5545 `TEXT` value (`\`, `;`, `,`, and line breaks) and strips forbidden
/// ASCII control characters so untrusted user text cannot inject properties or headers.
pub(crate) fn escape_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Formats epoch milliseconds as an RFC 5545 UTC `DATE-TIME` (`YYYYMMDDTHHMMSSZ`),
/// returning `None` if outside calendar years 1 to 9999.
pub(crate) fn format_utc_datetime(millis: i64) -> Option<String> {
    let ts = Timestamp::from_millisecond(millis).ok()?;
    let dt = TimeZone::UTC.to_datetime(ts);
    let year = dt.year();
    if !(1..=9999).contains(&year) {
        return None;
    }
    let mut formatted = String::with_capacity(16);
    let _ = write!(
        formatted,
        "{year:04}{:02}{:02}T{:02}{:02}{:02}Z",
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    );
    Some(formatted)
}

/// Appends one RFC 5545 content line, folding on UTF-8 character boundaries so neither
/// the initial line nor any space-prefixed continuation line exceeds 75 octets.
pub(crate) fn push_folded_line(out: &mut String, line: &str) {
    let mut line_octets = 0_usize;
    let mut is_first_segment = true;
    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        let max_octets = if is_first_segment {
            ICS_LINE_LIMIT_OCTETS
        } else {
            ICS_LINE_LIMIT_OCTETS - 1
        };
        if line_octets > 0 && line_octets + ch_len > max_octets {
            out.push_str("\r\n ");
            line_octets = 0;
            is_first_segment = false;
        }
        out.push(ch);
        line_octets += ch_len;
    }
    out.push_str("\r\n");
}

fn push_event(out: &mut String, dtstamp: &str, event: &CalendarEvent) {
    let Some((dtstart_line, dtend_line)) = event_time_lines(&event.time) else {
        return;
    };
    push_folded_line(out, "BEGIN:VEVENT");
    push_folded_line(out, &format!("UID:{}", escape_text(&event.uid)));
    push_folded_line(out, &format!("DTSTAMP:{dtstamp}"));
    push_folded_line(out, &dtstart_line);
    push_folded_line(out, &dtend_line);
    if let Some(rrule) = event.rrule.as_deref().filter(|s| !s.is_empty()) {
        push_folded_line(out, &format!("RRULE:{rrule}"));
    }
    push_folded_line(out, &format!("SUMMARY:{}", escape_text(&event.summary)));
    if let Some(description) = event.description.as_deref().filter(|s| !s.is_empty()) {
        push_folded_line(out, &format!("DESCRIPTION:{}", escape_text(description)));
    }
    if let Some(location) = event.location.as_deref().filter(|s| !s.is_empty()) {
        push_folded_line(out, &format!("LOCATION:{}", escape_text(location)));
    }
    push_folded_line(out, &format!("CATEGORIES:{}", event.categories));
    if let Some(modified) = format_utc_datetime(event.updated_at) {
        push_folded_line(out, &format!("LAST-MODIFIED:{modified}"));
    }
    push_folded_line(out, "END:VEVENT");
}

fn event_time_lines(time: &CalendarEventTime) -> Option<(String, String)> {
    match time {
        CalendarEventTime::AllDay { date } => {
            let start = compact_date(date)?;
            let next_day = add_days(date, 1)?;
            let end = compact_date(&next_day)?;
            Some((
                format!("DTSTART;VALUE=DATE:{start}"),
                format!("DTEND;VALUE=DATE:{end}"),
            ))
        }
        CalendarEventTime::Timed {
            start_millis,
            end_millis,
        } => {
            let start = format_utc_datetime(*start_millis)?;
            let end_ms = (*end_millis).max(*start_millis);
            let end = format_utc_datetime(end_ms)?;
            Some((format!("DTSTART:{start}"), format!("DTEND:{end}")))
        }
    }
}

fn compact_date(date: &str) -> Option<String> {
    if !is_calendar_date(date) {
        return None;
    }
    Some(date.replace('-', ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_strict_rfc5545_lines(ics: &str) {
        assert!(ics.ends_with("\r\n"), "ICS must end with CRLF");
        let without_crlf = ics.replace("\r\n", "");
        assert!(
            !without_crlf.contains('\r') && !without_crlf.contains('\n'),
            "ICS must contain only CRLF line breaks, never bare CR or LF"
        );
        for line in ics.split("\r\n") {
            assert!(
                line.len() <= ICS_LINE_LIMIT_OCTETS,
                "line exceeds {ICS_LINE_LIMIT_OCTETS} octets ({} bytes): {line:?}",
                line.len()
            );
        }
    }

    fn unfold(ics: &str) -> Vec<String> {
        ics.replace("\r\n ", "")
            .split("\r\n")
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn renders_empty_calendar_with_required_headers_and_crlf() {
        let ics = render_calendar("fvoci", 1_764_633_600_000, &[]);
        assert_strict_rfc5545_lines(&ics);
        let lines = unfold(&ics);
        assert_eq!(lines.first().map(String::as_str), Some("BEGIN:VCALENDAR"));
        assert_eq!(lines.last().map(String::as_str), Some("END:VCALENDAR"));
        assert!(lines.contains(&"VERSION:2.0".to_owned()));
        assert!(lines.contains(&"PRODID:-//fvoci//Calendar Feed//EN".to_owned()));
        assert!(lines.contains(&"CALSCALE:GREGORIAN".to_owned()));
        assert!(lines.contains(&"METHOD:PUBLISH".to_owned()));
    }

    #[test]
    fn folds_ascii_korean_and_emoji_at_75_octet_boundaries_without_splitting_utf8() {
        let summary = format!(
            "{}한글테스트🎉{}",
            "a".repeat(65),
            "가나다라마바사🎉".repeat(6)
        );
        let event = CalendarEvent {
            uid: "card-1@fvoci".to_owned(),
            summary: summary.clone(),
            description: Some(format!("설명: {}", "끝없는테스트🔥".repeat(20))),
            location: None,
            categories: "CARD",
            time: CalendarEventTime::AllDay {
                date: "2026-12-31".to_owned(),
            },
            rrule: None,
            updated_at: 1_764_633_600_000,
            sort_key_millis: 1_764_633_600_000,
        };
        let ics = render_calendar("fvoci (테스트사용자)", 1_764_633_600_000, &[event]);
        assert_strict_rfc5545_lines(&ics);
        let lines = unfold(&ics);
        assert!(lines.contains(&format!("SUMMARY:{}", escape_text(&summary))));
        assert!(lines.contains(&"DTSTART;VALUE=DATE:20261231".to_owned()));
        assert!(lines.contains(&"DTEND;VALUE=DATE:20270101".to_owned()));
    }

    #[test]
    fn escapes_special_chars_and_blocks_crlf_injection() {
        let payload = "Real title\r\nBEGIN:VEVENT\r\nSUMMARY:Injected;evil,text\\slash\nline2\rline3\0ctrl\x07end";
        let event = CalendarEvent {
            uid: "meeting-1@fvoci".to_owned(),
            summary: payload.to_owned(),
            description: Some("Desc;\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nSUMMARY:Fake".to_owned()),
            location: Some("Room A, B; C\\\r\nATTACH:https://evil.example".to_owned()),
            categories: "COURSE,MEETING",
            time: CalendarEventTime::Timed {
                start_millis: 1_764_633_600_000,
                end_millis: 1_764_637_200_000,
            },
            rrule: None,
            updated_at: 1_764_633_600_000,
            sort_key_millis: 1_764_633_600_000,
        };
        let ics = render_calendar("fvoci\r\nBEGIN:VEVENT", 1_764_633_600_000, &[event]);
        assert_strict_rfc5545_lines(&ics);
        let lines = unfold(&ics);
        let begin_events = lines
            .iter()
            .filter(|l| l.as_str() == "BEGIN:VEVENT")
            .count();
        let end_events = lines.iter().filter(|l| l.as_str() == "END:VEVENT").count();
        assert_eq!(begin_events, 1, "CRLF injection must never add a VEVENT");
        assert_eq!(end_events, 1, "CRLF injection must never close a VEVENT");
        assert!(
            !lines.iter().any(|l| l.starts_with("ATTACH:")),
            "CRLF injection must never add an ATTACH property"
        );
        let summary_line = lines
            .iter()
            .find(|l| l.starts_with("SUMMARY:"))
            .expect("summary line");
        assert_eq!(
            summary_line,
            r"SUMMARY:Real title\nBEGIN:VEVENT\nSUMMARY:Injected\;evil\,text\\slash\nline2\nline3ctrlend"
        );
    }

    #[test]
    fn prioritize_and_cap_keeps_upcoming_first_and_sorts_chronologically() {
        let now = 1_000_000;
        let mut events: Vec<CalendarEvent> = (0..600)
            .map(|idx| {
                // 400 past events (idx 0..400), 200 future events (idx 400..600)
                let sort_key = if idx < 400 {
                    now - (400 - idx) * 1000
                } else {
                    now + (idx - 400) * 1000
                };
                CalendarEvent {
                    uid: format!("ev-{idx:04}@fvoci"),
                    summary: format!("Event {idx}"),
                    description: None,
                    location: None,
                    categories: "CARD",
                    time: CalendarEventTime::Timed {
                        start_millis: sort_key,
                        end_millis: sort_key + 1000,
                    },
                    rrule: None,
                    updated_at: now,
                    sort_key_millis: sort_key,
                }
            })
            .collect();

        prioritize_and_cap(&mut events, now, "1970-01-01", 500);
        assert_eq!(events.len(), 500);
        // Should keep all 200 future events plus the 300 most recent past events (idx 100..600).
        assert_eq!(
            events.first().map(|e| e.uid.as_str()),
            Some("ev-0100@fvoci")
        );
        assert_eq!(events.last().map(|e| e.uid.as_str()), Some("ev-0599@fvoci"));
        assert!(
            events
                .windows(2)
                .all(|w| w[0].sort_key_millis <= w[1].sort_key_millis),
            "retained events must be chronologically ascending"
        );
    }

    #[test]
    fn prioritize_and_cap_keeps_todays_all_day_events_after_utc_midnight_when_capped() {
        let today = "2026-12-02";
        let today_midnight = date_midnight_utc_millis(today).expect("today midnight");
        // 15:00 UTC (00:00 KST next day, well past 00:00 UTC).
        let now = today_midnight + 15 * 60 * 60 * 1_000;
        let yesterday = "2026-12-01";
        let yesterday_midnight = date_midnight_utc_millis(yesterday).expect("yesterday midnight");

        let mut events = vec![
            CalendarEvent {
                uid: "allday-yesterday@fvoci".to_owned(),
                summary: "Yesterday All Day".to_owned(),
                description: None,
                location: None,
                categories: "CARD",
                time: CalendarEventTime::AllDay {
                    date: yesterday.to_owned(),
                },
                rrule: None,
                updated_at: now,
                sort_key_millis: yesterday_midnight,
            },
            CalendarEvent {
                uid: "allday-today@fvoci".to_owned(),
                summary: "Today All Day".to_owned(),
                description: None,
                location: None,
                categories: "CARD",
                time: CalendarEventTime::AllDay {
                    date: today.to_owned(),
                },
                rrule: None,
                updated_at: now,
                sort_key_millis: today_midnight,
            },
        ];
        // Add 505 future timed events spread across subsequent days.
        for idx in 0..505_i64 {
            let start = now + (idx + 1) * 3_600_000;
            events.push(CalendarEvent {
                uid: format!("future-{idx:04}@fvoci"),
                summary: format!("Future {idx}"),
                description: None,
                location: None,
                categories: "CARD",
                time: CalendarEventTime::Timed {
                    start_millis: start,
                    end_millis: start + 3_600_000,
                },
                rrule: None,
                updated_at: now,
                sort_key_millis: start,
            });
        }

        prioritize_and_cap(&mut events, now, today, 500);
        assert_eq!(events.len(), 500);
        assert_eq!(
            events.first().map(|e| e.uid.as_str()),
            Some("allday-today@fvoci"),
            "today's all-day event must remain upcoming after 00:00 UTC and not be evicted"
        );
        assert!(
            !events.iter().any(|e| e.uid == "allday-yesterday@fvoci"),
            "yesterday's all-day event is past and evicted before future events"
        );
        assert_eq!(
            events.last().map(|e| e.uid.as_str()),
            Some("future-0498@fvoci"),
            "furthest future events past the 500 cap are trimmed"
        );
    }

    #[test]
    fn emits_rrule_for_recurring_card_events() {
        let event = CalendarEvent {
            uid: "card-rec@fvoci".to_owned(),
            summary: "Weekly standup".to_owned(),
            description: None,
            location: None,
            categories: "CARD",
            time: CalendarEventTime::AllDay {
                date: "2026-04-06".to_owned(),
            },
            rrule: Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20260630".to_owned()),
            updated_at: 1_764_633_600_000,
            sort_key_millis: 1_764_633_600_000,
        };
        let ics = render_calendar("fvoci", 1_764_633_600_000, &[event]);
        assert_strict_rfc5545_lines(&ics);
        let lines = unfold(&ics);
        assert!(
            lines.contains(&"RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20260630".to_owned()),
            "expected RRULE line in {lines:?}"
        );
    }
}
