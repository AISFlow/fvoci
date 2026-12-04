//! Positive parity for all Trip container, organization geo settings, geo proxy,
//! offline export, `.xlsx` import, and shared trip public-link operations.

use std::io::{Cursor, Write as _};

use reqwest::multipart::{Form, Part};
use serde_json::json;
use zip::write::SimpleFileOptions;

use super::Case;

pub(super) async fn exercise(case: &mut Case) {
    case.run("getOrgGeoSettings", &[], json!({})).await;
    case.run("putOrgGeoSettings", &[], json!({"enabled": true}))
        .await;

    let title = format!("{} roadtrip", case.label);
    let made = case
        .run(
            "createTrip",
            &[],
            json!({"visibility": "private", "title": title}),
        )
        .await
        .value();
    let trip = case.remember(&made, "id");
    let at_trip = &[("tripId", trip.as_str())];
    case.present("listTrips", &[], &trip).await;
    case.run(
        "putTripSettings",
        at_trip,
        json!({
            "startDate": "2026-07-10",
            "endDate": "2026-07-12",
            "homeCurrency": "KRW",
            "defaultTripCurrency": "USD",
            "exchangeRates": {"USD": 1380.0},
            "allowExternalGeo": true
        }),
    )
    .await;

    let traveler = exercise_travelers(case, &trip).await;
    exercise_itinerary_and_wishlist(case, &trip).await;
    exercise_bookings_and_expenses(case, &trip, &traveler).await;
    exercise_prep_tabs(case, &trip).await;
    exercise_geo_exports_and_shared(case, &trip).await;
    exercise_xlsx_import(case).await;

    case.run("deleteOrgGeoSettings", &[], json!({})).await;
}

async fn exercise_travelers(case: &mut Case, trip: &str) -> String {
    let at_trip = &[("tripId", trip)];
    let first = case
        .run(
            "createTripTraveler",
            at_trip,
            json!({"name": format!("{} Alice", case.label), "role": "driver"}),
        )
        .await
        .value();
    let keep_id = case.remember(&first, "id");
    let second = case
        .run(
            "createTripTraveler",
            at_trip,
            json!({"name": format!("{} Bob", case.label), "role": "guest"}),
        )
        .await
        .value();
    let drop_id = case.remember(&second, "id");
    case.present("listTripTravelers", at_trip, &keep_id).await;
    let at_drop = &[("tripId", trip), ("travelerId", drop_id.as_str())];
    case.run("patchTripTraveler", at_drop, json!({"role": "navigator"}))
        .await;
    case.run("deleteTripTraveler", at_drop, json!({})).await;
    keep_id
}

async fn exercise_itinerary_and_wishlist(case: &mut Case, trip: &str) {
    let at_trip = &[("tripId", trip)];
    let s1 = case
        .run(
            "createTripStop",
            at_trip,
            json!({
                "dayDate": "2026-07-10",
                "title": format!("{} Mather Point", case.label),
                "arriveTime": "09:00",
                "departTime": "10:00",
                "lat": 36.1069,
                "lng": -112.1129
            }),
        )
        .await
        .value();
    let stop1 = case.remember(&s1, "id");
    let s2 = case
        .run(
            "createTripStop",
            at_trip,
            json!({"dayDate": "2026-07-10", "title": format!("{} Backup", case.label)}),
        )
        .await
        .value();
    let stop2 = case.remember(&s2, "id");
    let s3 = case
        .run(
            "createTripStop",
            at_trip,
            json!({"dayDate": "2026-07-10", "title": format!("{} Drop", case.label)}),
        )
        .await
        .value();
    let stop3 = case.remember(&s3, "id");
    case.present("listTripStops", at_trip, &stop1).await;
    case.run(
        "patchTripStop",
        &[("tripId", trip), ("stopId", stop1.as_str())],
        json!({"mealNote": "Pack water"}),
    )
    .await;
    case.run(
        "shiftTripDay",
        &[("tripId", trip), ("dayDate", "2026-07-10")],
        json!({"fromStopId": stop1, "deltaMinutes": 15}),
    )
    .await;
    case.run(
        "demoteTripStop",
        &[("tripId", trip), ("stopId", stop2.as_str())],
        json!({"category": "attraction"}),
    )
    .await;
    case.run(
        "deleteTripStop",
        &[("tripId", trip), ("stopId", stop3.as_str())],
        json!({}),
    )
    .await;

    let w1 = case
        .run(
            "createTripWishlistItem",
            at_trip,
            json!({"title": format!("{} Cafe", case.label), "category": "cafe"}),
        )
        .await
        .value();
    let wish1 = case.remember(&w1, "id");
    let w2 = case
        .run(
            "createTripWishlistItem",
            at_trip,
            json!({"title": format!("{} Drop Wish", case.label)}),
        )
        .await
        .value();
    let wish2 = case.remember(&w2, "id");
    case.present("listTripWishlist", at_trip, &wish1).await;
    case.run(
        "patchTripWishlistItem",
        &[("tripId", trip), ("itemId", wish1.as_str())],
        json!({"notes": "Morning espresso"}),
    )
    .await;
    case.run(
        "promoteTripWishlistItem",
        &[("tripId", trip), ("itemId", wish1.as_str())],
        json!({"dayDate": "2026-07-11"}),
    )
    .await;
    case.run(
        "deleteTripWishlistItem",
        &[("tripId", trip), ("itemId", wish2.as_str())],
        json!({}),
    )
    .await;
}

