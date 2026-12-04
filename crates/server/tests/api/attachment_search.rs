//! End-to-end API integration tests for pure-Rust attachment text extraction (`.hwp`,
//! `.hwpx`, `.docx`, `.doc`, and all attachment filenames), parent-document unified search
//! across DB search, `OpenSearch`, and Meilisearch, `[filename] …` snippets, version
//! updates/restores, attachment removal, and tenant/private/diary isolation.

use fvoci_model::{
    Block, Card, Container, ContainerVisibility, OrgKind, SearchHit, SearchKind, Unit,
    UserWorkspace,
};
use fvoci_server::config::search::SearchSettings;
use fvoci_server::file_text::fixtures::{
    DocPiece, DocProtection, DocTable, build_doc, build_docx, build_hwp, build_simple_docx,
    build_simple_hwp, build_simple_hwpx, build_zip, hwp_para_text,
};
use fvoci_server::search::tend;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::boards::{duplicate_board, new_board};
use crate::card_attachments::attachments_of;
use crate::common::{Client, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer};
use crate::content_search::{search, started as started_opensearch};
use crate::export::{import, put_part};
use crate::fake_meilisearch::FakeMeilisearch;
use crate::fake_search::FakeSearch;
use crate::files::{upload, upload_in, uploaded_id};
use crate::search_pages::{new_page, new_wiki};

const EMPTY_HITS: [SearchHit; 0] = [];

fn body_with_files(text: &str, file_ids: &[&str]) -> Value {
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
    json!({"type": "doc", "content": content})
}

fn plain_body(text: &str) -> Value {
    json!({
        "type": "doc",
        "content": [{"type": "paragraph", "content": [{"type": "text", "text": text}]}],
    })
}

fn joined_snippet(hit: &SearchHit) -> String {
    hit.snippet.iter().map(|p| p.text.as_str()).collect()
}

fn has_matched(hit: &SearchHit, needle: &str) -> bool {
    hit.snippet
        .iter()
        .any(|part| part.matched && part.text.eq_ignore_ascii_case(needle))
}

async fn hits(client: &Client, ws: &str, query: &str) -> Vec<SearchHit> {
    search(client, ws, query).await.ok_json()
}

async fn upload_ok(client: &Client, container_id: &str, filename: &str, bytes: &[u8]) -> String {
    let res = upload(client, container_id, filename, bytes).await;
    res.check_created();
    uploaded_id(&res)
}

async fn upload_in_ok(
    client: &Client,
    ws_id: &str,
    container_id: &str,
    filename: &str,
    bytes: &[u8],
) -> String {
    let res = upload_in(client, ws_id, container_id, filename, bytes).await;
    res.check_created();
    uploaded_id(&res)
}

async fn seed_board_card_attachments(th: &TestServer) -> String {
    let board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Open,
            "Docs Board",
        ))
        .await
        .created_json();
    let deep_filler = "일반조항안내문 ".repeat(300);
    let contract_payload = build_simple_hwpx(&[&deep_filler, "제99조 심층특약키워드 확인"]);
    let contract_id = upload_ok(&th.client, &board.id, "계약서.hwpx", &contract_payload).await;
    let pdf_id = upload_ok(&th.client, &board.id, "연간예산안.pdf", b"%PDF-1.7\nbinary").await;
    let encrypted_hwp = build_hwp(1 << 1, &[&hwp_para_text("암호화비공개문구")]);
    let enc_id = upload_ok(&th.client, &board.id, "암호화문서.hwp", &encrypted_hwp).await;

    let card: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({
                "title": "계약 검토",
                "body": body_with_files("카드 개요", &[&contract_id, &pdf_id, &enc_id]),
            }),
        )
        .await
        .created_json();

    let notice_payload = build_simple_hwp(&["별첨 한글안내문키워드 포함"]);
    let notice_id = upload_ok(&th.client, &board.id, "안내문.hwp", &notice_payload).await;
    let _: Block = th
        .client
        .post(
            &attachments_of(&board.id, &card.id),
            &json!({"fileId": notice_id}),
        )
        .await
        .created_json();
    card.id
}

