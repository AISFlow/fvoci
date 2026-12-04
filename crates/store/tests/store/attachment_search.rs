//! Integration tests for attachment `search_text`, `file_refs.in_block` GC/search
//! separation, version-update `search_outbox` enqueueing, and DB `search_text` matching.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use fvoci_model::{
    Block, BlockPatch, BlockType, Body, BodyChange, Container, ContainerKind, ContainerVisibility,
    DuplicateAs, FileRecord, JsonMap, new_id,
};
use fvoci_store::{
    CopyChanges, CopyTitles, RestoredCopy, SearchDocument, SearchTarget, Store, Tenant, TextFound,
    TextSearch, VersionAdded, VersionRestored, VersionSearchText,
};
use serde_json::json;

use crate::common;

const EMPTY_IDS: [String; 0] = [];
const EMPTY_DOCS: [SearchDocument; 0] = [];
const EMPTY_CHANGES: [(SearchTarget, String); 0] = [];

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

fn plain_body(text: &str) -> Body {
    Body::parse(json!({
        "type": "doc",
        "content": [{"type": "paragraph", "content": [{"type": "text", "text": text}]}]
    }))
    .expect("valid body")
    .expect("non-empty body")
}

async fn save_doc_file(
    store: &Store,
    org_id: &str,
    container_id: &str,
    stored_name: &str,
    original_name: &str,
    extension: &str,
    search_text: &str,
) -> FileRecord {
    let secret = new_id().replace('-', "");
    let record = FileRecord {
        id: new_id(),
        container_id: container_id.to_owned(),
        stored_name: stored_name.to_owned(),
        created_at: 1_000,
        path: format!("{org_id}/{container_id}/{secret}"),
        name: original_name.to_owned(),
        extension: extension.to_owned(),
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

async fn insert_card_with_files(
    store: &Store,
    board_id: &str,
    user_id: &str,
    title: &str,
    body_text: &str,
    file_ids: &[&str],
) -> Block {
    let mut card = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title: title.to_owned(),
        body: Some(file_body(body_text, file_ids)),
        ..Block::default()
    };
    store
        .insert_block(&mut card, user_id)
        .await
        .expect("card inserted");
    card
}

async fn insert_sidebar_attachment(
    store: &Store,
    board_id: &str,
    card_id: &str,
    user_id: &str,
    file: &FileRecord,
) -> Block {
    let mut fields = JsonMap::new();
    fields.insert("fileId".to_owned(), json!(file.stored_name));
    fields.insert("name".to_owned(), json!(file.name));
    let mut attachment = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        parent_id: card_id.to_owned(),
        block_type: BlockType::Attachment,
        fields,
        ..Block::default()
    };
    store
        .insert_block(&mut attachment, user_id)
        .await
        .expect("attachment inserted");
    attachment
}

async fn run_text_search_in(
    store: &Store,
    workspace_id: &str,
    containers: Option<&[String]>,
    words: &[&str],
) -> Vec<String> {
    let owned: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
    let begun = AtomicBool::new(false);
    let found = store
        .search_text(
            &TextSearch {
                workspace_id,
                containers,
                kind: None,
                words: &owned,
                begun: &begun,
            },
            0,
            50,
            Instant::now() + Duration::from_secs(10),
        )
        .await
        .expect("search_text succeeds");
    match found {
        TextFound::Ids(ids) => ids,
        TextFound::OutOfTime => panic!("search_text timed out"),
    }
}

async fn run_text_search(store: &Store, workspace_id: &str, words: &[&str]) -> Vec<String> {
    run_text_search_in(store, workspace_id, None, words).await
}

async fn settle_outbox(store: &Store) -> Vec<(SearchTarget, String)> {
    let changes = store
        .due_search_changes(i64::MAX, 1_000)
        .await
        .expect("due changes");
    let mut listed = Vec::with_capacity(changes.len());
    for change in changes {
        listed.push((change.target, change.id.clone()));
        assert!(
            store
                .settle_search_change(&change)
                .await
                .expect("settle change"),
            "change should settle: {change:?}"
        );
    }
    listed.sort_by(|a, b| a.1.cmp(&b.1));
    listed
}

async fn setup_board_and_files(
    store: &Store,
    username: &str,
) -> (
    String,
    String,
    String,
    Container,
    FileRecord,
    FileRecord,
    FileRecord,
) {
    let org_id = store.tenant().org_id().expect("org id");
    let user_id = common::user(store, username).await;
    let workspace_id = common::workspace(store).await;
    let board = common::create_test_boards(store, &workspace_id, &user_id, 1)
        .await
        .remove(0);
    let hwpx = save_doc_file(
        store,
        &org_id,
        &board.id,
        "doc1.hwpx",
        "계약서.hwpx",
        ".hwpx",
        "초판본문 계약특약조항",
    )
    .await;
    let pdf = save_doc_file(
        store,
        &org_id,
        &board.id,
        "budget.pdf",
        "연간예산안.pdf",
        ".pdf",
        "",
    )
    .await;
    let side_hwp = save_doc_file(
        store,
        &org_id,
        &board.id,
        "side.hwp",
        "별첨규정.hwp",
        ".hwp",
        "별첨초판문구",
    )
    .await;
    (org_id, user_id, workspace_id, board, hwpx, pdf, side_hwp)
}

