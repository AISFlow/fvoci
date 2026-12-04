//! Store integration tests for `calendar_feed_tokens` (CRUD, rotation, cascade delete,
//! erasure, suspension/deactivation filtering, constant-time digest lookup) and
//! `workspace_calendar_feed_items` (due cards, course meetings/exams, unit reviews,
//! container permissions, and zero diary exposure).

use fvoci_model::{
    Block, BlockType, CardPropertyDefinition, Container, ContainerKind, ContainerMember,
    ContainerRole, ContainerVisibility, DiaryMaking, NewCourseExam, NewCourseMeeting,
    NewUnitReview, PropertyType, WorkspaceRole, new_id,
};
use fvoci_store::{CalendarFeedWindow, Erasing};
use serde_json::json;

use crate::common;

const T0: i64 = 1_764_633_600_000; // 2025-12-02T00:00:00Z
const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[tokio::test]
async fn token_lifecycle_rotation_monotonic_last_used_and_revocation() {
    let test = common::setup().await;
    let store = &test.store;
    let user_id = common::user(store, "caluser").await;

    assert_eq!(
        store
            .calendar_feed_status(&user_id)
            .await
            .expect("initial status"),
        None
    );

    let first = store
        .upsert_calendar_feed_token(&user_id, HASH_A, T0)
        .await
        .expect("issue first token");
    assert_eq!(first.user_id, user_id);
    assert_eq!(first.created_at, T0);
    assert_eq!(first.last_used_at, None);

    let live = store
        .live_calendar_feed_token(HASH_A)
        .await
        .expect("lookup hash A")
        .expect("hash A must be live");
    assert_eq!(live.user_id, user_id);
    assert_eq!(live.last_used_at, None);
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_B)
            .await
            .expect("lookup unknown hash"),
        None
    );

    // Record usage and ensure older timestamps do not move last_used_at backwards.
    store
        .record_calendar_feed_use(&user_id, HASH_A, T0 + 5_000)
        .await
        .expect("record use");
    store
        .record_calendar_feed_use(&user_id, HASH_A, T0 + 1_000)
        .await
        .expect("ignore stale use");
    let status = store
        .calendar_feed_status(&user_id)
        .await
        .expect("status after use")
        .expect("active");
    assert_eq!(status.last_used_at, Some(T0 + 5_000));

    // Rotate token: old hash stops resolving, last_used_at resets, stale hash update ignored.
    let rotated = store
        .upsert_calendar_feed_token(&user_id, HASH_B, T0 + 10_000)
        .await
        .expect("rotate token");
    assert_eq!(rotated.created_at, T0 + 10_000);
    assert_eq!(rotated.last_used_at, None);
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_A)
            .await
            .expect("old hash gone"),
        None
    );
    store
        .record_calendar_feed_use(&user_id, HASH_A, T0 + 20_000)
        .await
        .expect("stale hash update is no-op");
    let after_stale = store
        .calendar_feed_status(&user_id)
        .await
        .expect("status after rotation")
        .expect("active");
    assert_eq!(after_stale.last_used_at, None);

    assert!(
        store
            .live_calendar_feed_token(HASH_B)
            .await
            .expect("new hash live")
            .is_some()
    );

    // Revoke token immediately.
    assert!(
        store
            .delete_calendar_feed_token(&user_id)
            .await
            .expect("delete token")
    );
    assert!(
        !store
            .delete_calendar_feed_token(&user_id)
            .await
            .expect("second delete returns false")
    );
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_B)
            .await
            .expect("revoked hash gone"),
        None
    );

    test.teardown().await;
}

#[tokio::test]
async fn user_row_cascade_delete_and_erasure_remove_calendar_feed_tokens() {
    let test = common::setup().await;
    let store = &test.store;
    let user_cascade = common::user(store, "cascade_cal").await;
    let user_erase = common::user(store, "erase_cal").await;

    store
        .upsert_calendar_feed_token(&user_cascade, HASH_A, T0)
        .await
        .expect("insert cascade token");
    store
        .upsert_calendar_feed_token(&user_erase, HASH_B, T0)
        .await
        .expect("insert erase token");

    // Physical DELETE FROM users cascades to calendar_feed_tokens.
    common::remove_own_space(&test, &user_cascade).await;
    common::try_execute_raw(
        &test.database_connection(),
        &format!("DELETE FROM users WHERE id = '{user_cascade}'"),
    )
    .await
    .expect("delete user row");
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_A)
            .await
            .expect("cascaded token gone"),
        None
    );

    // Account erasure removes calendar_feed_tokens even though users row stays as tombstone.
    crate::account_erasure::erase(&test, &user_erase, Erasing::AtOnce, T0).await;
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_B)
            .await
            .expect("erased user token gone"),
        None
    );
    assert_eq!(
        store
            .calendar_feed_status(&user_erase)
            .await
            .expect("erased user status none"),
        None
    );

    test.teardown().await;
}

