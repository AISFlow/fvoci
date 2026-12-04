//! Integration tests for `ContainerKind::Trip`:
//! - 4-tab CRUD, derived daily rollups, transit conflicts, opening-hours/reservation warnings,
//!   prior-day fuel hint (`>= 400 km`), TZ-shift badge, atomic ripple day shift (success & rollback)
//! - Plan B wishlist promote/demote
//! - Multi-currency settlement with dynamic headcount (`4 -> 3 -> 2`) and zero rounding drift
//! - Duplicate & Trash delete/restore round-trip
//! - Today (`D-7`..`endDate` + 3-day `freeCancelUntil`), Workspace Search (`Cmd+K`),
//!   WebSocket `tripChanged` broadcast (`OrgKind::Shared` only, silent in `OrgKind::Personal`)
//! - Public link (`/api/v1/shared/{id}/trip`) isolation, redaction toggles, zero external calls

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use fvoci_model::{
    AccountToday, Container, OrgKind, SearchHit, SharedTripSnapshot, TripBooking,
    TripSettlementSummary, TripSnapshot, TripStop, TripWishlistItem, UserWorkspace, WorkspaceToday,
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::common::{
    Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WS, TestServer, UNKNOWN_ID, carried_out,
};
use crate::fake_geo::FakeGeo;

async fn create_trip(client: &Client, ws: &str, title: &str, visibility: &str) -> Container {
    client
        .post(
            &format!("{ws}/trips"),
            &json!({ "visibility": visibility, "title": title, "icon": "🗺️" }),
        )
        .await
        .created_json()
}

async fn personal_ws_path(client: &Client) -> String {
    let list: Vec<UserWorkspace> = client.get("/users/me/workspaces").await.ok_json();
    let own = list
        .into_iter()
        .find(|w| w.kind == OrgKind::Personal)
        .expect("personal workspace");
    format!("/w/{}", own.id)
}

async fn seed_travelers_4_to_2(client: &Client, base: &str) -> Vec<String> {
    let specs: [(&str, &str, Option<&str>, Option<&str>); 4] = [
        ("Alice", "driver", None, None),
        ("Bob", "navigator", None, None),
        ("Cara", "companion", None, Some("2026-07-11")),
        ("Dan", "companion", None, Some("2026-07-10")),
    ];
    let mut ids = Vec::new();
    for (idx, (name, role, from, until)) in specs.into_iter().enumerate() {
        let row: Value = client
            .post(
                &format!("{base}/travelers"),
                &json!({
                    "name": name,
                    "role": role,
                    "sortOrder": idx + 1,
                    "activeFrom": from,
                    "activeUntil": until,
                }),
            )
            .await
            .created_json();
        ids.push(row["id"].as_str().expect("traveler id").to_owned());
    }
    ids
}

async fn seed_itinerary_and_check_rollups(client: &Client, base: &str) -> (String, String) {
    // Day 1: 2 stops with transit conflict, reservation warning, TZ shift, auto-parsed Google URL
    let s1: TripStop = client
        .post(
            &format!("{base}/stops"),
            &json!({
                "dayDate": "2026-07-10",
                "title": "Las Vegas Departure",
                "mapsUrl": "https://www.google.com/maps/@36.1147,-115.1728,14z",
                "arriveTime": "08:00",
                "departTime": "09:00",
                "ianaTz": "America/Los_Angeles",
            }),
        )
        .await
        .created_json();
    assert!(
        (s1.lat.expect("auto-parsed lat") - 36.1147).abs() < 1e-4,
        "offline auto-enrichment extracts lat from Google Maps URL"
    );
    let s2: TripStop = client
        .post(
            &format!("{base}/stops"),
            &json!({
                "dayDate": "2026-07-10",
                "title": "Zion Canyon Overlook",
                "placeName": "Zion National Park",
                "arriveTime": "10:00",
                "departTime": "12:30",
                "openHours": "11:00-17:00",
                "reservationTime": "09:45",
                "transitMode": "drive",
                "transitMinutes": 90,
                "distanceKm": 260.0,
                "lat": 37.2134,
                "lng": -112.9416,
                "ianaTz": "America/Denver",
            }),
        )
        .await
        .created_json();
    // Day 2: >= 400 km long drive triggers longDriveDay on Day 2 and fuelRecommended on Day 1
    let _s3: TripStop = client
        .post(
            &format!("{base}/stops"),
            &json!({
                "dayDate": "2026-07-11",
                "title": "Monument Valley Drive",
                "arriveTime": "15:00",
                "departTime": "18:00",
                "transitMode": "drive",
                "transitMinutes": 270,
                "distanceKm": 420.0,
                "lat": 36.9980,
                "lng": -110.0985,
                "ianaTz": "America/Denver",
            }),
        )
        .await
        .created_json();

    let snap: TripSnapshot = client.get(base).await.ok_json();
    assert_eq!(snap.days.len(), 2, "2 itinerary days");
    assert!(
        snap.days[0].fuel_recommended,
        "prior-day fuel hint before >=400km day"
    );
    assert!(snap.days[1].long_drive_day, "day 2 flagged long_drive_day");
    assert_eq!(
        snap.days[0].timezone_shift_label.as_deref(),
        Some("+1h"),
        "LA -> Denver TZ shift badge"
    );
    assert!(
        snap.days[0].multi_stop_maps_url.is_some(),
        "multi-stop Google Maps URL generated"
    );
    let enriched_s2 = snap.stops.iter().find(|s| s.id == s2.id).expect("s2");
    assert_eq!(enriched_s2.stay_minutes, Some(150), "stay duration 2h30m");
    assert_eq!(
        enriched_s2.transit_conflict_minutes,
        Some(30),
        "09:00 + 90m = 10:30 > 10:00 => 30m conflict"
    );
    assert!(
        enriched_s2.hours_or_reservation_warning.is_some(),
        "missed reservation / open hours warning set"
    );
    (s1.id, s2.id)
}

async fn verify_shift_and_wishlist(client: &Client, base: &str, s2_id: &str) {
    // Valid +30m shift updates s2 atomically
    let shifted: Value = client
        .post(
            &format!("{base}/days/2026-07-10/shift"),
            &json!({ "fromStopId": s2_id, "deltaMinutes": 30 }),
        )
        .await
        .ok_json();
    assert_eq!(shifted["shiftedCount"], 1, "shifted s2");
    assert_eq!(shifted["stops"][0]["arriveTime"], "08:00", "s1 unchanged");
    assert_eq!(shifted["stops"][1]["arriveTime"], "10:30", "10:00 -> 10:30");

    // Midnight-crossing shift fails 400 and rolls back untouched
    let bad = client
        .post(
            &format!("{base}/days/2026-07-10/shift"),
            &json!({ "fromStopId": s2_id, "deltaMinutes": 1000 }),
        )
        .await;
    bad.check_status(StatusCode::BAD_REQUEST);
    let stops: Vec<TripStop> = client.get(&format!("{base}/stops")).await.ok_json();
    let s2 = stops.iter().find(|s| s.id == s2_id).expect("s2 intact");
    assert_eq!(s2.arrive_time.as_deref(), Some("10:30"), "rolled back");

    // Wishlist create -> promote -> demote round-trip
    let wish: TripWishlistItem = client
        .post(
            &format!("{base}/wishlist"),
            &json!({
                "title": "Antelope Canyon Backup",
                "category": "attraction",
                "region": "Page",
                "lat": 36.8619,
                "lng": -111.3743,
            }),
        )
        .await
        .created_json();
    let promoted: TripStop = client
        .post(
            &format!("{base}/wishlist/{}/promote", wish.id),
            &json!({ "dayDate": "2026-07-11", "arriveTime": "09:00", "departTime": "11:00" }),
        )
        .await
        .created_json();
    assert_eq!(promoted.title, "Antelope Canyon Backup", "promoted title");
    let demoted: TripWishlistItem = client
        .post(
            &format!("{base}/stops/{}/demote", promoted.id),
            &json!({ "category": "indoor_backup", "region": "Page" }),
        )
        .await
        .created_json();
    assert_eq!(demoted.title, "Antelope Canyon Backup", "demoted back");
}

/// The identifiers of `trips`, sorted: two trips made in one millisecond list in either order.
fn sorted_ids(trips: &[Container]) -> Vec<&str> {
    let mut ids: Vec<&str> = trips.iter().map(|trip| trip.id.as_str()).collect();
    ids.sort_unstable();
    ids
}

/// A guest lists the trips it was added to, open or private, and no other open trip of the
/// workspace: none crosses the wire to it, as no other open board, wiki or course does.
/// Whoever works in the workspace lists the open trips it has not joined.
#[tokio::test]
async fn a_guest_lists_only_the_trips_it_was_added_to() {
    let th = Setup::native().start().await.init_basic().await;
    let list = format!("{TEST_WS}/trips");
    let unjoined = create_trip(&th.client, TEST_WS, "Unjoined Coast", "open").await;
    let open = create_trip(&th.client, TEST_WS, "Invited Harbor", "open").await;
    let private = create_trip(&th.client, TEST_WS, "Invited Inland", "private").await;

    // A member of the workspace on none of them: the open ones, and no private one of another.
    let as_member: Vec<Container> = th.client2.get(&list).await.ok_json();
    let mut want = vec![unjoined.id.as_str(), open.id.as_str()];
    want.sort_unstable();
    assert_eq!(
        sorted_ids(&as_member),
        want,
        "a member lists the open trips"
    );

    let guest = crate::guests::guest_of_the_workspace(&th).await;
    for invited in [&open, &private] {
        crate::references::let_read(&th.client, &invited.id, &guest).await;
    }
    let answer = th.client2.get(&list).await;
    let as_guest: Vec<Container> = answer.ok_json();
    let mut want = vec![open.id.as_str(), private.id.as_str()];
    want.sort_unstable();
    assert_eq!(
        sorted_ids(&as_guest),
        want,
        "a guest lists the trips it is on"
    );
    let body = answer.text();
    assert!(
        !body.contains(&unjoined.id) && !body.contains("Unjoined Coast"),
        "nothing of the open trip the guest is not on is sent to it: {body}"
    );
}

#[tokio::test]
async fn trip_four_tab_crud_trash_restore_and_duplicate() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let trip = create_trip(&ts.client, ROOT_WS, "Southwest Loop", "private").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);

    // Update settings with multi-currency rates
    let settings: Value = ts
        .client
        .put(
            &format!("{base}/settings"),
            &json!({
                "startDate": "2026-07-10",
                "endDate": "2026-07-12",
                "homeCurrency": "KRW",
                "defaultTripCurrency": "USD",
                "exchangeRates": { "USD": 1400.0, "EUR": 1500.0 },
                "principles": ["No night driving"],
                "allowExternalGeo": true,
            }),
        )
        .await
        .ok_json();
    assert_eq!(settings["allowExternalGeo"], true, "shared org geo allowed");

    let travelers = seed_travelers_4_to_2(&ts.client, &base).await;
    let (_s1_id, s2_id) = seed_itinerary_and_check_rollups(&ts.client, &base).await;
    verify_shift_and_wishlist(&ts.client, &base, &s2_id).await;

    // Tab 2 booking
    let _booking: TripBooking = ts
        .client
        .post(
            &format!("{base}/bookings"),
            &json!({
                "bookingKind": "lodging",
                "provider": "Zion Lodge",
                "confirmationNo": "ZL-9988",
                "startAt": "2026-07-10",
                "endAt": "2026-07-11",
                "freeCancelUntil": "2026-07-08",
                "lat": 37.2506,
                "lng": -112.9562,
            }),
        )
        .await
        .created_json();
    seed_expenses_and_verify_settlement(&ts.client, &base, &travelers).await;
    seed_tab4_prep(&ts.client, &base).await;
    verify_duplicate_and_trash_restore(&ts.client, &trip.id, &base).await;
    ts.teardown().await;
}