async fn assert_finds_card(store: &Store, workspace_id: &str, words: &[&str], card_id: &str) {
    assert_eq!(
        run_text_search(store, workspace_id, words).await,
        [card_id],
        "expected {card_id} for {words:?}"
    );
}

async fn assert_outbox_block(store: &Store, block_id: &str) {
    assert_eq!(
        settle_outbox(store).await,
        [(SearchTarget::Block, block_id.to_owned())],
        "expected outbox entry for {block_id}"
    );
}

async fn promote_version(
    store: &Store,
    org_id: &str,
    target: &FileRecord,
    base: i64,
    search_text: &str,
    user_id: &str,
) {
    let upload_name = format!("v{}_{}", base + 1, target.stored_name);
    let next = save_doc_file(
        store,
        org_id,
        &target.container_id,
        &upload_name,
        &upload_name,
        &target.extension,
        search_text,
    )
    .await;
    let added = store
        .add_file_version(
            &target.container_id,
            &target.stored_name,
            base,
            &next.stored_name,
            user_id,
        )
        .await
        .expect("add_file_version");
    assert!(matches!(added, VersionAdded::Written(_)), "{added:?}");
}

#[tokio::test]
async fn attachment_search_indexes_documents_and_enqueues_outbox_on_version_changes() {
    let test = common::setup().await;
    let store = &test.store;
    store.keep_search_outbox();
    let (org_id, user_id, workspace_id, board, hwpx, pdf, side_hwp) =
        setup_board_and_files(store, "attsearch").await;

    let card = insert_card_with_files(
        store,
        &board.id,
        &user_id,
        "프로젝트 카드",
        "카드 기본 본문",
        &[&hwpx.stored_name, &pdf.stored_name],
    )
    .await;
    insert_sidebar_attachment(store, &board.id, &card.id, &user_id, &side_hwp).await;

    let docs = store
        .search_documents(&[card.id.as_str()])
        .await
        .expect("search_documents");
    assert_eq!(docs.len(), 1, "one card document");
    assert_eq!(docs[0].body_text(), "카드 기본 본문");
    assert_eq!(docs[0].attachments.len(), 3, "three active attachments");
    assert!(docs[0].text.contains("[계약서.hwpx] 초판본문 계약특약조항"));
    assert!(docs[0].text.contains("[연간예산안.pdf]"));
    assert!(docs[0].text.contains("[별첨규정.hwp] 별첨초판문구"));

    assert_finds_card(store, &workspace_id, &["계약특약조항"], &card.id).await;
    assert_finds_card(store, &workspace_id, &["연간예산안"], &card.id).await;
    assert_finds_card(store, &workspace_id, &["별첨초판문구"], &card.id).await;
    assert_finds_card(
        store,
        &workspace_id,
        &["프로젝트", "계약특약조항"],
        &card.id,
    )
    .await;
    settle_outbox(store).await;

    // New version of body `.hwpx` updates search_text and enqueues referencing card.
    promote_version(store, &org_id, &hwpx, 1, "개정판신규특약", &user_id).await;
    assert_outbox_block(store, &card.id).await;
    assert_finds_card(store, &workspace_id, &["개정판신규특약"], &card.id).await;
    assert_eq!(
        run_text_search(store, &workspace_id, &["계약특약조항"]).await,
        EMPTY_IDS
    );

    // New version of child sidebar `.hwp` also enqueues parent card.
    promote_version(store, &org_id, &side_hwp, 1, "별첨개정문구", &user_id).await;
    assert_outbox_block(store, &card.id).await;
    assert_finds_card(store, &workspace_id, &["별첨개정문구"], &card.id).await;

    // Restoring v1 updates search_text and enqueues parent card again.
    let restored_path = format!("{org_id}/{}/restoredsecret1", board.id);
    store
        .mark_writing(&restored_path, 2_000)
        .await
        .expect("mark_writing");
    let restored = store
        .restore_file_version(
            &board.id,
            &hwpx.stored_name,
            2,
            RestoredCopy {
                from: 1,
                path: &restored_path,
                by: &user_id,
                search_text: Some(VersionSearchText {
                    text: "복원된초판특약",
                    truncated: false,
                }),
            },
        )
        .await
        .expect("restore_file_version");
    assert!(
        matches!(restored, VersionRestored::Written(_)),
        "{restored:?}"
    );
    assert_outbox_block(store, &card.id).await;
    assert_finds_card(store, &workspace_id, &["복원된초판특약"], &card.id).await;

    test.teardown().await;
}

