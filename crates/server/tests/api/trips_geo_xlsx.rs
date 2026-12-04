//! Integration tests for `ContainerKind::Trip` geo proxy, BYOK encryption,
//! `OrgKind::Personal` privacy boundary, `Diary` isolation, hourly rate limits,
//! offline exports (`.gpx`, `.geojson`, `.ics`), and `.xlsx` import (including ZIP-bomb 422).

use std::io::{Cursor, Write as _};

use fvoci_model::{
    AuditAction, AuditRecord, Container, GeoKeySource, OrgGeoSettingsView, OrgKind,
    TripComputeRouteResponse, TripImportResult, TripLocationSource, TripParsedLocation,
    TripPlacesSearchResponse, TripRouteSource, UserWorkspace,
};
use fvoci_server::config::Configuration;
use reqwest::StatusCode;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::common::{Client, ROOT_WS, Setup};
use crate::fake_geo::{FakeGeo, OPERATOR_GEO_KEY};
use crate::oidc::{org_of, secret_key};

const ORG_BYOK_KEY: &str = "AIzaSyOrgByokSecretKey9876543210";

fn with_secret_key(config: &mut Configuration) {
    config.secret_key = Some(secret_key());
}

async fn create_trip(client: &Client, ws: &str, title: &str) -> Container {
    client
        .post(
            &format!("{ws}/trips"),
            &json!({ "visibility": "private", "title": title }),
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

fn build_synthetic_xlsx() -> Vec<u8> {
    let workbook = r#"<?xml version="1.0"?>
<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="설정" sheetId="1" r:id="rId1"/>
    <sheet name="동행" sheetId="2" r:id="rId2"/>
    <sheet name="일정" sheetId="3" r:id="rId3"/>
    <sheet name="경비" sheetId="4" r:id="rId4"/>
  </sheets>
</workbook>"#;
    let rels = r#"<?xml version="1.0"?>
<Relationships>
  <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Target="worksheets/sheet2.xml"/>
  <Relationship Id="rId3" Target="worksheets/sheet3.xml"/>
  <Relationship Id="rId4" Target="worksheets/sheet4.xml"/>
</Relationships>"#;
    let shared = r#"<?xml version="1.0"?>
<sst><si><t>날짜</t></si><si><t>제목</t></si><si><t>지도</t></si><si><t>도착</t></si></sst>"#;
    let s1 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="inlineStr"><is><t>제목</t></is></c><c r="B1" t="inlineStr"><is><t>Uploaded Canyon Plan</t></is></c></row>
  <row r="2"><c r="A2" t="inlineStr"><is><t>환율</t></is></c><c r="B2" t="inlineStr"><is><t>USD=1380</t></is></c></row>
</sheetData></worksheet>"#;
    let s2 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="inlineStr"><is><t>이름</t></is></c></row>
  <row r="2"><c r="A2" t="inlineStr"><is><t>Minji</t></is></c></row>
</sheetData></worksheet>"#;
    let s3 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c><c r="D1" t="s"><v>3</v></c></row>
  <row r="2">
    <c r="A2" t="inlineStr"><is><t>2026-08-15</t></is></c>
    <c r="B2" t="inlineStr"><is><t>Mather Point</t></is></c>
    <c r="C2"><f>HYPERLINK("https://www.google.com/maps/@36.0617,-112.1079,15z", "Maps")</f></c>
    <c r="D2"><v>0.375</v></c>
  </row>
</sheetData></worksheet>"#;
    let s4 = r#"<?xml version="1.0"?>
<worksheet><sheetData>
  <row r="1"><c r="A1" t="inlineStr"><is><t>날짜</t></is></c><c r="B1" t="inlineStr"><is><t>항목</t></is></c><c r="C1" t="inlineStr"><is><t>결제자</t></is></c><c r="D1" t="inlineStr"><is><t>금액</t></is></c><c r="E1" t="inlineStr"><is><t>통화</t></is></c></row>
  <row r="2"><c r="A2" t="inlineStr"><is><t>2026-08-15</t></is></c><c r="B2" t="inlineStr"><is><t>Park Pass</t></is></c><c r="C2" t="inlineStr"><is><t>Minji</t></is></c><c r="D2"><v>35.00</v></c><c r="E2" t="inlineStr"><is><t>USD</t></is></c></row>
</sheetData></worksheet>"#;
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        for (name, body) in [
            ("xl/workbook.xml", workbook.as_bytes()),
            ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
            ("xl/sharedStrings.xml", shared.as_bytes()),
            ("xl/worksheets/sheet1.xml", s1.as_bytes()),
            ("xl/worksheets/sheet2.xml", s2.as_bytes()),
            ("xl/worksheets/sheet3.xml", s3.as_bytes()),
            ("xl/worksheets/sheet4.xml", s4.as_bytes()),
        ] {
            zw.start_file(name, opts).expect("start entry");
            zw.write_all(body).expect("write entry");
        }
        zw.finish().expect("finish zip");
    }
    cursor.into_inner()
}

fn build_zip_bomb_xlsx() -> Vec<u8> {
    let huge = vec![b' '; 36 * 1024 * 1024];
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("xl/workbook.xml", opts).expect("wb");
        zw.write_all(b"<workbook><sheets><sheet name=\"S1\" r:id=\"rId1\"/></sheets></workbook>")
            .expect("wb");
        zw.start_file("xl/sharedStrings.xml", opts).expect("ss");
        zw.write_all(&huge).expect("huge");
        zw.finish().expect("finish");
    }
    cursor.into_inner()
}

