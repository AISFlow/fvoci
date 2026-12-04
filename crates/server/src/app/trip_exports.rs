//! Offline geographic and calendar exports for `ContainerKind::Trip`:
//! - GPX 1.1 (`.gpx`) with `<wpt>` waypoints and `<trk>` route segments
//! - RFC 7946 `GeoJSON` (`.geojson`) `FeatureCollection` (`Point` + `LineString`)
//! - RFC 5545 iCalendar (`.ics`) with `GEO:lat;lng`, `LOCATION`, and optional `TZID`
//!
//! All exports operate purely on persisted database state and never make outbound network calls.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use fvoci_model::{
    TripBooking, TripStop, add_days, decode_polyline, format_hhmm, is_trip_date_time, parse_hhmm,
};
use serde_json::{Value, json};

use super::App;
use crate::auth::now_millis;
use crate::error::AppError;
use crate::permissions::ContainerPermission;

/// Denial text when exporting a trip without read access.
const EXPORT_READ_DENIED: &str = "access denied to export trip";

impl App {
    /// Exports a `Trip` container's geocoded stops and polylines as GPX 1.1 XML.
    ///
    /// Returns `(filename, xml_body)`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 if `user_id` cannot view the trip, or store errors.
    pub async fn export_trip_gpx(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<(String, String), AppError> {
        let on = self.reach(user_id, container_id).await?;
        let container = on.require(ContainerPermission::View, EXPORT_READ_DENIED)?;
        let raw = self.store().get_trip_raw_data(container_id).await?;
        let slug = safe_file_slug(&container.title, "trip");
        let xml = render_gpx(&container.title, &raw.stops);
        Ok((format!("{slug}.gpx"), xml))
    }

    /// Exports a `Trip` container's stops, bookings, and route polylines as RFC 7946 `GeoJSON`.
    ///
    /// Returns `(filename, json_body)`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 if `user_id` cannot view the trip, or store errors.
    pub async fn export_trip_geojson(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<(String, String), AppError> {
        let on = self.reach(user_id, container_id).await?;
        let container = on.require(ContainerPermission::View, EXPORT_READ_DENIED)?;
        let raw = self.store().get_trip_raw_data(container_id).await?;
        let slug = safe_file_slug(&container.title, "trip");
        let body = render_geojson(&container.title, &raw.stops, &raw.bookings)?;
        Ok((format!("{slug}.geojson"), body))
    }

    /// Exports a `Trip` container's itinerary stops and bookings as RFC 5545 iCalendar (`.ics`).
    ///
    /// Returns `(filename, ics_body)`.
    ///
    /// # Errors
    ///
    /// Returns 403/404 if `user_id` cannot view the trip, or store errors.
    pub async fn export_trip_ics(
        &self,
        container_id: &str,
        user_id: &str,
    ) -> Result<(String, String), AppError> {
        let on = self.reach(user_id, container_id).await?;
        let container = on.require(ContainerPermission::View, EXPORT_READ_DENIED)?;
        let raw = self.store().get_trip_raw_data(container_id).await?;
        let slug = safe_file_slug(&container.title, "trip");
        let dtstamp = format_utc_stamp(now_millis());
        let body = render_ics(&container.title, &raw.stops, &raw.bookings, &dtstamp);
        Ok((format!("{slug}.ics"), body))
    }
}

/// Renders GPX 1.1 XML containing waypoints for geocoded stops and per-day tracks.
#[must_use]
pub(crate) fn render_gpx(trip_title: &str, stops: &[TripStop]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <gpx version=\"1.1\" creator=\"fvoci\" \
         xmlns=\"http://www.topografix.com/GPX/1/1\">\n  <metadata>\n    <name>",
    );
    push_xml_escaped(&mut xml, trip_title);
    xml.push_str("</name>\n  </metadata>\n");

    for stop in stops {
        if let (Some(lat), Some(lng)) = (stop.lat, stop.lng) {
            let _ = writeln!(xml, "  <wpt lat=\"{lat:.6}\" lon=\"{lng:.6}\">");
            if let Some(ele) = stop.elevation_m {
                let _ = writeln!(xml, "    <ele>{ele}</ele>");
            }
            xml.push_str("    <name>");
            push_xml_escaped(&mut xml, &stop.title);
            xml.push_str("</name>\n");
            let desc = stop_description(stop);
            if !desc.is_empty() {
                xml.push_str("    <desc>");
                push_xml_escaped(&mut xml, &desc);
                xml.push_str("</desc>\n");
            }
            xml.push_str("  </wpt>\n");
        }
    }

    let mut by_day: BTreeMap<&str, Vec<(f64, f64)>> = BTreeMap::new();
    for stop in stops {
        let pts = by_day.entry(stop.day_date.as_str()).or_default();
        if let Some(poly) = stop.route_polyline.as_deref() {
            let decoded = decode_polyline(poly);
            if !decoded.is_empty() {
                pts.extend(decoded);
                continue;
            }
        }
        if let (Some(lat), Some(lng)) = (stop.lat, stop.lng) {
            pts.push((lat, lng));
        }
    }
    for (day, pts) in by_day {
        if pts.len() < 2 {
            continue;
        }
        xml.push_str("  <trk>\n    <name>");
        push_xml_escaped(&mut xml, day);
        xml.push_str("</name>\n    <trkseg>\n");
        for (lat, lng) in pts {
            let _ = writeln!(xml, "      <trkpt lat=\"{lat:.6}\" lon=\"{lng:.6}\"/>");
        }
        xml.push_str("    </trkseg>\n  </trk>\n");
    }

    xml.push_str("</gpx>\n");
    xml
}

/// Renders RFC 7946 `GeoJSON` `FeatureCollection` with `[lng, lat]` point and route features.
fn render_geojson(
    trip_title: &str,
    stops: &[TripStop],
    bookings: &[TripBooking],
) -> Result<String, AppError> {
    let mut features: Vec<Value> = Vec::new();
    for stop in stops {
        if let (Some(lat), Some(lng)) = (stop.lat, stop.lng) {
            features.push(json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [lng, lat] },
                "properties": {
                    "kind": "stop",
                    "id": stop.id,
                    "dayDate": stop.day_date,
                    "title": stop.title,
                    "placeName": stop.place_name,
                    "formattedAddress": stop.formatted_address,
                    "arriveTime": stop.arrive_time,
                    "departTime": stop.depart_time,
                    "transitMode": stop.transit_mode,
                    "countryCode": stop.country_code,
                    "ianaTz": stop.iana_tz,
                }
            }));
        }
        if let Some(poly) = stop.route_polyline.as_deref() {
            let coords: Vec<[f64; 2]> = decode_polyline(poly)
                .into_iter()
                .map(|(lat, lng)| [lng, lat])
                .collect();
            if coords.len() >= 2 {
                features.push(json!({
                    "type": "Feature",
                    "geometry": { "type": "LineString", "coordinates": coords },
                    "properties": {
                        "kind": "route",
                        "stopId": stop.id,
                        "dayDate": stop.day_date,
                        "title": stop.title,
                        "transitMode": stop.transit_mode,
                        "transitMinutes": stop.transit_minutes,
                        "distanceKm": stop.distance_km,
                    }
                }));
            }
        }
    }
    for booking in bookings {
        if let (Some(lat), Some(lng)) = (booking.lat, booking.lng) {
            features.push(json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [lng, lat] },
                "properties": {
                    "kind": "booking",
                    "id": booking.id,
                    "bookingKind": booking.booking_kind,
                    "provider": booking.provider,
                    "codeOrFlightNo": booking.code_or_flight_no,
                    "startAt": booking.start_at,
                    "endAt": booking.end_at,
                    "address": booking.destination_or_address,
                }
            }));
        }
    }
    let collection = json!({
        "type": "FeatureCollection",
        "properties": { "title": trip_title },
        "features": features,
    });
    serde_json::to_string_pretty(&collection)
        .map_err(|err| AppError::internal(format_args!("failed to serialize GeoJSON: {err}")))
}

