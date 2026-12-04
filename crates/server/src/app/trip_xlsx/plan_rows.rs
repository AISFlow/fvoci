//! The rows of the plan's sheets: travelers, the itinerary, Plan B and bookings. Each is
//! read as the body of the API's create would be and checked by its `validate`.

use fvoci_model::{
    NewTripBooking, NewTripStop, NewTripTraveler, NewTripWishlistItem, TripBooking,
    TripBookingKind, TripList, TripStop, TripTransitMode, TripTraveler, TripWishlistCategory,
    TripWishlistItem, new_id, parse_location_text,
};

use super::ooxml::{ParsedSheet, XlsxCell, parse_cell_date, parse_cell_date_time, parse_cell_time};
use super::{Warnings, cell_at, find_col, header_map, matches_any, row_order, text_at};

pub(super) fn import_travelers(sheet: &ParsedSheet, out: &mut Vec<TripTraveler>, w: &mut Warnings) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_name = find_col(&h, &["이름", "name", "동행", "traveler"]).or(Some(0));
    let c_role = find_col(&h, &["역할", "role"]);
    let c_from = find_col(&h, &["합류", "시작", "from", "active_from"]);
    let c_until = find_col(&h, &["귀국", "종료", "until", "active_until"]);
    for (i, row) in data.iter().enumerate() {
        let name = text_at(row, c_name);
        if name.is_empty() {
            continue;
        }
        let input = NewTripTraveler {
            name,
            sort_order: row_order(i),
            user_id: None,
            role: text_at(row, c_role),
            active_from: cell_at(row, c_from).and_then(parse_cell_date),
            active_until: cell_at(row, c_until).and_then(parse_cell_date),
        };
        if !w.admit(sheet, i, TripList::Travelers, out.len(), input.validate()) {
            continue;
        }
        out.push(TripTraveler {
            id: new_id(),
            sort_order: input.sort_order,
            name: input.name,
            role: input.role,
            active_from: input.active_from,
            active_until: input.active_until,
            ..TripTraveler::default()
        });
    }
}

pub(super) fn import_stops(sheet: &ParsedSheet, out: &mut Vec<TripStop>, w: &mut Warnings) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_date = find_col(&h, &["날짜", "date", "day"]);
    let c_title = find_col(&h, &["일정", "제목", "장소명", "title", "stop", "place"]);
    let c_place = find_col(&h, &["장소", "place_name", "location"]);
    let c_arr = find_col(&h, &["도착", "시작", "arrive", "start"]);
    let c_dep = find_col(&h, &["출발", "종료", "depart", "end"]);
    let c_mode = find_col(&h, &["이동수단", "교통", "mode", "transit_mode"]);
    let c_tmin = find_col(&h, &["이동시간", "운전", "transit_minutes", "drive_min"]);
    let c_dist = find_col(&h, &["거리", "km", "distance"]);
    let c_map = find_col(&h, &["지도", "링크", "maps", "url", "좌표"]);
    let c_tips = find_col(&h, &["메모", "팁", "비고", "notes", "tips"]);
    let mut last_date = "2026-01-01".to_owned();

    for (i, row) in data.iter().enumerate() {
        if let Some(d) = cell_at(row, c_date).and_then(parse_cell_date) {
            last_date = d;
        }
        let title = text_at(row, c_title);
        if title.is_empty() {
            continue;
        }
        let maps_url = extract_row_maps_url(row, c_map, c_title, c_place);
        let parsed_geo = parse_location_text(&maps_url);
        let input = NewTripStop {
            day_date: last_date.clone(),
            sort_order: Some(row_order(i)),
            title,
            place_name: text_at(row, c_place),
            maps_url,
            arrive_time: cell_at(row, c_arr).and_then(parse_cell_time),
            depart_time: cell_at(row, c_dep).and_then(parse_cell_time),
            transit_mode: parse_transit_mode(&text_at(row, c_mode)),
            transit_minutes: text_at(row, c_tmin).parse::<i32>().ok().filter(|&m| m >= 0),
            distance_km: text_at(row, c_dist)
                .replace("km", "")
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|d| d.is_finite() && *d >= 0.0),
            lat: parsed_geo.as_ref().map(|g| g.lat),
            lng: parsed_geo.as_ref().map(|g| g.lng),
            tips_note: text_at(row, c_tips),
            ..NewTripStop::default()
        };
        if !w.admit(sheet, i, TripList::Stops, out.len(), input.validate()) {
            continue;
        }
        out.push(TripStop {
            id: new_id(),
            day_date: input.day_date,
            sort_order: row_order(i),
            title: input.title,
            place_name: input.place_name,
            maps_url: input.maps_url,
            arrive_time: input.arrive_time,
            depart_time: input.depart_time,
            transit_mode: input.transit_mode,
            transit_minutes: input.transit_minutes,
            distance_km: input.distance_km,
            lat: input.lat,
            lng: input.lng,
            tips_note: input.tips_note,
            ..TripStop::default()
        });
    }
}

