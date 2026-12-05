//! Pure Rust offline geographic URL/coordinate parser, Haversine route fallback,
//! encoded polyline decoder, daily itinerary rollup, conflict detector, and ripple shift planner.

mod parser;

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use parser::parse_location_text;

use crate::date_value::{days_between, is_calendar_date};
use crate::geo::{GeoPoint, TripComputeRouteResponse, TripRouteSource};
use crate::trip::{TripBooking, TripBookingKind, TripStop, TripTransitMode};

/// Earth mean radius in kilometers (WGS84 / IUGG).
const EARTH_RADIUS_KM: f64 = 6371.0088;

/// Daily driving distance threshold (km) that triggers a prior-evening refueling hint.
pub const LONG_DRIVE_FUEL_THRESHOLD_KM: f64 = 400.0;

/// Per-day itinerary rollup computed from a trip's stops and lodging bookings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripDaySummary {
    /// Calendar date (`YYYY-MM-DD`).
    pub day_date: String,
    /// 1-based day number relative to `settings.startDate` (or earliest stop date).
    pub day_number: i32,
    /// Earliest arrival or departure clock time (`HH:MM`) on this day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_start: Option<String>,
    /// Latest departure or arrival clock time (`HH:MM`) on this day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_end: Option<String>,
    /// Sum of incoming pure transit/driving durations on this day (minutes).
    pub total_transit_minutes: i32,
    /// Sum of pure place stay/activity durations on this day (minutes).
    pub total_stay_minutes: i32,
    /// Sum of incoming leg distances on this day (km, rounded to 1 decimal).
    pub total_distance_km: f64,
    /// Number of scheduled stops on this day.
    pub stop_count: usize,
    /// `true` when `totalDistanceKm >= 400.0`.
    pub long_drive_day: bool,
    /// `true` when the next calendar day has `totalDistanceKm >= 400.0` (refuel tonight).
    pub fuel_recommended: bool,
    /// Time-zone offset delta badge vs prior stop/day (e.g. `"-1h"`, `"+1h"`, `"+30m"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone_shift_label: Option<String>,
    /// Name of the lodging booking covering this night, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lodging_title: Option<String>,
    /// Multi-waypoint Google Maps directions URL across this day's ordered stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_stop_maps_url: Option<String>,
}

/// Error returned when a ripple day shift cannot be applied safely.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TripShiftError {
    /// `fromStopId` does not exist on the target `dayDate`.
    #[error("stop {stop_id} was not found on {day_date}")]
    StopNotFound {
        /// Requested stop identifier.
        stop_id: String,
        /// Target calendar date.
        day_date: String,
    },
    /// Shifting a stop's `arriveTime` or `departTime` would cross midnight (`00:00..23:59`).
    #[error("shifting stop {stop_id} ({title}) by {delta_minutes}m crosses midnight")]
    CrossesMidnight {
        /// Offending stop identifier.
        stop_id: String,
        /// Stop title for diagnostics.
        title: String,
        /// Requested shift delta in minutes.
        delta_minutes: i32,
    },
}

/// One stop's shifted `arriveTime`, `departTime`, and recomputed `stayMinutes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftedStopTimes {
    /// Stop identifier.
    pub stop_id: String,
    /// Updated arrival time (`HH:MM`), if present.
    pub arrive_time: Option<String>,
    /// Updated departure time (`HH:MM`), if present.
    pub depart_time: Option<String>,
    /// Recomputed stay duration in minutes.
    pub stay_minutes: Option<i32>,
}

/// Converts `"HH:MM"` (`00:00..=23:59`) into minutes since midnight (`0..1440`).
#[must_use]
pub fn parse_hhmm(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    let hour: i32 = text[0..2].parse().ok()?;
    let min: i32 = text[3..5].parse().ok()?;
    if (0..24).contains(&hour) && (0..60).contains(&min) {
        Some(hour * 60 + min)
    } else {
        None
    }
}

/// Formats minutes since midnight (`0..1440`) as `"HH:MM"`.
#[must_use]
pub fn format_hhmm(minutes: i32) -> Option<String> {
    if !(0..1440).contains(&minutes) {
        return None;
    }
    Some(format!("{:02}:{:02}", minutes / 60, minutes % 60))
}