/// Renders RFC 5545 iCalendar (`.ics`) for stops and bookings with `GEO`, `LOCATION`, and `TZID`.
#[must_use]
pub(crate) fn render_ics(
    trip_title: &str,
    stops: &[TripStop],
    bookings: &[TripBooking],
    dtstamp: &str,
) -> String {
    let mut out = String::new();
    push_ics_line(&mut out, "BEGIN:VCALENDAR");
    push_ics_line(&mut out, "VERSION:2.0");
    push_ics_line(&mut out, "PRODID:-//fvoci//Trip//EN");
    push_ics_line(&mut out, "CALSCALE:GREGORIAN");
    push_ics_line(
        &mut out,
        &format!("X-WR-CALNAME:{}", escape_ics(trip_title)),
    );

    for stop in stops {
        append_stop_vevent(&mut out, stop, dtstamp);
    }
    for booking in bookings {
        append_booking_vevent(&mut out, booking, dtstamp);
    }
    push_ics_line(&mut out, "END:VCALENDAR");
    out
}

fn append_stop_vevent(out: &mut String, stop: &TripStop, dtstamp: &str) {
    push_ics_line(out, "BEGIN:VEVENT");
    push_ics_line(out, &format!("UID:trip-stop-{}@fvoci", stop.id));
    push_ics_line(out, &format!("DTSTAMP:{dtstamp}"));
    let compact_date = stop.day_date.replace('-', "");
    if let Some(arrive) = stop
        .arrive_time
        .as_deref()
        .filter(|s| parse_hhmm(s).is_some())
    {
        let depart = stop
            .depart_time
            .as_deref()
            .filter(|s| parse_hhmm(s).is_some())
            .map_or_else(
                || {
                    let start_m = parse_hhmm(arrive).unwrap_or(0);
                    format_hhmm((start_m + 60).min(1439)).unwrap_or_else(|| arrive.to_owned())
                },
                str::to_owned,
            );
        let start_val = format!("{compact_date}T{}00", arrive.replace(':', ""));
        let end_val = format!("{compact_date}T{}00", depart.replace(':', ""));
        if let Some(tz) = stop.iana_tz.as_deref().filter(|s| is_safe_tzid(s)) {
            push_ics_line(out, &format!("DTSTART;TZID={tz}:{start_val}"));
            push_ics_line(out, &format!("DTEND;TZID={tz}:{end_val}"));
        } else {
            push_ics_line(out, &format!("DTSTART:{start_val}"));
            push_ics_line(out, &format!("DTEND:{end_val}"));
        }
    } else {
        let next = add_days(&stop.day_date, 1).unwrap_or_else(|| stop.day_date.clone());
        push_ics_line(out, &format!("DTSTART;VALUE=DATE:{compact_date}"));
        push_ics_line(out, &format!("DTEND;VALUE=DATE:{}", next.replace('-', "")));
    }
    push_ics_line(out, &format!("SUMMARY:{}", escape_ics(&stop.title)));
    let location = if stop.formatted_address.is_empty() {
        stop.place_name.as_str()
    } else {
        stop.formatted_address.as_str()
    };
    if !location.is_empty() {
        push_ics_line(out, &format!("LOCATION:{}", escape_ics(location)));
    }
    if let (Some(lat), Some(lng)) = (stop.lat, stop.lng) {
        push_ics_line(out, &format!("GEO:{lat:.6};{lng:.6}"));
    }
    let desc = stop_description(stop);
    if !desc.is_empty() {
        push_ics_line(out, &format!("DESCRIPTION:{}", escape_ics(&desc)));
    }
    push_ics_line(out, "END:VEVENT");
}

