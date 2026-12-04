//! Offline parser extracting `(lat, lng, label)` from Google Maps URLs, Apple Maps URLs,
//! decimal coordinate strings, and degrees-minutes-seconds (DMS) coordinate strings.

use crate::geo::{TripLocationSource, TripParsedLocation};

/// Parses a Google Maps URL, Apple Maps URL, decimal coordinate pair, or DMS coordinate
/// string into `(lat, lng, label)` without making any network requests.
#[must_use]
pub fn parse_location_text(raw: &str) -> Option<TripParsedLocation> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("maps.apple.com") {
        return parse_apple_maps_url(text);
    }
    if lower.contains("google.") && (lower.contains("/maps") || lower.contains("maps.google")) {
        return parse_google_maps_url(text);
    }
    parse_dms_pair(text).or_else(|| parse_decimal_pair(text))
}

fn parse_google_maps_url(url: &str) -> Option<TripParsedLocation> {
    let label = extract_google_place_label(url)
        .or_else(|| extract_query_param(url, "q").filter(|q| parse_lat_lng_csv(q).is_none()));
    // Exact pin coordinates (`!3dLAT!4dLNG`) win over viewport center (`/@LAT,LNG`).
    if let Some((lat, lng)) = extract_bang_3d_4d(url) {
        return Some(TripParsedLocation {
            lat,
            lng,
            label,
            source: TripLocationSource::GoogleMapsUrl,
        });
    }
    if let Some((lat, lng)) = extract_at_coords(url) {
        return Some(TripParsedLocation {
            lat,
            lng,
            label,
            source: TripLocationSource::GoogleMapsUrl,
        });
    }
    for param in ["q", "ll", "query", "destination", "center"] {
        if let Some(val) = extract_query_param(url, param)
            && let Some((lat, lng)) = parse_lat_lng_csv(&val)
        {
            return Some(TripParsedLocation {
                lat,
                lng,
                label,
                source: TripLocationSource::GoogleMapsUrl,
            });
        }
    }
    None
}

fn parse_apple_maps_url(url: &str) -> Option<TripParsedLocation> {
    let label = extract_query_param(url, "q")
        .or_else(|| extract_query_param(url, "address"))
        .filter(|q| parse_lat_lng_csv(q).is_none());
    for param in ["ll", "sll", "daddr", "q"] {
        if let Some(val) = extract_query_param(url, param)
            && let Some((lat, lng)) = parse_lat_lng_csv(&val)
        {
            return Some(TripParsedLocation {
                lat,
                lng,
                label,
                source: TripLocationSource::AppleMapsUrl,
            });
        }
    }
    None
}

fn extract_google_place_label(url: &str) -> Option<String> {
    let idx = url.find("/place/")?;
    let rest = &url[idx + "/place/".len()..];
    let segment = rest.split(['/', '?', '#']).next()?;
    let decoded = percent_decode(segment).trim().to_owned();
    if decoded.is_empty() || parse_lat_lng_csv(&decoded).is_some() {
        None
    } else {
        Some(decoded)
    }
}

fn extract_bang_3d_4d(url: &str) -> Option<(f64, f64)> {
    let lat_pos = url.rfind("!3d")?;
    let after_lat = &url[lat_pos + 3..];
    let lat_str = take_number_prefix(after_lat);
    let lng_rel = after_lat.find("!4d")?;
    let lng_str = take_number_prefix(&after_lat[lng_rel + 3..]);
    valid_pair(lat_str.parse().ok()?, lng_str.parse().ok()?)
}

fn extract_at_coords(url: &str) -> Option<(f64, f64)> {
    let at_pos = url.find("/@").or_else(|| url.find('@'))?;
    let after = url[at_pos..].trim_start_matches(['/', '@']);
    let mut parts = after.split(',');
    let lat: f64 = take_number_prefix(parts.next()?).parse().ok()?;
    let lng: f64 = take_number_prefix(parts.next()?).parse().ok()?;
    valid_pair(lat, lng)
}

fn extract_query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next()?;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k == key {
            let decoded = percent_decode(v).trim().to_owned();
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn parse_decimal_pair(text: &str) -> Option<TripParsedLocation> {
    let (lat, lng) = parse_lat_lng_csv(text)?;
    Some(TripParsedLocation {
        lat,
        lng,
        label: None,
        source: TripLocationSource::DecimalCoords,
    })
}

fn parse_lat_lng_csv(text: &str) -> Option<(f64, f64)> {
    let cleaned = text.trim().trim_start_matches("loc:");
    let parts: Vec<&str> = if cleaned.contains(',') {
        cleaned.split(',').map(str::trim).collect()
    } else {
        cleaned.split_whitespace().collect()
    };
    if parts.len() != 2 {
        return None;
    }
    let lat: f64 = parts[0].parse().ok()?;
    let lng: f64 = parts[1].parse().ok()?;
    valid_pair(lat, lng)
}

fn parse_dms_pair(text: &str) -> Option<TripParsedLocation> {
    if !text.contains('°') {
        return None;
    }
    let mut lat: Option<f64> = None;
    let mut lng: Option<f64> = None;
    let mut cursor = text;
    while let Some((val, hemi, rest)) = consume_one_dms(cursor) {
        match hemi {
            'N' | 'S' if lat.is_none() => {
                lat = Some(if hemi == 'S' { -val } else { val });
            }
            'E' | 'W' if lng.is_none() => {
                lng = Some(if hemi == 'W' { -val } else { val });
            }
            _ => return None,
        }
        cursor = rest;
    }
    let (lat, lng) = valid_pair(lat?, lng?)?;
    Some(TripParsedLocation {
        lat,
        lng,
        label: None,
        source: TripLocationSource::DmsCoords,
    })
}

fn consume_one_dms(input: &str) -> Option<(f64, char, &str)> {
    let deg_idx = input.find('°')?;
    let before_deg = input[..deg_idx].trim();
    let deg_token = before_deg
        .rsplit(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?;
    let deg: f64 = deg_token.parse().ok()?;
    let after_deg = &input[deg_idx + '°'.len_utf8()..];
    let hemi_idx =
        after_deg.find(|c: char| matches!(c.to_ascii_uppercase(), 'N' | 'S' | 'E' | 'W'))?;
    let hemi = after_deg[hemi_idx..].chars().next()?.to_ascii_uppercase();
    let middle = &after_deg[..hemi_idx];
    let nums: Vec<f64> = middle
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|tok| !tok.is_empty())
        .filter_map(|tok| tok.parse::<f64>().ok())
        .collect();
    let min = nums.first().copied().unwrap_or(0.0);
    let sec = nums.get(1).copied().unwrap_or(0.0);
    if min >= 60.0 || sec >= 60.0 {
        return None;
    }
    let decimal = deg + min / 60.0 + sec / 3600.0;
    let rest = &after_deg[hemi_idx + 1..];
    Some((decimal, hemi, rest))
}

fn take_number_prefix(text: &str) -> &str {
    let end = text
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+'))
        .unwrap_or(text.len());
    &text[..end]
}

fn valid_pair(lat: f64, lng: f64) -> Option<(f64, f64)> {
    if lat.is_finite()
        && lng.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lng)
    {
        Some((lat, lng))
    } else {
        None
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