#[tokio::test]
async fn org_geo_settings_byok_sealing_and_proxy_flow() {
    let fake_geo = FakeGeo::start().await;
    let ts = Setup::local_mode()
        .geo(fake_geo.settings_without_operator_key())
        .configure(with_secret_key)
        .start()
        .await
        .init_basic()
        .await;
    let org_id = org_of(&ts).await;
    let trip = create_trip(&ts.client, ROOT_WS, "Geo Proxy Trip").await;
    let base = format!("{ROOT_WS}/trips/{}", trip.id);

    // Unconfigured: GET shows none, compute-route degrades to Haversine, places-search -> 503
    let initial: OrgGeoSettingsView = ts
        .client
        .get(&format!("/org/{org_id}/geo-settings"))
        .await
        .ok_json();
    assert_eq!(initial.effective_source, GeoKeySource::None, "no key yet");
    let haversine: TripComputeRouteResponse = ts
        .client
        .post(
            &format!("{base}/geo/compute-route"),
            &json!({
                "origin": { "lat": 36.1147, "lng": -115.1728 },
                "destination": { "lat": 36.0617, "lng": -112.1079 },
                "transitMode": "drive",
            }),
        )
        .await
        .ok_json();
    assert_eq!(
        haversine.source,
        TripRouteSource::HaversineEstimate,
        "fallback"
    );
    assert!(
        fake_geo.requests().is_empty(),
        "zero outbound calls without key"
    );
    let unconf = ts
        .client
        .post(
            &format!("{base}/geo/places-search"),
            &json!({ "query": "Mather" }),
        )
        .await;
    unconf.check_status(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unconf.error_reason(), "geo_not_configured", "reason");

    // Store BYOK key sealed with AES-256-GCM; plaintext key never returned or audited
    let put_resp = ts
        .client
        .put(
            &format!("/org/{org_id}/geo-settings"),
            &json!({ "enabled": true, "apiKey": ORG_BYOK_KEY }),
        )
        .await;
    assert!(!put_resp.text().contains(ORG_BYOK_KEY), "key never echoed");
    let saved: OrgGeoSettingsView = put_resp.ok_json();
    assert!(saved.has_org_api_key, "org key stored");
    assert_eq!(saved.key_hint, "…3210", "masked 4-char suffix");
    assert_eq!(saved.effective_source, GeoKeySource::Org, "org source");
    let audit: Vec<AuditRecord> = ts
        .client
        .get(&format!("/org/{org_id}/audit"))
        .await
        .ok_json();
    let geo_entry = audit
        .iter()
        .find(|a| a.action == AuditAction::OrgGeoUpdated)
        .expect("audit recorded");
    assert!(
        !geo_entry
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains(ORG_BYOK_KEY),
        "key never audited"
    );

    verify_byok_proxy_calls(&ts.client, &base).await;
    assert!(
        fake_geo
            .requests()
            .iter()
            .all(|r| r.api_key.as_deref() == Some(ORG_BYOK_KEY)),
        "all 3 proxy calls used BYOK key"
    );

    // DELETE resets BYOK key cleanly
    let reset: OrgGeoSettingsView = ts
        .client
        .delete(&format!("/org/{org_id}/geo-settings"))
        .await
        .ok_json();
    assert!(!reset.has_org_api_key, "org key cleared");
    assert_eq!(
        reset.effective_source,
        GeoKeySource::None,
        "reverted to none"
    );

    ts.teardown().await;
}