async fn seed_wiki_and_course_attachments(th: &TestServer) -> (String, String) {
    let wiki = new_wiki(&th.client).await;
    let minutes_payload = build_docx(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>회의록 본문</w:t></w:r></w:p></w:body></w:document>"#,
        &[(
            "word/footnotes.xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote><w:p><w:r><w:t>워드각주고유키워드</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
        )],
    );
    let minutes_id = upload_ok(&th.client, &wiki, "회의록.docx", &minutes_payload).await;
    let page = new_page(&th.client, &wiki, "", "위키 문서", "초기").await;
    th.client
        .patch(
            &format!("{TEST_WS}/wikis/{wiki}/pages/{}", page.id),
            &json!({"readAt": page.updated_at, "body": body_with_files("위키 개요", &[&minutes_id])}),
        )
        .await
        .check_ok();

    let course_res = th
        .client
        .post(
            &format!("{TEST_WS}/courses"),
            &json!({"visibility": "open", "title": "강의"}),
        )
        .await;
    course_res.check_created();
    let course_id = course_res.value()["id"]
        .as_str()
        .expect("course id")
        .to_owned();
    let lecture_payload = build_doc(
        &[
            DocPiece::Cp1252(b"LegacyWordToken "),
            DocPiece::Utf16("구형워드강의핵심"),
        ],
        DocTable::Table1,
        DocProtection::Plain,
    );
    let lecture_id = upload_ok(&th.client, &course_id, "강의안.doc", &lecture_payload).await;
    let unit: Unit = th
        .client
        .post(
            &format!("{TEST_WS}/courses/{course_id}/units"),
            &json!({"kind": "unit", "parentId": "", "title": "1단원"}),
        )
        .await
        .created_json();
    th.client
        .patch(
            &format!("{TEST_WS}/courses/{course_id}/units/{}", unit.id),
            &json!({"readAt": unit.updated_at, "body": body_with_files("단원 개요", &[&lecture_id])}),
        )
        .await
        .check_ok();
    (page.id, unit.id)
}

async fn seed_private_board_and_diary_attachments(th: &TestServer) -> (String, String) {
    let priv_board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Private,
            "Secret Board",
        ))
        .await
        .created_json();
    let priv_hwpx = build_simple_hwpx(&["비공개보드첨부비밀"]);
    let priv_file = upload_ok(&th.client, &priv_board.id, "비공개.hwpx", &priv_hwpx).await;
    let _: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", priv_board.id),
            &json!({"title": "비밀", "body": body_with_files("비밀", &[&priv_file])}),
        )
        .await
        .created_json();

    let workspaces: Vec<UserWorkspace> = th.client.get("/users/me/workspaces").await.ok_json();
    let personal_ws = workspaces
        .iter()
        .find(|w| w.kind == OrgKind::Personal)
        .expect("personal workspace")
        .id
        .clone();
    let diary: Value = th
        .client
        .post(
            &format!("/w/{personal_ws}/diaries"),
            &json!({"title": "일기"}),
        )
        .await
        .created_json();
    let diary_id = diary["id"].as_str().expect("diary id").to_owned();
    let diary_hwpx = build_simple_hwpx(&["개인일기첨부기밀"]);
    let diary_file = upload_in_ok(
        &th.client,
        &personal_ws,
        &diary_id,
        "일기첨부.hwpx",
        &diary_hwpx,
    )
    .await;
    let entry: Value = th
        .client
        .post(
            &format!("/w/{personal_ws}/diaries/{diary_id}/entries"),
            &json!({"date": "2026-12-01", "place": "집"}),
        )
        .await
        .created_json();
    let entry_id = entry["id"].as_str().expect("entry id").to_owned();
    let entry_updated_at = entry["updatedAt"].as_i64().expect("entry updatedAt");
    th.client
        .patch(
            &format!("/w/{personal_ws}/diaries/{diary_id}/entries/{entry_id}"),
            &json!({"readAt": entry_updated_at, "body": body_with_files("오늘 기록", &[&diary_file])}),
        )
        .await
        .check_ok();
    (personal_ws, entry_id)
}

