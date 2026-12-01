//! A board made from a built-in template: somebody's own board, without the marks of
//! the template, its days moved to the day it is made on.

use std::collections::BTreeMap;

use fvoci_model::{Block, BlockType, Container, ContainersAndBlocks, DuplicateAs};
use fvoci_server::app::Device;
use serde_json::{Value, json};

use crate::common::{Client, ROOT_WORKSPACE_ID, ROOT_WS, Setup, TestServer};

/// 2026-12-31 20:00 UTC: the last evening of the year, and already the first morning
/// of the next in Seoul.
const NEW_YEARS_EVE: i64 = 1_798_747_200_000;

/// The marks of a built-in template among its board's properties.
const MARKS: [&str; 4] = [
    "onboarding",
    "templateKey",
    "templateLanguage",
    "templateBaseDate",
];

/// The built-in template of `key` as listed for the client's user.
async fn template(client: &Client, key: &str) -> Container {
    client
        .get(&format!("{ROOT_WS}/templates"))
        .await
        .ok_json::<Vec<Container>>()
        .into_iter()
        .find(|board| board.is_builtin && board.properties.get("templateKey") == Some(&json!(key)))
        .unwrap_or_else(|| panic!("the built-in template {key}"))
}

/// The date values of the cards of a board, by the title of the card: every value of a
/// card's that has a `from`.
async fn days_of(client: &Client, board_id: &str) -> BTreeMap<String, Vec<Value>> {
    let blocks =
        crate::blocks::blocks_of_in(client, crate::common::ROOT_WORKSPACE_ID, board_id).await;
    days_among(&blocks)
}

fn days_among(blocks: &[Block]) -> BTreeMap<String, Vec<Value>> {
    blocks
        .iter()
        .filter(|block| block.block_type == BlockType::Card)
        .map(|card| {
            let values = card.fields.get("properties").and_then(Value::as_object);
            let days = values
                .into_iter()
                .flat_map(|values| values.values())
                .filter(|value| value.get("from").is_some())
                .cloned()
                .collect();
            (card.title.clone(), days)
        })
        .collect()
}

/// A board of the client's user made from `template_id` at [`NEW_YEARS_EVE`].
async fn made_on_new_years_eve(
    ts: &TestServer,
    client: &Client,
    template_id: &str,
) -> ContainersAndBlocks {
    let user = client.me().await;
    let (copy, _) = ts
        .app
        .duplicate_container_at(
            template_id,
            &user.id,
            ROOT_WORKSPACE_ID,
            DuplicateAs::Copy,
            &Device::default(),
            NEW_YEARS_EVE,
        )
        .await
        .expect("the template is copied");
    copy
}

/// The days of a built-in template are counted from the day it was written for, and a
/// board made from it has them counted from the day it is for whoever makes it: in the
/// time zone of their settings, or in UTC where the settings leave it to the device.
#[tokio::test]
async fn a_board_made_from_a_built_in_template_has_its_days_moved_to_the_makers_day() {
    let ts = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    let schedule = template(&ts.client, "project-schedule").await;
    assert_eq!(
        schedule.properties.get("templateBaseDate"),
        Some(&json!("2026-12-01")),
        "the day the template was written for"
    );
    let written = days_of(&ts.client, &schedule.id).await;
    let first = "Agree on the scope";
    assert_eq!(
        written[first],
        [json!({"from": "2026-12-01", "to": "2026-12-03"})],
        "as the file has it"
    );

    // The settings leave the zone to the device: the day in UTC, thirty days on.
    let copy = made_on_new_years_eve(&ts, &ts.client, &schedule.id).await;
    let moved = days_among(&copy.blocks);
    assert_eq!(
        moved[first],
        [json!({"from": "2026-12-31", "to": "2027-01-02"})],
        "as it is answered"
    );
    assert_eq!(
        days_of(&ts.client, &copy.containers[0].id).await,
        moved,
        "and as it is stored"
    );
    assert_eq!(
        moved.keys().collect::<Vec<_>>(),
        written.keys().collect::<Vec<_>>(),
        "the same cards"
    );
    assert!(
        written.iter().all(|(title, days)| days != &moved[title]),
        "every card of the template has a day, and each is moved: {moved:?}"
    );

    // The settings name a zone where the next day has begun: thirty-one days on.
    ts.client
        .patch("/users/me/settings", &json!({"timeZone": "Asia/Seoul"}))
        .await
        .check_ok();
    let copy = made_on_new_years_eve(&ts, &ts.client, &schedule.id).await;
    assert_eq!(
        days_among(&copy.blocks)[first],
        [json!({"from": "2027-01-01", "to": "2027-01-03"})],
        "the day in Seoul"
    );
    // The other user's settings are their own.
    let copy = made_on_new_years_eve(&ts, &ts.client2, &schedule.id).await;
    assert_eq!(
        days_among(&copy.blocks)[first],
        [json!({"from": "2026-12-31", "to": "2027-01-02"})],
        "the day in UTC for the other user"
    );

    // The template itself stays as it was written.
    assert_eq!(days_of(&ts.client, &schedule.id).await, written);
    ts.teardown().await;
}