/// The link of a row: a cell's `http`/`https` link (the reader keeps no other), or a cell
/// whose text is one.
fn extract_row_maps_url(
    row: &[XlsxCell],
    c_map: Option<usize>,
    c_title: Option<usize>,
    c_place: Option<usize>,
) -> String {
    for col in [c_map, c_place, c_title] {
        if let Some(cell) = cell_at(row, col) {
            if let Some(link) = &cell.hyperlink {
                return link.to_string();
            }
            if fvoci_model::is_web_url(&cell.text) {
                return cell.text.to_string();
            }
        }
    }
    row.iter()
        .find_map(|c| c.hyperlink.as_deref().map(str::to_owned))
        .unwrap_or_default()
}

fn parse_transit_mode(raw: &str) -> TripTransitMode {
    let s = raw.trim().to_ascii_lowercase();
    if matches_any(&s, &["운전", "차", "렌트", "drive", "car"]) {
        TripTransitMode::Drive
    } else if matches_any(&s, &["도보", "걷", "walk"]) {
        TripTransitMode::Walk
    } else if matches_any(
        &s,
        &["대중", "지하철", "버스", "기차", "transit", "train", "bus"],
    ) {
        TripTransitMode::Transit
    } else if matches_any(&s, &["항공", "비행", "flight", "air"]) {
        TripTransitMode::Flight
    } else if matches_any(&s, &["페리", "배", "ferry", "boat"]) {
        TripTransitMode::Ferry
    } else {
        TripTransitMode::None
    }
}

pub(super) fn import_wishlist(
    sheet: &ParsedSheet,
    out: &mut Vec<TripWishlistItem>,
    w: &mut Warnings,
) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_title = find_col(&h, &["제목", "장소", "이름", "title", "name"]).or(Some(0));
    let c_cat = find_col(&h, &["분류", "종류", "category"]);
    let c_region = find_col(&h, &["지역", "region", "area"]);
    let c_map = find_col(&h, &["지도", "링크", "maps", "url"]);
    let c_notes = find_col(&h, &["메모", "비고", "notes"]);
    for (i, row) in data.iter().enumerate() {
        let title = text_at(row, c_title);
        if title.is_empty() {
            continue;
        }
        let maps_url = extract_row_maps_url(row, c_map, c_title, None);
        let parsed = parse_location_text(&maps_url);
        let input = NewTripWishlistItem {
            category: wishlist_category(&text_at(row, c_cat)),
            region: text_at(row, c_region),
            title,
            maps_url,
            lat: parsed.as_ref().map(|g| g.lat),
            lng: parsed.as_ref().map(|g| g.lng),
            notes: text_at(row, c_notes),
            sort_order: Some(row_order(i)),
            ..NewTripWishlistItem::default()
        };
        if !w.admit(sheet, i, TripList::Wishlist, out.len(), input.validate()) {
            continue;
        }
        out.push(TripWishlistItem {
            id: new_id(),
            category: input.category,
            region: input.region,
            title: input.title,
            maps_url: input.maps_url,
            lat: input.lat,
            lng: input.lng,
            notes: input.notes,
            sort_order: row_order(i),
            ..TripWishlistItem::default()
        });
    }
}