fn append_booking_vevent(out: &mut String, booking: &TripBooking, dtstamp: &str) {
    // A booking's times are checked as they are written; one that is not a date or a
    // date and a time all the same (stored before, or by hand) is no event.
    let start = booking.start_at.trim();
    if !is_trip_date_time(start) {
        return;
    }
    push_ics_line(out, "BEGIN:VEVENT");
    push_ics_line(out, &format!("UID:trip-booking-{}@fvoci", booking.id));
    push_ics_line(out, &format!("DTSTAMP:{dtstamp}"));
    let end = Some(booking.end_at.trim())
        .filter(|end| is_trip_date_time(end))
        .unwrap_or(start);
    push_booking_dt(out, "DTSTART", start);
    if start.len() == 10 && end.len() == 10 {
        let exclusive = add_days(end, 1).unwrap_or_else(|| end.to_owned());
        push_booking_dt(out, "DTEND", &exclusive);
    } else {
        push_booking_dt(out, "DTEND", end);
    }
    let summary = if booking.code_or_flight_no.is_empty() {
        booking.provider.clone()
    } else {
        format!("{} ({})", booking.provider, booking.code_or_flight_no)
    };
    push_ics_line(out, &format!("SUMMARY:{}", escape_ics(&summary)));
    if !booking.destination_or_address.is_empty() {
        push_ics_line(
            out,
            &format!("LOCATION:{}", escape_ics(&booking.destination_or_address)),
        );
    }
    if let (Some(lat), Some(lng)) = (booking.lat, booking.lng) {
        push_ics_line(out, &format!("GEO:{lat:.6};{lng:.6}"));
    }
    let mut parts = Vec::new();
    if !booking.confirmation_no.is_empty() {
        parts.push(format!("Confirmation: {}", booking.confirmation_no));
    }
    if !booking.policy_note.is_empty() {
        parts.push(booking.policy_note.clone());
    }
    if !parts.is_empty() {
        push_ics_line(
            out,
            &format!("DESCRIPTION:{}", escape_ics(&parts.join("\n"))),
        );
    }
    push_ics_line(out, "END:VEVENT");
}