/// Computes stay duration in minutes from `arrive_time` and `depart_time`.
#[must_use]
pub fn compute_stay_minutes(arrive_time: Option<&str>, depart_time: Option<&str>) -> Option<i32> {
    let start = parse_hhmm(arrive_time?)?;
    let end = parse_hhmm(depart_time?)?;
    (end >= start).then_some(end - start)
}

/// Great-circle Haversine distance between two WGS84 coordinates in kilometers.
#[must_use]
pub fn haversine_km(origin: GeoPoint, destination: GeoPoint) -> f64 {
    let d_lat = (destination.lat - origin.lat).to_radians();
    let d_lng = (destination.lng - origin.lng).to_radians();
    let lat1 = origin.lat.to_radians();
    let lat2 = destination.lat.to_radians();
    let sin_lat = (d_lat * 0.5).sin();
    let sin_lng = (d_lng * 0.5).sin();
    let a = sin_lat * sin_lat + lat1.cos() * lat2.cos() * sin_lng * sin_lng;
    let c = 2.0 * a.clamp(0.0, 1.0).sqrt().asin();
    EARTH_RADIUS_KM * c
}

/// Estimates transit time and road distance offline using Haversine distance and mode-specific
/// road detour factors (`1.28×` drive, `1.20×` walk, `1.25×` transit, `1.0×` flight, `1.15×` ferry).
#[must_use]
pub fn estimate_route_haversine(
    origin: GeoPoint,
    destination: GeoPoint,
    mode: TripTransitMode,
) -> TripComputeRouteResponse {
    if mode == TripTransitMode::None {
        return TripComputeRouteResponse {
            source: TripRouteSource::HaversineEstimate,
            transit_minutes: 0,
            distance_km: 0.0,
            route_polyline: None,
        };
    }
    let straight_km = haversine_km(origin, destination);
    let (road_factor, speed_kmh, fixed_buffer_min) = match mode {
        TripTransitMode::Drive => {
            let speed = if straight_km > 80.0 { 85.0 } else { 60.0 };
            (1.28, speed, 0.0)
        }
        TripTransitMode::Walk => (1.20, 4.8, 0.0),
        TripTransitMode::Transit => (1.25, 32.0, 8.0),
        TripTransitMode::Flight => (1.00, 750.0, 45.0),
        TripTransitMode::Ferry => (1.15, 30.0, 15.0),
        TripTransitMode::None => (0.0, 1.0, 0.0),
    };
    let distance_km = round1(straight_km * road_factor);
    let raw_minutes = if distance_km <= 0.0 {
        0.0
    } else {
        (distance_km / speed_kmh) * 60.0 + fixed_buffer_min
    };
    let transit_minutes = rounded_non_negative_i32(raw_minutes);
    TripComputeRouteResponse {
        source: TripRouteSource::HaversineEstimate,
        transit_minutes,
        distance_km,
        route_polyline: None,
    }
}

/// Decodes a Google Encoded Polyline string into WGS84 `(lat, lng)` points.
///
/// Invalid or truncated byte sequences stop decoding gracefully and return whatever
/// valid coordinates were decoded so far.
#[must_use]
pub fn decode_polyline(encoded: &str) -> Vec<(f64, f64)> {
    let bytes = encoded.as_bytes();
    let mut index = 0_usize;
    let mut lat: i64 = 0;
    let mut lng: i64 = 0;
    let mut points = Vec::new();
    while index < bytes.len() {
        let Some(d_lat) = decode_polyline_delta(bytes, &mut index) else {
            break;
        };
        let Some(d_lng) = decode_polyline_delta(bytes, &mut index) else {
            break;
        };
        lat = lat.saturating_add(d_lat);
        lng = lng.saturating_add(d_lng);
        let lat_deg = i64_to_f64_scaled_e5(lat);
        let lng_deg = i64_to_f64_scaled_e5(lng);
        if (-90.0..=90.0).contains(&lat_deg) && (-180.0..=180.0).contains(&lng_deg) {
            points.push((lat_deg, lng_deg));
        }
    }
    points
}