/// DB search finds parent cards, wiki pages, course units, and personal diary entries by
/// `.hwpx`, `.hwp`, `.docx`, `.doc` contents and any attachment's filename, shows
/// `[filename] …` snippets even for deep-in-file matches, fails open on encrypted HWP
/// uploads, and preserves private-board and personal-diary isolation.
#[tokio::test]
async fn db_search_indexes_hwp_hwpx_docx_doc_filenames_and_all_parent_kinds() {
    let th = Setup::native()
        .search(SearchSettings {
            search_requests_per_second: 0,
            ..SearchSettings::default()
        })
        .start()
        .await
        .init_basic()
        .await;

    let card_id = seed_board_card_attachments(&th).await;
    let (page_id, unit_id) = seed_wiki_and_course_attachments(&th).await;
    let (personal_ws, entry_id) = seed_private_board_and_diary_attachments(&th).await;

    let deep_hits = hits(&th.client, TEST_WS, "심층특약키워드").await;
    assert_eq!(deep_hits.len(), 1, "deep hwpx match finds card");
    assert_eq!(
        (deep_hits[0].id.as_str(), deep_hits[0].kind),
        (card_id.as_str(), SearchKind::Card)
    );
    let deep_snip = joined_snippet(&deep_hits[0]);
    assert!(
        deep_snip.starts_with("[계약서.hwpx] …"),
        "deep attachment snippet must show `[filename] …`: {deep_snip:?}"
    );
    assert!(has_matched(&deep_hits[0], "심층특약키워드"));

    let hwp_hits = hits(&th.client, TEST_WS, "한글안내문키워드").await;
    assert_eq!(hwp_hits.len(), 1);
    assert_eq!(hwp_hits[0].id, card_id);
    assert!(joined_snippet(&hwp_hits[0]).starts_with("[안내문.hwp] "));

    let pdf_hits = hits(&th.client, TEST_WS, "연간예산안").await;
    assert_eq!(pdf_hits.len(), 1);
    assert_eq!(pdf_hits[0].id, card_id);
    assert!(joined_snippet(&pdf_hits[0]).contains("[연간예산안.pdf]"));
    assert!(has_matched(&pdf_hits[0], "연간예산안"));

    assert_eq!(
        hits(&th.client, TEST_WS, "암호화비공개문구").await,
        EMPTY_HITS
    );
    assert_eq!(hits(&th.client, TEST_WS, "암호화문서").await.len(), 1);

    let minutes_hits = hits(&th.client, TEST_WS, "워드각주고유키워드").await;
    assert_eq!(minutes_hits.len(), 1);
    assert_eq!(
        (minutes_hits[0].id.as_str(), minutes_hits[0].kind),
        (page_id.as_str(), SearchKind::Page)
    );
    assert!(joined_snippet(&minutes_hits[0]).starts_with("[회의록.docx] "));

    let lecture_hits = hits(&th.client, TEST_WS, "구형워드강의핵심 LegacyWordToken").await;
    assert_eq!(lecture_hits.len(), 1);
    assert_eq!(
        (lecture_hits[0].id.as_str(), lecture_hits[0].kind),
        (unit_id.as_str(), SearchKind::Unit)
    );
    assert!(joined_snippet(&lecture_hits[0]).starts_with("[강의안.doc] "));

    assert_eq!(
        hits(&th.client2, TEST_WS, "비공개보드첨부비밀").await,
        EMPTY_HITS
    );
    let diary_hits = hits(&th.client, &format!("/w/{personal_ws}"), "개인일기첨부기밀").await;
    assert_eq!(diary_hits.len(), 1);
    assert_eq!(
        (diary_hits[0].id.as_str(), diary_hits[0].kind),
        (entry_id.as_str(), SearchKind::Entry)
    );
    assert!(joined_snippet(&diary_hits[0]).starts_with("[일기첨부.hwpx] "));
    assert_eq!(
        hits(&th.client, TEST_WS, "개인일기첨부기밀").await,
        EMPTY_HITS
    );
    assert_eq!(
        hits(&th.client2, TEST_WS, "개인일기첨부기밀").await,
        EMPTY_HITS
    );

    th.teardown().await;
}