async fn verify_byok_proxy_calls(client: &Client, base: &str) {
    let places: TripPlacesSearchResponse = client
        .post(
            &format!("{base}/geo/places-search"),
            &json!({ "query": "Mather Point" }),
        )
        .await
        .ok_json();
    assert_eq!(places.places.len(), 1, "mock place returned");
    assert_eq!(
        places.places[0].google_place_id, "ChIJ_synthetic_place_1",
        "place id"
    );

    let route: TripComputeRouteResponse = client
        .post(
            &format!("{base}/geo/compute-route"),
            &json!({
                "origin": { "lat": 36.1147, "lng": -115.1728 },
                "destination": { "lat": 36.0617, "lng": -112.1079 },
                "transitMode": "drive",
            }),
        )
        .await
        .ok_json();
    assert_eq!(
        route.source,
        TripRouteSource::GoogleRoutes,
        "Google Routes used"
    );
    assert_eq!(route.transit_minutes, 90, "5400s => 90m");

    client
        .post(
            &format!("{base}/stops"),
            &json!({
                "dayDate": "2026-08-15",
                "title": "Mather Point",
                "lat": 36.0617,
                "lng": -112.1079,
                "routePolyline": route.route_polyline,
            }),
        )
        .await
        .check_created();
    let map = client
        .get(&format!(
            "{base}/geo/static-map?day=2026-08-15&width=500&height=320"
        ))
        .await;
    map.check_ok();
    assert_eq!(map.header("content-type"), "image/png", "PNG type");
    assert_eq!(
        map.header("cache-control"),
        "private, max-age=3600",
        "private 1h cache"
    );
    assert!(
        map.body.starts_with(b"\x89PNG\r\n\x1a\n"),
        "PNG magic bytes"
    );
}

#[tokio::test]
async fn personal_space_default_block_diary_isolation_and_operator_rate_limit() {
    let fake_geo = FakeGeo::start().await;
    let mut geo_settings = fake_geo.settings();
    geo_settings.geo_requests_per_user_hour = 2;
    let ts = Setup::local_mode()
        .geo(geo_settings)
        .start()
        .await
        .init_basic()
        .await;
    let own_ws = personal_ws_path(&ts.client).await;
    let trip = create_trip(&ts.client, &own_ws, "Personal Solo Trip").await;
    let base = format!("{own_ws}/trips/{}", trip.id);

    // Personal space defaults allow_external_geo = false
    let snap: Value = ts.client.get(&base).await.ok_json();
    assert_eq!(
        snap["settings"]["allowExternalGeo"], false,
        "personal opt-out default"
    );
    let blocked = ts
        .client
        .post(
            &format!("{base}/geo/places-search"),
            &json!({ "query": "Seoul" }),
        )
        .await;
    blocked.check_status(StatusCode::FORBIDDEN);
    assert_eq!(
        blocked.error_reason(),
        "external_geo_disabled",
        "blocked by default"
    );
    assert!(
        fake_geo.requests().is_empty(),
        "zero outbound calls while disabled"
    );

    // Offline parse-location works while external geo is disabled
    let parsed: TripParsedLocation = ts
        .client
        .post(
            &format!("{base}/geo/parse-location"),
            &json!({ "text": "36°06'24.8\"N 112°06'46.4\"W" }),
        )
        .await
        .ok_json();
    assert_eq!(
        parsed.source,
        TripLocationSource::DmsCoords,
        "DMS parsed offline"
    );
    assert!((parsed.lat - 36.1069).abs() < 1e-3, "DMS lat");

    // Diary container has 0% access to Trip / geo proxy routes
    let diary: Container = ts
        .client
        .post(
            &format!("{own_ws}/diaries"),
            &json!({ "title": "My Diary" }),
        )
        .await
        .created_json();
    ts.client
        .post(
            &format!("{own_ws}/trips/{}/geo/places-search", diary.id),
            &json!({ "query": "Private Entry" }),
        )
        .await
        .check_not_found();

    // Explicitly opt in on Personal Trip -> operator key works up to hourly limit (2), 3rd -> 429
    ts.client
        .put(
            &format!("{base}/settings"),
            &json!({ "allowExternalGeo": true }),
        )
        .await
        .check_ok();
    for _ in 0..2 {
        ts.client
            .post(
                &format!("{base}/geo/places-search"),
                &json!({ "query": "Mather" }),
            )
            .await
            .check_ok();
    }
    let limited = ts
        .client
        .post(
            &format!("{base}/geo/places-search"),
            &json!({ "query": "Mather" }),
        )
        .await;
    limited.check_status(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        limited.error_reason(),
        "geo_rate_limited",
        "operator rate limited"
    );
    assert_eq!(
        fake_geo.requests()[0].api_key.as_deref(),
        Some(OPERATOR_GEO_KEY),
        "operator key used"
    );

    ts.teardown().await;
}

