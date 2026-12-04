//! What a trip refuses and keeps: the inputs its routes do not take, the lists it holds
//! no more of, the users its travelers may link and forget, the files its records attach,
//! what a token sees of it on Today, and the legs that never go to Google.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use futures_util::future::join_all;
use fvoci_model::{
    Container, IssuedApiToken, TripComputeRouteResponse, TripExpense, TripImportResult,
    TripRouteSource, TripSnapshot, TripStop, TripTraveler, WorkspaceToday,
};
use fvoci_store::testing::time_sql;
use reqwest::StatusCode;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::common::{
    ApiResponse, Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WORKSPACE_ID, TEST_WS,
};
use crate::fake_geo::FakeGeo;
use crate::files::{upload_in, uploaded_id};
use crate::oidc::org_of;

async fn create_trip(client: &Client, ws: &str, title: &str) -> Container {
    client
        .post(
            &format!("{ws}/trips"),
            &json!({ "visibility": "private", "title": title }),
        )
        .await
        .created_json()
}

/// Today's date in UTC, as the server reads it for a caller without a zone.
fn today() -> String {
    jiff::tz::TimeZone::UTC
        .to_datetime(
            jiff::Timestamp::from_millisecond(fvoci_server::auth::now_millis()).expect("now"),
        )
        .date()
        .to_string()
}

/// A token is held to the kinds its holder's agents reach, which trips are not: the
/// workspace's Today shows it no trip and no cancel warning, though its owner's session
/// sees both.
#[tokio::test]
async fn trips_today_shows_a_token_no_trip() {
    let ts = Setup::native().start().await.init_basic().await;
    let trip = create_trip(&ts.client, TEST_WS, "Token-blind Trip").await;
    let base = format!("{TEST_WS}/trips/{}", trip.id);
    let day = today();
    let end = fvoci_model::add_days(&day, 3).expect("end");
    let cancel = fvoci_model::add_days(&day, 1).expect("cancel");
    ts.client
        .put(
            &format!("{base}/settings"),
            &json!({ "startDate": day, "endDate": end }),
        )
        .await
        .check_ok();
    ts.client
        .post(
            &format!("{base}/bookings"),
            &json!({
                "bookingKind": "lodging",
                "provider": "Harbor Inn",
                "startAt": day,
                "freeCancelUntil": cancel,
            }),
        )
        .await
        .check_created();

    let session: WorkspaceToday = ts.client.get(&format!("{TEST_WS}/today")).await.ok_json();
    assert_eq!(session.trips.len(), 1, "the session sees the trip");
    assert_eq!(session.trip_cancel_warnings.len(), 1, "and its warning");

    let issued: IssuedApiToken = ts
        .client
        .post(
            "/users/me/api-tokens",
            &json!({"name": "agent", "scope": "read", "workspaceIds": [TEST_WORKSPACE_ID]}),
        )
        .await
        .created_json();
    let agent = ts.client_with_token(&issued.token);
    let seen: Value = agent.get(&format!("{TEST_WS}/today")).await.ok_json();
    assert_eq!(seen["trips"], json!([]), "no trip for a token: {seen}");
    assert_eq!(seen["tripCancelWarnings"], json!([]), "no warning: {seen}");
    assert_eq!(seen["hasMoreTripCancelWarnings"], json!(false), "{seen}");
    ts.teardown().await;
}