#[tokio::test]
async fn attachment_in_block_separation_keeps_gc_protection_while_excluding_from_search() {
    let test = common::setup().await;
    let store = &test.store;
    store.keep_search_outbox();
    let (org_id, user_id, workspace_id, board, hwpx, _, side_hwp) =
        setup_board_and_files(store, "inblock").await;

    let card = insert_card_with_files(
        store,
        &board.id,
        &user_id,
        "본문 카드",
        "카드 본문",
        &[&hwpx.stored_name],
    )
    .await;
    let attachment =
        insert_sidebar_attachment(store, &board.id, &card.id, &user_id, &side_hwp).await;

    // Snapshot a body_version while the card shows `hwpx`, then remove `hwpx` from body.
    store
        .keep_body_version(&card.id)
        .await
        .expect("body version kept");
    store
        .patch_block(
            &card.id,
            &BlockPatch {
                body: BodyChange::Set(plain_body("첨부 제거 후 본문")),
                ..BlockPatch::default()
            },
            &user_id,
        )
        .await
        .expect("card body cleared");
    settle_outbox(store).await;

    // Removed attachment vanishes from both DB search and SearchDocument while
    // `in_block = false` protects it from GC.
    assert_eq!(
        run_text_search(store, &workspace_id, &["계약특약조항"]).await,
        EMPTY_IDS
    );
    assert_eq!(
        run_text_search(store, &workspace_id, &["계약서"]).await,
        EMPTY_IDS
    );
    let docs_after_remove = store
        .search_documents(&[card.id.as_str()])
        .await
        .expect("search_documents after body removal");
    assert_eq!(docs_after_remove.len(), 1);
    assert!(
        !docs_after_remove[0].text.contains("계약특약조항")
            && !docs_after_remove[0].text.contains("계약서.hwpx"),
        "removed body attachment must be excluded from SearchDocument: {:?}",
        docs_after_remove[0].text
    );
    assert_eq!(
        docs_after_remove[0].attachments.len(),
        1,
        "only live sidebar attachment remains: {:?}",
        docs_after_remove[0].attachments
    );
    let collected = store
        .collect_unreferenced_files(i64::MAX)
        .await
        .expect("collect unreferenced");
    assert!(
        !collected.iter().any(|f| f.stored_name == hwpx.stored_name),
        "body_versions history ref (`in_block = false`) must still protect file from GC"
    );
    assert!(
        store
            .get_file_record(&board.id, &hwpx.stored_name)
            .await
            .is_ok()
    );

    // Updating a history-only (`in_block = false`) file must not enqueue the card.
    promote_version(store, &org_id, &hwpx, 1, "과거버전갱신", &user_id).await;
    assert_eq!(settle_outbox(store).await, EMPTY_CHANGES);

    // Trashing & restoring the child sidebar attachment notifies parent card and updates search.
    store
        .delete_block(&attachment.id, &user_id)
        .await
        .expect("attachment trashed");
    assert_outbox_block(store, &card.id).await;
    assert_eq!(
        run_text_search(store, &workspace_id, &["별첨초판문구"]).await,
        EMPTY_IDS
    );

    store
        .undelete_block(&attachment.id, &user_id)
        .await
        .expect("attachment restored");
    assert_outbox_block(store, &card.id).await;
    assert_finds_card(store, &workspace_id, &["별첨초판문구"], &card.id).await;

    test.teardown().await;
}

async fn seed_second_org_attachment_card(store: &Store) -> (Store, String, String) {
    let user_b = common::user(&store.scoped(Tenant::Unset), "iso_b").await;
    let started_b = store
        .system()
        .start_organization(&user_b, "Org B", 10)
        .await
        .expect("org b");
    let store_b = store.for_org(&started_b.org_id).expect("store b");
    let mut board_b = Container {
        id: new_id(),
        workspace_id: started_b.workspace_id.clone(),
        kind: ContainerKind::Board,
        title: "Board B".to_owned(),
        visibility: ContainerVisibility::Open,
        ..Container::default()
    };
    store_b
        .insert_container(&mut board_b, &user_b)
        .await
        .expect("board b");
    let file_b = save_doc_file(
        &store_b,
        &started_b.org_id,
        &board_b.id,
        "secret_b.hwpx",
        "타조직문서.hwpx",
        ".hwpx",
        "타조직비밀키워드",
    )
    .await;
    let card_b = insert_card_with_files(
        &store_b,
        &board_b.id,
        &user_b,
        "Org B Card",
        "B body",
        &[&file_b.stored_name],
    )
    .await;
    (store_b, started_b.workspace_id, card_b.id)
}