async fn seed_expenses_and_verify_settlement(client: &Client, base: &str, travelers: &[String]) {
    for (date, title, payer, amt, cur) in [
        (
            "2026-07-10",
            "Day1 Dinner",
            &travelers[0],
            10_000_i64,
            "USD",
        ),
        ("2026-07-11", "Day2 Gas", &travelers[1], 10_000_i64, "KRW"),
        ("2026-07-12", "Day3 Lunch", &travelers[0], 2_000_i64, "EUR"),
    ] {
        client
            .post(
                &format!("{base}/expenses"),
                &json!({
                    "expenseDate": date,
                    "category": "food",
                    "title": title,
                    "paidByTravelerId": payer,
                    "amountMinor": amt,
                    "currency": cur,
                    "splitMode": "all_active_on_date",
                }),
            )
            .await
            .check_created();
    }
    let settlement: TripSettlementSummary =
        client.get(&format!("{base}/settlement")).await.ok_json();
    assert_eq!(settlement.total_home_minor, 180_000, "140k + 10k + 30k");
    let owed_sum: i64 = settlement
        .traveler_balances
        .iter()
        .map(|b| b.owed_home_minor)
        .sum();
    let net_sum: i64 = settlement
        .traveler_balances
        .iter()
        .map(|b| b.net_home_minor)
        .sum();
    assert_eq!(owed_sum, 180_000, "zero rounding drift in splits");
    assert_eq!(net_sum, 0, "balances sum strictly to zero");
    assert_eq!(
        settlement.totals_by_day[0].active_traveler_count, 4,
        "day 1: 4"
    );
    assert_eq!(
        settlement.totals_by_day[1].active_traveler_count, 3,
        "day 2: 3"
    );
    assert_eq!(
        settlement.totals_by_day[2].active_traveler_count, 2,
        "day 3: 2"
    );
}