fn decode_polyline_delta(bytes: &[u8], index: &mut usize) -> Option<i64> {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    loop {
        let b = u64::from(*bytes.get(*index)?).checked_sub(63)?;
        *index += 1;
        result |= (b & 0x1f).checked_shl(shift)?;
        shift = shift.checked_add(5)?;
        if b < 0x20 {
            break;
        }
        if shift > 60 {
            return None;
        }
    }
    let shifted = i64::try_from(result >> 1).ok()?;
    Some(if (result & 1) != 0 { !shifted } else { shifted })
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "WGS84 E5 integers fit well within f64 53-bit mantissa"
)]
fn i64_to_f64_scaled_e5(value: i64) -> f64 {
    (value as f64) / 1e5
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "value is clamped to 0..=1_000_000 before integer conversion"
)]
fn rounded_non_negative_i32(value: f64) -> i32 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    value.round().clamp(0.0, 1_000_000.0) as i32
}

/// Computes stay durations, per-stop transit conflicts and hours/reservation warnings,
/// and daily itinerary rollups (including fuel hints, time-zone shift badges, lodging,
/// and multi-waypoint Google Maps URLs).
pub fn build_trip_days_and_enrich_stops(
    start_date: Option<&str>,
    stops: &mut [TripStop],
    bookings: &[TripBooking],
) -> Vec<TripDaySummary> {
    stops.sort_by(|a, b| {
        a.day_date
            .cmp(&b.day_date)
            .then_with(|| a.sort_order.cmp(&b.sort_order))
            .then_with(|| a.id.cmp(&b.id))
    });
    let anchor = start_date
        .filter(|d| is_calendar_date(d))
        .map(str::to_owned)
        .or_else(|| stops.first().map(|s| s.day_date.clone()));

    let mut day_indices: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, stop) in stops.iter().enumerate() {
        day_indices
            .entry(stop.day_date.clone())
            .or_default()
            .push(idx);
    }

    let mut days = Vec::with_capacity(day_indices.len());
    let mut prev_tz: Option<String> = None;
    for (day_date, indices) in &day_indices {
        let summary = build_one_day(
            day_date,
            anchor.as_deref(),
            stops,
            indices,
            bookings,
            &mut prev_tz,
        );
        days.push(summary);
    }
    mark_prior_day_fuel_hints(&mut days);
    days
}

fn build_one_day(
    day_date: &str,
    anchor: Option<&str>,
    stops: &mut [TripStop],
    indices: &[usize],
    bookings: &[TripBooking],
    prev_tz: &mut Option<String>,
) -> TripDaySummary {
    let mut prev_depart: Option<i32> = None;
    let mut first_min: Option<i32> = None;
    let mut last_min: Option<i32> = None;
    let mut total_transit: i32 = 0;
    let mut total_stay: i32 = 0;
    let mut total_km = 0.0_f64;
    let mut tz_shift: Option<String> = None;

    for &idx in indices {
        let stop = &mut stops[idx];
        stop.stay_minutes =
            compute_stay_minutes(stop.arrive_time.as_deref(), stop.depart_time.as_deref())
                .or(stop.stay_minutes);
        let arrive = stop.arrive_time.as_deref().and_then(parse_hhmm);
        let depart = stop.depart_time.as_deref().and_then(parse_hhmm);
        stop.transit_conflict_minutes = compute_conflict(prev_depart, stop.transit_minutes, arrive);
        stop.hours_or_reservation_warning = compute_hours_or_reservation_warning(
            arrive,
            stop.reservation_time.as_deref(),
            &stop.open_hours,
        );

        for t in arrive.into_iter().chain(depart) {
            first_min = Some(first_min.map_or(t, |cur| cur.min(t)));
            last_min = Some(last_min.map_or(t, |cur| cur.max(t)));
        }
        if let Some(m) = stop.transit_minutes {
            total_transit = total_transit.saturating_add(m.max(0));
        }
        if let Some(s) = stop.stay_minutes {
            total_stay = total_stay.saturating_add(s.max(0));
        }
        if let Some(km) = stop.distance_km
            && km.is_finite()
            && km > 0.0
        {
            total_km += km;
        }
        if let Some(tz) = stop.iana_tz.as_deref().filter(|s| !s.is_empty()) {
            if let Some(before) = prev_tz.as_deref()
                && before != tz
                && let Some(delta) = format_tz_shift(day_date, before, tz)
            {
                tz_shift = Some(delta);
            }
            *prev_tz = Some(tz.to_owned());
        }
        prev_depart = depart.or(arrive);
    }

    let rounded_km = round1(total_km);
    let day_number = anchor
        .and_then(|start| days_between(start, day_date))
        .and_then(|delta| i32::try_from(delta.saturating_add(1)).ok())
        .unwrap_or(1);
    let day_stops: Vec<&TripStop> = indices.iter().map(|&i| &stops[i]).collect();

    TripDaySummary {
        day_date: day_date.to_owned(),
        day_number,
        first_start: first_min.and_then(format_hhmm),
        last_end: last_min.and_then(format_hhmm),
        total_transit_minutes: total_transit,
        total_stay_minutes: total_stay,
        total_distance_km: rounded_km,
        stop_count: indices.len(),
        long_drive_day: rounded_km >= LONG_DRIVE_FUEL_THRESHOLD_KM,
        fuel_recommended: false,
        timezone_shift_label: tz_shift,
        lodging_title: lodging_for_day(day_date, bookings),
        multi_stop_maps_url: build_multi_stop_maps_url(&day_stops),
    }
}