fn wishlist_category(raw: &str) -> TripWishlistCategory {
    let cat = raw.to_ascii_lowercase();
    if matches_any(&cat, &["식당", "맛집", "restaurant", "food"]) {
        TripWishlistCategory::Restaurant
    } else if matches_any(&cat, &["카페", "cafe", "coffee"]) {
        TripWishlistCategory::Cafe
    } else if matches_any(&cat, &["실내", "우천", "backup", "indoor"]) {
        TripWishlistCategory::IndoorBackup
    } else if matches_any(&cat, &["명소", "관광", "attraction", "sight"]) {
        TripWishlistCategory::Attraction
    } else {
        TripWishlistCategory::Other
    }
}

fn booking_kind(raw: &str) -> TripBookingKind {
    let kind = raw.to_ascii_lowercase();
    if matches_any(&kind, &["항공", "flight"]) {
        TripBookingKind::Flight
    } else if matches_any(&kind, &["렌트", "차량", "car", "rental"]) {
        TripBookingKind::RentalCar
    } else if matches_any(
        &kind,
        &["패스", "티켓", "기차", "pass", "ticket", "transit"],
    ) {
        TripBookingKind::TransitOrPass
    } else {
        TripBookingKind::Lodging
    }
}

pub(super) fn import_bookings(sheet: &ParsedSheet, out: &mut Vec<TripBooking>, w: &mut Warnings) {
    let Some((header, data)) = sheet.rows.split_first() else {
        return;
    };
    let h = header_map(header);
    let c_kind = find_col(&h, &["종류", "구분", "kind", "type"]);
    let c_prov = find_col(&h, &["업체", "항공사", "숙소", "이름", "provider", "name"]).or(Some(0));
    let c_code = find_col(&h, &["편명", "코드", "flight", "code"]);
    let c_conf = find_col(&h, &["예약번호", "확인번호", "confirmation"]);
    let c_start = find_col(&h, &["시작", "체크인", "출발", "start", "checkin"]);
    let c_end = find_col(&h, &["종료", "체크아웃", "도착", "end", "checkout"]);
    let c_cancel = find_col(&h, &["무료취소", "취소기한", "cancel"]);
    let c_addr = find_col(&h, &["주소", "address", "destination"]);
    let c_map = find_col(&h, &["지도", "링크", "maps", "url"]);
    for (i, row) in data.iter().enumerate() {
        let provider = text_at(row, c_prov);
        if provider.is_empty() {
            continue;
        }
        let maps_url = extract_row_maps_url(row, c_map, c_prov, c_addr);
        let parsed = parse_location_text(&maps_url);
        let input = NewTripBooking {
            booking_kind: booking_kind(&text_at(row, c_kind)),
            provider,
            code_or_flight_no: text_at(row, c_code),
            confirmation_no: text_at(row, c_conf),
            start_at: cell_at(row, c_start)
                .and_then(parse_cell_date_time)
                .unwrap_or_default(),
            end_at: cell_at(row, c_end)
                .and_then(parse_cell_date_time)
                .unwrap_or_default(),
            destination_or_address: text_at(row, c_addr),
            free_cancel_until: cell_at(row, c_cancel).and_then(parse_cell_date),
            lat: parsed.as_ref().map(|g| g.lat),
            lng: parsed.as_ref().map(|g| g.lng),
            sort_order: Some(row_order(i)),
            ..NewTripBooking::default()
        };
        if !w.admit(sheet, i, TripList::Bookings, out.len(), input.validate()) {
            continue;
        }
        out.push(TripBooking {
            id: new_id(),
            booking_kind: input.booking_kind,
            provider: input.provider,
            code_or_flight_no: input.code_or_flight_no,
            confirmation_no: input.confirmation_no,
            start_at: input.start_at,
            end_at: input.end_at,
            destination_or_address: input.destination_or_address,
            free_cancel_until: input.free_cancel_until,
            lat: input.lat,
            lng: input.lng,
            sort_order: row_order(i),
            ..TripBooking::default()
        });
    }
}