async fn seed_tab4_prep(client: &Client, base: &str) {
    client
        .post(
            &format!("{base}/tasks"),
            &json!({ "title": "Apply ESTA", "category": "docs" }),
        )
        .await
        .check_created();
    client
        .post(
            &format!("{base}/packing"),
            &json!({ "title": "Car charger", "scope": "shared", "quantity": 2 }),
        )
        .await
        .check_created();
    client
        .post(
            &format!("{base}/contacts"),
            &json!({ "name": "US Embassy", "roleOrLabel": "Emergency", "phone": "+1-555-0100" }),
        )
        .await
        .check_created();
}

async fn verify_duplicate_and_trash_restore(client: &Client, trip_id: &str, base: &str) {
    client
        .post(
            &format!("{ROOT_WS}/containers/{trip_id}/duplicate?asTemplate=true"),
            &json!({}),
        )
        .await
        .check_status(StatusCode::BAD_REQUEST);
    let dup: Value = client
        .post(
            &format!("{ROOT_WS}/containers/{trip_id}/duplicate"),
            &json!({}),
        )
        .await
        .created_json();
    let copy_id = dup["containers"][0]["id"].as_str().expect("copy id");
    let copy_snap: TripSnapshot = client
        .get(&format!("{ROOT_WS}/trips/{copy_id}"))
        .await
        .ok_json();
    assert_eq!(copy_snap.travelers.len(), 4, "copied travelers");
    assert_eq!(copy_snap.expenses.len(), 3, "copied expenses");

    client
        .delete(&format!("{ROOT_WS}/containers/{trip_id}"))
        .await
        .check_no_content();
    client.get(base).await.check_not_found();
    client
        .post(
            &format!("{ROOT_WS}/containers/{trip_id}/restore"),
            &json!({}),
        )
        .await
        .check_ok();
    let restored: TripSnapshot = client.get(base).await.ok_json();
    assert_eq!(restored.travelers.len(), 4, "restored travelers");
    assert_eq!(restored.bookings.len(), 1, "restored bookings");
    assert_eq!(restored.expenses.len(), 3, "restored expenses");
    assert_eq!(restored.tasks.len(), 1, "restored tasks");
    assert_eq!(restored.packing_items.len(), 1, "restored packing");
    assert_eq!(restored.contacts.len(), 1, "restored contacts");
}