/// A file a stop, a booking or an expense attaches is put down as a block's is: the
/// purge does not forget it while the record is there, the collector keeps it, and it
/// goes once the record lets it go.
#[tokio::test]
async fn trips_a_file_a_record_attaches_outlives_the_purge_and_goes_with_it() {
    let ts = Setup::native().start().await.init_basic().await;
    let trip = create_trip(&ts.client, ROOT_WS, "Files Trip").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);
    let upload = |name: &'static str| {
        let client = &ts.client;
        let trip_id = trip.id.clone();
        async move { uploaded_id(&upload_in(client, ROOT_WORKSPACE_ID, &trip_id, name, b"bytes").await) }
    };
    let (kept, loose) = (upload("ticket.pdf").await, upload("loose.pdf").await);
    let stop: TripStop = ts
        .client
        .post(
            &format!("{base}/stops"),
            &json!({ "dayDate": "2026-08-01", "title": "Pier", "fileIds": [kept] }),
        )
        .await
        .created_json();
    ts.client
        .post(
            &format!("{base}/stops"),
            &json!({ "dayDate": "2026-08-01", "title": "Elsewhere", "fileIds": ["not-a-file"] }),
        )
        .await
        .check_bad_request();

    let store = ts.app.store();
    store.purge_trash(i64::MAX).await.expect("purged");
    let collected = store
        .collect_unreferenced_files(i64::MAX)
        .await
        .expect("collected");
    let names: Vec<&str> = collected
        .iter()
        .map(|file| file.stored_name.as_str())
        .collect();
    assert_eq!(names, [loose.as_str()], "the attached file is kept");

    // Through the trash: a purge meanwhile forgets nothing the trip brings back.
    let trip_at = format!("{ROOT_WS}/containers/{}", trip.id);
    ts.client.delete(&trip_at).await.check_no_content();
    store.purge_trash(0).await.expect("purged");
    ts.client
        .post(&format!("{trip_at}/restore"), &json!({}))
        .await
        .check_ok();
    let collected = store
        .collect_unreferenced_files(i64::MAX)
        .await
        .expect("collected");
    assert!(collected.is_empty(), "kept once back: {collected:?}");
    let back: TripSnapshot = ts.client.get(&base).await.ok_json();
    assert_eq!(
        back.stops[0].file_ids,
        std::slice::from_ref(&kept),
        "still attached"
    );

    ts.client
        .delete(&format!("{base}/stops/{}", stop.id))
        .await
        .check_no_content();
    store.purge_trash(i64::MAX).await.expect("purged");
    let collected = store
        .collect_unreferenced_files(i64::MAX)
        .await
        .expect("collected");
    let names: Vec<&str> = collected
        .iter()
        .map(|file| file.stored_name.as_str())
        .collect();
    assert_eq!(names, [kept.as_str()], "gone with its stop");
    ts.teardown().await;
}

/// Patches of one stop that change different fields wait for each other under the
/// trip's lock: none is lost (PostgreSQL's read committed would lose one otherwise).
#[tokio::test]
async fn trips_concurrent_patches_of_a_stop_lose_no_field() {
    let ts = Setup::native().start().await.init_basic().await;
    let trip = create_trip(&ts.client, ROOT_WS, "Busy Trip").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);
    for round in 0..4 {
        let stop: TripStop = ts
            .client
            .post(
                &format!("{base}/stops"),
                &json!({ "dayDate": "2026-08-01", "title": format!("Stop {round}") }),
            )
            .await
            .created_json();
        let path = format!("{base}/stops/{}", stop.id);
        let patches = [
            json!({ "placeName": "Harbor" }),
            json!({ "tipsNote": "Bring cash" }),
            json!({ "arriveTime": "09:00" }),
            json!({ "departTime": "10:00" }),
            json!({ "transitMinutes": 25 }),
            json!({ "routeText": "Coast road" }),
        ];
        let answers = join_all(patches.iter().map(|patch| ts.client.patch(&path, patch))).await;
        for answer in &answers {
            answer.check_ok();
        }
        let snapshot: TripSnapshot = ts.client.get(&base).await.ok_json();
        let stored = snapshot
            .stops
            .iter()
            .find(|one| one.id == stop.id)
            .expect("the stop");
        assert_eq!(
            (
                stored.place_name.as_str(),
                stored.tips_note.as_str(),
                stored.arrive_time.as_deref(),
                stored.depart_time.as_deref(),
                stored.transit_minutes,
                stored.route_text.as_str(),
            ),
            (
                "Harbor",
                "Bring cash",
                Some("09:00"),
                Some("10:00"),
                Some(25),
                "Coast road"
            ),
            "round {round}: every patch kept"
        );
    }
    ts.teardown().await;
}

/// Checks a 400 and, where given, the member it names.
#[track_caller]
fn check_refused(case: &str, answer: &ApiResponse, at: Option<&str>) {
    assert_eq!(
        answer.status,
        StatusCode::BAD_REQUEST,
        "{case}: {}",
        answer.text()
    );
    if let Some(at) = at {
        assert_eq!(answer.refused_at(), at, "{case}: {}", answer.text());
    }
}