async fn exercise_bookings_and_expenses(case: &mut Case, trip: &str, traveler_id: &str) {
    let at_trip = &[("tripId", trip)];
    let b1 = case
        .run(
            "createTripBooking",
            at_trip,
            json!({
                "bookingKind": "lodging",
                "provider": format!("{} Lodge", case.label),
                "startAt": "2026-07-10",
                "endAt": "2026-07-11"
            }),
        )
        .await
        .value();
    let booking1 = case.remember(&b1, "id");
    let b2 = case
        .run(
            "createTripBooking",
            at_trip,
            json!({"bookingKind": "rental_car", "provider": format!("{} SUV", case.label)}),
        )
        .await
        .value();
    let booking2 = case.remember(&b2, "id");
    case.present("listTripBookings", at_trip, &booking1).await;
    let at_booking = &[("tripId", trip), ("bookingId", booking2.as_str())];
    case.run(
        "patchTripBooking",
        at_booking,
        json!({"confirmationNo": "SUV-1"}),
    )
    .await;
    case.run("deleteTripBooking", at_booking, json!({})).await;

    let e1 = case
        .run(
            "createTripExpense",
            at_trip,
            json!({
                "title": format!("{} Dinner", case.label),
                "expenseDate": "2026-07-10",
                "category": "food",
                "currency": "USD",
                "amountMinor": 4000,
                "paidByTravelerId": traveler_id,
                "splitMode": "all_active_on_date"
            }),
        )
        .await
        .value();
    let exp1 = case.remember(&e1, "id");
    let e2 = case
        .run(
            "createTripExpense",
            at_trip,
            json!({
                "expenseDate": "2026-07-10",
                "title": format!("{} Snacks", case.label),
                "currency": "USD",
                "amountMinor": 1000
            }),
        )
        .await
        .value();
    let exp2 = case.remember(&e2, "id");
    case.present("listTripExpenses", at_trip, &exp1).await;
    let at_expense = &[("tripId", trip), ("expenseId", exp2.as_str())];
    case.run("patchTripExpense", at_expense, json!({"amountMinor": 1200}))
        .await;
    case.run("getTripSettlement", at_trip, json!({})).await;
    case.run("deleteTripExpense", at_expense, json!({})).await;
}