async fn setup_version_test_card(th: &TestServer) -> (Container, Card, Block, String, String) {
    let board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Open,
            "Versions Board",
        ))
        .await
        .created_json();
    let policy_id = upload_ok(
        &th.client,
        &board.id,
        "규정.hwp",
        &build_simple_hwp(&["초판독점키워드 내용"]),
    )
    .await;
    let body_doc_id = upload_ok(
        &th.client,
        &board.id,
        "첨부.hwpx",
        &build_simple_hwpx(&["본문첨부제거대상"]),
    )
    .await;
    let card: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "버전 테스트", "body": body_with_files("개요", &[&body_doc_id])}),
        )
        .await
        .created_json();
    let att: Block = th
        .client
        .post(
            &attachments_of(&board.id, &card.id),
            &json!({"fileId": policy_id}),
        )
        .await
        .created_json();
    (board, card, att, policy_id, body_doc_id)
}

/// Saving a new HWP version updates extracted search text, restoring an older version
/// restores its extracted text, removing an attachment from the body excludes it from
/// search while keeping GC/download intact via `body_versions`, and deleting/restoring a
/// sidebar attachment updates search immediately.
#[tokio::test]
async fn db_search_reflects_file_versions_restore_removal_and_sidebar_trash() {
    let th = Setup::native()
        .search(SearchSettings {
            search_requests_per_second: 0,
            ..SearchSettings::default()
        })
        .start()
        .await
        .init_basic()
        .await;
    let (board, card, att, policy_id, body_doc_id) = setup_version_test_card(&th).await;

    assert_eq!(hits(&th.client, TEST_WS, "초판독점키워드").await.len(), 1);
    assert_eq!(hits(&th.client, TEST_WS, "본문첨부제거대상").await.len(), 1);

    let upload_v2 = upload_ok(
        &th.client,
        &board.id,
        "규정_v2.hwp",
        &build_simple_hwp(&["개정판신규키워드 내용"]),
    )
    .await;
    th.client
        .post(
            &format!(
                "{TEST_WS}/containers/{}/files/{policy_id}/versions",
                board.id
            ),
            &json!({"baseVersion": 1, "fileId": upload_v2}),
        )
        .await
        .check_created();
    assert_eq!(hits(&th.client, TEST_WS, "개정판신규키워드").await.len(), 1);
    assert_eq!(
        hits(&th.client, TEST_WS, "초판독점키워드").await,
        EMPTY_HITS
    );

    th.client
        .post(
            &format!(
                "{TEST_WS}/containers/{}/files/{policy_id}/versions/1/restore",
                board.id
            ),
            &json!({"baseVersion": 2}),
        )
        .await
        .check_ok();
    assert_eq!(hits(&th.client, TEST_WS, "초판독점키워드").await.len(), 1);
    assert_eq!(
        hits(&th.client, TEST_WS, "개정판신규키워드").await,
        EMPTY_HITS
    );

    th.app
        .store()
        .keep_body_version(&card.id)
        .await
        .expect("keep body version");
    th.client
        .patch(
            &format!("{TEST_WS}/cards/{}", card.id),
            &json!({"readAt": card.updated_at, "body": plain_body("첨부 제거 후")}),
        )
        .await
        .check_ok();
    assert_eq!(
        hits(&th.client, TEST_WS, "본문첨부제거대상").await,
        EMPTY_HITS
    );
    th.client
        .get(&format!(
            "{TEST_WS}/containers/{}/files/{body_doc_id}",
            board.id
        ))
        .await
        .check_ok();

    th.client
        .delete(&format!(
            "{}/{}",
            attachments_of(&board.id, &card.id),
            att.id
        ))
        .await
        .check_status(StatusCode::NO_CONTENT);
    assert_eq!(
        hits(&th.client, TEST_WS, "초판독점키워드").await,
        EMPTY_HITS
    );
    th.client
        .post(
            &format!("{}/{}/restore", attachments_of(&board.id, &card.id), att.id),
            &json!({}),
        )
        .await
        .check_ok();
    assert_eq!(hits(&th.client, TEST_WS, "초판독점키워드").await.len(), 1);

    th.teardown().await;
}

