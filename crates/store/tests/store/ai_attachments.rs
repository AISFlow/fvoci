//! Store integration tests for [`Store::block_attachment_texts`]: direct body references + child `attachment` blocks, deduplication,
//! `file_refs.in_block = true` enforcement (history-only refs excluded), empty-text
//! skipping, `ContainerKinds::SHARED` diary exclusion, SQL cumulative byte budget,
//! container mismatch isolation, and cross-organization isolation.

use fvoci_model::{
    Block, BlockPatch, BlockType, Body, BodyChange, Container, ContainerKind, ContainerKinds,
    ContainerVisibility, DiaryDate, DiaryMaking, ENTRIES_PER_DIARY, FileRecord, JsonMap,
    NewDiaryEntry, new_id,
};
use fvoci_store::{BlockAttachmentText, Store, StoreError, Tenant};
use serde_json::json;

use crate::common;

const EMPTY_ATTACHMENTS: [BlockAttachmentText; 0] = [];

fn file_body(text: &str, file_ids: &[&str]) -> Body {
    let mut content = vec![json!({
        "type": "paragraph",
        "content": [{"type": "text", "text": text}],
    })];
    for file_id in file_ids {
        content.push(json!({
            "type": "file",
            "attrs": {"fileId": file_id},
        }));
    }
    Body::parse(json!({"type": "doc", "content": content}))
        .expect("valid body")
        .expect("non-empty body")
}

async fn save_file(
    store: &Store,
    org_id: &str,
    container_id: &str,
    created_at: i64,
    stored_name: &str,
    original_name: &str,
    search_text: &str,
) -> FileRecord {
    let secret = new_id().replace('-', "");
    let record = FileRecord {
        id: new_id(),
        container_id: container_id.to_owned(),
        stored_name: stored_name.to_owned(),
        created_at,
        path: format!("{org_id}/{container_id}/{secret}"),
        name: original_name.to_owned(),
        extension: ".hwpx".to_owned(),
        size: 128,
        search_text: search_text.to_owned(),
        ..FileRecord::default()
    };
    store
        .save_file_record(&record)
        .await
        .expect("file record saved");
    record
}

async fn insert_child_attachment(
    store: &Store,
    container_id: &str,
    parent_id: &str,
    user_id: &str,
    file: &FileRecord,
) -> Block {
    let mut fields = JsonMap::new();
    fields.insert("fileId".to_owned(), json!(file.stored_name));
    fields.insert("name".to_owned(), json!(file.name));
    let mut attachment = Block {
        id: new_id(),
        container_id: container_id.to_owned(),
        parent_id: parent_id.to_owned(),
        block_type: BlockType::Attachment,
        fields,
        ..Block::default()
    };
    store
        .insert_block(&mut attachment, user_id)
        .await
        .expect("child attachment inserted");
    attachment
}

async fn seed_card_attachments(
    store: &Store,
    org_id: &str,
    board_a: &Container,
    board_b: &Container,
    user_id: &str,
) -> Block {
    let first = save_file(
        store,
        org_id,
        &board_a.id,
        1_000,
        "f1.hwpx",
        "강의안.hwpx",
        "  소유권과 빌림  ",
    )
    .await;
    let second = save_file(
        store,
        org_id,
        &board_a.id,
        2_000,
        "f2.docx",
        "실습과제.docx",
        "별첨 실습 내용",
    )
    .await;
    let empty_img = save_file(
        store,
        org_id,
        &board_a.id,
        3_000,
        "img.png",
        "사진.png",
        "   \n\t ",
    )
    .await;
    let removed = save_file(
        store,
        org_id,
        &board_a.id,
        4_000,
        "old.hwp",
        "삭제된자료.hwp",
        "이력에만 남은 기밀",
    )
    .await;
    let _other_board = save_file(
        store,
        org_id,
        &board_b.id,
        5_000,
        "other.docx",
        "타보드문서.docx",
        "다른 보드 기밀",
    )
    .await;

    let mut card = Block {
        id: new_id(),
        container_id: board_a.id.clone(),
        block_type: BlockType::Card,
        title: "테스트 카드".to_owned(),
        body: Some(file_body(
            "초기 본문",
            &[
                &first.stored_name,
                &empty_img.stored_name,
                &removed.stored_name,
            ],
        )),
        ..Block::default()
    };
    store
        .insert_block(&mut card, user_id)
        .await
        .expect("card inserted");
    store
        .keep_body_version(&card.id)
        .await
        .expect("body version kept");
    store
        .patch_block(
            &card.id,
            &BlockPatch {
                body: BodyChange::Set(file_body(
                    "수정 본문",
                    &[&first.stored_name, &empty_img.stored_name],
                )),
                ..BlockPatch::default()
            },
            user_id,
        )
        .await
        .expect("card patched");
    insert_child_attachment(store, &board_a.id, &card.id, user_id, &first).await;
    insert_child_attachment(store, &board_a.id, &card.id, user_id, &second).await;
    card
}

