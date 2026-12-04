//! Cards that repeat: a card of a board that has a rule of done (`doneWhen`) and a due
//! date property may say how it repeats ([`Recurrence`]). When it is completed, the
//! server either makes the next card in the same write ([`RecurrenceMode::SpawnNext`],
//! the default) or advances the card's own due date and resets its completion state
//! ([`RecurrenceMode::AdvanceDue`]).
//!
//! In `spawn_next` mode, the next card carries the completed card's title, icon, parent
//! card, values and body, with the value of the rule of done set back to one that is not
//! done, the task items of the body unchecked, and the due date moved on
//! ([`Recurrence::next_due`]). How it repeats goes with it to the next card; the
//! completed one keeps the identifier of the next (`recurredTo`), which the server alone
//! writes. Setting how it repeats again (undoing the completion sends it back) clears
//! that link, so a card completed, reopened and completed again makes one next card.
//!
//! Counted from the due date, the next cards of one card are a chain whose steps are
//! all counted from the due date of its first card ([`Recurrence::from`]), so that a
//! chain from the 31st keeps the ends of months, and one from the 29th of February
//! comes back to it in a leap year. Weekly recurrences may additionally pin specific
//! weekdays ([`Recurrence::by_weekday`]), and any recurrence may stop after an end date
//! ([`Recurrence::until`]).

use std::fmt::Write as _;

use jiff::civil::Date;
use jiff::{Span, Timestamp, Unit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::JsonMap;
use crate::board_ops::DoneWhen;
use crate::body::Body;
use crate::card_property::{CardPropertyDefinition, PropertyType};
use crate::date_value::{LAST_MILLISECOND, is_calendar_date};
use crate::settings::TimeZone;

/// The member of a card's fields that says how it repeats.
pub const RECURRENCE_FIELD: &str = "recurrence";

/// The member of a completed card's fields that names the card made after it.
pub const RECURRED_TO_FIELD: &str = "recurredTo";

/// The member of a completed card's fields that holds the number of the card made
/// after it (`Card.number` of the card [`RECURRED_TO_FIELD`] names), written with it.
pub const RECURRED_TO_NUMBER_FIELD: &str = "recurredToNumber";

/// The most periods one step of a repeat may span: a year of days.
pub const MOST_PERIODS: u16 = 365;

/// How a card repeats: every `every` days, weeks, months or years, counted from its due
/// date or from the day it was completed, optionally constrained to weekdays (`byWeekday`)
/// and an inclusive end date (`until`), and either spawning a new card (`spawn_next`) or
/// advancing the card's own due date (`advance_due`) on completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", try_from = "RecurrenceShape")]
pub struct Recurrence {
    /// How many units apart: from 1 to 365.
    #[schema(minimum = 1, maximum = 365)]
    pub every: u16,
    /// The unit.
    pub unit: RecurrenceUnit,
    /// What the next due date is counted from.
    pub anchor: RecurrenceAnchor,
    /// The due date of the first card of the chain this card is of, which every step
    /// of a recurrence counted from the due date is counted from: the server hands it
    /// to the next card, and takes it away when how the card repeats is changed or
    /// its due date is. None for the first card; a date after the card's due date
    /// counts for none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "date_text_of"
    )]
    #[schema(value_type = Option<String>, format = Date, nullable = false)]
    pub from: Option<Date>,
    /// Specific days of the week for a weekly recurrence (`unit == "week"`), kept in
    /// Monday-to-Sunday order without duplicates. Empty for any other unit or when the
    /// card keeps its original weekday.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_weekday: Vec<RecurrenceWeekday>,
    /// Optional inclusive calendar date (`YYYY-MM-DD`) after which no further occurrence
    /// is scheduled: completing the last occurrence ends the recurrence instead of
    /// spawning or advancing past `until`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "date_text_of"
    )]
    #[schema(value_type = Option<String>, format = Date, nullable = false)]
    pub until: Option<Date>,
    /// What happens when the card is completed: spawn the next card (`spawn_next`, the
    /// default) or advance the same card's due date and reset its completion state
    /// (`advance_due`).
    #[serde(default, skip_serializing_if = "is_default_mode")]
    pub mode: RecurrenceMode,
}