/// Runs the full attachment upload -> index -> deep-snippet search -> new version reindex
/// -> removal reindex lifecycle against an external search engine (`FakeSearch` or
/// `FakeMeilisearch`).
async fn verify_engine_attachment_lifecycle(th: &TestServer, engine_name: &str) {
    let board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Open,
            &format!("{engine_name} Board"),
        ))
        .await
        .created_json();

    let filler = "긴문서서문내용 ".repeat(260);
    let deep_payload = build_simple_hwpx(&[&filler, "엔진심층키워드 본문"]);
    let deep_file_id = upload_ok(&th.client, &board.id, "심층계약서.hwpx", &deep_payload).await;
    let memo_id = upload_ok(
        &th.client,
        &board.id,
        "공문.hwp",
        &build_simple_hwp(&["엔진초판키워드"]),
    )
    .await;
    let card: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "엔진 카드", "body": body_with_files("카드 앞부분", &[&deep_file_id, &memo_id])}),
        )
        .await
        .created_json();
    tend(&th.app).await;

    let deep_hits = hits(&th.client, TEST_WS, "엔진심층키워드").await;
    assert_eq!(deep_hits.len(), 1, "{engine_name}: deep hwpx match");
    assert_eq!(deep_hits[0].id, card.id, "{engine_name}: parent card hit");
    let deep_snip = joined_snippet(&deep_hits[0]);
    assert!(
        deep_snip.starts_with("[심층계약서.hwpx] …"),
        "{engine_name}: deep match snippet must start with `[filename] …`: {deep_snip:?}"
    );
    assert!(
        has_matched(&deep_hits[0], "엔진심층키워드"),
        "{engine_name}: deep match highlighted"
    );

    let v1_hits = hits(&th.client, TEST_WS, "엔진초판키워드").await;
    assert_eq!(v1_hits.len(), 1, "{engine_name}: hwp v1 indexed");
    assert!(
        joined_snippet(&v1_hits[0]).starts_with("[공문.hwp] "),
        "{engine_name}: v1 snippet starts with filename"
    );

    let upload_v2 = upload_ok(
        &th.client,
        &board.id,
        "공문_v2.hwp",
        &build_simple_hwp(&["엔진개정키워드"]),
    )
    .await;
    th.client
        .post(
            &format!("{TEST_WS}/containers/{}/files/{memo_id}/versions", board.id),
            &json!({"baseVersion": 1, "fileId": upload_v2}),
        )
        .await
        .check_created();
    tend(&th.app).await;

    assert_eq!(
        hits(&th.client, TEST_WS, "엔진개정키워드").await.len(),
        1,
        "{engine_name}: v2 keyword indexed"
    );
    assert_eq!(
        hits(&th.client, TEST_WS, "엔진초판키워드").await,
        EMPTY_HITS,
        "{engine_name}: replaced v1 keyword gone"
    );

    th.client
        .patch(
            &format!("{TEST_WS}/cards/{}", card.id),
            &json!({"readAt": card.updated_at, "body": plain_body("첨부 없음")}),
        )
        .await
        .check_ok();
    tend(&th.app).await;

    assert_eq!(
        hits(&th.client, TEST_WS, "엔진개정키워드").await,
        EMPTY_HITS,
        "{engine_name}: removed hwp keyword gone"
    );
    assert_eq!(
        hits(&th.client, TEST_WS, "엔진심층키워드").await,
        EMPTY_HITS,
        "{engine_name}: removed hwpx keyword gone"
    );
}