/// A board made from a built-in template is somebody's own: it carries none of the
/// marks that say a board is a built-in template. A copy of that board, which is no
/// template, keeps its days whenever it is made.
#[tokio::test]
async fn a_board_made_from_a_built_in_template_is_unmarked_and_its_copy_keeps_its_days() {
    let ts = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    for key in ["welcome", "meeting-notes"] {
        let template = template(&ts.client, key).await;
        for mark in MARKS
            .iter()
            .filter(|mark| key == "welcome" || **mark != "onboarding")
        {
            assert!(
                template.properties.contains_key(*mark),
                "{key} is marked with {mark}"
            );
        }
        // By the route, on the day it is.
        let made: ContainersAndBlocks = ts
            .client
            .post_empty(&format!("{ROOT_WS}/containers/{}/duplicate", template.id))
            .await
            .created_json();
        let [board] = made.containers.as_slice() else {
            panic!("one board is made: {:?}", made.containers);
        };
        assert!(!board.is_template && !board.is_builtin, "{key}: a board");
        for mark in MARKS {
            assert_eq!(
                board.properties.get(mark),
                None,
                "{key}: answered without {mark}"
            );
        }
        let stored: Container = ts
            .client
            .get(&format!("{ROOT_WS}/containers/{}", board.id))
            .await
            .ok_json();
        assert_eq!(
            stored.properties, board.properties,
            "{key}: stored as answered"
        );
    }

    let notes = template(&ts.client, "meeting-notes").await;
    let board = made_on_new_years_eve(&ts, &ts.client, &notes.id).await;
    let days = days_among(&board.blocks);
    assert!(
        days.values().any(|days| !days.is_empty()),
        "the board has days"
    );
    let later = NEW_YEARS_EVE + 90 * 86_400_000;
    let user = ts.client.me().await;
    let (copy, _) = ts
        .app
        .duplicate_container_at(
            &board.containers[0].id,
            &user.id,
            ROOT_WORKSPACE_ID,
            DuplicateAs::Copy,
            &Device::default(),
            later,
        )
        .await
        .expect("the board is copied");
    assert_eq!(days_among(&copy.blocks), days, "a board's days are its own");
    ts.teardown().await;
}