#[tokio::test]
async fn suspended_or_deactivated_user_token_is_never_live() {
    let test = common::setup().await;
    let store = &test.store;
    let user_id = common::user(store, "susp_cal").await;
    store
        .upsert_calendar_feed_token(&user_id, HASH_A, T0)
        .await
        .expect("insert token");

    // Suspend personal data processing.
    common::try_execute_raw(
        &test.database_connection(),
        &format!(
            "UPDATE users SET processing_suspended_at = {}, processing_suspended_reason = 'test' WHERE id = '{user_id}'",
            fvoci_store::testing::time_sql(T0)
        ),
    )
    .await
    .expect("suspend user");
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_A)
            .await
            .expect("suspended lookup"),
        None
    );

    // Restore processing, then mark user deleted_at.
    common::try_execute_raw(
        &test.database_connection(),
        &format!(
            "UPDATE users SET processing_suspended_at = NULL, processing_suspended_reason = NULL, deleted_at = {} WHERE id = '{user_id}'",
            fvoci_store::testing::time_sql(T0)
        ),
    )
    .await
    .expect("deactivate user");
    assert_eq!(
        store
            .live_calendar_feed_token(HASH_A)
            .await
            .expect("deactivated lookup"),
        None
    );

    test.teardown().await;
}

async fn seed_boards_and_cards(store: &fvoci_store::Store, ws_id: &str, alice: &str, bob: &str) {
    let props = vec![
        CardPropertyDefinition {
            id: "assignee".to_owned(),
            name: "Assignee".to_owned(),
            property_type: PropertyType::Person,
            options: Vec::new(),
        },
        CardPropertyDefinition {
            id: "due".to_owned(),
            name: "Due".to_owned(),
            property_type: PropertyType::Date,
            options: Vec::new(),
        },
    ];
    let mut private_board = Container {
        id: new_id(),
        workspace_id: ws_id.to_owned(),
        kind: ContainerKind::Board,
        visibility: ContainerVisibility::Private,
        title: "Secret Board".to_owned(),
        card_properties: props.clone(),
        due_date_property_id: Some("due".to_owned()),
        ..Container::default()
    };
    store
        .insert_container(&mut private_board, alice)
        .await
        .expect("private board");
    let mut open_board = Container {
        id: new_id(),
        workspace_id: ws_id.to_owned(),
        kind: ContainerKind::Board,
        visibility: ContainerVisibility::Open,
        title: "Team Board".to_owned(),
        card_properties: props,
        due_date_property_id: Some("due".to_owned()),
        ..Container::default()
    };
    store
        .insert_container(&mut open_board, alice)
        .await
        .expect("open board");

    let mut cards = vec![
        Block {
            id: new_id(),
            container_id: private_board.id.clone(),
            block_type: BlockType::Card,
            title: "Hidden Private Card".to_owned(),
            fields: json!({"properties": {"assignee": bob, "due": {"from": "2026-12-05"}}})
                .as_object()
                .expect("object")
                .clone(),
            ..Block::default()
        },
        Block {
            id: new_id(),
            container_id: open_board.id.clone(),
            block_type: BlockType::Card,
            title: "Visible Open Card".to_owned(),
            fields: json!({"properties": {"assignee": bob, "due": {"from": "2026-12-06"}}})
                .as_object()
                .expect("object")
                .clone(),
            ..Block::default()
        },
    ];
    common::insert_blocks(store, &mut cards, alice).await;
}