/// The unit a card repeats by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum RecurrenceUnit {
    /// Days.
    Day,
    /// Weeks of seven days.
    Week,
    /// Calendar months: the 31st of a month of 30 days is its 30th.
    Month,
    /// Calendar years: the 29th of February of a year that has none is the 28th.
    Year,
}

/// What the next due date of a card that repeats is counted from.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum RecurrenceAnchor {
    /// The due date: the next is the first date after today a whole number of periods
    /// after it, so that a card completed late keeps its days.
    #[default]
    Due,
    /// The day it was completed, in the completer's time zone: the next is one period
    /// after it.
    Done,
}

/// A day of the week in Monday-to-Sunday order for weekly recurrences (`byWeekday`).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum RecurrenceWeekday {
    /// Monday.
    Mon,
    /// Tuesday.
    Tue,
    /// Wednesday.
    Wed,
    /// Thursday.
    Thu,
    /// Friday.
    Fri,
    /// Saturday.
    Sat,
    /// Sunday.
    Sun,
}

impl RecurrenceWeekday {
    /// Days after Monday (`0` for Monday through `6` for Sunday).
    #[must_use]
    pub const fn offset_from_monday(self) -> i64 {
        match self {
            Self::Mon => 0,
            Self::Tue => 1,
            Self::Wed => 2,
            Self::Thu => 3,
            Self::Fri => 4,
            Self::Sat => 5,
            Self::Sun => 6,
        }
    }

    /// Lowercase wire representation (`"mon"`..`"sun"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mon => "mon",
            Self::Tue => "tue",
            Self::Wed => "wed",
            Self::Thu => "thu",
            Self::Fri => "fri",
            Self::Sat => "sat",
            Self::Sun => "sun",
        }
    }

    /// Two-letter RFC 5545 `BYDAY` token (`"MO"`..`"SU"`).
    #[must_use]
    pub const fn as_ics_day(self) -> &'static str {
        match self {
            Self::Mon => "MO",
            Self::Tue => "TU",
            Self::Wed => "WE",
            Self::Thu => "TH",
            Self::Fri => "FR",
            Self::Sat => "SA",
            Self::Sun => "SU",
        }
    }
}

/// How a repeating card handles completion.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RecurrenceMode {
    /// Leave the completed card as history and create the next cycle's card atomically.
    #[default]
    SpawnNext,
    /// Advance the same card's due date to the next cycle and reset its done state.
    AdvanceDue,
}

impl RecurrenceMode {
    /// Whether this mode is the default (`spawn_next`), omitted on serialization.
    #[must_use]
    pub const fn is_default(self) -> bool {
        matches!(self, Self::SpawnNext)
    }

    /// Wire representation (`"spawn_next"` or `"advance_due"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SpawnNext => "spawn_next",
            Self::AdvanceDue => "advance_due",
        }
    }
}

/// A [`Recurrence`] as JSON has it, before its invariants are checked.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecurrenceShape {
    every: u16,
    unit: RecurrenceUnit,
    #[serde(default)]
    anchor: RecurrenceAnchor,
    #[serde(default)]
    from: Option<String>,
    // `null` is as good as left out for each optional member, as the input schema of
    // `save_card` (`mcp/tools.json`) lets a client send it.
    #[serde(default)]
    by_weekday: Option<Vec<RecurrenceWeekday>>,
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    mode: Option<RecurrenceMode>,
}

/// Why JSON is no [`Recurrence`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidRecurrence {
    /// `every` is out of its range.
    #[error("a card repeats every 1 to 365 days, weeks, months or years")]
    OutOfRange,
    /// `from` is no day of the calendar.
    #[error("a chain of cards that repeat counts from a calendar date, YYYY-MM-DD")]
    NotADate,
    /// `until` is no day of the calendar.
    #[error("a recurrence end date must be a calendar date, YYYY-MM-DD")]
    InvalidUntil,
    /// `until` precedes `from`.
    #[error("a recurrence end date cannot be before its chain start date")]
    UntilBeforeFrom,
    /// `byWeekday` was specified for a non-weekly unit.
    #[error("byWeekday is only allowed when repeating by week")]
    WeekdayNeedsWeekly,
    /// `byWeekday` contained the same day more than once.
    #[error("byWeekday cannot contain duplicate days")]
    DuplicateWeekday,
}