async fn exercise_prep_tabs(case: &mut Case, trip: &str) {
    let at_trip = &[("tripId", trip)];
    let task = case
        .run(
            "createTripTask",
            at_trip,
            json!({"title": format!("{} ESTA", case.label)}),
        )
        .await
        .value();
    let task_id = case.remember(&task, "id");
    case.present("listTripTasks", at_trip, &task_id).await;
    let at_task = &[("tripId", trip), ("taskId", task_id.as_str())];
    case.run("patchTripTask", at_task, json!({"done": true}))
        .await;
    case.run("deleteTripTask", at_task, json!({})).await;

    let pack = case
        .run(
            "createTripPackingItem",
            at_trip,
            json!({"title": format!("{} Adapter", case.label)}),
        )
        .await
        .value();
    let pack_id = case.remember(&pack, "id");
    case.present("listTripPackingItems", at_trip, &pack_id)
        .await;
    let at_pack = &[("tripId", trip), ("itemId", pack_id.as_str())];
    case.run("patchTripPackingItem", at_pack, json!({"packed": true}))
        .await;
    case.run("deleteTripPackingItem", at_pack, json!({})).await;

    let contact = case
        .run(
            "createTripContact",
            at_trip,
            json!({"name": format!("{} Embassy", case.label), "phone": "+1-555-0100"}),
        )
        .await
        .value();
    let contact_id = case.remember(&contact, "id");
    case.present("listTripContacts", at_trip, &contact_id).await;
    let at_contact = &[("tripId", trip), ("contactId", contact_id.as_str())];
    case.run("patchTripContact", at_contact, json!({"notes": "24h"}))
        .await;
    case.run("deleteTripContact", at_contact, json!({})).await;
}

async fn exercise_geo_exports_and_shared(case: &mut Case, trip: &str) {
    let at_trip = &[("tripId", trip)];
    case.present("getTrip", at_trip, trip).await;
    case.run(
        "parseTripLocation",
        at_trip,
        json!({"text": "36.1069, -112.1129"}),
    )
    .await;
    case.run(
        "searchTripPlaces",
        at_trip,
        json!({"query": "Mather Point"}),
    )
    .await;
    case.run(
        "computeTripRoute",
        at_trip,
        json!({
            "origin": {"lat": 36.1069, "lng": -112.1129},
            "destination": {"lat": 36.2, "lng": -112.2},
            "transitMode": "drive"
        }),
    )
    .await;
    case.run("getTripStaticMap", at_trip, json!({})).await;
    case.run("exportTripGpx", at_trip, json!({})).await;
    case.run("exportTripGeoJson", at_trip, json!({})).await;
    case.run("exportTripIcs", at_trip, json!({})).await;

    let at_container = &[("containerId", trip)];
    let sharing = case
        .run("setPublicLink", at_container, json!({"enabled": true}))
        .await
        .value();
    let token = sharing["token"].as_str().expect("trip read token");
    let request = super::with_query(
        case.request("getSharedTrip", at_container),
        "readToken",
        token,
    );
    let shared = case.send("getSharedTrip", request).await;
    assert!(
        shared.text().contains(trip),
        "getSharedTrip returns the shared trip"
    );
    assert!(
        !shared.text().contains(&case.user),
        "getSharedTrip hides user IDs"
    );
    assert!(
        !shared.text().contains(&case.workspace),
        "getSharedTrip hides workspace IDs"
    );
}

async fn exercise_xlsx_import(case: &mut Case) {
    let bytes = synthetic_trip_xlsx();
    let form = Form::new()
        .part("file", Part::bytes(bytes).file_name("synthetic.xlsx"))
        .text("title", format!("{} imported", case.label));
    let req = case.request("importTripXlsx", &[]).multipart(form);
    let imported = case.send("importTripXlsx", req).await.value();
    case.remember(&imported["container"], "id");
}

fn synthetic_trip_xlsx() -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        let files: &[(&str, &str)] = &[
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="일정" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>날짜</t></is></c><c r="B1" t="inlineStr"><is><t>제목</t></is></c><c r="C1" t="inlineStr"><is><t>시간</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>2026-07-10</t></is></c><c r="B2" t="inlineStr"><is><t>Canyon Stop</t></is></c><c r="C2" t="inlineStr"><is><t>09:00</t></is></c></row></sheetData></worksheet>"#,
            ),
        ];
        for (name, content) in files {
            zip.start_file(*name, opts).expect("start xlsx entry");
            zip.write_all(content.as_bytes()).expect("write xlsx entry");
        }
        zip.finish().expect("finish xlsx zip");
    }
    cursor.into_inner()
}