async fn seed_course_events(
    store: &fvoci_store::Store,
    ws_id: &str,
    alice: &str,
    bob: &str,
) -> (String, String, String, String) {
    let mut course = Container {
        id: new_id(),
        workspace_id: ws_id.to_owned(),
        kind: ContainerKind::Course,
        visibility: ContainerVisibility::Private,
        title: "Rust 101".to_owned(),
        ..Container::default()
    };
    store
        .insert_container(&mut course, alice)
        .await
        .expect("course");
    store
        .save_member(&ContainerMember {
            container_id: course.id.clone(),
            user_id: bob.to_owned(),
            role: ContainerRole::Viewer,
            synthetic: false,
            inherited_role: None,
        })
        .await
        .expect("enroll bob");
    let mut unit = vec![Block {
        id: new_id(),
        container_id: course.id.clone(),
        block_type: BlockType::Unit,
        title: "Ownership".to_owned(),
        ..Block::default()
    }];
    common::insert_blocks(store, &mut unit, alice).await;
    let meeting = store
        .create_course_meeting(
            &course.id,
            &NewCourseMeeting {
                title: "Live Session".to_owned(),
                starts_at: T0 + 86_400_000,
                location: "Room 1".to_owned(),
                unit_ids: Vec::new(),
                presenter_id: None,
                host_id: None,
                notes: String::new(),
            }
            .check_request()
            .expect("valid meeting"),
        )
        .await
        .expect("create meeting");
    let exam = store
        .create_course_exam(
            &course.id,
            &NewCourseExam {
                title: "Midterm".to_owned(),
                exam_date: Some("2026-12-10".to_owned()),
                max_score: 100.0,
                description: "Chapters 1-3".to_owned(),
            }
            .check_request()
            .expect("valid exam"),
        )
        .await
        .expect("create exam");
    let review = store
        .schedule_unit_review(
            &course.id,
            &unit[0].id,
            bob,
            &NewUnitReview {
                scheduled_date: "2026-12-08".to_owned(),
                interval_days: 3,
            },
            Some(T0),
        )
        .await
        .expect("schedule review");
    (course.id, meeting.id, exam.id, review.id)
}

#[tokio::test]
async fn workspace_feed_items_enforce_permissions_and_exclude_diaries() {
    let test = common::setup().await;
    let store = &test.store;
    let alice = common::user(store, "cal_alice").await;
    let bob = common::user(store, "cal_bob").await;
    let ws_id = common::workspace_of(store, &[&alice, &bob]).await;

    seed_boards_and_cards(store, &ws_id, &alice, &bob).await;
    let (course_id, meeting_id, exam_id, review_id) =
        seed_course_events(store, &ws_id, &alice, &bob).await;

    // Seed a real personal-space Diary + Entry, personal board card, and personal course
    // meeting/exam/review: SQL predicates (`o.kind = 'shared'`) and container-kind filters
    // must exclude all personal-space and diary items completely.
    let (own_store, own_ws_id) = common::in_own_space(&test, &bob).await;
    let diary = own_store
        .create_diary(
            crate::diaries::new_diary(&own_ws_id),
            &bob,
            DiaryMaking::Another,
        )
        .await
        .expect("create personal diary");
    crate::diaries::written(&own_store, &diary.diary.id, "2026-12-02", &bob).await;
    seed_boards_and_cards(&own_store, &own_ws_id, &bob, &bob).await;
    seed_course_events(&own_store, &own_ws_id, &bob, &bob).await;

    let window = CalendarFeedWindow {
        min_date: "2025-01-01",
        max_date: "2027-12-31",
        today_date: "2026-12-02",
        min_millis: T0 - 86_400_000,
        max_millis: T0 + 365 * 86_400_000,
        now_millis: T0,
        limit: 500,
    };
    let own_items = own_store
        .workspace_calendar_feed_items(&own_ws_id, &bob, &window)
        .await
        .expect("query own space");
    assert_eq!(own_items.cards, [], "personal-space cards excluded in SQL");
    assert_eq!(
        own_items.meetings,
        [],
        "personal-space meetings excluded in SQL"
    );
    assert_eq!(own_items.exams, [], "personal-space exams excluded in SQL");
    assert_eq!(
        own_items.reviews,
        [],
        "personal-space reviews excluded in SQL"
    );
    let items = store
        .workspace_calendar_feed_items(&ws_id, &bob, &window)
        .await
        .expect("query feed items");
    assert_eq!(items.cards.len(), 1);
    assert_eq!(items.cards[0].title, "Visible Open Card");
    assert_eq!(items.meetings.len(), 1);
    assert_eq!(items.meetings[0].meeting_id, meeting_id);
    assert_eq!(items.exams.len(), 1);
    assert_eq!(items.exams[0].exam_id, exam_id);
    assert_eq!(items.reviews.len(), 1);
    assert_eq!(items.reviews[0].review_id, review_id);

    // Revoke bob's course membership: meetings, exams, and reviews disappear immediately.
    store
        .delete_member(&course_id, &bob)
        .await
        .expect("remove bob from course");
    let after_revoke = store
        .workspace_calendar_feed_items(&ws_id, &bob, &window)
        .await
        .expect("query after revoke");
    assert_eq!(after_revoke.meetings, []);
    assert_eq!(after_revoke.exams, []);
    assert_eq!(after_revoke.reviews, []);
    assert_eq!(after_revoke.cards.len(), 1);

    // Demote bob to guest: open board card disappears immediately.
    store
        .change_workspace_role(
            &ws_id,
            &bob,
            (WorkspaceRole::Member, WorkspaceRole::Guest),
            &alice,
        )
        .await
        .expect("demote bob to guest");
    let as_guest = store
        .workspace_calendar_feed_items(&ws_id, &bob, &window)
        .await
        .expect("query as guest");
    assert_eq!(as_guest.cards, []);

    test.teardown().await;
}