impl TryFrom<RecurrenceShape> for Recurrence {
    type Error = InvalidRecurrence;

    fn try_from(shape: RecurrenceShape) -> Result<Self, Self::Error> {
        if !(1..=MOST_PERIODS).contains(&shape.every) {
            return Err(InvalidRecurrence::OutOfRange);
        }
        let from = parse_opt_date(shape.from.as_deref(), InvalidRecurrence::NotADate)?;
        let until = parse_opt_date(shape.until.as_deref(), InvalidRecurrence::InvalidUntil)?;
        if let (Some(from_date), Some(until_date)) = (from, until)
            && until_date < from_date
        {
            return Err(InvalidRecurrence::UntilBeforeFrom);
        }
        let mut by_weekday = shape.by_weekday.unwrap_or_default();
        if !by_weekday.is_empty() && shape.unit != RecurrenceUnit::Week {
            return Err(InvalidRecurrence::WeekdayNeedsWeekly);
        }
        by_weekday.sort_unstable();
        if by_weekday.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(InvalidRecurrence::DuplicateWeekday);
        }
        Ok(Self {
            every: shape.every,
            unit: shape.unit,
            anchor: shape.anchor,
            from,
            by_weekday,
            until,
            mode: shape.mode.unwrap_or_default(),
        })
    }
}

fn parse_opt_date(
    raw: Option<&str>,
    error: InvalidRecurrence,
) -> Result<Option<Date>, InvalidRecurrence> {
    match raw {
        Some(text) if is_calendar_date(text) => text.parse().map(Some).map_err(|_| error),
        Some(_) => Err(error),
        None => Ok(None),
    }
}

/// Writes an optional calendar date as `YYYY-MM-DD`.
#[expect(
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature `serialize_with` asks for"
)]
fn date_text_of<S: serde::Serializer>(date: &Option<Date>, out: S) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => out.collect_str(date),
        None => out.serialize_none(),
    }
}

/// Checks whether a recurrence mode is the default (`spawn_next`).
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature `skip_serializing_if` asks for"
)]
const fn is_default_mode(mode: &RecurrenceMode) -> bool {
    mode.is_default()
}

impl Recurrence {
    /// How the card whose fields these are repeats; `None` for a card that does not, or
    /// whose member is no recurrence.
    #[must_use]
    pub fn of_fields(fields: &JsonMap) -> Option<Self> {
        fields
            .get(RECURRENCE_FIELD)
            .and_then(|value| Self::deserialize(value).ok())
    }