/// The welcome board is such a board: asked for on the last evening of the year, each
/// of its days is thirty days after the day the template has.
#[tokio::test]
async fn a_welcome_board_has_its_days_moved_to_the_day_it_is_asked_for() {
    let ts = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    let written = days_of(&ts.client, &template(&ts.client, "welcome").await.id).await;
    let user = ts.client.me().await;
    let board_id = ts
        .app
        .create_welcome_board_at(
            &user.id,
            ROOT_WORKSPACE_ID,
            &Device::default(),
            NEW_YEARS_EVE,
        )
        .await
        .expect("the welcome board is made");
    let moved = days_of(&ts.client, &board_id).await;

    let mut compared = 0;
    for (title, days) in &written {
        for (before, after) in days.iter().zip(&moved[title]) {
            let (Some(before), Some(after)) = (before["from"].as_str(), after["from"].as_str())
            else {
                panic!("a day of {title} is written as a day: {before} and {after}");
            };
            assert_eq!(
                fvoci_model::days_between(before, after),
                Some(30),
                "{title}"
            );
            compared += 1;
        }
        assert_eq!(days.len(), moved[title].len(), "{title}");
    }
    assert!(compared > 0, "the welcome board has days: {written:?}");
    ts.teardown().await;
}

/// 2026-11-29 16:00 UTC: 2026-11-30 01:00 in Seoul, the nine hours of each day when
/// Seoul is a day ahead of UTC.
const SEOUL_ALREADY_TOMORROW: i64 = 1_795_968_000_000;

/// The days of the first card of a copy of the built-in schedule made at `now` for the
/// client's user, as the device `device` says it is.
async fn schedule_days_made_at(
    ts: &TestServer,
    client: &Client,
    template_id: &str,
    device: &Device,
    now: i64,
) -> Value {
    let user = client.me().await;
    let (copy, _) = ts
        .app
        .duplicate_container_at(
            template_id,
            &user.id,
            ROOT_WORKSPACE_ID,
            DuplicateAs::Copy,
            device,
            now,
        )
        .await
        .expect("the template is copied");
    days_among(&copy.blocks)["Agree on the scope"][0].clone()
}

/// Where the settings leave the zone to the device, the days of a copy are those of the
/// day in the zone the device says it is in: at one in the morning in Seoul a copy is
/// not made for the day before. A name that is no zone is no refusal and no guess: the
/// day is the one in UTC, as for a device that says nothing; and a zone the settings
/// name wins over the one the device says.
#[tokio::test]
async fn a_copy_has_the_day_in_the_zone_the_device_says_where_the_settings_leave_it() {
    let ts = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    let schedule = template(&ts.client, "project-schedule").await;
    let made = async |client: &Client, zone: Option<&str>| {
        let device = Device::default().in_time_zone(zone);
        schedule_days_made_at(&ts, client, &schedule.id, &device, SEOUL_ALREADY_TOMORROW).await
    };
    let seoul_day = json!({"from": "2026-11-30", "to": "2026-12-02"});
    let utc_day = json!({"from": "2026-11-29", "to": "2026-12-01"});

    assert_eq!(
        made(&ts.client, Some("Asia/Seoul")).await,
        seoul_day,
        "Seoul"
    );
    assert_eq!(made(&ts.client, None).await, utc_day, "no zone said");
    for evil in ["Evil/Zone", "asia/seoul", "", "Factory", "../Asia/Seoul"] {
        assert_eq!(made(&ts.client, Some(evil)).await, utc_day, "{evil:?}");
    }

    // The settings name Los Angeles, where it is still the 29th: they win.
    ts.client
        .patch(
            "/users/me/settings",
            &json!({"timeZone": "America/Los_Angeles"}),
        )
        .await
        .check_ok();
    assert_eq!(
        made(&ts.client, Some("Asia/Seoul")).await,
        utc_day,
        "the settings' zone wins"
    );
    // The other user's settings leave the zone to the device: Seoul's day for them.
    assert_eq!(
        made(&ts.client2, Some("Asia/Seoul")).await,
        seoul_day,
        "the device's zone for whoever leaves it to the device"
    );
    ts.teardown().await;
}