fn mark_prior_day_fuel_hints(days: &mut [TripDaySummary]) {
    for i in 0..days.len().saturating_sub(1) {
        let next_is_long = days[i + 1].long_drive_day;
        let is_consecutive = days_between(&days[i].day_date, &days[i + 1].day_date) == Some(1);
        if next_is_long && is_consecutive {
            days[i].fuel_recommended = true;
        }
    }
}

fn compute_conflict(
    prev_depart: Option<i32>,
    transit_minutes: Option<i32>,
    arrive: Option<i32>,
) -> Option<i32> {
    let prev = prev_depart?;
    let transit = transit_minutes.unwrap_or(0).max(0);
    let arr = arrive?;
    let earliest_arrival = prev.saturating_add(transit);
    (earliest_arrival > arr).then_some(earliest_arrival - arr)
}

fn compute_hours_or_reservation_warning(
    arrive: Option<i32>,
    reservation_time: Option<&str>,
    open_hours: &str,
) -> Option<String> {
    let arr = arrive?;
    if let Some(res_str) = reservation_time
        && let Some(res_min) = parse_hhmm(res_str)
        && arr > res_min
    {
        return Some(format!(
            "arrival {} is {}m after reservation {}",
            format_hhmm(arr).unwrap_or_default(),
            arr - res_min,
            res_str
        ));
    }
    if let Some((open_min, close_min)) = parse_open_hours_window(open_hours) {
        if arr < open_min {
            return Some(format!(
                "arrival {} is before opening time {}",
                format_hhmm(arr).unwrap_or_default(),
                format_hhmm(open_min).unwrap_or_default()
            ));
        }
        if arr >= close_min {
            return Some(format!(
                "arrival {} is at or after closing time {}",
                format_hhmm(arr).unwrap_or_default(),
                format_hhmm(close_min).unwrap_or_default()
            ));
        }
    }
    None
}

fn parse_open_hours_window(text: &str) -> Option<(i32, i32)> {
    let cleaned = text.replace(['~', '–', '—'], "-");
    let mut parts = cleaned.split('-');
    let left = parts.next()?.trim();
    let right = parts.next()?.trim();
    let open = extract_last_hhmm(left)?;
    let close = extract_first_hhmm(right)?;
    (close > open).then_some((open, close))
}

fn extract_first_hhmm(text: &str) -> Option<i32> {
    for token in text.split(|c: char| !c.is_ascii_digit() && c != ':') {
        if let Some(m) = parse_hhmm(token) {
            return Some(m);
        }
    }
    None
}

fn extract_last_hhmm(text: &str) -> Option<i32> {
    text.split(|c: char| !c.is_ascii_digit() && c != ':')
        .filter_map(parse_hhmm)
        .next_back()
}