#[tokio::test]
async fn active_block_attachments_dedup_exclude_history_empty_and_enforce_budget() {
    let test = common::setup().await;
    let store = &test.store;
    let org_id = store.tenant().org_id().expect("org id");
    let user_id = common::user(store, "ai_att_user").await;
    let workspace_id = common::workspace(store).await;
    let boards = common::create_test_boards(store, &workspace_id, &user_id, 2).await;
    let (board_a, board_b) = (&boards[0], &boards[1]);
    let card = seed_card_attachments(store, &org_id, board_a, board_b, &user_id).await;

    let found = store
        .block_attachment_texts(&board_a.id, &card.id, ContainerKinds::SHARED, 24 * 1024)
        .await
        .expect("active attachments");
    assert_eq!(
        found,
        vec![
            BlockAttachmentText {
                original_name: "강의안.hwpx".to_owned(),
                search_text: "소유권과 빌림".to_owned(),
                truncated: false,
            },
            BlockAttachmentText {
                original_name: "실습과제.docx".to_owned(),
                search_text: "별첨 실습 내용".to_owned(),
                truncated: false,
            },
        ]
    );
    let debug = format!("{found:?}");
    assert!(!debug.contains("강의안.hwpx"), "{debug}");
    assert!(!debug.contains("소유권과 빌림"), "{debug}");

    let wrong_container = store
        .block_attachment_texts(&board_b.id, &card.id, ContainerKinds::SHARED, 24 * 1024)
        .await
        .expect("wrong container empty");
    assert_eq!(wrong_container, EMPTY_ATTACHMENTS);

    let tight = store
        .block_attachment_texts(&board_a.id, &card.id, ContainerKinds::SHARED, 10)
        .await
        .expect("budgeted attachments");
    assert_eq!(tight.len(), 1, "second file past cumulative budget skipped");
    assert_eq!(tight[0].original_name, "강의안.hwpx");
    assert!(
        tight[0].search_text.len() <= 10,
        "{}",
        tight[0].search_text.len()
    );
    assert!(tight[0].truncated);

    let zero = store
        .block_attachment_texts(&board_a.id, &card.id, ContainerKinds::SHARED, 0)
        .await
        .expect("zero budget empty");
    assert_eq!(zero, EMPTY_ATTACHMENTS);
}

#[tokio::test]
async fn shared_container_kinds_never_read_diary_attachment_texts() {
    let test = common::setup().await;
    let user_id = common::user(&test.store, "ai_diary_user").await;
    let (own, own_ws) = common::in_own_space(&test, &user_id).await;
    let own_org = own.tenant().org_id().expect("personal org id");

    let diary_input = Container {
        id: new_id(),
        workspace_id: own_ws,
        kind: ContainerKind::Diary,
        visibility: ContainerVisibility::Private,
        title: "내 일기".to_owned(),
        ..Container::default()
    };
    let diary = own
        .create_diary(diary_input, &user_id, DiaryMaking::Another)
        .await
        .expect("diary created")
        .diary;
    let diary_file = save_file(
        &own,
        &own_org,
        &diary.id,
        6_000,
        "secret.hwpx",
        "일기첨부.hwpx",
        "절대 외부 전송 금지 일기 첨부",
    )
    .await;
    let date: DiaryDate = "2026-12-02".parse().expect("diary date");
    let entry = own
        .create_diary_entry(
            &diary.id,
            date,
            NewDiaryEntry {
                date: "2026-12-02".to_owned(),
                mood: None,
                weather: String::new(),
                place: String::new(),
            },
            ENTRIES_PER_DIARY,
            &user_id,
        )
        .await
        .expect("entry created")
        .entry;
    own.patch_block(
        &entry.id,
        &BlockPatch {
            body: BodyChange::Set(file_body("오늘의 비밀", &[&diary_file.stored_name])),
            ..BlockPatch::default()
        },
        &user_id,
    )
    .await
    .expect("entry patched with attachment");

    let shared_diary = own
        .block_attachment_texts(&diary.id, &entry.id, ContainerKinds::SHARED, 24 * 1024)
        .await
        .expect("shared query on diary");
    assert_eq!(shared_diary, EMPTY_ATTACHMENTS);
}