/// The welcome board is made for the day it is in the zone the device says: at one in
/// the morning in Seoul, a day later than for a device that is in UTC or says nothing.
#[tokio::test]
async fn a_welcome_board_has_the_day_in_the_zone_the_device_says() {
    let ts = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    let user = ts.client.me().await;
    let welcome_at = async |zone: Option<&str>| {
        let device = Device::default().in_time_zone(zone);
        let board_id = ts
            .app
            .create_welcome_board_at(&user.id, ROOT_WORKSPACE_ID, &device, SEOUL_ALREADY_TOMORROW)
            .await
            .expect("the welcome board is made");
        days_of(&ts.client, &board_id).await
    };
    let first_day = |days: &BTreeMap<String, Vec<Value>>| -> String {
        days.values()
            .flatten()
            .filter_map(|day| day["from"].as_str())
            .min()
            .expect("the welcome board has days")
            .to_owned()
    };
    let seoul = first_day(&welcome_at(Some("Asia/Seoul")).await);
    let utc = first_day(&welcome_at(None).await);
    let evil = first_day(&welcome_at(Some("Evil/Zone")).await);
    assert_eq!(
        fvoci_model::days_between(&utc, &seoul),
        Some(1),
        "Seoul is a day ahead: {utc} and {seoul}"
    );
    assert_eq!(evil, utc, "a name that is no zone is read in UTC");
    ts.teardown().await;
}

/// Asked for by the route, the welcome board is made for the day in the zone of
/// `X-Fvoci-Time-Zone`, and a header that says nothing usable is no reason to refuse
/// it. The zones are the farthest apart there are (UTC+14 and UTC-12), so that the days
/// they give are never the same one whatever the moment.
#[tokio::test]
async fn the_onboard_route_reads_the_time_zone_header_and_never_refuses_it() {
    use reqwest::header::HeaderValue;

    let ts = Setup::native()
        .with_templates()
        .start()
        .await
        .init_basic()
        .await;
    let written = days_of(&ts.client, &template(&ts.client, "welcome").await.id).await;
    // The days the board is moved by: how far its first day is from the template's.
    let moved_by = async |header: Option<HeaderValue>| -> i64 {
        let mut request = ts
            .client
            .request(reqwest::Method::POST, &format!("{ROOT_WS}/onboard"));
        if let Some(value) = header {
            request = request.header("X-Fvoci-Time-Zone", value);
        }
        let answer: Value = Client::send(request).await.ok_json();
        let board_id = answer["boardId"].as_str().expect("the board's identifier");
        let moved = days_of(&ts.client, board_id).await;
        let (title, days) = written
            .iter()
            .find(|(_, days)| !days.is_empty())
            .expect("the template has a day");
        let (before, after) = (days[0]["from"].as_str(), moved[title][0]["from"].as_str());
        fvoci_model::days_between(before.expect("a day"), after.expect("a day")).expect("two days")
    };
    let said = |text: &str| Some(HeaderValue::from_str(text).expect("a header value"));

    let line_islands = moved_by(said("Pacific/Kiritimati")).await;
    let baker_island = moved_by(said("Etc/GMT+12")).await;
    let utc_before = moved_by(None).await;
    assert!(
        baker_island <= utc_before && utc_before <= line_islands,
        "the zones were read: {baker_island}, {utc_before}, {line_islands}"
    );
    assert!(
        line_islands > baker_island,
        "the days of UTC+14 and UTC-12 are two days: {baker_island}, {line_islands}"
    );
    // Unreadable or unknown, a header leaves the day to UTC, and the route answers.
    let unusable = [
        said("Evil/Zone"),
        said(""),
        said("auto"),
        Some(HeaderValue::from_bytes(b"Asia/Seoul\xff").expect("bytes")),
    ];
    let mut by_unusable = Vec::new();
    for header in unusable {
        by_unusable.push((format!("{header:?}"), moved_by(header).await));
    }
    // The day may turn in UTC between the requests: it is one of the two it was.
    let utc_after = moved_by(None).await;
    for (header, by) in by_unusable {
        assert!(
            by == utc_before || by == utc_after,
            "{header}: {by}, UTC {utc_before} then {utc_after}"
        );
    }
    ts.teardown().await;
}