fn format_tz_shift(day_date: &str, from_tz: &str, to_tz: &str) -> Option<String> {
    let date: Date = day_date.parse().ok()?;
    let noon = date.at(12, 0, 0, 0);
    let from = TimeZone::get(from_tz).ok()?;
    let to = TimeZone::get(to_tz).ok()?;
    let from_off = from
        .to_ambiguous_zoned_datetime(noon)
        .compatible()
        .ok()?
        .offset()
        .seconds();
    let to_off = to
        .to_ambiguous_zoned_datetime(noon)
        .compatible()
        .ok()?
        .offset()
        .seconds();
    let diff_min = (to_off - from_off) / 60;
    if diff_min == 0 {
        return None;
    }
    let sign = if diff_min > 0 { '+' } else { '-' };
    let abs = diff_min.abs();
    if abs % 60 == 0 {
        Some(format!("{sign}{}h", abs / 60))
    } else {
        Some(format!("{sign}{}h{}m", abs / 60, abs % 60))
    }
}

fn lodging_for_day(day_date: &str, bookings: &[TripBooking]) -> Option<String> {
    bookings
        .iter()
        .filter(|b| b.booking_kind == TripBookingKind::Lodging)
        .find(|b| {
            let start = b.start_at.get(..10).filter(|s| is_calendar_date(s));
            let end = b.end_at.get(..10).filter(|s| is_calendar_date(s));
            match (start, end) {
                (Some(s), Some(e)) => day_date >= s && day_date < e,
                (Some(s), None) => day_date == s,
                _ => false,
            }
        })
        .map(|b| b.provider.clone())
}

fn build_multi_stop_maps_url(stops: &[&TripStop]) -> Option<String> {
    let points: Vec<String> = stops.iter().filter_map(|s| stop_maps_waypoint(s)).collect();
    if points.len() < 2 {
        return None;
    }
    let origin = encode_query_component(&points[0]);
    let destination = encode_query_component(points.last()?);
    let mut url =
        format!("https://www.google.com/maps/dir/?api=1&origin={origin}&destination={destination}");
    if points.len() > 2 {
        let waypoints: Vec<String> = points[1..points.len() - 1]
            .iter()
            .take(9)
            .map(|p| encode_query_component(p))
            .collect();
        url.push_str("&waypoints=");
        url.push_str(&waypoints.join("%7C"));
    }
    Some(url)
}

fn stop_maps_waypoint(stop: &TripStop) -> Option<String> {
    if let (Some(lat), Some(lng)) = (stop.lat, stop.lng) {
        return Some(format!("{lat:.6},{lng:.6}"));
    }
    let label = if !stop.place_name.trim().is_empty() {
        stop.place_name.trim()
    } else if !stop.formatted_address.trim().is_empty() {
        stop.formatted_address.trim()
    } else {
        stop.title.trim()
    };
    (!label.is_empty()).then(|| label.to_owned())
}

fn encode_query_component(raw: &str) -> String {
    percent_encoding::utf8_percent_encode(raw, QUERY_COMPONENT)
        .to_string()
        .replace(' ', "+")
}

/// What a query component keeps as it is: letters, digits, `-`, `_`, `.`, `~`, `,`, and
/// the space, which it writes as `+`.
const QUERY_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~')
    .remove(b',')
    .remove(b' ');

/// Computes atomic ripple-shift updates for all stops on `day_date` starting at `from_stop_id`.
///
/// # Errors
///
/// Returns [`TripShiftError::StopNotFound`] if `from_stop_id` is absent from `day_stops`,
/// or [`TripShiftError::CrossesMidnight`] if any shifted arrival/departure falls outside `00:00..=23:59`.
pub fn plan_day_shift(
    day_date: &str,
    day_stops: &[TripStop],
    from_stop_id: &str,
    delta_minutes: i32,
) -> Result<Vec<ShiftedStopTimes>, TripShiftError> {
    let Some(start_pos) = day_stops.iter().position(|s| s.id == from_stop_id) else {
        return Err(TripShiftError::StopNotFound {
            stop_id: from_stop_id.to_owned(),
            day_date: day_date.to_owned(),
        });
    };
    let mut updates = Vec::with_capacity(day_stops.len() - start_pos);
    for stop in &day_stops[start_pos..] {
        let arrive_time = shift_opt_clock(stop, stop.arrive_time.as_deref(), delta_minutes)?;
        let depart_time = shift_opt_clock(stop, stop.depart_time.as_deref(), delta_minutes)?;
        let stay_minutes = compute_stay_minutes(arrive_time.as_deref(), depart_time.as_deref())
            .or(stop.stay_minutes);
        updates.push(ShiftedStopTimes {
            stop_id: stop.id.clone(),
            arrive_time,
            depart_time,
            stay_minutes,
        });
    }
    Ok(updates)
}