#[tokio::test]
async fn attachment_search_enforces_template_and_organization_isolation() {
    let test = common::setup().await;
    let store = &test.store;
    let org_a = store.tenant().org_id().expect("org a");
    let user_a = common::user(store, "iso_a").await;
    let ws_a = common::workspace(store).await;
    let board_a = common::create_test_boards(store, &ws_a, &user_a, 1)
        .await
        .remove(0);

    let tpl_file = save_doc_file(
        store,
        &org_a,
        &board_a.id,
        "tpl.hwpx",
        "템플릿문서.hwpx",
        ".hwpx",
        "템플릿전용키워드",
    )
    .await;
    let mut tpl_fields = JsonMap::new();
    tpl_fields.insert("isTemplate".to_owned(), json!(true));
    let mut tpl_card = Block {
        id: new_id(),
        container_id: board_a.id.clone(),
        block_type: BlockType::Card,
        title: "템플릿 카드".to_owned(),
        fields: tpl_fields,
        body: Some(file_body("본문", &[&tpl_file.stored_name])),
        ..Block::default()
    };
    store
        .insert_block(&mut tpl_card, &user_a)
        .await
        .expect("template card inserted");
    assert_eq!(
        run_text_search(store, &ws_a, &["템플릿전용키워드"]).await,
        EMPTY_IDS
    );
    assert_eq!(
        store
            .search_documents(&[tpl_card.id.as_str()])
            .await
            .expect("docs"),
        EMPTY_DOCS
    );

    let (store_b, ws_b, card_b_id) = seed_second_org_attachment_card(store).await;
    assert_finds_card(&store_b, &ws_b, &["타조직비밀키워드"], &card_b_id).await;
    assert_eq!(
        run_text_search(store, &ws_a, &["타조직비밀키워드"]).await,
        EMPTY_IDS
    );
    assert_eq!(
        run_text_search(store, &ws_b, &["타조직비밀키워드"]).await,
        EMPTY_IDS
    );
    assert_eq!(
        store
            .search_documents(&[card_b_id.as_str()])
            .await
            .expect("cross-org search_documents"),
        EMPTY_DOCS
    );

    test.teardown().await;
}

/// Two containers inside the same organization sharing the same `files.name` (`stored_name`)
/// must never bleed attachment `search_text` across containers in `search_text` or
/// `search_documents` (closing mutation gap `M2a`).
#[tokio::test]
async fn cross_container_same_stored_name_is_isolated_in_search_and_documents() {
    let test = common::setup().await;
    let store = &test.store;
    let org_id = store.tenant().org_id().expect("org id");
    let user_id = common::user(store, "same_stored_name").await;
    let ws_id = common::workspace(store).await;
    let mut boards = common::create_test_boards(store, &ws_id, &user_id, 2).await;
    let board_1 = boards.remove(0);
    let board_2 = boards.remove(0);

    let f1_body = save_doc_file(
        store,
        &org_id,
        &board_1.id,
        "shared_body.hwpx",
        "보드1본문.hwpx",
        ".hwpx",
        "보드1본문독점키워드",
    )
    .await;
    let f2_body = save_doc_file(
        store,
        &org_id,
        &board_2.id,
        "shared_body.hwpx",
        "보드2본문.hwpx",
        ".hwpx",
        "보드2본문타보드비밀",
    )
    .await;
    let f1_side = save_doc_file(
        store,
        &org_id,
        &board_1.id,
        "shared_side.hwp",
        "보드1별첨.hwp",
        ".hwp",
        "보드1별첨독점키워드",
    )
    .await;
    let f2_side = save_doc_file(
        store,
        &org_id,
        &board_2.id,
        "shared_side.hwp",
        "보드2별첨.hwp",
        ".hwp",
        "보드2별첨타보드비밀",
    )
    .await;

    let card_1 = insert_card_with_files(
        store,
        &board_1.id,
        &user_id,
        "보드1 카드",
        "개요",
        &[&f1_body.stored_name],
    )
    .await;
    insert_sidebar_attachment(store, &board_1.id, &card_1.id, &user_id, &f1_side).await;
    let card_2 = insert_card_with_files(
        store,
        &board_2.id,
        &user_id,
        "보드2 카드",
        "개요",
        &[&f2_body.stored_name],
    )
    .await;
    insert_sidebar_attachment(store, &board_2.id, &card_2.id, &user_id, &f2_side).await;

    let only_board_1 = std::slice::from_ref(&board_1.id);
    assert_eq!(
        run_text_search_in(store, &ws_id, Some(only_board_1), &["보드2본문타보드비밀"]).await,
        EMPTY_IDS,
        "direct ref join must scope files by container_id"
    );
    assert_eq!(
        run_text_search_in(store, &ws_id, Some(only_board_1), &["보드2별첨타보드비밀"]).await,
        EMPTY_IDS,
        "child attachment join must scope files by container_id"
    );
    assert_eq!(
        run_text_search_in(store, &ws_id, Some(only_board_1), &["보드1본문독점키워드"]).await,
        [card_1.id.as_str()]
    );
    assert_eq!(
        run_text_search_in(store, &ws_id, Some(only_board_1), &["보드1별첨독점키워드"]).await,
        [card_1.id.as_str()]
    );

    let docs_1 = store
        .search_documents(&[card_1.id.as_str()])
        .await
        .expect("search_documents card_1");
    assert_eq!(docs_1.len(), 1);
    assert!(docs_1[0].text.contains("보드1본문독점키워드"));
    assert!(docs_1[0].text.contains("보드1별첨독점키워드"));
    assert!(
        !docs_1[0].text.contains("보드2본문타보드비밀")
            && !docs_1[0].text.contains("보드2별첨타보드비밀"),
        "search_documents must not leak same-stored-name files from another container"
    );

    test.teardown().await;
}