#[tokio::test]
async fn trip_exports_and_xlsx_import_with_zip_bomb_rejection() {
    let fake_geo = FakeGeo::start().await;
    let ts = Setup::local_mode()
        .geo(fake_geo.settings())
        .start()
        .await
        .init_basic()
        .await;

    // Import valid synthetic .xlsx workbook
    let xlsx = build_synthetic_xlsx();
    let form = Form::new().part("file", Part::bytes(xlsx).file_name("canyon-plan.xlsx"));
    let import_resp = crate::common::Client::send(
        ts.client
            .request(
                reqwest::Method::POST,
                &format!("{ROOT_WS}/trips/import-xlsx"),
            )
            .multipart(form),
    )
    .await;
    let imported: TripImportResult = import_resp.created_json();
    assert_eq!(
        imported.container.title, "Uploaded Canyon Plan",
        "sheet title"
    );
    assert_eq!(imported.counts.travelers, 1, "1 traveler imported");
    assert_eq!(imported.counts.stops, 1, "1 stop imported");
    assert_eq!(imported.counts.expenses, 1, "1 expense imported");

    // Offline GPX, GeoJSON, and ICS exports produce valid payloads with ZERO outbound Google calls
    fake_geo.clear();
    let base = format!("{ROOT_WS}/trips/{}", imported.container.id);
    let gpx = ts.client.get(&format!("{base}/export.gpx")).await;
    gpx.check_ok();
    assert!(
        gpx.text()
            .contains("<wpt lat=\"36.061700\" lon=\"-112.107900\">"),
        "GPX wpt"
    );
    let geojson = ts.client.get(&format!("{base}/export.geojson")).await;
    geojson.check_ok();
    let gj: Value = geojson.value();
    assert_eq!(gj["type"], "FeatureCollection", "GeoJSON FeatureCollection");
    assert_eq!(
        gj["features"][0]["geometry"]["coordinates"][0], -112.1079,
        "GeoJSON lon"
    );
    let ics = ts.client.get(&format!("{base}/export.ics")).await;
    ics.check_ok();
    assert!(
        ics.text().contains("GEO:36.061700;-112.107900\r\n"),
        "ICS GEO"
    );
    assert!(fake_geo.requests().is_empty(), "exports are 100% offline");

    // Malformed payload & ZIP-bomb return 422
    for (name, bytes) in [
        ("corrupt.xlsx", b"not-a-zip".to_vec()),
        ("bomb.xlsx", build_zip_bomb_xlsx()),
    ] {
        let form = Form::new().part("file", Part::bytes(bytes).file_name(name));
        let resp = crate::common::Client::send(
            ts.client
                .request(
                    reqwest::Method::POST,
                    &format!("{ROOT_WS}/trips/import-xlsx"),
                )
                .multipart(form),
        )
        .await;
        resp.check_status(StatusCode::UNPROCESSABLE_ENTITY);
    }

    ts.teardown().await;
}
