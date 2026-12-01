//! Whom the server writes for: the language it writes in for them, of those it writes
//! its own text in, and the day it is for them.

use fvoci_model::{TimeZone, UserSettings};

use super::App;
use super::language::Language;
use crate::error::AppError;

/// What a request says of the device it comes from, for a server that writes for the
/// person at it before it knows their settings, or while those leave it to the device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Device {
    /// The request's `Accept-Language`.
    pub accept_language: Option<String>,
    /// The time zone the device says it is in (`X-Fvoci-Time-Zone`). It counts only
    /// where the reader's settings leave their time zone to the device, and only as a
    /// zone of the server's database: a name that is none was left out when it was read
    /// ([`Device::in_time_zone`]), whatever else the request was.
    pub time_zone: Option<TimeZone>,
}

impl Device {
    /// A device that says nothing but the languages its person takes.
    #[must_use]
    pub fn speaking(accept_language: Option<&str>) -> Self {
        Self {
            accept_language: accept_language.map(str::to_owned),
            time_zone: None,
        }
    }

    /// This device, in the time zone `name` (`X-Fvoci-Time-Zone`). A name that is no zone
    /// of the server's database, or is "auto" (which says nothing), leaves it with none:
    /// what a device says about itself is never a reason to refuse its request.
    #[must_use]
    pub fn in_time_zone(self, name: Option<&str>) -> Self {
        let time_zone = name
            .and_then(|name| name.parse::<TimeZone>().ok())
            .filter(|zone| zone.as_str() != TimeZone::AUTO);
        Self { time_zone, ..self }
    }

    /// This device, written to in `language` where it names one: the tag a registration
    /// or an acceptance was made on, which counts before the header.
    #[must_use]
    pub fn written_to_in(&self, language: Option<&str>) -> Self {
        Self {
            accept_language: language
                .map(str::to_owned)
                .or_else(|| self.accept_language.clone()),
            time_zone: self.time_zone.clone(),
        }
    }
}

/// Whoever the server writes something for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reader {
    /// The language the server writes in for them ([`App::language_for`]).
    pub(super) language: Language,
    /// The calendar day it is for them, as `YYYY-MM-DD`: in the time zone of their
    /// settings; where those leave the zone to the device, in the one the request
    /// says the device is in ([`Device::time_zone`]); else in UTC. `None` at a time
    /// outside years 1 to 9999.
    pub(super) today: Option<String>,
}

impl App {
    /// The user as somebody the server writes for at the time `now`, in milliseconds,
    /// by what the request says of `device` where their settings leave it to the device:
    /// the language of its `Accept-Language` where they name no language of the
    /// server's, the day in its time zone where they name no time zone.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the settings cannot be read.
    pub(super) async fn reader_at(
        &self,
        user_id: &str,
        device: &Device,
        now: i64,
    ) -> Result<Reader, AppError> {
        let settings = self.user_settings(user_id).await?;
        Ok(Reader {
            language: language_of(&settings, device.accept_language.as_deref()),
            today: fvoci_model::day_at(now, &time_zone_of(&settings, device)),
        })
    }

    /// The language the server writes in for a user: the titles of a copy, the built-in
    /// templates they are offered and their welcome board. It is the language of their
    /// settings; where those leave it to the device, or name a language the server
    /// writes nothing in, the first language of the server's that `accept_language`
    /// (the request's `Accept-Language`) prefers; failing both, English.
    ///
    /// # Errors
    ///
    /// Returns the store's error if the settings cannot be read.
    pub(super) async fn language_for(
        &self,
        user_id: &str,
        accept_language: Option<&str>,
    ) -> Result<Language, AppError> {
        let settings = self.user_settings(user_id).await?;
        Ok(language_of(&settings, accept_language))
    }
}

/// The time zone of the settings; where they leave it to the device, the one the
/// device says it is in; failing both, the default, which is UTC.
pub(super) fn time_zone_of(settings: &UserSettings, device: &Device) -> TimeZone {
    if settings.time_zone.as_str() != TimeZone::AUTO {
        return settings.time_zone.clone();
    }
    device.time_zone.clone().unwrap_or_default()
}

/// The language of the settings, or else the one `accept_language` prefers, or else
/// English.
fn language_of(settings: &UserSettings, accept_language: Option<&str>) -> Language {
    Language::first_of([
        Language::written_in(settings.language.as_str()),
        accept_language.and_then(accepted_language),
    ])
}

/// The language an `Accept-Language` header prefers among those the server writes in:
/// the ranges are tried from the highest `q` down, as they stand in the header for the
/// same `q`, and the first that names a language of [`Language`] gives it. `*` is the
/// first of [`Language::ALL`]. A range with `q=0`, or with a `q` that is no number from
/// 0 to 1, is none.
///
/// `None` for a header that names no language of the server's.
fn accepted_language(header: &str) -> Option<Language> {
    let mut ranges: Vec<(&str, f32)> = header.split(',').filter_map(range_of).collect();
    // Stable: ranges of the same weight stay in the order the header gives them.
    ranges.sort_by(|(_, one), (_, other)| other.total_cmp(one));
    ranges.into_iter().find_map(|(tag, _)| {
        if tag == "*" {
            Language::ALL.first().copied()
        } else {
            Language::written_in(tag)
        }
    })
}