/// The creates the routes refuse, with the member each names: (case, path, body, member).
fn refused_creates(
    base: &str,
    traveler_id: &str,
) -> Vec<(&'static str, String, Value, Option<&'static str>)> {
    vec![
        (
            "Hangul time",
            format!("{base}/bookings"),
            json!({ "provider": "Inn", "startAt": "2026년 8월 1일" }),
            Some("/startAt"),
        ),
        (
            "CRLF in a time",
            format!("{base}/bookings"),
            json!({ "provider": "Inn", "startAt": "2026-08-01T10:00\r\nX-INJECT:1" }),
            Some("/startAt"),
        ),
        (
            "cut time",
            format!("{base}/bookings"),
            json!({ "provider": "Inn", "endAt": "2026-08-01T1" }),
            Some("/endAt"),
        ),
        (
            "javascript: link",
            format!("{base}/stops"),
            json!({ "dayDate": "2026-08-01", "title": "A", "mapsUrl": "javascript:alert(1)" }),
            Some("/mapsUrl"),
        ),
        (
            "NUL in a title",
            format!("{base}/stops"),
            json!({ "dayDate": "2026-08-01", "title": "a\u{0}b" }),
            Some("/title"),
        ),
        (
            "long name",
            format!("{base}/travelers"),
            json!({ "name": "x".repeat(10_000) }),
            Some("/name"),
        ),
        (
            "order past the bound",
            format!("{base}/wishlist"),
            json!({ "title": "B", "sortOrder": 2_000_000_000 }),
            Some("/sortOrder"),
        ),
        (
            "amount past the bound",
            format!("{base}/expenses"),
            json!({ "expenseDate": "2026-08-01", "title": "C", "amountMinor": 1_000_000_000_000_001_i64, "currency": "USD" }),
            Some("/amountMinor"),
        ),
        (
            "shares past i64",
            format!("{base}/expenses"),
            json!({
                "expenseDate": "2026-08-01", "title": "D", "amountMinor": 100, "currency": "USD",
                "splitMode": "exact_amounts",
                "splits": [
                    { "travelerId": traveler_id, "shareMinor": i64::MAX },
                    { "travelerId": traveler_id, "shareMinor": i64::MAX },
                ],
            }),
            None,
        ),
        (
            "ftp link",
            format!("{base}/wishlist"),
            json!({ "title": "E", "mapsUrl": "ftp://example.com/x" }),
            Some("/mapsUrl"),
        ),
    ]
}

/// The routes take what their API says and nothing else: a time that is no time, a
/// link that is not to the web, a share no amount can hold, NUL, a text too long, an
/// order out of range. A `null` clears what it may clear, and an omitted member is kept.
#[tokio::test]
async fn trips_refuse_what_their_inputs_do_not_take() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let trip = create_trip(&ts.client, ROOT_WS, "Strict Trip").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);
    let traveler: TripTraveler = ts
        .client
        .post(&format!("{base}/travelers"), &json!({ "name": "Ana" }))
        .await
        .created_json();
    let item: Value = ts
        .client
        .post(&format!("{base}/wishlist"), &json!({ "title": "Cafe" }))
        .await
        .created_json();
    let stop: TripStop = ts
        .client
        .post(
            &format!("{base}/stops"),
            &json!({ "dayDate": "2026-08-01", "title": "Pier", "arriveTime": "09:00", "tipsNote": "kept" }),
        )
        .await
        .created_json();
    let item_path = format!("{base}/wishlist/{}", item["id"].as_str().expect("id"));
    let stop_path = format!("{base}/stops/{}", stop.id);
    let long = "x".repeat(10_000);
    for (case, path, body, at) in &refused_creates(&base, &traveler.id) {
        check_refused(case, &ts.client.post(path, body).await, *at);
    }
    let patches: [(&str, &str, Value, Option<&str>); 4] = [
        (
            "NUL in an address",
            &item_path,
            json!({ "formattedAddress": "a\u{0}b" }),
            Some("/formattedAddress"),
        ),
        (
            "long place id",
            &item_path,
            json!({ "googlePlaceId": long }),
            Some("/googlePlaceId"),
        ),
        (
            "javascript: in a patch",
            &stop_path,
            json!({ "weatherUrl": "JavaScript:alert(1)" }),
            Some("/weatherUrl"),
        ),
        (
            "order past the bound",
            &stop_path,
            json!({ "sortOrder": -2_000_000_000 }),
            Some("/sortOrder"),
        ),
    ];
    for (case, path, body, at) in &patches {
        check_refused(case, &ts.client.patch(path, body).await, *at);
    }
    check_refused(
        "long region",
        &ts.client
            .post(&format!("{stop_path}/demote"), &json!({ "region": long }))
            .await,
        Some("/region"),
    );

    let cleared: TripStop = ts
        .client
        .patch(&stop_path, &json!({ "arriveTime": null }))
        .await
        .ok_json();
    assert_eq!(cleared.arrive_time, None, "null clears");
    assert_eq!(cleared.tips_note, "kept", "omitted is kept");
    ts.teardown().await;
}