/// Container trash/restore (`delete_container` / `undelete_container`) and container
/// duplication preserve `files.search_text` and keep attachments searchable.
#[tokio::test]
async fn container_trash_restore_and_copy_preserve_attachment_search_text() {
    let test = common::setup().await;
    let store = &test.store;
    let (org_id, user_id, ws_id, board, hwpx, _, _) =
        setup_board_and_files(store, "container_lifecycle").await;
    common::works_in(store, &ws_id, &user_id).await;
    let card = insert_card_with_files(
        store,
        &board.id,
        &user_id,
        "라이프사이클 카드",
        "개요",
        &[&hwpx.stored_name],
    )
    .await;

    store
        .delete_container(&board.id, &user_id)
        .await
        .expect("delete_container");
    assert_eq!(
        run_text_search(store, &ws_id, &["계약특약조항"]).await,
        EMPTY_IDS
    );
    store
        .undelete_container(&board.id, &user_id)
        .await
        .expect("undelete_container");
    let restored_file = store
        .get_file_record(&board.id, &hwpx.stored_name)
        .await
        .expect("restored file record");
    assert_eq!(restored_file.search_text, "초판본문 계약특약조항");
    assert_finds_card(store, &ws_id, &["계약특약조항"], &card.id).await;

    let (copied, _) = store
        .duplicate_container(
            &board.id,
            &user_id,
            None,
            DuplicateAs::Copy,
            &CopyTitles {
                copy_of: |title| format!("Copy of {title}"),
                new_template: "New template",
            },
            CopyChanges::default(),
        )
        .await
        .expect("duplicate_container");
    let copied_board_id = &copied.containers[0].id;
    let copied_card = copied
        .blocks
        .iter()
        .find(|b| b.block_type == BlockType::Card)
        .expect("copied card");
    let copied_file = FileRecord {
        id: new_id(),
        container_id: copied_board_id.clone(),
        path: format!("{org_id}/{copied_board_id}/copiedsecret1"),
        ..restored_file
    };
    store
        .save_file_record(&copied_file)
        .await
        .expect("copied file record saved");
    let copied_docs = store
        .search_documents(&[copied_card.id.as_str()])
        .await
        .expect("search_documents copied card");
    assert_eq!(copied_docs.len(), 1);
    assert!(copied_docs[0].text.contains("계약특약조항"));

    test.teardown().await;
}

async fn save_timed_file(
    store: &Store,
    org_id: &str,
    board_id: &str,
    stored_name: &str,
    original_name: &str,
    created_at: i64,
    payload: String,
) -> String {
    let record = FileRecord {
        id: new_id(),
        container_id: board_id.to_owned(),
        stored_name: stored_name.to_owned(),
        created_at,
        path: format!("{org_id}/{board_id}/{stored_name}"),
        name: original_name.to_owned(),
        extension: ".hwpx".to_owned(),
        size: 1024,
        search_text: payload,
        ..FileRecord::default()
    };
    store
        .save_file_record(&record)
        .await
        .expect("timed file saved");
    record.stored_name
}