fn shift_opt_clock(
    stop: &TripStop,
    clock: Option<&str>,
    delta_minutes: i32,
) -> Result<Option<String>, TripShiftError> {
    let Some(raw) = clock else {
        return Ok(None);
    };
    let Some(mins) = parse_hhmm(raw) else {
        return Ok(Some(raw.to_owned()));
    };
    let shifted = mins + delta_minutes;
    let Some(formatted) = format_hhmm(shifted) else {
        return Err(TripShiftError::CrossesMidnight {
            stop_id: stop.id.clone(),
            title: stop.title.clone(),
            delta_minutes,
        });
    };
    Ok(Some(formatted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::TripLocationSource;

    #[test]
    fn parses_google_apple_decimal_and_dms_locations() {
        let g = parse_location_text(
            "https://www.google.com/maps/place/Grand+Canyon+South+Rim/@36.1069,-112.1129,14z",
        )
        .expect("google maps place url");
        assert_eq!(g.source, TripLocationSource::GoogleMapsUrl, "source");
        assert!((g.lat - 36.1069).abs() < 1e-6, "lat");
        assert!((g.lng - (-112.1129)).abs() < 1e-6, "lng");
        assert_eq!(g.label.as_deref(), Some("Grand Canyon South Rim"), "label");

        let g_data = parse_location_text(
            "https://www.google.com/maps/place/Shibuya/@35.65,139.70,15z/data=!3m1!4b1!3d35.6595!4d139.7004",
        )
        .expect("google maps !3d!4d");
        assert!((g_data.lat - 35.6595).abs() < 1e-6, "prefers exact !3d lat");
        assert!(
            (g_data.lng - 139.7004).abs() < 1e-6,
            "prefers exact !4d lng"
        );

        let a =
            parse_location_text("https://maps.apple.com/?ll=37.5665,126.9780&q=Seoul+City+Hall")
                .expect("apple maps url");
        assert_eq!(a.source, TripLocationSource::AppleMapsUrl, "apple source");
        assert!((a.lat - 37.5665).abs() < 1e-6, "apple lat");
        assert_eq!(a.label.as_deref(), Some("Seoul City Hall"), "apple label");
        let flag_first = parse_location_text("https://maps.apple.com/?dirflg&ll=37.5665,126.9780")
            .expect("a key without a value does not end the query");
        assert!(
            (flag_first.lat - 37.5665).abs() < 1e-6,
            "ll after a bare key"
        );

        let dec = parse_location_text("36.1069, -112.1129").expect("decimal coords");
        assert_eq!(dec.source, TripLocationSource::DecimalCoords, "decimal");

        let dms = parse_location_text("36°06'24.8\"N 112°06'46.4\"W").expect("dms coords");
        assert_eq!(dms.source, TripLocationSource::DmsCoords, "dms");
        assert!((dms.lat - 36.106_888).abs() < 1e-4, "dms lat {}", dms.lat);
        assert!(
            (dms.lng - (-112.112_888)).abs() < 1e-4,
            "dms lng {}",
            dms.lng
        );
    }

    #[test]
    fn haversine_route_fallback_uses_mode_road_factors() {
        let la = GeoPoint {
            lat: 34.0522,
            lng: -118.2437,
        };
        let lv = GeoPoint {
            lat: 36.1699,
            lng: -115.1398,
        };
        let straight = haversine_km(la, lv);
        let drive = estimate_route_haversine(la, lv, TripTransitMode::Drive);
        assert_eq!(drive.source, TripRouteSource::HaversineEstimate, "source");
        assert!(
            (drive.distance_km - round1(straight * 1.28)).abs() < 0.2,
            "drive road factor 1.28x"
        );
        let walk = estimate_route_haversine(la, lv, TripTransitMode::Walk);
        assert!(
            (walk.distance_km - round1(straight * 1.20)).abs() < 0.2,
            "walk factor 1.20x"
        );
        assert!(walk.transit_minutes > drive.transit_minutes, "walk slower");
    }

    #[test]
    fn daily_rollup_detects_conflicts_hours_fuel_tz_and_ripple_shift() {
        let mut stops = vec![
            TripStop {
                id: "s1".to_owned(),
                day_date: "2026-07-01".to_owned(),
                sort_order: 0,
                title: "Las Vegas".to_owned(),
                arrive_time: Some("09:00".to_owned()),
                depart_time: Some("10:00".to_owned()),
                lat: Some(36.1699),
                lng: Some(-115.1398),
                iana_tz: Some("America/Los_Angeles".to_owned()),
                ..TripStop::default()
            },
            TripStop {
                id: "s2".to_owned(),
                day_date: "2026-07-01".to_owned(),
                sort_order: 1,
                title: "Hoover Dam".to_owned(),
                arrive_time: Some("10:30".to_owned()),
                depart_time: Some("12:00".to_owned()),
                open_hours: "09:00-10:15".to_owned(),
                transit_mode: TripTransitMode::Drive,
                transit_minutes: Some(50),
                distance_km: Some(60.0),
                lat: Some(36.016),
                lng: Some(-114.7377),
                ..TripStop::default()
            },
            TripStop {
                id: "s3".to_owned(),
                day_date: "2026-07-02".to_owned(),
                sort_order: 0,
                title: "Grand Canyon".to_owned(),
                arrive_time: Some("14:00".to_owned()),
                depart_time: Some("17:00".to_owned()),
                transit_mode: TripTransitMode::Drive,
                transit_minutes: Some(270),
                distance_km: Some(445.0),
                lat: Some(36.1069),
                lng: Some(-112.1129),
                iana_tz: Some("America/Denver".to_owned()),
                ..TripStop::default()
            },
        ];
        let bookings = vec![TripBooking {
            id: "b1".to_owned(),
            booking_kind: TripBookingKind::Lodging,
            provider: "Desert Lodge".to_owned(),
            start_at: "2026-07-01".to_owned(),
            end_at: "2026-07-02".to_owned(),
            ..TripBooking::default()
        }];
        let days = build_trip_days_and_enrich_stops(Some("2026-07-01"), &mut stops, &bookings);
        assert_eq!(days.len(), 2, "two days");
        assert_eq!(
            stops[1].transit_conflict_minutes,
            Some(20),
            "10:00+50m > 10:30"
        );
        assert!(
            stops[1].hours_or_reservation_warning.is_some(),
            "arrival 10:30 >= closing 10:15"
        );
        assert!(days[0].fuel_recommended, "day 2 is >= 400km");
        assert!(days[1].long_drive_day, "day 2 is long drive");
        assert_eq!(
            days[0].lodging_title.as_deref(),
            Some("Desert Lodge"),
            "lodging"
        );
        assert_eq!(
            days[1].timezone_shift_label.as_deref(),
            Some("+1h"),
            "tz shift"
        );
        assert!(
            days[0]
                .multi_stop_maps_url
                .as_deref()
                .is_some_and(|u| u.starts_with("https://www.google.com/maps/dir/?api=1&")),
            "multi-stop url"
        );

        let shifted = plan_day_shift("2026-07-01", &stops[0..2], "s2", 30).expect("valid shift");
        assert_eq!(shifted.len(), 1, "only s2 shifted");
        assert_eq!(
            shifted[0].arrive_time.as_deref(),
            Some("11:00"),
            "shifted arrive"
        );
        assert_eq!(
            shifted[0].depart_time.as_deref(),
            Some("12:30"),
            "shifted depart"
        );

        let err = plan_day_shift("2026-07-01", &stops[0..2], "s1", 720)
            .expect_err("crossing midnight fails");
        assert!(
            matches!(err, TripShiftError::CrossesMidnight { .. }),
            "{err}"
        );
    }

    #[test]
    fn decodes_google_encoded_polyline() {
        // Canonical Google documentation test vector: (38.5, -120.2), (40.7, -120.95), (43.252, -126.453)
        let pts = decode_polyline("_p~iF~ps|U_ulLnnqC_mqNvxq`@");
        assert_eq!(pts.len(), 3, "three decoded vertices");
        assert!((pts[0].0 - 38.5).abs() < 1e-4, "p0 lat");
        assert!((pts[0].1 - (-120.2)).abs() < 1e-4, "p0 lng");
        assert!((pts[2].0 - 43.252).abs() < 1e-4, "p2 lat");
        assert!((pts[2].1 - (-126.453)).abs() < 1e-4, "p2 lng");
    }
}