/// An expense whose sharer was deleted keeps the shares of who is left: a patch of its
/// title or notes is taken as it is, and only a patch of the amount, the mode or the
/// splits is checked against them.
#[tokio::test]
async fn trips_an_expense_whose_sharer_was_deleted_stays_editable() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let trip = create_trip(&ts.client, ROOT_WS, "Split Trip").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);
    let mut travelers = Vec::new();
    for name in ["Ana", "Ben"] {
        let traveler: TripTraveler = ts
            .client
            .post(&format!("{base}/travelers"), &json!({ "name": name }))
            .await
            .created_json();
        travelers.push(traveler.id);
    }
    let (ana, ben) = (&travelers[0], &travelers[1]);
    let expense: TripExpense = ts
        .client
        .post(
            &format!("{base}/expenses"),
            &json!({
                "expenseDate": "2026-08-01", "title": "Dinner", "amountMinor": 1_000,
                "currency": "USD", "paidByTravelerId": ana, "splitMode": "exact_amounts",
                "splits": [
                    { "travelerId": ana, "shareMinor": 600 },
                    { "travelerId": ben, "shareMinor": 400 },
                ],
            }),
        )
        .await
        .created_json();
    let expense_at = format!("{base}/expenses/{}", expense.id);
    ts.client
        .delete(&format!("{base}/travelers/{ben}"))
        .await
        .check_no_content();

    let renamed: TripExpense = ts
        .client
        .patch(
            &expense_at,
            &json!({ "title": "Late dinner", "notes": "kept" }),
        )
        .await
        .ok_json();
    assert_eq!(renamed.title, "Late dinner", "the title is taken");
    let shares: Vec<(&str, i64)> = renamed
        .splits
        .iter()
        .map(|s| (s.traveler_id.as_str(), s.share_minor))
        .collect();
    assert_eq!(shares, [(ana.as_str(), 600)], "the shares of who is left");

    check_refused(
        "an amount the shares do not make",
        &ts.client
            .patch(&expense_at, &json!({ "amountMinor": 900 }))
            .await,
        None,
    );
    let mended: TripExpense = ts
        .client
        .patch(
            &expense_at,
            &json!({ "splits": [{ "travelerId": ana, "shareMinor": 1_000 }] }),
        )
        .await
        .ok_json();
    assert_eq!(mended.splits.len(), 1, "new shares are taken");
    ts.teardown().await;
}