/// `search_documents` streams and caps attachment `search_text` per parent at 1 MiB
/// (`MAX_DOC_ATTACHMENT_TEXT_BYTES`) while always preserving every `[filename]` entry
/// and cutting boundary multi-byte UTF-8 text cleanly on a character boundary.
#[tokio::test]
async fn search_documents_bounds_attachment_text_per_parent_and_keeps_all_filenames() {
    const ONE_MIB: usize = 1024 * 1024;
    let test = common::setup().await;
    let store = &test.store;
    let org_id = store.tenant().org_id().expect("org id");
    let user_id = common::user(store, "doc_budget").await;
    let ws_id = common::workspace(store).await;
    let board = common::create_test_boards(store, &ws_id, &user_id, 1)
        .await
        .remove(0);

    // Card 1: 12 distinct 128 KiB attachments (1.5 MiB raw > 1 MiB budget).
    let mut stored_names = Vec::with_capacity(12);
    for idx in 0..12_usize {
        let prefix = format!("MARK{idx:02}_");
        let payload = format!("{prefix}{}", "x".repeat(128 * 1024 - prefix.len()));
        stored_names.push(
            save_timed_file(
                store,
                &org_id,
                &board.id,
                &format!("b1_f{idx:02}.hwpx"),
                &format!("문서_{idx:02}.hwpx"),
                10_000 + i64::try_from(idx).expect("idx fits"),
                payload,
            )
            .await,
        );
    }
    let name_refs: Vec<&str> = stored_names.iter().map(String::as_str).collect();
    let card_1 =
        insert_card_with_files(store, &board.id, &user_id, "대용량카드", "개요", &name_refs).await;

    // Card 2: boundary multi-byte UTF-8 truncation (1_048_500 ASCII + 100 Hangul chars + tail).
    let card_2_files = [
        (
            "b2_head.hwpx",
            "머리.hwpx",
            20_000,
            "a".repeat(ONE_MIB - 76),
        ),
        ("b2_mid.hwpx", "경계.hwpx", 20_001, "한".repeat(100)),
        (
            "b2_tail.hwpx",
            "꼬리.hwpx",
            20_002,
            "초과꼬리텍스트".to_owned(),
        ),
    ];
    for (stored, orig, ts, payload) in card_2_files {
        save_timed_file(store, &org_id, &board.id, stored, orig, ts, payload).await;
    }
    let card_2 = insert_card_with_files(
        store,
        &board.id,
        &user_id,
        "경계카드",
        "개요",
        &["b2_head.hwpx", "b2_mid.hwpx", "b2_tail.hwpx"],
    )
    .await;

    let docs = store
        .search_documents(&[card_1.id.as_str(), card_2.id.as_str()])
        .await
        .expect("search_documents bounded");
    let doc_1 = docs.iter().find(|d| d.id == card_1.id).expect("doc_1");
    assert_eq!(doc_1.attachments.len(), 12, "all 12 filenames preserved");
    let total_extracted_1: usize = doc_1
        .attachments
        .iter()
        .map(|att| att.end - att.content_start)
        .sum();
    assert_eq!(total_extracted_1, ONE_MIB, "exact 1 MiB text budget");
    for idx in 0..8_usize {
        assert!(doc_1.text.contains(&format!("MARK{idx:02}_")));
    }
    for idx in 8..12_usize {
        assert!(doc_1.text.contains(&format!("[문서_{idx:02}.hwpx]")));
        assert!(!doc_1.text.contains(&format!("MARK{idx:02}_")));
        assert_eq!(
            doc_1.attachments[idx].content_start,
            doc_1.attachments[idx].end
        );
    }

    let doc_2 = docs.iter().find(|d| d.id == card_2.id).expect("doc_2");
    assert_eq!(doc_2.attachments.len(), 3, "all 3 filenames preserved");
    assert_eq!(
        doc_2.attachments[1].end - doc_2.attachments[1].content_start,
        (76 / 3) * 3,
        "UTF-8 3-byte Hangul cut cleanly at char boundary"
    );
    assert!(doc_2.text.contains("[꼬리.hwpx]"));
    assert!(!doc_2.text.contains("초과꼬리텍스트"));
    assert_eq!(doc_2.attachments[2].content_start, doc_2.attachments[2].end);

    test.teardown().await;
}

struct VersionFixture {
    test: common::TestStore,
    org_id: String,
    user_id: String,
    board_id: String,
}

impl VersionFixture {
    async fn new(username: &str) -> Self {
        let test = common::setup().await;
        let store = &test.store;
        let org_id = store.tenant().org_id().expect("org id");
        let user_id = common::user(store, username).await;
        let ws_id = common::workspace(store).await;
        let board = common::create_test_boards(store, &ws_id, &user_id, 1)
            .await
            .remove(0);
        Self {
            test,
            org_id,
            user_id,
            board_id: board.id,
        }
    }

    async fn save_hwpx(&self, stored: &str, name: &str, text: &str) -> String {
        save_doc_file(
            &self.test.store,
            &self.org_id,
            &self.board_id,
            stored,
            name,
            ".hwpx",
            text,
        )
        .await
        .stored_name
    }

    async fn add_version(&self, base: &str, expected: i64, stored: &str, text: &str) -> String {
        let upload = self.save_hwpx(stored, stored, text).await;
        let added = self
            .test
            .store
            .add_file_version(&self.board_id, base, expected, &upload, &self.user_id)
            .await
            .expect("add version");
        match added {
            VersionAdded::Written(v) => {
                assert_eq!(v.version, expected + 1, "version should increment");
                v.path
            }
            other => panic!("expected version written, got {other:?}"),
        }
    }
}