fn make_due_card(board_id: &str, assignee: &str, title: String, due: &serde_json::Value) -> Block {
    Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title,
        fields: json!({"properties": {"assignee": assignee, "due": due}})
            .as_object()
            .expect("object")
            .clone(),
        ..Block::default()
    }
}

async fn insert_due_board(store: &fvoci_store::Store, ws_id: &str, owner: &str) -> String {
    let mut board = Container {
        id: new_id(),
        workspace_id: ws_id.to_owned(),
        kind: ContainerKind::Board,
        visibility: ContainerVisibility::Open,
        title: "Cap Board".to_owned(),
        card_properties: vec![
            CardPropertyDefinition {
                id: "assignee".to_owned(),
                name: "Assignee".to_owned(),
                property_type: PropertyType::Person,
                options: Vec::new(),
            },
            CardPropertyDefinition {
                id: "due".to_owned(),
                name: "Due".to_owned(),
                property_type: PropertyType::Date,
                options: Vec::new(),
            },
        ],
        due_date_property_id: Some("due".to_owned()),
        ..Container::default()
    };
    store
        .insert_container(&mut board, owner)
        .await
        .expect("insert cap board");
    board.id
}

#[tokio::test]
async fn query_cards_upcoming_first_limit_does_not_evict_tomorrow_for_500_overdue_today() {
    let test = common::setup().await;
    let store = &test.store;
    let alice = common::user(store, "cap_alice").await;
    let ws_id = common::workspace_of(store, &[&alice]).await;
    let board_id = insert_due_board(store, &ws_id, &alice).await;

    // Anchor at 2025-12-02T12:00:00Z so 500 overdue timed cards at 1-minute intervals
    // earlier on 2025-12-02 all share `due_date == "2025-12-02"` while `due_at < now`.
    let now = T0 + 12 * 60 * 60 * 1_000;
    let mut cards: Vec<Block> = (1..=500_i64)
        .map(|minute| {
            make_due_card(
                &board_id,
                &alice,
                format!("Overdue Today #{minute:03}"),
                &json!({"from": now - minute * 60_000}),
            )
        })
        .collect();
    cards.push(make_due_card(
        &board_id,
        &alice,
        "Upcoming Later Today".to_owned(),
        &json!({"from": now + 60_000}),
    ));
    cards.push(make_due_card(
        &board_id,
        &alice,
        "Upcoming All-Day Today".to_owned(),
        &json!({"from": "2025-12-02"}),
    ));
    cards.push(make_due_card(
        &board_id,
        &alice,
        "Upcoming Tomorrow".to_owned(),
        &json!({"from": "2025-12-03"}),
    ));
    for chunk in cards.chunks_mut(100) {
        common::insert_blocks(store, chunk, &alice).await;
    }

    let window = CalendarFeedWindow {
        min_date: "2025-09-01",
        max_date: "2026-12-02",
        today_date: "2025-12-02",
        min_millis: now - 90 * 86_400_000,
        max_millis: now + 365 * 86_400_000,
        now_millis: now,
        limit: 500,
    };
    let items = store
        .workspace_calendar_feed_items(&ws_id, &alice, &window)
        .await
        .expect("query capped cards");
    assert_eq!(items.cards.len(), 500);
    assert_eq!(items.cards[0].title, "Upcoming All-Day Today");
    assert_eq!(items.cards[1].title, "Upcoming Later Today");
    assert_eq!(items.cards[2].title, "Upcoming Tomorrow");
    assert_eq!(items.cards[3].title, "Overdue Today #001");
    assert!(!items.cards.iter().any(|c| c.title == "Overdue Today #500"));

    test.teardown().await;
}