#[tokio::test]
async fn trip_today_search_and_websocket_isolation() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let trip = create_trip(&ts.client, ROOT_WS, "Kyoto Autumn Trip", "private").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);

    // Compute today's UTC calendar date so the trip is active today
    let today_str = jiff::tz::TimeZone::UTC
        .to_datetime(
            jiff::Timestamp::from_millisecond(fvoci_server::auth::now_millis()).expect("now ts"),
        )
        .date()
        .to_string();
    let end_date = fvoci_model::add_days(&today_str, 5).expect("end date");
    let cancel_date = fvoci_model::add_days(&today_str, 2).expect("cancel date");
    ts.client
        .put(
            &format!("{base}/settings"),
            &json!({ "startDate": today_str, "endDate": end_date }),
        )
        .await
        .check_ok();
    ts.client
        .post(
            &format!("{base}/stops"),
            &json!({
                "dayDate": today_str,
                "title": "Kiyomizu Temple Walk",
                "placeName": "Higashiyama Ward",
                "formattedAddress": "1-294 Kiyomizu, Kyoto",
                "arriveTime": "09:00",
            }),
        )
        .await
        .check_created();
    ts.client
        .post(
            &format!("{base}/bookings"),
            &json!({
                "bookingKind": "flight",
                "provider": "Korean Air",
                "codeOrFlightNo": "KE723",
                "confirmationNo": "PNR-KYOTO9",
                "startAt": today_str,
                "freeCancelUntil": cancel_date,
            }),
        )
        .await
        .check_created();

    // Today hub (workspace + account) surfaces active trip and 3-day cancel warning
    let ws_today: WorkspaceToday = ts.client.get(&format!("{ROOT_WS}/today")).await.ok_json();
    assert_eq!(ws_today.trips.len(), 1, "active trip in workspace today");
    assert_eq!(ws_today.trips[0].today_stops.len(), 1, "today's stop shown");
    assert_eq!(
        ws_today.trips[0].today_checkins.len(),
        1,
        "today's flight shown"
    );
    assert_eq!(
        ws_today.trip_cancel_warnings.len(),
        1,
        "3-day cancel warning shown"
    );
    let acc_today: AccountToday = ts.client.get("/users/me/today").await.ok_json();
    assert_eq!(acc_today.trips.len(), 1, "active trip in account today");

    // Workspace Search matches title, stop place/address, booking flight/PNR, isolated from non-member user2
    for query in ["Kyoto", "Higashiyama", "KE723", "PNR-KYOTO9"] {
        let hits: Vec<SearchHit> = ts
            .client
            .get(&format!("{ROOT_WS}/search?q={query}&kind=trip"))
            .await
            .ok_json();
        assert!(!hits.is_empty(), "owner finds trip hit for {query}");
        let denied: Vec<SearchHit> = ts
            .client2
            .get(&format!("{ROOT_WS}/search?q={query}&kind=trip"))
            .await
            .ok_json();
        assert!(
            denied.is_empty(),
            "non-member user2 must NOT see private trip for {query}"
        );
    }

    verify_ws_trip_broadcast_isolation(&ts, &trip.id, &base).await;
    ts.teardown().await;
}