/// `file_versions.search_text` preserves each version's plain text across v1, v2, and restore.
#[tokio::test]
async fn file_versions_preserve_search_text_across_add_and_restore() {
    let fx = VersionFixture::new("ver_diff_user").await;
    let store = &fx.test.store;
    let v1_name = fx
        .save_hwpx("contract.hwpx", "계약서.hwpx", "제1조 목적\n초판 조항")
        .await;

    let only_v1 = store
        .file_version_pair(&fx.board_id, &v1_name, 1, 1)
        .await
        .expect("v1 pair succeeds");
    assert_eq!(only_v1.extension, ".hwpx");
    assert_eq!(
        only_v1.from.search_text.as_deref(),
        Some("제1조 목적\n초판 조항")
    );
    assert_eq!(
        only_v1.to.search_text.as_deref(),
        Some("제1조 목적\n초판 조항")
    );
    assert!(!only_v1.from.search_text_truncated);
    assert!(
        store
            .file_version_pair(&fx.board_id, &v1_name, 1, 2)
            .await
            .expect_err("missing v2")
            .is_not_found()
    );
    assert!(
        store
            .file_version_pair(&fx.board_id, &v1_name, 0, 1)
            .await
            .expect_err("non-positive version")
            .is_not_found()
    );

    let _v2 = fx
        .add_version(
            &v1_name,
            1,
            "contract_v2.hwpx",
            "제1조 목적\n개정 조항\n특약 추가",
        )
        .await;
    let pair_12 = store
        .file_version_pair(&fx.board_id, &v1_name, 1, 2)
        .await
        .expect("v1 vs v2");
    assert_eq!(
        pair_12.from.search_text.as_deref(),
        Some("제1조 목적\n초판 조항")
    );
    assert_eq!(
        pair_12.to.search_text.as_deref(),
        Some("제1조 목적\n개정 조항\n특약 추가")
    );
    assert!(!pair_12.from.version.is_current && pair_12.to.version.is_current);

    let v3_path = format!("{}/{}/restored_v3", fx.org_id, fx.board_id);
    store
        .mark_writing(&v3_path, i64::MAX)
        .await
        .expect("mark v3");
    let copy = RestoredCopy {
        from: 1,
        path: &v3_path,
        by: &fx.user_id,
        search_text: Some(VersionSearchText {
            text: "제1조 목적\n초판 조항",
            truncated: true,
        }),
    };
    let restored = store
        .restore_file_version(&fx.board_id, &v1_name, 2, copy)
        .await
        .expect("restore v3");
    assert!(matches!(restored, VersionRestored::Written(v) if v.version == 3));
    let pair_23 = store
        .file_version_pair(&fx.board_id, &v1_name, 2, 3)
        .await
        .expect("v2 vs v3");
    assert_eq!(
        pair_23.to.search_text.as_deref(),
        Some("제1조 목적\n초판 조항")
    );
    assert!(pair_23.to.search_text_truncated);

    fx.test.teardown().await;
}

/// `backfill_file_version_search_text` fills unextracted (`NULL`) rows safely at UTF-8 character
/// boundaries without overwriting existing text, and file collection leaves no `file_versions` rows.
#[tokio::test]
async fn file_versions_backfill_utf8_safely_and_purge_without_residue() {
    let fx = VersionFixture::new("ver_purge_user").await;
    let store = &fx.test.store;
    let v1_name = fx.save_hwpx("purge.hwpx", "파기.hwpx", "원본 조항").await;
    let v2_path = fx.add_version(&v1_name, 1, "purge_v2.hwpx", "").await;

    let pair_before = store
        .file_version_pair(&fx.board_id, &v1_name, 1, 2)
        .await
        .expect("pair before backfill");
    assert_eq!(pair_before.to.search_text, None, "unextracted v2 is NULL");
    let huge_korean = "가".repeat(fvoci_store::MAX_VERSION_SEARCH_TEXT_BYTES / 2);
    store
        .backfill_file_version_search_text(
            &fx.board_id,
            &v1_name,
            2,
            &v2_path,
            VersionSearchText {
                text: &huge_korean,
                truncated: false,
            },
        )
        .await
        .expect("backfill v2");
    store
        .backfill_file_version_search_text(
            &fx.board_id,
            &v1_name,
            1,
            &pair_before.from.version.path,
            VersionSearchText {
                text: "덮어쓰기시도",
                truncated: false,
            },
        )
        .await
        .expect("backfill guard no-op");

    let pair_after = store
        .file_version_pair(&fx.board_id, &v1_name, 1, 2)
        .await
        .expect("pair after backfill");
    assert_eq!(pair_after.from.search_text.as_deref(), Some("원본 조항"));
    let backfilled = pair_after.to.search_text.as_deref().expect("v2 backfilled");
    assert_eq!(
        backfilled.len(),
        (fvoci_store::MAX_VERSION_SEARCH_TEXT_BYTES / 3) * 3,
        "UTF-8 Hangul truncated cleanly on char boundary"
    );
    assert!(backfilled.chars().all(|ch| ch == '가'));
    assert!(
        pair_after.to.search_text_truncated,
        "store byte cap marks search_text_truncated"
    );

    let collected = store
        .collect_unreferenced_files(i64::MAX)
        .await
        .expect("collect unreferenced");
    assert!(collected.iter().any(|f| f.stored_name == v1_name));
    assert!(
        store
            .file_version_pair(&fx.board_id, &v1_name, 1, 2)
            .await
            .expect_err("purged file gone")
            .is_not_found()
    );
    let remaining = store
        .texts_unchecked("SELECT search_text FROM file_versions")
        .await
        .expect("query file_versions");
    assert!(
        remaining.is_empty(),
        "no file_versions search_text residue after collection: {remaining:?}"
    );

    fx.test.teardown().await;
}