/// A traveler links only a member of the trip's workspace; one who leaves it, or whose
/// account is erased, is unlinked from the trips there, in the trash too.
#[tokio::test]
async fn trips_travelers_link_members_and_forget_who_goes() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let live = create_trip(&ts.client, ROOT_WS, "Live Trip").await;
    let trashed = create_trip(&ts.client, ROOT_WS, "Trashed Trip").await;
    // The stranger works in the root workspace alone.
    let elsewhere = create_trip(&ts.client, TEST_WS, "Elsewhere Trip").await;
    let stranger = ts.stranger().await;
    let refused = ts
        .client
        .post(
            &format!("{TEST_WS}/trips/{}/travelers", elsewhere.id),
            &json!({ "name": "Who", "userId": stranger }),
        )
        .await;
    check_refused("a stranger", &refused, Some("/userId"));
    assert_eq!(
        refused.error_message(),
        "userId does not name a member of this workspace"
    );

    let leaver = ts.client2.me().await.id;
    let erased_client = ts.add_user("erased_traveler").await;
    let erased = erased_client.me().await.id;
    for trip in [&live, &trashed] {
        for (name, user) in [("Leaver", &leaver), ("Erased", &erased)] {
            ts.client
                .post(
                    &format!("{ROOT_WS}/trips/{}/travelers", trip.id),
                    &json!({ "name": name, "userId": user }),
                )
                .await
                .check_created();
        }
    }
    ts.client
        .delete(&format!("{ROOT_WS}/containers/{}", trashed.id))
        .await
        .check_no_content();

    let org_id = org_of(&ts).await;
    ts.client2
        .post_empty(&format!("/org/{org_id}/leave"))
        .await
        .check_no_content();
    ts.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE users SET deleted_at = {at}, delete_after = {at} WHERE id = '{erased}'",
            at = time_sql(1)
        ))
        .await
        .expect("marked for erasure");
    ts.app.erase_due_accounts().await;

    // Forgotten in the trash already, not only once the trip comes back.
    let snapshots = ts
        .app
        .store()
        .system()
        .texts_unchecked(&format!(
            "SELECT CAST(trip_snapshot AS TEXT) FROM deleted_containers \
             WHERE CAST(id AS TEXT) = '{}'",
            trashed.id
        ))
        .await
        .expect("the trashed trip is read");
    assert_eq!(snapshots.len(), 1, "in the trash");
    assert!(
        snapshots[0].contains("Leaver") && !snapshots[0].contains(&leaver),
        "the leaver is unlinked in the trash: {}",
        snapshots[0]
    );
    assert!(
        !snapshots[0].contains(&erased),
        "the erased account is unlinked in the trash: {}",
        snapshots[0]
    );

    ts.client
        .post(
            &format!("{ROOT_WS}/containers/{}/restore", trashed.id),
            &json!({}),
        )
        .await
        .check_ok();
    for trip in [&live, &trashed] {
        let snapshot: TripSnapshot = ts
            .client
            .get(&format!("{ROOT_WS}/trips/{}", trip.id))
            .await
            .ok_json();
        let linked: Vec<(&str, Option<&str>)> = snapshot
            .travelers
            .iter()
            .map(|one| (one.name.as_str(), one.user_id.as_deref()))
            .collect();
        assert_eq!(
            linked,
            [("Leaver", None), ("Erased", None)],
            "{}: nobody gone stays linked",
            trip.title
        );
    }
    ts.teardown().await;
}

/// A flight, a ferry or a leg of no mode is estimated, never asked of Google's road
/// routes as a drive; a drive is asked.
#[tokio::test]
async fn trips_flight_and_ferry_legs_are_never_sent_to_google() {
    let fake_geo = FakeGeo::start().await;
    let ts = Setup::local_mode()
        .geo(fake_geo.settings())
        .start()
        .await
        .init_basic()
        .await;
    let trip = create_trip(&ts.client, ROOT_WS, "Island Hop").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);
    ts.client
        .put(
            &format!("{base}/settings"),
            &json!({ "allowExternalGeo": true }),
        )
        .await
        .check_ok();
    let route = |mode: &'static str| {
        let client = &ts.client;
        let path = format!("{base}/geo/compute-route");
        async move {
            let body = json!({
                "origin": { "lat": 33.4996, "lng": 126.5312 },
                "destination": { "lat": 34.7604, "lng": 127.6622 },
                "transitMode": mode,
            });
            client
                .post(&path, &body)
                .await
                .ok_json::<TripComputeRouteResponse>()
        }
    };
    for mode in ["flight", "ferry", "none"] {
        let estimated = route(mode).await;
        assert_eq!(
            estimated.source,
            TripRouteSource::HaversineEstimate,
            "{mode}"
        );
        assert!(fake_geo.requests().is_empty(), "{mode}: nothing sent");
    }
    let driven = route("drive").await;
    assert_eq!(
        driven.source,
        TripRouteSource::GoogleRoutes,
        "a drive is asked"
    );
    assert_eq!(fake_geo.requests().len(), 1, "once");
    ts.teardown().await;
}