#[tokio::test]
async fn cross_organization_and_unscoped_handles_cannot_read_block_attachment_texts() {
    let test = common::setup().await;
    let unset = test.scoped(Tenant::Unset);
    let ours = &test.store;
    let our_org = ours.tenant().org_id().expect("our org id");
    let user_id = common::user(ours, "cross_org_ai_user").await;
    let our_ws = common::workspace(ours).await;
    let our_board = common::create_test_boards(ours, &our_ws, &user_id, 1)
        .await
        .remove(0);

    let (theirs, their_ws) = {
        let (other_org, other_ws) = common::organization(&unset, "other-org").await;
        (test.for_org(&other_org).expect("other org store"), other_ws)
    };
    let their_board = common::create_test_boards(&theirs, &their_ws, &user_id, 1)
        .await
        .remove(0);

    let our_file = save_file(
        ours,
        &our_org,
        &our_board.id,
        1_000,
        "ours.docx",
        "우리조직문서.docx",
        "우리 조직 기밀 텍스트",
    )
    .await;
    let mut our_card = Block {
        id: new_id(),
        container_id: our_board.id.clone(),
        block_type: BlockType::Card,
        title: "우리 카드".to_owned(),
        body: Some(file_body("본문", &[&our_file.stored_name])),
        ..Block::default()
    };
    ours.insert_block(&mut our_card, &user_id)
        .await
        .expect("our card inserted");

    let own = ours
        .block_attachment_texts(
            &our_board.id,
            &our_card.id,
            ContainerKinds::SHARED,
            24 * 1024,
        )
        .await
        .expect("own read");
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].original_name, "우리조직문서.docx");

    let cross_same_ids = theirs
        .block_attachment_texts(
            &our_board.id,
            &our_card.id,
            ContainerKinds::SHARED,
            24 * 1024,
        )
        .await
        .expect("cross org read");
    assert_eq!(cross_same_ids, EMPTY_ATTACHMENTS);

    let cross_swapped = theirs
        .block_attachment_texts(
            &their_board.id,
            &our_card.id,
            ContainerKinds::SHARED,
            24 * 1024,
        )
        .await
        .expect("swapped container read");
    assert_eq!(cross_swapped, EMPTY_ATTACHMENTS);

    let err = unset
        .block_attachment_texts(
            &our_board.id,
            &our_card.id,
            ContainerKinds::SHARED,
            24 * 1024,
        )
        .await
        .expect_err("unscoped handle rejected");
    assert!(matches!(err, StoreError::NoOrganization), "{err:?}");
}

#[tokio::test]
async fn byte_budget_slices_multibyte_hangul_within_exact_utf8_ceiling() {
    let test = common::setup().await;
    let store = &test.store;
    let org_id = store.tenant().org_id().expect("org id");
    let user_id = common::user(store, "ai_hangul_budget_user").await;
    let workspace_id = common::workspace(store).await;
    let boards = common::create_test_boards(store, &workspace_id, &user_id, 1).await;
    let board = &boards[0];

    let hangul_text = "가".repeat(20_000);
    assert_eq!(hangul_text.len(), 60_000);
    let large = save_file(
        store,
        &org_id,
        &board.id,
        1_000,
        "hangul.hwpx",
        "대용량강의안.hwpx",
        &hangul_text,
    )
    .await;
    let second = save_file(
        store,
        &org_id,
        &board.id,
        2_000,
        "after.docx",
        "뒤첨부.docx",
        "두번째 문서 본문",
    )
    .await;
    let mut card = Block {
        id: new_id(),
        container_id: board.id.clone(),
        block_type: BlockType::Card,
        title: "한글 대용량".to_owned(),
        body: Some(file_body(
            "본문",
            &[&large.stored_name, &second.stored_name],
        )),
        ..Block::default()
    };
    store
        .insert_block(&mut card, &user_id)
        .await
        .expect("card inserted");

    let budget = 24_577;
    let found = store
        .block_attachment_texts(&board.id, &card.id, ContainerKinds::SHARED, budget)
        .await
        .expect("byte-capped hangul attachments");
    assert_eq!(found.len(), 1, "second file omitted once byte budget met");
    assert_eq!(found[0].original_name, "대용량강의안.hwpx");
    assert!(found[0].truncated);
    let total_returned_bytes: usize = found.iter().map(|item| item.search_text.len()).sum();
    assert!(
        total_returned_bytes <= budget,
        "returned {total_returned_bytes} bytes past {budget}"
    );
    // 24_577 = 8_192 * 3 + 1 -> drops the 1 partial trailing byte -> 24_576 valid UTF-8 bytes.
    assert_eq!(total_returned_bytes, 24_576);
    assert!(found[0].search_text.chars().all(|ch| ch == '가'));
    let debug = format!("{found:?}");
    assert!(!debug.contains("대용량강의안"), "{debug}");
    assert!(!debug.contains('가'), "{debug}");
}