/// Backfilling a confirmed-empty extraction transitions `NULL` to `Some("")` and blocks overwrites.
#[tokio::test]
async fn file_versions_backfill_empty_extraction_sets_sentinel_and_blocks_overwrite() {
    let fx = VersionFixture::new("ver_empty_sentinel").await;
    let store = &fx.test.store;
    let v1_name = fx
        .save_hwpx("empty_base.hwpx", "빈문서.hwpx", "원본 조항")
        .await;
    let v2_path = fx.add_version(&v1_name, 1, "empty_v2.hwpx", "").await;

    let before = store
        .file_version_pair(&fx.board_id, &v1_name, 1, 2)
        .await
        .expect("pair before");
    assert_eq!(before.to.search_text, None, "unextracted starts as NULL");

    store
        .backfill_file_version_search_text(
            &fx.board_id,
            &v1_name,
            2,
            &v2_path,
            VersionSearchText {
                text: "",
                truncated: false,
            },
        )
        .await
        .expect("backfill empty v2");
    store
        .backfill_file_version_search_text(
            &fx.board_id,
            &v1_name,
            2,
            &v2_path,
            VersionSearchText {
                text: "덮어쓰기시도",
                truncated: false,
            },
        )
        .await
        .expect("second backfill on confirmed empty is no-op");

    let after = store
        .file_version_pair(&fx.board_id, &v1_name, 1, 2)
        .await
        .expect("pair after");
    assert_eq!(after.to.search_text.as_deref(), Some(""));
    assert!(!after.to.search_text_truncated);

    fx.test.teardown().await;
}

/// One row of the NFC/NFD search matrix: what holds the word, in which form it is
/// stored, and the word as it is stored.
struct StoredForm {
    case: &'static str,
    id: String,
    word: String,
}

/// A word asked for in NFC or in NFD finds the cards and pages that hold it in NFC (as
/// the server writes text now) and those that hold it in NFD (as text pasted on macOS
/// was written before), in a title or in a body.
#[tokio::test]
async fn text_search_finds_nfc_and_nfd_stored_titles_and_bodies_by_either_form() {
    use unicode_normalization::UnicodeNormalization as _;

    let test = common::setup().await;
    let store = &test.store;
    let user_id = common::user(store, "nfc_nfd_matrix").await;
    let workspace_id = common::workspace(store).await;
    common::works_in(store, &workspace_id, &user_id).await;
    let board = common::create_test_boards(store, &workspace_id, &user_id, 1)
        .await
        .remove(0);
    let wiki = crate::pages::stored(store, &workspace_id, &user_id, ContainerKind::Wiki).await;
    let nfd = |word: &str| -> String { word.nfd().collect() };

    let mut rows = Vec::new();
    for (case, word, stored) in [
        ("card title, NFC", "회의록", "회의록".to_owned()),
        ("card title, NFD", "결재안", nfd("결재안")),
        ("card body, NFC", "예산서", "예산서".to_owned()),
        ("card body, NFD", "계약서", nfd("계약서")),
        ("page title, NFC", "기획안", "기획안".to_owned()),
        ("page title, NFD", "보고서", nfd("보고서")),
    ] {
        let id = if case.starts_with("page") {
            let new = fvoci_model::NewPage {
                title: stored.clone(),
                ..fvoci_model::NewPage::default()
            };
            store
                .create_page(&wiki.id, &new, fvoci_model::PageLimits::default(), &user_id)
                .await
                .expect("the page is made")
                .first
                .id
        } else if case.contains("title") {
            insert_card_with_files(store, &board.id, &user_id, &stored, "본문", &[])
                .await
                .id
        } else {
            insert_card_with_files(store, &board.id, &user_id, "card", &stored, &[])
                .await
                .id
        };
        let read_back = store.get_block(&id).await.expect("the block reads back");
        let held = format!(
            "{} {}",
            read_back.title,
            read_back.body.as_ref().map_or_default(Body::text)
        );
        assert!(
            held.contains(&stored),
            "{case}: stored as given, not normalized on the way: {held:?}"
        );
        assert_eq!(stored == nfd(word), case.ends_with("NFD"), "{case}");
        rows.push(StoredForm {
            case,
            id,
            word: word.to_owned(),
        });
    }

    for row in &rows {
        for (form, asked) in [("NFC", row.word.clone()), ("NFD", nfd(&row.word))] {
            assert_eq!(
                run_text_search(store, &workspace_id, &[&asked]).await,
                std::slice::from_ref(&row.id),
                "{} asked for in {form}",
                row.case
            );
        }
    }
    test.teardown().await;
}