#[tokio::test]
async fn opensearch_and_meilisearch_index_attachments_revisions_and_deep_snippets() {
    let opensearch = FakeSearch::start().await;
    let os_server = started_opensearch(&opensearch).await;
    verify_engine_attachment_lifecycle(&os_server, "OpenSearch").await;
    os_server.teardown().await;

    let meilisearch = FakeMeilisearch::start().await;
    let meili_server = Setup::native()
        .search(meilisearch.settings())
        .start()
        .await
        .init_basic()
        .await;
    tend(&meili_server.app).await;
    verify_engine_attachment_lifecycle(&meili_server, "Meilisearch").await;
    meili_server.teardown().await;
}

/// Uploads `bytes` under `name` and posts `POST /w/{workspace_id}/archive/import` with `format`.
async fn import_with_format(
    client: &Client,
    workspace_id: &str,
    name: &str,
    bytes: &[u8],
    format: &str,
) {
    let opened = client
        .post(
            &format!("/w/{workspace_id}/archive/uploads"),
            &json!({"name": name, "size": bytes.len()}),
        )
        .await;
    opened.check_created();
    let upload_id = opened.value()["uploadId"]
        .as_str()
        .expect("uploadId")
        .to_owned();
    let part_size = opened.value()["partSize"]
        .as_u64()
        .and_then(|s| usize::try_from(s).ok())
        .expect("partSize");
    for (idx, part) in bytes.chunks(part_size).enumerate() {
        put_part(client, workspace_id, &upload_id, idx + 1, part)
            .await
            .check_status(StatusCode::NO_CONTENT);
    }
    client
        .post(
            &format!("/w/{workspace_id}/archive/import"),
            &json!({"uploadId": upload_id, "format": format}),
        )
        .await
        .check_ok();
}

async fn verify_notion_docx_import(client: &Client) {
    let docx_bytes = build_simple_docx(&["노션스테이징첨부키워드 본문"]);
    let notion_zip = build_zip(&[
        (
            "Export/Guide 0123456789abcdef0123456789abcdef.md",
            b"# Guide\n\nSee [Spec](Guide%200123456789abcdef0123456789abcdef/spec.docx).\n",
        ),
        (
            "Export/Guide 0123456789abcdef0123456789abcdef/spec.docx",
            docx_bytes.as_slice(),
        ),
    ]);
    import_with_format(
        client,
        TEST_WORKSPACE_ID,
        "notion.zip",
        &notion_zip,
        "notion",
    )
    .await;
    let notion_hits = hits(client, TEST_WS, "노션스테이징첨부키워드").await;
    assert_eq!(
        notion_hits.len(),
        1,
        "imported Notion wiki page with .docx attachment must be searchable"
    );
    assert_eq!(
        notion_hits[0].kind,
        SearchKind::Page,
        "imported Notion page has SearchKind::Page"
    );
    assert!(
        joined_snippet(&notion_hits[0]).starts_with("[spec.docx] "),
        "imported Notion snippet carries filename: {:?}",
        joined_snippet(&notion_hits[0])
    );
}