/// One range of the header and its weight: `ko-KR;q=0.8` is `ko-KR` at 0.8, and a
/// range without `q` weighs 1. `None` for a blank one and for one that is not accepted.
fn range_of(range: &str) -> Option<(&str, f32)> {
    let mut members = range.split(';').map(str::trim);
    let tag = members.next().filter(|tag| !tag.is_empty())?;
    let weight = match members.find_map(|member| {
        let (name, value) = member.split_once('=')?;
        name.trim().eq_ignore_ascii_case("q").then(|| value.trim())
    }) {
        Some(value) => value.parse::<f32>().ok()?,
        None => 1.0,
    };
    (weight > 0.0 && weight <= 1.0).then_some((tag, weight))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepted(header: &str) -> Option<Language> {
        accepted_language(header)
    }

    /// 2026-11-29 16:00 UTC: already 2026-11-30 01:00 in Seoul.
    const SEOUL_ALREADY_TOMORROW: i64 = 1_795_968_000_000;

    fn settings_in(zone: &str) -> UserSettings {
        UserSettings {
            time_zone: zone.parse().expect("a zone of the database, or auto"),
            ..UserSettings::default()
        }
    }

    fn today(settings: &UserSettings, device: &Device) -> Option<String> {
        fvoci_model::day_at(SEOUL_ALREADY_TOMORROW, &time_zone_of(settings, device))
    }

    #[test]
    fn a_device_in_seoul_has_its_day_where_the_settings_leave_the_zone_to_it() {
        let seoul = Device::default().in_time_zone(Some("Asia/Seoul"));
        assert_eq!(
            today(&settings_in("auto"), &seoul).as_deref(),
            Some("2026-11-30")
        );
        assert_eq!(
            today(&settings_in("auto"), &Device::default()).as_deref(),
            Some("2026-11-29"),
            "a device that says nothing is read in UTC"
        );
    }

    #[test]
    fn a_zone_that_is_no_zone_of_the_database_is_left_out_and_the_day_is_utc() {
        for name in [
            "Evil/Zone",
            "",
            "asia/seoul",
            "Factory",
            "../etc/localtime",
            "auto",
        ] {
            let device = Device::default().in_time_zone(Some(name));
            assert_eq!(device.time_zone, None, "{name:?}");
            assert_eq!(
                today(&settings_in("auto"), &device).as_deref(),
                Some("2026-11-29"),
                "{name:?}"
            );
        }
        let long = "A".repeat(TimeZone::MAX_LENGTH + 1);
        assert_eq!(Device::default().in_time_zone(Some(&long)).time_zone, None);
    }

    #[test]
    fn a_zone_the_settings_name_counts_before_the_one_the_device_says() {
        let seoul = Device::default().in_time_zone(Some("Asia/Seoul"));
        assert_eq!(
            today(&settings_in("America/Los_Angeles"), &seoul).as_deref(),
            Some("2026-11-29")
        );
        let los_angeles = Device::default().in_time_zone(Some("America/Los_Angeles"));
        assert_eq!(
            today(&settings_in("Asia/Seoul"), &los_angeles).as_deref(),
            Some("2026-11-30")
        );
    }

    #[test]
    fn the_language_a_registration_was_made_in_counts_before_the_header() {
        let device = Device::speaking(Some("en-GB")).in_time_zone(Some("Asia/Seoul"));
        let written = device.written_to_in(Some("ko"));
        assert_eq!(written.accept_language.as_deref(), Some("ko"));
        assert_eq!(written.time_zone, device.time_zone, "the zone stays");
        assert_eq!(device.written_to_in(None), device, "none says nothing");
    }

    #[test]
    fn the_first_language_the_server_writes_in_is_accepted() {
        assert_eq!(accepted("ko-KR,ko;q=0.9,en;q=0.8"), Some(Language::Korean));
        assert_eq!(accepted("en-GB, ko;q=0.5"), Some(Language::English));
        assert_eq!(
            accepted("ja, de;q=0.9, KO;q=0.2"),
            Some(Language::Korean),
            "the languages before it are none of the server's"
        );
    }

    #[test]
    fn the_weights_order_the_ranges_and_the_header_orders_equal_ones() {
        assert_eq!(accepted("en;q=0.3, ko;q=0.8"), Some(Language::Korean));
        assert_eq!(accepted("en;q=0.8, ko;q=0.8"), Some(Language::English));
        assert_eq!(accepted("ko ; Q = 0.4 , en;q=0.5"), Some(Language::English));
    }

    #[test]
    fn a_range_that_is_refused_or_malformed_is_none() {
        assert_eq!(accepted("ko;q=0, en;q=0.1"), Some(Language::English));
        assert_eq!(accepted("ko;q=0"), None);
        assert_eq!(accepted("ko;q=much, ja"), None);
        assert_eq!(accepted("ko;q=1.5"), None);
        assert_eq!(accepted("ko;q=NaN"), None);
        assert_eq!(accepted(""), None);
        assert_eq!(accepted(" , ;q=1"), None);
    }

    #[test]
    fn any_language_is_the_first_the_server_writes_in() {
        assert_eq!(accepted("ja, *;q=0.1"), Some(Language::English));
        assert_eq!(accepted("*, ko;q=0.9"), Some(Language::English));
        assert_eq!(accepted("ko;q=0.9, *;q=0.5"), Some(Language::Korean));
    }
}