    /// The recurrence as a card's fields hold it.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut value = json!({
            "every": self.every,
            "unit": self.unit,
            "anchor": self.anchor,
        });
        if let Some(from) = self.from {
            value["from"] = Value::from(from.to_string());
        }
        if !self.by_weekday.is_empty() {
            value["byWeekday"] = Value::Array(
                self.by_weekday
                    .iter()
                    .map(|day| Value::from(day.as_str()))
                    .collect(),
            );
        }
        if let Some(until) = self.until {
            value["until"] = Value::from(until.to_string());
        }
        if !self.mode.is_default() {
            value["mode"] = Value::from(self.mode.as_str());
        }
        value
    }

    /// Whether `other` repeats with the exact same rule, wherever its chain is counted from.
    #[must_use]
    pub fn same_rule(&self, other: &Self) -> bool {
        (
            self.every,
            self.unit,
            self.anchor,
            self.by_weekday.as_slice(),
            self.until,
            self.mode,
        ) == (
            other.every,
            other.unit,
            other.anchor,
            other.by_weekday.as_slice(),
            other.until,
            other.mode,
        )
    }

    /// Whether `other` keeps the same calendar cadence, even if `until` or `mode` changed.
    #[must_use]
    pub fn same_rhythm(&self, other: &Self) -> bool {
        (
            self.every,
            self.unit,
            self.anchor,
            self.by_weekday.as_slice(),
        ) == (
            other.every,
            other.unit,
            other.anchor,
            other.by_weekday.as_slice(),
        )
    }

    /// The same rule, as the first card of a chain has it.
    #[must_use]
    pub fn anew(&self) -> Self {
        Self {
            from: None,
            ..self.clone()
        }
    }

    /// How the next card repeats, after a card due `due` (in `time_zone`'s days):
    /// counted from the due date, from the first date of the chain, which is `due`'s
    /// own for the first card of one; counted from the day it is done, from nothing.
    #[must_use]
    pub fn handed_on(&self, due: Option<&Value>, time_zone: &TimeZone) -> Self {
        let from = match self.anchor {
            RecurrenceAnchor::Due => day_of(due, &zone_of(time_zone)).map(|old| self.origin(old)),
            RecurrenceAnchor::Done => None,
        };
        Self {
            from,
            ..self.clone()
        }
    }

    /// Whether a card due `due` (in `time_zone`'s days) is due on a date of the chain
    /// this recurrence counts from ([`Recurrence::from`]): its first date, or a whole
    /// number of steps after it. A due date moved onto its chain (the undo of a
    /// completion that advanced the card in place gives the date before back) keeps the
    /// chain; any other starts it anew. Never for a rule counted from the day it is
    /// done, whose chain is none.
    #[must_use]
    pub fn is_on_chain(&self, due: Option<&Value>, time_zone: &TimeZone) -> bool {
        let (Some(from), RecurrenceAnchor::Due) = (self.from, self.anchor) else {
            return false;
        };
        let Some(day) = day_of(due, &zone_of(time_zone)) else {
            return false;
        };
        day == from
            || (day > from
                && day
                    .yesterday()
                    .ok()
                    .and_then(|before| self.first_after(from, before))
                    == Some(day))
    }

    /// Builds an RFC 5545 `RRULE` property value for `.ics` export of a card due on the
    /// date `start` (`DTSTART;VALUE=DATE`): [`Recurrence::to_rrule_of_range`] of a range
    /// of one day.
    #[must_use]
    pub fn to_rrule(&self, start: Date) -> Option<String> {
        self.to_rrule_of_range(start, start)
    }

    /// Builds an RFC 5545 `RRULE` property value for `.ics` export of a card due on the
    /// dates `first` to `last` (`DTSTART;VALUE=DATE` is `last`, its deadline), when the
    /// recurrence is anchored to its due date (`RecurrenceAnchor::Due`).
    ///
    /// A chain counted from the 29th, 30th or 31st of a month clamps to the last day of
    /// a shorter month ([`Recurrence::next_due`]), where RFC 5545 skips the month: the
    /// rule takes the last of the days from the 28th to the chain's day that the month
    /// has (`BYMONTHDAY=28,29,30,31;BYSETPOS=-1` for the 31st), and a yearly chain from
    /// the 29th of February the 28th of a year without one.
    ///
    /// The chain of a range counts its steps from `first` and moves `last` by as many
    /// days, so its deadlines follow a rule counted from `last` only where that keeps
    /// the span between the two (every step of a daily rule and of a weekly one on no
    /// weekday or a span of whole weeks; a monthly or yearly one on the chain's day whose
    /// range ends by the 28th); `UNTIL` bounds the
    /// deadlines, as many days after [`Recurrence::until`] as the range is long.
    ///
    /// A weekly rule on weekdays every two weeks or more names its weeks from Monday
    /// (`WKST=MO`), as the chain counts them, whatever a client's own default.
    ///
    /// Returns `None` for completion-anchored rules, whose schedule cannot be expressed
    /// statically, for a start that is not the day the chain clamps to, for a weekly
    /// rule on weekdays whose `DTSTART` is none of them or falls in a week the chain
    /// skips (RFC 5545 leaves such a start to each client, and strict ones drop it) and
    /// for a range whose deadlines no rule counted from `last` gives, where the
    /// subscriber's dates would differ from the server's. A card due at a time has no
    /// rule: its chain keeps its wall-clock time and weekdays in the time zone of
    /// whoever completes it, which a `DTSTART` in UTC does not carry across offsets and
    /// their changes, and which nothing exported can name beforehand.
    #[must_use]
    pub fn to_rrule_of_range(&self, first: Date, last: Date) -> Option<String> {
        if self.anchor != RecurrenceAnchor::Due {
            return None;
        }
        let span = i64::from(first.until((Unit::Day, last)).ok()?.get_days());
        let clamped_days = match span {
            0 => self.clamped_days(last)?,
            1.. if self.keeps_its_span(first, span) => "",
            _ => return None,
        };
        let on_weekdays = self.unit == RecurrenceUnit::Week && !self.by_weekday.is_empty();
        if on_weekdays && !self.starts_on_its_weekdays(first, last)? {
            return None;
        }
        let freq = match self.unit {
            RecurrenceUnit::Day => "DAILY",
            RecurrenceUnit::Week => "WEEKLY",
            RecurrenceUnit::Month => "MONTHLY",
            RecurrenceUnit::Year => "YEARLY",
        };
        let mut rrule = format!("FREQ={freq}");
        if self.every > 1 {
            let _ = write!(rrule, ";INTERVAL={}", self.every);
        }
        if on_weekdays {
            rrule.push_str(";BYDAY=");
            for (index, day) in self.by_weekday.iter().enumerate() {
                if index > 0 {
                    rrule.push(',');
                }
                rrule.push_str(day.as_ics_day());
            }
            if self.every > 1 {
                rrule.push_str(";WKST=MO");
            }
        }
        rrule.push_str(clamped_days);
        if let Some(until) = self.until {
            let until = until.checked_add(Span::new().try_days(span).ok()?).ok()?;
            let _ = write!(
                rrule,
                ";UNTIL={:04}{:02}{:02}",
                until.year(),
                until.month(),
                until.day()
            );
        }
        Some(rrule)
    }

    /// Whether a weekly chain on weekdays of a range from `first` to `last` (whole weeks
    /// apart, or one day) starts its rule where RFC 5545 counts it from: `last`, its
    /// `DTSTART`, on one of the weekdays, and `first` in a week the chain is on, counted
    /// every [`Recurrence::every`] weeks from the week of the chain's first date. `None`
    /// past the dates a week may start on.
    fn starts_on_its_weekdays(&self, first: Date, last: Date) -> Option<bool> {
        let weekday = i64::from(last.weekday().to_monday_zero_offset());
        if !self
            .by_weekday
            .iter()
            .any(|day| day.offset_from_monday() == weekday)
        {
            return Some(false);
        }
        let weeks = week_monday(self.origin(first))?
            .until((Unit::Day, week_monday(first)?))
            .ok()?
            .get_days()
            / 7;
        Some(i64::from(weeks) % i64::from(self.every) == 0)
    }

    /// Whether the deadlines of a chain of ranges from `first`, `span` days long (one at
    /// least), fall where a rule counted from the range's last day puts them: a day or a
    /// week moves both ends alike, and so do weekdays a whole number of weeks apart; a
    /// month or a year only while the range never reaches past the 28th, the last day
    /// every month has, since the chain moves its first day by months and its last by
    /// as many days.
    fn keeps_its_span(&self, first: Date, span: i64) -> bool {
        let origin = self.origin(first);
        match self.unit {
            RecurrenceUnit::Day => true,
            RecurrenceUnit::Week => self.by_weekday.is_empty() || span % 7 == 0,
            RecurrenceUnit::Month => {
                first.day() == origin.day() && i64::from(origin.day()) + span <= 28
            }
            RecurrenceUnit::Year => {
                (first.month(), first.day()) == (origin.month(), origin.day())
                    && i64::from(origin.day()) + span <= 28
            }
        }
    }

    /// The members of an `RRULE` (after `FREQ`, `INTERVAL` and `BYDAY`) that keep the
    /// days of a chain that clamps to the ends of shorter months: `""` for a chain that
    /// never clamps, `None` where `start` cannot be shown to be the chain's own day.
    fn clamped_days(&self, start: Date) -> Option<&'static str> {
        let origin = self.origin(start);
        match self.unit {
            RecurrenceUnit::Day | RecurrenceUnit::Week => Some(""),
            RecurrenceUnit::Month => {
                let day = origin.day();
                if day < 29 && start.day() < 29 {
                    return Some("");
                }
                if start.day() != day.min(start.days_in_month()) {
                    return None;
                }
                Some(match day {
                    29 => ";BYMONTHDAY=28,29;BYSETPOS=-1",
                    30 => ";BYMONTHDAY=28,29,30;BYSETPOS=-1",
                    _ => ";BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
                })
            }
            RecurrenceUnit::Year => {
                let leap_day = (origin.month(), origin.day()) == (2, 29);
                if !leap_day && (start.month(), start.day()) != (2, 29) {
                    return Some("");
                }
                if !leap_day || start.month() != 2 || start.day() != 29.min(start.days_in_month()) {
                    return None;
                }
                Some(";BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1")
            }
        }
    }

    /// The date the steps of a card due `old` are counted from: its chain's first,
    /// unless that is after `old`, which counts for none.
    fn origin(&self, old: Date) -> Date {
        self.from.filter(|from| *from <= old).unwrap_or(old)
    }

    /// `count` steps of the recurrence.
    fn periods(&self, count: i64) -> Option<Span> {
        let units = i64::from(self.every).checked_mul(count)?;
        let span = Span::new();
        match self.unit {
            RecurrenceUnit::Day => span.try_days(units),
            RecurrenceUnit::Week => span.try_weeks(units),
            RecurrenceUnit::Month => span.try_months(units),
            RecurrenceUnit::Year => span.try_years(units),
        }
        .ok()
    }

    /// The first date strictly after `today` matching `self.by_weekday` on an active
    /// week every `self.every` weeks from `anchor`'s ISO week.
    fn first_after_by_weekday(&self, anchor: Date, after: Date) -> Option<Date> {
        let origin_monday = week_monday(anchor)?;
        let after_monday = week_monday(after)?;
        let days_diff = i64::from(
            origin_monday
                .until((Unit::Day, after_monday))
                .ok()?
                .get_days(),
        );
        let weeks_diff = days_diff.div_euclid(7);
        let every = i64::from(self.every);
        let rem = weeks_diff.rem_euclid(every);
        if rem == 0 {
            for &day in &self.by_weekday {
                let candidate = after_monday
                    .checked_add(Span::new().try_days(day.offset_from_monday()).ok()?)
                    .ok()?;
                if candidate > after {
                    return Some(candidate);
                }
            }
        }
        let steps_ahead = if rem == 0 { every } else { every - rem };
        let next_monday = after_monday
            .checked_add(Span::new().try_weeks(steps_ahead).ok()?)
            .ok()?;
        let first_day = *self.by_weekday.first()?;
        next_monday
            .checked_add(Span::new().try_days(first_day.offset_from_monday()).ok()?)
            .ok()
    }

    /// The first date after `today` a whole number of steps (one at least) after
    /// `anchor`, each counted from `anchor` itself: the 31st of January three months on
    /// is the 30th of April, and four the 31st of May.
    fn first_after(&self, anchor: Date, today: Date) -> Option<Date> {
        if self.unit == RecurrenceUnit::Week && !self.by_weekday.is_empty() {
            return self.first_after_by_weekday(anchor, today);
        }
        let unit = match self.unit {
            RecurrenceUnit::Day | RecurrenceUnit::Week => Unit::Day,
            RecurrenceUnit::Month => Unit::Month,
            RecurrenceUnit::Year => Unit::Year,
        };
        let between = anchor.until((unit, today)).ok()?;
        let whole = match self.unit {
            RecurrenceUnit::Day => i64::from(between.get_days()),
            RecurrenceUnit::Week => i64::from(between.get_days()) / 7,
            RecurrenceUnit::Month => i64::from(between.get_months()),
            RecurrenceUnit::Year => i64::from(between.get_years()),
        };
        // One step short of the steps that fit, so that none after today is passed.
        let mut count = (whole / i64::from(self.every)).saturating_sub(1).max(1);
        for _ in 0..4 {
            let date = anchor.checked_add(self.periods(count)?).ok()?;
            if date > today {
                return Some(date);
            }
            count = count.checked_add(1)?;
        }
        None
    }

    /// Next occurrence date after completion on `today` for `RecurrenceAnchor::Done`.
    fn next_from_done(&self, today: Date) -> Option<Date> {
        if self.unit == RecurrenceUnit::Week && !self.by_weekday.is_empty() {
            if self.every == 1 {
                return self.first_after_by_weekday(today, today);
            }
            let target_monday = week_monday(today)?
                .checked_add(Span::new().try_weeks(i64::from(self.every)).ok()?)
                .ok()?;
            let first_day = *self.by_weekday.first()?;
            return target_monday
                .checked_add(Span::new().try_days(first_day.offset_from_monday()).ok()?)
                .ok();
        }
        today.checked_add(self.periods(1)?).ok()
    }

    /// Rejects `candidate` if it falls past `self.until`.
    fn within_until(&self, candidate: Date) -> Option<Date> {
        if self.until.is_some_and(|until| candidate > until) {
            return None;
        }
        Some(candidate)
    }

    /// The due value of the next card: of the kind the completed card's is (a date, a
    /// range of dates, a time), moved on as [`RecurrenceAnchor`] says; a range keeps its
    /// length, a time its time of day in `time_zone`. Today and the day of a time are
    /// those of `time_zone`, UTC where the settings leave the zone to the device.
    /// Counted from the due date, it is after the completed card's too, a whole number
    /// of steps after the first date of the chain ([`Recurrence::from`]). A card
    /// without a due date has its next one step after today. Returns `None` past
    /// [`Recurrence::until`] or past the years a date may have.
    #[must_use]
    pub fn next_due(
        &self,
        due: Option<&Value>,
        now_millis: i64,
        time_zone: &TimeZone,
    ) -> Option<Value> {
        let zone = zone_of(time_zone);
        let today = zone
            .to_datetime(Timestamp::from_millisecond(now_millis).ok()?)
            .date();
        let next_date = |old: Date| {
            let candidate = match self.anchor {
                RecurrenceAnchor::Due => self.first_after(self.origin(old), today.max(old)),
                RecurrenceAnchor::Done => self.next_from_done(today),
            }?;
            self.within_until(candidate)
        };
        let due = due.and_then(Value::as_object);
        let from = due.and_then(|value| value.get("from"));
        if let Some(day) = from.and_then(Value::as_str) {
            let old: Date = day.parse().ok()?;
            let new = next_date(old)?;
            let mut next = json!({"from": date_text(new)?});
            if let Some(to) = due
                .and_then(|value| value.get("to"))
                .and_then(Value::as_str)
            {
                let moved = to
                    .parse::<Date>()
                    .ok()?
                    .checked_add(old.until(new).ok()?)
                    .ok()?;
                next["to"] = Value::from(date_text(moved)?);
            }
            return Some(next);
        }
        if let Some(millis) = from.and_then(Value::as_i64) {
            let old = zone.to_datetime(Timestamp::from_millisecond(millis).ok()?);
            let new = next_date(old.date())?.to_datetime(old.time());
            let landing = zone.to_timestamp(new).ok()?.as_millisecond();
            let moved_by = landing.checked_sub(millis)?;
            let mut next = json!({"from": time_value(landing)?});
            if let Some(to) = due
                .and_then(|value| value.get("to"))
                .and_then(Value::as_i64)
            {
                next["to"] = Value::from(time_value(to.checked_add(moved_by)?)?);
            }
            return Some(next);
        }
        // Without a due date, counted from the day it is done as with one, and counted
        // from the due date from today's week.
        let first = match self.anchor {
            RecurrenceAnchor::Done => self.next_from_done(today)?,
            RecurrenceAnchor::Due
                if self.unit == RecurrenceUnit::Week && !self.by_weekday.is_empty() =>
            {
                self.first_after_by_weekday(today, today)?
            }
            RecurrenceAnchor::Due => today.checked_add(self.periods(1)?).ok()?,
        };
        let first = self.within_until(first)?;
        Some(json!({"from": date_text(first)?}))
    }
}