async fn verify_ws_trip_broadcast_isolation(ts: &TestServer, trip_id: &str, base: &str) {
    let client = &ts.client;
    let ws = ts.app.ws();
    let mut socket = client.connect_websocket().await;
    socket
        .send(Message::Text(
            json!({ "type": "subscribeWorkspace", "workspaceId": ROOT_WORKSPACE_ID })
                .to_string()
                .into(),
        ))
        .await
        .expect("subscribe ws");
    let _ = carried_out(ws, &mut socket).await;

    client
        .post(
            &format!("{base}/tasks"),
            &json!({ "title": "Print boarding pass" }),
        )
        .await
        .check_created();
    let shared_event = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if val["type"] == "tripChanged" && val["containerId"] == trip_id {
                return Some(val);
            }
        }
        None
    })
    .await
    .expect("received shared tripChanged");
    assert_eq!(shared_event.expect("event")["area"], "prep", "area is prep");

    let own_ws = personal_ws_path(client).await;
    let own_ws_id = own_ws.trim_start_matches("/w/");
    let own_trip = create_trip(client, &own_ws, "Private Solo Trip", "private").await;
    socket
        .send(Message::Text(
            json!({ "type": "subscribeWorkspace", "workspaceId": own_ws_id })
                .to_string()
                .into(),
        ))
        .await
        .expect("subscribe personal ws");
    let _ = carried_out(ws, &mut socket).await;
    client
        .post(
            &format!("{own_ws}/trips/{}/tasks", own_trip.id),
            &json!({ "title": "Personal errand" }),
        )
        .await
        .check_created();
    let leaked = tokio::time::timeout(Duration::from_millis(300), async {
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if val["type"] == "tripChanged" && val["containerId"] == own_trip.id {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(
        !leaked,
        "OrgKind::Personal must never broadcast tripChanged"
    );
}

async fn seed_public_link_trip_data(client: &Client, base: &str, user_id: &str) {
    let t1: Value = client
        .post(
            &format!("{base}/travelers"),
            &json!({ "name": "Host", "userId": user_id }),
        )
        .await
        .created_json();
    client
        .post(
            &format!("{base}/stops"),
            &json!({
                "dayDate": "2026-09-01",
                "title": "Zermatt Station",
                "lat": 46.0244,
                "lng": 7.7480,
                "tipsNote": "Secret locker pin 1234",
            }),
        )
        .await
        .check_created();
    client
        .post(
            &format!("{base}/bookings"),
            &json!({
                "bookingKind": "flight",
                "provider": "Alpine Air",
                "confirmationNo": "SECRET-PNR-88",
                "codeOrFlightNo": "LX1234",
                "terminalOrRoom": "T2 gate 41",
                "baggageNote": "Ski bag tag 7781",
                "totalCostMinor": 480_000,
                "currency": "KRW",
            }),
        )
        .await
        .check_created();
    client
        .post(
            &format!("{base}/expenses"),
            &json!({
                "expenseDate": "2026-09-01",
                "title": "Train Pass",
                "paidByTravelerId": t1["id"],
                "amountMinor": 25000,
                "currency": "KRW",
            }),
        )
        .await
        .check_created();
    client
        .post(
            &format!("{base}/contacts"),
            &json!({ "name": "Family Doctor", "phone": "+82-10-9999-0000" }),
        )
        .await
        .check_created();
}

/// The notes a public link hides by default (`shareHideSensitiveNotes`), and the cost it
/// shows until the spending is hidden too.
#[track_caller]
fn check_hidden_by_default(shared: &SharedTripSnapshot) {
    let booking = &shared.bookings[0];
    assert_eq!(
        (
            shared.stops[0].tips_note.as_str(),
            booking.confirmation_no.as_str(),
            booking.code_or_flight_no.as_str(),
            booking.terminal_or_room.as_str(),
            booking.baggage_note.as_str(),
            shared.contacts[0].phone.as_str(),
        ),
        ("", "", "", "", "", ""),
        "sensitive notes hidden by default"
    );
    assert_eq!(booking.total_cost_minor, Some(480_000), "cost shown");
    assert_eq!(
        shared.expenses.len(),
        1,
        "expenses shown before hide toggle"
    );
    assert!(
        shared.settlement.is_some(),
        "settlement shown before hide toggle"
    );
}

/// The owner may show the notes on the public link at `shared`.
async fn check_notes_shown_on_opt_out(ts: &TestServer, base: &str, shared: &str) {
    ts.client
        .put(
            &format!("{base}/settings"),
            &json!({ "shareHideSensitiveNotes": false }),
        )
        .await
        .check_ok();
    let shown: SharedTripSnapshot = ts.anonymous().get(shared).await.ok_json();
    assert_eq!(
        shown.bookings[0].code_or_flight_no, "LX1234",
        "shown on opt-out"
    );
    assert_eq!(
        shown.stops[0].tips_note, "Secret locker pin 1234",
        "tips shown"
    );
}

#[tokio::test]
async fn trip_public_link_isolation_redaction_and_zero_external_calls() {
    let fake_geo = FakeGeo::start().await;
    let ts = Setup::local_mode()
        .geo(fake_geo.settings())
        .start()
        .await
        .init_basic()
        .await;
    let trip = create_trip(&ts.client, ROOT_WS, "Family Alps Trip", "private").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);
    let me = ts.client.me().await;

    seed_public_link_trip_data(&ts.client, &base, &me.id).await;

    let link: Value = ts
        .client
        .post(
            &format!("{ROOT_WS}/containers/{}/public-link", trip.id),
            &json!({ "enabled": true }),
        )
        .await
        .ok_json();
    let token = link["token"].as_str().expect("read token");
    fake_geo.clear();

    // Default public view strips userId, hides the sensitive notes (on by default), and
    // makes ZERO external Google calls
    let shared: SharedTripSnapshot = ts
        .anonymous()
        .get(&format!("/shared/{}/trip?readToken={token}", trip.id))
        .await
        .ok_json();
    assert!(shared.travelers[0].user_id.is_none(), "userId stripped");
    assert!(shared.container.created_by.is_empty(), "createdBy stripped");
    check_hidden_by_default(&shared);
    assert!(
        fake_geo.requests().is_empty(),
        "public link must never invoke external Google APIs"
    );

    check_notes_shown_on_opt_out(
        &ts,
        &base,
        &format!("/shared/{}/trip?readToken={token}", trip.id),
    )
    .await;
    ts.client
        .put(
            &format!("{base}/settings"),
            &json!({ "shareHideExpenses": true, "shareHideSensitiveNotes": true }),
        )
        .await
        .check_ok();
    let redacted: SharedTripSnapshot = ts
        .anonymous()
        .get(&format!("/shared/{}/trip?readToken={token}", trip.id))
        .await
        .ok_json();
    assert!(redacted.expenses.is_empty(), "expenses hidden");
    assert!(redacted.settlement.is_none(), "settlement hidden");
    assert_eq!(
        redacted.bookings[0].total_cost_minor, None,
        "booking cost hidden"
    );
    assert!(redacted.stops[0].tips_note.is_empty(), "stop tips redacted");
    assert!(
        redacted.bookings[0].confirmation_no.is_empty(),
        "PNR redacted"
    );
    assert!(
        redacted.contacts[0].phone.is_empty(),
        "contact phone redacted"
    );

    // Invalid token, missing container, and non-trip container all return 404
    ts.anonymous()
        .get(&format!("/shared/{}/trip?readToken=wrong", trip.id))
        .await
        .check_not_found();
    ts.anonymous()
        .get(&format!("/shared/{UNKNOWN_ID}/trip?readToken={token}"))
        .await
        .check_not_found();
    let board = ts
        .create_board(ROOT_WORKSPACE_ID, fvoci_model::ContainerVisibility::Private)
        .await;
    let board_link: Value = ts
        .client
        .post(
            &format!("{ROOT_WS}/containers/{}/public-link", board.id),
            &json!({ "enabled": true }),
        )
        .await
        .ok_json();
    let board_tok = board_link["token"].as_str().expect("board token");
    ts.anonymous()
        .get(&format!("/shared/{}/trip?readToken={board_tok}", board.id))
        .await
        .check_not_found();

    ts.teardown().await;
}