/// A workbook of one travelers sheet of `count` names.
fn travelers_workbook(count: usize) -> Vec<u8> {
    let mut sheet = String::from(
        "<worksheet><sheetData><row r=\"1\"><c t=\"inlineStr\"><is><t>이름</t></is></c></row>",
    );
    for n in 0..count {
        write!(
            sheet,
            "<row r=\"{}\"><c t=\"inlineStr\"><is><t>Traveler {n}</t></is></c></row>",
            n + 2
        )
        .expect("a String takes it");
    }
    sheet.push_str("</sheetData></worksheet>");
    let entries = [
        (
            "xl/workbook.xml",
            "<workbook><sheets><sheet name=\"동행\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
                .to_owned(),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            "<Relationships><Relationship Id=\"rId1\" Target=\"worksheets/sheet1.xml\"/></Relationships>"
                .to_owned(),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        for (name, body) in &entries {
            zip.start_file(*name, SimpleFileOptions::default())
                .expect("entry");
            zip.write_all(body.as_bytes()).expect("written");
        }
        zip.finish().expect("finished");
    }
    cursor.into_inner()
}

/// A trip holds at most 200 travelers: the workbook brings in the first 200 and says
/// so, and the next create is refused.
#[tokio::test]
async fn trips_a_full_list_takes_no_more_rows() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let form = Form::new().part(
        "file",
        Part::bytes(travelers_workbook(205)).file_name("crowd.xlsx"),
    );
    let imported: TripImportResult = Client::send(
        ts.client
            .request(
                reqwest::Method::POST,
                &format!("{ROOT_WS}/trips/import-xlsx"),
            )
            .multipart(form),
    )
    .await
    .created_json();
    assert_eq!(imported.counts.travelers, 200, "the first 200");
    assert_eq!(
        imported.warnings,
        ["travelers: only the first 200 rows are imported"],
        "said once"
    );
    let full = ts
        .client
        .post(
            &format!("{ROOT_WS}/trips/{}/travelers", imported.container.id),
            &json!({ "name": "One more" }),
        )
        .await;
    check_refused("the 201st traveler", &full, None);
    assert_eq!(full.error_message(), "a trip holds at most 200 travelers");
    ts.teardown().await;
}

/// `bytes`, a ZIP, with the first line of each `container.jsonl` changed by `change`.
fn with_container_lines(bytes: &[u8], change: impl Fn(&str) -> String) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("an archive");
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut written = ZipWriter::new(&mut cursor);
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("an entry");
            let name = entry.name().expect("a name").into_owned();
            let mut body = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut body).expect("read");
            if name.ends_with("/container.jsonl") {
                let text = String::from_utf8(body).expect("text");
                let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
                body = format!("{}\n{rest}", change(first)).into_bytes();
            }
            written
                .start_file(name, SimpleFileOptions::default())
                .expect("entry");
            written.write_all(&body).expect("written");
        }
        written.finish().expect("finished");
    }
    cursor.into_inner()
}

/// A trip has no archive: one that names a container of the kind `trip` is refused
/// whole, and nothing of it is stored.
#[tokio::test]
async fn trips_an_archive_that_names_a_trip_is_refused() {
    let ts = Setup::native().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, fvoci_model::ContainerVisibility::Open)
        .await;
    let exported = ts
        .client
        .get(&format!("{TEST_WS}/containers/{}/archive/export", board.id))
        .await;
    exported.check_ok();
    let renamed = with_container_lines(&exported.body, |line| {
        assert!(line.contains("\"kind\":\"board\""), "{line}");
        line.replacen("\"kind\":\"board\"", "\"kind\":\"trip\"", 1)
    });
    let answer = crate::export::import(&ts.client, TEST_WORKSPACE_ID, &renamed).await;
    check_refused("a trip in an archive", &answer, None);
    assert!(
        answer
            .error_message()
            .starts_with("a trip cannot be imported from an archive"),
        "{}",
        answer.text()
    );
    ts.teardown().await;
}