/// Monday of the ISO week containing `date`.
fn week_monday(date: Date) -> Option<Date> {
    let offset = i64::from(date.weekday().to_monday_zero_offset());
    date.checked_sub(Span::new().days(offset)).ok()
}

/// The zone of the settings' time zone: UTC where they leave it to the device.
fn zone_of(time_zone: &TimeZone) -> jiff::tz::TimeZone {
    time_zone
        .name()
        .and_then(|name| jiff::tz::TimeZoneDatabase::bundled().get(name).ok())
        .unwrap_or(jiff::tz::TimeZone::UTC)
}

/// The day a due value begins on in `zone`: its first date, or the day of its time.
fn day_of(due: Option<&Value>, zone: &jiff::tz::TimeZone) -> Option<Date> {
    let from = due.and_then(Value::as_object)?.get("from")?;
    if let Some(day) = from.as_str() {
        return day.parse().ok();
    }
    let millis = from.as_i64()?;
    Some(
        zone.to_datetime(Timestamp::from_millisecond(millis).ok()?)
            .date(),
    )
}

/// A date as a date value writes it, if it is one a date value may have.
fn date_text(date: Date) -> Option<String> {
    let text = date.to_string();
    is_calendar_date(&text).then_some(text)
}

/// A time as a date value writes it, if it is one a date value may have.
fn time_value(millis: i64) -> Option<i64> {
    (0..=LAST_MILLISECOND).contains(&millis).then_some(millis)
}