/// Native `.fvoci` export/import round-trip, staged external (Notion ZIP) import, and
/// board duplication all extract or preserve `files.search_text` so imported and copied
/// `.hwpx`/`.docx` attachments are content-searchable identically to direct uploads.
#[tokio::test]
async fn imported_native_and_notion_archives_and_board_copies_are_attachment_searchable() {
    let th = Setup::native()
        .search(SearchSettings {
            search_requests_per_second: 0,
            ..SearchSettings::default()
        })
        .start()
        .await
        .init_basic()
        .await;

    let board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Open,
            "RoundTrip Board",
        ))
        .await
        .created_json();
    let hwpx_bytes = build_simple_hwpx(&["네이티브이관첨부키워드 본문"]);
    let file_id = upload_ok(&th.client, &board.id, "이관계약서.hwpx", &hwpx_bytes).await;
    let original_card: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "이관 카드", "body": body_with_files("개요", &[&file_id])}),
        )
        .await
        .created_json();

    duplicate_board(
        &th.client,
        &board.id,
        &format!("?asTemplate=false&toWorkspace={TEST_WORKSPACE_ID}"),
    )
    .await
    .check_created();
    assert_eq!(
        hits(&th.client, TEST_WS, "네이티브이관첨부키워드")
            .await
            .len(),
        2,
        "both original and duplicated board cards are attachment-searchable"
    );

    let exported = th
        .client
        .get(&format!("{TEST_WS}/containers/{}/archive/export", board.id))
        .await;
    exported.check_ok();
    let archive_bytes = exported.body;

    let existing_boards: Vec<Container> =
        th.client.get(&format!("{TEST_WS}/boards")).await.ok_json();
    for b in existing_boards {
        th.client
            .delete(&format!("{TEST_WS}/containers/{}", b.id))
            .await
            .check_status(StatusCode::NO_CONTENT);
    }
    assert_eq!(
        hits(&th.client, TEST_WS, "네이티브이관첨부키워드").await,
        EMPTY_HITS
    );

    import(&th.client, TEST_WORKSPACE_ID, &archive_bytes)
        .await
        .check_ok();
    let native_hits = hits(&th.client, TEST_WS, "네이티브이관첨부키워드").await;
    assert_eq!(
        native_hits.len(),
        1,
        "imported native card must be searchable"
    );
    assert_ne!(
        native_hits[0].id, original_card.id,
        "matched card is the newly imported copy"
    );
    assert!(
        joined_snippet(&native_hits[0]).starts_with("[이관계약서.hwpx] "),
        "imported native snippet carries filename: {:?}",
        joined_snippet(&native_hits[0])
    );

    verify_notion_docx_import(&th.client).await;
    th.teardown().await;
}

/// Uploading a macOS NFD `.hwpx` containing NFD Korean body text indexes both filename and
/// body as NFC so `⌘K` search hits under both NFC and NFD queries with an NFC snippet.
#[tokio::test]
async fn db_search_matches_macos_nfd_uploaded_attachment_filename_and_body() {
    let th = Setup::native()
        .search(SearchSettings {
            search_requests_per_second: 0,
            ..SearchSettings::default()
        })
        .start()
        .await
        .init_basic()
        .await;
    let board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Open,
            "NFC Search Board",
        ))
        .await
        .created_json();

    let nfd_name = "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8}.hwpx";
    let nfd_keyword =
        "\u{110E}\u{1169}\u{110B}\u{1161}\u{11AB}\u{1100}\u{1165}\u{11B7}\u{1110}\u{1169}";
    let payload = build_simple_hwpx(&[&format!("부서 {nfd_keyword} 결과")]);
    let file_id = upload_ok(&th.client, &board.id, nfd_name, &payload).await;
    let card: Card = th
        .client
        .post(
            &format!("{TEST_WS}/boards/{}/cards", board.id),
            &json!({"title": "검색 카드", "body": body_with_files("개요", &[&file_id])}),
        )
        .await
        .created_json();

    for query in [
        "회의록",
        "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8}",
        "초안검토",
        nfd_keyword,
    ] {
        let found = hits(&th.client, TEST_WS, query).await;
        assert_eq!(
            found.len(),
            1,
            "query {query:?} must match NFC-normalized attachment"
        );
        assert_eq!(found[0].id, card.id, "matched card id for {query:?}");
        let snip = joined_snippet(&found[0]);
        assert!(
            snip.starts_with("[회의록.hwpx]"),
            "snippet uses NFC filename for {query:?}: {snip:?}"
        );
    }
    th.teardown().await;
}