/// Writes `value`, `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`, as a date or a floating local time;
/// anything else, nothing. Slices only what is checked to be ASCII there.
fn push_booking_dt(out: &mut String, prop: &str, value: &str) {
    if !is_trip_date_time(value) {
        return;
    }
    let Some(date) = value.get(..10).map(|day| day.replace('-', "")) else {
        return;
    };
    match value.get(11..16) {
        Some(time) => {
            let time = time.replace(':', "");
            push_ics_line(out, &format!("{prop}:{date}T{time}00"));
        }
        None => push_ics_line(out, &format!("{prop};VALUE=DATE:{date}")),
    }
}

fn stop_description(stop: &TripStop) -> String {
    let mut parts = Vec::new();
    if let (Some(a), Some(d)) = (&stop.arrive_time, &stop.depart_time) {
        parts.push(format!("{a}-{d}"));
    }
    if !stop.open_hours.is_empty() {
        parts.push(format!("Hours: {}", stop.open_hours));
    }
    if !stop.parking.is_empty() {
        parts.push(format!("Parking: {}", stop.parking));
    }
    if !stop.tips_note.is_empty() {
        parts.push(stop.tips_note.clone());
    }
    parts.join(" | ")
}

fn push_xml_escaped(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
}

fn escape_ics(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Appends one RFC 5545 content line folded to <= 75 UTF-8 octets with CRLF endings.
fn push_ics_line(out: &mut String, line: &str) {
    const MAX_OCTETS: usize = 75;
    let mut rest = line;
    let mut first = true;
    while !rest.is_empty() {
        let limit = if first { MAX_OCTETS } else { MAX_OCTETS - 1 };
        if !first {
            out.push(' ');
        }
        if rest.len() <= limit {
            out.push_str(rest);
            out.push_str("\r\n");
            break;
        }
        let mut split = limit;
        while split > 0 && !rest.is_char_boundary(split) {
            split -= 1;
        }
        if split == 0 {
            split = rest.chars().next().map_or(0, char::len_utf8);
        }
        out.push_str(&rest[..split]);
        out.push_str("\r\n");
        rest = &rest[split..];
        first = false;
    }
}

fn is_safe_tzid(tz: &str) -> bool {
    !tz.is_empty()
        && tz.len() <= 64
        && tz
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

fn format_utc_stamp(millis: i64) -> String {
    let ts = jiff::Timestamp::from_millisecond(millis).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let dt = jiff::tz::TimeZone::UTC.to_datetime(ts);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

fn safe_file_slug(title: &str, fallback: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

#[cfg(test)]
mod tests {
    use fvoci_model::{TripBookingKind, TripTransitMode};

    use super::*;

    fn sample_stop() -> TripStop {
        TripStop {
            id: "s1".to_owned(),
            container_id: "c1".to_owned(),
            day_date: "2026-07-10".to_owned(),
            sort_order: 1,
            title: "Grand Canyon & Rim".to_owned(),
            place_name: "Mather Point".to_owned(),
            arrive_time: Some("09:00".to_owned()),
            depart_time: Some("11:30".to_owned()),
            lat: Some(36.0617),
            lng: Some(-112.1079),
            formatted_address: "Grand Canyon Village, AZ".to_owned(),
            iana_tz: Some("America/Phoenix".to_owned()),
            elevation_m: Some(2170),
            transit_mode: TripTransitMode::Drive,
            ..TripStop::default()
        }
    }

    #[test]
    fn gpx_geojson_and_ics_exports_emit_valid_geodata() {
        let stop = sample_stop();
        let booking = TripBooking {
            id: "b1".to_owned(),
            container_id: "c1".to_owned(),
            booking_kind: TripBookingKind::Lodging,
            provider: "Bright Angel Lodge".to_owned(),
            confirmation_no: "CONF-42".to_owned(),
            start_at: "2026-07-10".to_owned(),
            end_at: "2026-07-11".to_owned(),
            lat: Some(36.0571),
            lng: Some(-112.1419),
            destination_or_address: "9 Village Loop Dr".to_owned(),
            ..TripBooking::default()
        };
        let gpx = render_gpx("Southwest <Trip>", std::slice::from_ref(&stop));
        assert!(gpx.contains("Grand Canyon &amp; Rim"), "XML escaped");
        assert!(gpx.contains("lat=\"36.061700\" lon=\"-112.107900\""), "wpt");
        assert!(gpx.contains("<ele>2170</ele>"), "elevation");

        let geojson = render_geojson(
            "Southwest Trip",
            std::slice::from_ref(&stop),
            std::slice::from_ref(&booking),
        )
        .expect("geojson");
        let parsed: Value = serde_json::from_str(&geojson).expect("valid JSON");
        assert_eq!(parsed["type"], "FeatureCollection", "RFC 7946 root");
        assert_eq!(
            parsed["features"][0]["geometry"]["coordinates"][0], -112.1079,
            "lng first"
        );

        let ics = render_ics("Southwest Trip", &[stop], &[booking], "20260701T000000Z");
        assert!(
            ics.contains("DTSTART;TZID=America/Phoenix:20260710T090000\r\n"),
            "TZID"
        );
        assert!(ics.contains("GEO:36.061700;-112.107900\r\n"), "stop GEO");
        assert!(
            ics.contains("LOCATION:Grand Canyon Village\\, AZ\r\n"),
            "escaped comma"
        );
        assert!(
            ics.contains("UID:trip-booking-b1@fvoci\r\n"),
            "booking VEVENT"
        );
    }

    #[test]
    fn a_booking_time_that_is_no_date_is_no_event_and_no_panic() {
        let odd = |id: &str, start: &str, end: &str| TripBooking {
            id: id.to_owned(),
            provider: "P".to_owned(),
            start_at: start.to_owned(),
            end_at: end.to_owned(),
            ..TripBooking::default()
        };
        let bookings = [
            // Hangul across byte 10, a CRLF inside, and a time cut in a character.
            odd("hangul", "2026년07월10일 오전", ""),
            odd("crlf", "2026-07-10\r\nX:Y", ""),
            odd("cut", "2026-07-10T0시", ""),
            odd("good-start", "2026-07-10T09:30", "2026-07-1\u{d55c}"),
        ];
        let ics = render_ics("T", &[], &bookings, "20260701T000000Z");
        assert!(!ics.contains("trip-booking-hangul"), "no event for Hangul");
        assert!(
            !ics.contains("trip-booking-crlf"),
            "no event for an inner CRLF"
        );
        assert!(!ics.contains("trip-booking-cut"), "no event for a cut time");
        assert!(
            ics.contains("DTSTART:20260710T093000\r\nDTEND:20260710T093000\r\n"),
            "an end that is no date ends at the start: {ics}"
        );
        assert!(!ics.contains("X:Y"), "no injected property");
    }
}