/// Whether `value` is how a card repeats, as a card's fields hold it.
pub(crate) fn is_recurrence_value(value: &Value) -> bool {
    Recurrence::deserialize(value).is_ok()
}

/// Whether `value` may name the card made after a completed one.
pub(crate) fn is_recurred_to_value(value: &Value) -> bool {
    value.as_str().is_some_and(crate::id::is_id)
}

/// Whether `value` may be the number of the card made after a completed one: a card
/// number, from 1.
pub(crate) fn is_recurred_to_number_value(value: &Value) -> bool {
    value
        .as_u64()
        .is_some_and(|number| number >= 1 && u32::try_from(number).is_ok())
}

/// The value of the property of the rule of done (`definition`) that the next card
/// starts with, not done, from the completed card's (`current`) and the one it had
/// before it was done (`before`): for a choice of one, the option it was in if that is
/// one of the property's and not done, else the first that is not done; for a choice
/// of several, what was chosen but the options that are done; for a checkbox, none.
/// `None` for no value.
#[must_use]
pub fn not_done_value(
    definition: &CardPropertyDefinition,
    done_when: &DoneWhen,
    current: Option<&Value>,
    before: Option<&Value>,
) -> Option<Value> {
    let is_done = |id: &str| done_when.option_ids.iter().any(|done| done == id);
    let open = |id: &str| !is_done(id) && definition.options.iter().any(|option| option.id == id);
    match definition.property_type {
        PropertyType::Select => before
            .and_then(Value::as_str)
            .filter(|id| open(id))
            .or_else(|| {
                definition
                    .options
                    .iter()
                    .map(|option| option.id.as_str())
                    .find(|id| !is_done(id))
            })
            .map(Value::from),
        PropertyType::MultiSelect => {
            let kept: Vec<Value> = current
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|item| item.as_str().is_some_and(|id| !is_done(id)))
                .cloned()
                .collect();
            (!kept.is_empty()).then_some(Value::Array(kept))
        }
        PropertyType::Checkbox => None,
        _ => current.cloned(),
    }
}

/// The body with every task item unchecked, for the next card of one that repeats.
#[must_use]
pub fn with_tasks_unchecked(body: &Body) -> Body {
    let mut document = body.document().clone();
    uncheck(&mut document);
    Body::from_stored(document)
}

fn uncheck(node: &mut Value) {
    let Value::Object(members) = node else {
        return;
    };
    if members.get("type").and_then(Value::as_str) == Some("taskItem")
        && let Some(Value::Object(attrs)) = members.get_mut("attrs")
        && attrs.contains_key("checked")
    {
        attrs.insert("checked".to_owned(), Value::Bool(false));
    }
    if let Some(Value::Array(content)) = members.get_mut("content") {
        content.iter_mut().for_each(uncheck);
    }
}

#[cfg(test)]
mod tests;
