//! End-to-end API integration tests for importing `.hwp`, `.hwpx`, and `.docx` files
//! directly into editable wiki pages (`POST /w/{workspaceId}/wikis/{wikiId}/pages/import`).

use fvoci_model::{
    ApiTokenScope, Container, ContainerRole, ContainerVisibility, IssuedApiToken, Page, PageNode,
    SearchHit, TableGrid,
};
use fvoci_server::file_text::fixtures::{
    DocPiece, DocProtection, DocTable, HwpTableHeader, build_cfb_v3, build_doc, build_docx,
    build_encrypted_docx_cfb, build_encrypted_hwpx, build_hwp, build_hwp_with_doc_info,
    build_hwpx_with_parts, build_simple_docx, build_simple_hwpx, build_zip, hwp_para_header,
    hwp_para_shape, hwp_para_text_at, hwp_record, hwp_table_records,
};
use reqwest::multipart::{Form, Part};
use reqwest::{Method, StatusCode};
use serde_json::json;

use crate::common::{ApiResponse, Client, Setup, TEST_WORKSPACE_ID, TEST_WS};
use crate::content_search::search;

async fn create_wiki(client: &Client, visibility: ContainerVisibility, title: &str) -> Container {
    client
        .post(
            &format!("{TEST_WS}/wikis"),
            &json!({"visibility": visibility, "title": title}),
        )
        .await
        .created_json()
}

async fn import_doc(
    client: &Client,
    wiki_id: &str,
    filename: &str,
    bytes: Vec<u8>,
    title: Option<&str>,
    parent_id: Option<&str>,
) -> ApiResponse {
    let mut form = Form::new().part("file", Part::bytes(bytes).file_name(filename.to_owned()));
    if let Some(title) = title {
        form = form.text("title", title.to_owned());
    }
    if let Some(parent_id) = parent_id {
        form = form.text("parentId", parent_id.to_owned());
    }
    Client::send(
        client
            .request(
                Method::POST,
                &format!("{TEST_WS}/wikis/{wiki_id}/pages/import"),
            )
            .multipart(form),
    )
    .await
}

fn structured_docx_fixture() -> Vec<u8> {
    let styles = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:pPr><w:outlineLvl w:val="0"/></w:pPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading2">
    <w:name w:val="heading 2"/>
    <w:pPr><w:outlineLvl w:val="1"/></w:pPr>
  </w:style>
</w:styles>"#;
    let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>운영 가이드</w:t></w:r></w:p>
    <w:p><w:r><w:t>워즈독스특수검색키워드 안내 문단</w:t><w:br/><w:t>줄바꿈 확인</w:t></w:r></w:p>
    <w:tbl>
      <w:tr>
        <w:trPr><w:tblHeader/></w:trPr>
        <w:tc><w:p><w:r><w:t>구분</w:t></w:r></w:p></w:tc>
        <w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>담당자</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>개발</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>서버</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>민수</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>
        <w:tc><w:p><w:r><w:t>웹</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>지은</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;
    build_docx(doc, &[("word/styles.xml", styles)])
}

fn structured_hwpx_fixture() -> Vec<u8> {
    let header_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<hh:head xmlns:hh="http://www.hancom.co.kr/hwpml/2011/head">
  <hh:refList>
    <hh:paraProperties>
      <hh:paraPr id="0"><hh:heading type="NONE" level="0"/></hh:paraPr>
      <hh:paraPr id="1"><hh:heading type="OUTLINE" level="0"/></hh:paraPr>
    </hh:paraProperties>
  </hh:refList>
</hh:head>"#;
    let section0 = r#"<?xml version="1.0" encoding="UTF-8"?>
<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">
  <hp:p paraPrIDRef="1"><hp:run><hp:t>분기 계획</hp:t></hp:run></hp:p>
  <hp:p paraPrIDRef="0"><hp:run><hp:t>한글엑스특수검색키워드 본문</hp:t></hp:run></hp:p>
  <hp:p paraPrIDRef="0"><hp:run>
    <hp:tbl rowCnt="2" colCnt="2">
      <hp:tr>
        <hp:tc header="1"><hp:subList><hp:p><hp:run><hp:t>항목</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="0" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
        <hp:tc header="1"><hp:subList><hp:p><hp:run><hp:t>상태</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="1" rowAddr="0"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
      </hp:tr>
      <hp:tr>
        <hp:tc header="0"><hp:subList><hp:p><hp:run><hp:t>검증</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="0" rowAddr="1"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
        <hp:tc header="0"><hp:subList><hp:p><hp:run><hp:t>통과</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="1" rowAddr="1"/><hp:cellSpan colSpan="1" rowSpan="1"/></hp:tc>
      </hp:tr>
    </hp:tbl>
  </hp:run></hp:p>
</hs:sec>"#;
    build_hwpx_with_parts(
        &[section0],
        &[("Contents/header.xml", header_xml.as_bytes())],
    )
}

fn structured_hwp_fixture() -> Vec<u8> {
    let mut doc_info = Vec::new();
    doc_info.extend_from_slice(&hwp_para_shape(None));
    doc_info.extend_from_slice(&hwp_para_shape(Some(0)));

    let mut section = Vec::new();
    section.extend_from_slice(&hwp_para_header(0, 1, 0));
    section.extend_from_slice(&hwp_para_text_at(1, "한글 보고서"));
    section.extend_from_slice(&hwp_para_header(0, 0, 0));
    section.extend_from_slice(&hwp_para_text_at(1, "한글바이너리특수검색키워드 본문"));
    // Repeating page header must be ignored.
    section.extend_from_slice(&hwp_record(71, 1, b"daeh"));
    section.extend_from_slice(&hwp_para_header(2, 0, 0));
    section.extend_from_slice(&hwp_para_text_at(3, "머리말제외확인"));
    let cells: &[(u16, u16, u16, u16, &[&str])] = &[
        (0, 0, 1, 1, &["항목"]),
        (0, 1, 1, 1, &["수량"]),
        (1, 0, 1, 1, &["장비"]),
        (1, 1, 1, 1, &["3대"]),
    ];
    section.extend_from_slice(&hwp_table_records(
        1,
        HwpTableHeader::RepeatFirstRow,
        2,
        2,
        cells,
    ));
    build_hwp_with_doc_info(1, Some(&doc_info), &[&section])
}

#[tokio::test]
async fn imports_docx_hwpx_and_hwp_with_headings_paragraphs_and_tables() {
    let ts = Setup::native().start().await.init_basic().await;
    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "Docs Wiki").await;

    // 1. DOCX at top level with filename-derived title.
    let docx_res = import_doc(
        &ts.client,
        &wiki.id,
        "2026_운영_가이드.docx",
        structured_docx_fixture(),
        None,
        None,
    )
    .await;
    docx_res.check_created();
    let docx_page: Page = docx_res.json();
    assert_eq!(docx_page.title, "2026_운영_가이드");
    assert_eq!(docx_page.parent_id, "");
    let docx_body = docx_page.body.as_ref().expect("docx page has body");
    let docx_nodes = docx_body.document()["content"].as_array().expect("nodes");
    assert_eq!(docx_nodes[0]["type"], "heading");
    assert_eq!(docx_nodes[0]["attrs"]["level"], 1);
    assert_eq!(docx_nodes[1]["type"], "paragraph");
    assert_eq!(docx_nodes[1]["content"][1]["type"], "hardBreak");
    assert_eq!(docx_nodes[2]["type"], "table");
    assert!(TableGrid::of(&docx_nodes[2]).expect("grid").is_filled());

    // 2. HWPX under the DOCX page with explicit custom title.
    let owpml_res = import_doc(
        &ts.client,
        &wiki.id,
        "report.hwpx",
        structured_hwpx_fixture(),
        Some("직접 지정한 분기 보고서"),
        Some(&docx_page.id),
    )
    .await;
    owpml_res.check_created();
    let owpml_page: Page = owpml_res.json();
    assert_eq!(owpml_page.title, "직접 지정한 분기 보고서");
    assert_eq!(owpml_page.parent_id, docx_page.id);
    let owpml_nodes = owpml_page.body.as_ref().expect("hwpx body").document()["content"]
        .as_array()
        .expect("nodes");
    assert_eq!(owpml_nodes[0]["type"], "heading");
    assert_eq!(owpml_nodes[1]["type"], "paragraph");
    assert_eq!(owpml_nodes[2]["type"], "table");

    // 3. HWP 5.0 at top level.
    let binary_res = import_doc(
        &ts.client,
        &wiki.id,
        "장비현황.hwp",
        structured_hwp_fixture(),
        None,
        None,
    )
    .await;
    binary_res.check_created();
    let binary_page: Page = binary_res.json();
    assert_eq!(binary_page.title, "장비현황");
    let binary_body = binary_page.body.as_ref().expect("hwp body");
    let binary_nodes = binary_body.document()["content"].as_array().expect("nodes");
    assert_eq!(binary_nodes[0]["type"], "heading");
    assert_eq!(binary_nodes[1]["type"], "paragraph");
    assert_eq!(binary_nodes[2]["type"], "table");
    assert!(!binary_body.text().contains("머리말제외확인"));

    // Tree contains all 3 pages in expected parent-child layout.
    let tree: Vec<PageNode> = ts
        .client
        .get(&format!("{TEST_WS}/wikis/{}/pages", wiki.id))
        .await
        .ok_json();
    assert_eq!(tree.len(), 3);

    // Imported page is immediately editable via patchPage.
    let patched: Page = ts
        .client
        .patch(
            &format!("{TEST_WS}/wikis/{}/pages/{}", wiki.id, binary_page.id),
            &json!({"title": "장비현황 (수정됨)"}),
        )
        .await
        .ok_json();
    assert_eq!(patched.title, "장비현황 (수정됨)");

    // Imported bodies are immediately indexed for workspace search.
    for (needle, expected_id) in [
        ("워즈독스특수검색키워드", &docx_page.id),
        ("한글엑스특수검색키워드", &owpml_page.id),
        ("한글바이너리특수검색키워드", &binary_page.id),
    ] {
        let hits: Vec<SearchHit> = search(&ts.client, TEST_WS, needle).await.ok_json();
        assert!(
            hits.iter().any(|hit| &hit.id == expected_id),
            "expected search hit for {needle}, got {hits:?}"
        );
    }
}

fn check_422(res: &ApiResponse, expected_reason: &str) {
    res.check_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.error_reason(), expected_reason, "{}", res.text());
}

#[tokio::test]
async fn rejects_encrypted_and_unsupported_files_with_422() {
    let ts = Setup::native().start().await.init_basic().await;
    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "Validation Wiki").await;

    // Encrypted DOCX, HWPX, and HWP (password, distribution, DRM).
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "locked.docx",
            build_encrypted_docx_cfb(),
            None,
            None,
        )
        .await,
        "document_encrypted",
    );
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "locked.hwpx",
            build_encrypted_hwpx(),
            None,
            None,
        )
        .await,
        "document_encrypted",
    );
    for flag in [1 << 1, 1 << 2, 1 << 4] {
        let hwp = build_hwp(1 | flag, &[b"secret"]);
        check_422(
            &import_doc(&ts.client, &wiki.id, "locked.hwp", hwp, None, None).await,
            "document_encrypted",
        );
    }

    // Unsupported formats.
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "notes.txt",
            b"hello world".to_vec(),
            None,
            None,
        )
        .await,
        "document_unsupported",
    );
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "archive.zip",
            build_zip(&[("a.txt", b"hello")]),
            None,
            None,
        )
        .await,
        "document_unsupported",
    );
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "legacy.doc",
            build_doc(
                &[DocPiece::Cp1252(b"legacy")],
                DocTable::Table0,
                DocProtection::Plain,
            ),
            None,
            None,
        )
        .await,
        "document_unsupported",
    );

    let tree: Vec<PageNode> = ts
        .client
        .get(&format!("{TEST_WS}/wikis/{}/pages", wiki.id))
        .await
        .ok_json();
    assert!(tree.is_empty(), "failed imports must leave zero pages");
}

#[tokio::test]
async fn rejects_corrupt_and_bomb_files_with_422_and_serves_problem_docs() {
    let ts = Setup::native().start().await.init_basic().await;
    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "Bomb Wiki").await;

    // Corrupt DOCX, corrupt HWP, and decompression bomb.
    let broken_docx = build_docx("<w:document><w:body><w:p><w:r><w:t>truncated", &[]);
    check_422(
        &import_doc(&ts.client, &wiki.id, "broken.docx", broken_docx, None, None).await,
        "document_unreadable",
    );
    let mut bad_hwp_hdr = vec![0_u8; 256];
    bad_hwp_hdr[..17].copy_from_slice(b"HWP Document File");
    bad_hwp_hdr[36..40].copy_from_slice(&1_u32.to_le_bytes());
    let broken_hwp = build_cfb_v3(
        &[("FileHeader", bad_hwp_hdr.as_slice())],
        Some(("BodyText", &[("Section0", &[0xFF, 0xFE, 0xFD])])),
    );
    check_422(
        &import_doc(&ts.client, &wiki.id, "broken.hwp", broken_hwp, None, None).await,
        "document_unreadable",
    );
    let mut bomb_xml = String::from(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>"#,
    );
    bomb_xml.push_str(&" ".repeat(34 * 1024 * 1024));
    bomb_xml.push_str("</w:t></w:r></w:p></w:body></w:document>");
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "bomb.docx",
            build_docx(&bomb_xml, &[]),
            None,
            None,
        )
        .await,
        "document_unreadable",
    );

    let tree: Vec<PageNode> = ts
        .client
        .get(&format!("{TEST_WS}/wikis/{}/pages", wiki.id))
        .await
        .ok_json();
    assert!(tree.is_empty(), "failed imports must leave zero pages");

    // Problem documentation endpoints serve all new problem types.
    for path in [
        "/problems/unprocessable-entity",
        "/problems/document-encrypted",
        "/problems/document-unsupported",
        "/problems/document-unreadable",
    ] {
        let res = Client::send(ts.anonymous().raw_request(Method::GET, path)).await;
        assert_eq!(res.status, StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn enforces_wiki_member_and_api_token_permissions() {
    let ts = Setup::native().start().await.init_basic().await;
    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "Scoped Wiki").await;
    let sample = build_simple_docx(&["권한 경계 테스트"]);

    // Unauthenticated -> 401.
    let anon = import_doc(
        &ts.anonymous(),
        &wiki.id,
        "a.docx",
        sample.clone(),
        None,
        None,
    )
    .await;
    anon.check_status(StatusCode::UNAUTHORIZED);

    // Non-member of private wiki -> 404.
    let outsider = import_doc(&ts.client2, &wiki.id, "a.docx", sample.clone(), None, None).await;
    outsider.check_status(StatusCode::NOT_FOUND);

    // Viewer & commenter -> 403.
    let user2_id = ts.client2.me().await.id;
    ts.client
        .post(
            &format!("{TEST_WS}/containers/{}/members", wiki.id),
            &json!({"containerId": wiki.id, "userId": user2_id, "role": ContainerRole::Viewer}),
        )
        .await
        .check_ok();
    let viewer = import_doc(&ts.client2, &wiki.id, "a.docx", sample.clone(), None, None).await;
    viewer.check_status(StatusCode::FORBIDDEN);

    ts.client
        .put(
            &format!("{TEST_WS}/containers/{}/members/{user2_id}", wiki.id),
            &json!({"role": ContainerRole::Commenter}),
        )
        .await
        .check_ok();
    let commenter = import_doc(&ts.client2, &wiki.id, "a.docx", sample.clone(), None, None).await;
    commenter.check_status(StatusCode::FORBIDDEN);

    // Personal API token scopes: read -> 403, write -> 201.
    let read_token: IssuedApiToken = ts
        .client
        .post(
            "/users/me/api-tokens",
            &json!({"name": "reader", "scope": ApiTokenScope::Read, "workspaceIds": [TEST_WORKSPACE_ID]}),
        )
        .await
        .created_json();
    let read_client = ts.client_with_token(&read_token.token);
    let pat_read = import_doc(&read_client, &wiki.id, "a.docx", sample.clone(), None, None).await;
    pat_read.check_status(StatusCode::FORBIDDEN);
    assert_eq!(pat_read.error_reason(), "token_scope_insufficient");

    let write_token: IssuedApiToken = ts
        .client
        .post(
            "/users/me/api-tokens",
            &json!({"name": "writer", "scope": ApiTokenScope::Write, "workspaceIds": [TEST_WORKSPACE_ID]}),
        )
        .await
        .created_json();
    let write_client = ts.client_with_token(&write_token.token);
    let pat_write = import_doc(&write_client, &wiki.id, "pat-doc.docx", sample, None, None).await;
    pat_write.check_created();
}

#[tokio::test]
async fn enforces_parent_boundary_multipart_validation_and_size_limit() {
    let ts = Setup::native()
        .configure(|config| config.max_file_bytes = 256 * 1024)
        .start()
        .await
        .init_basic()
        .await;

    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "Limit Wiki").await;
    let other_wiki = create_wiki(&ts.client, ContainerVisibility::Private, "Other Wiki").await;
    let other_page: Page = ts
        .client
        .post(
            &format!("{TEST_WS}/wikis/{}/pages", other_wiki.id),
            &json!({"title": "Foreign Parent"}),
        )
        .await
        .created_json();
    let sample = build_simple_docx(&["권한 경계 테스트"]);

    // Cross-wiki parentId -> 400 at /parentId.
    let cross_parent = import_doc(
        &ts.client,
        &wiki.id,
        "child.docx",
        sample,
        None,
        Some(&other_page.id),
    )
    .await;
    cross_parent.check_bad_request();
    assert_eq!(cross_parent.refused_at(), "/parentId");

    // Non-multipart body -> 400.
    let not_multipart = ts
        .client
        .post(
            &format!("{TEST_WS}/wikis/{}/pages/import", wiki.id),
            &json!({"title": "nope"}),
        )
        .await;
    not_multipart.check_bad_request();

    // Missing file part -> 400.
    let no_file = Client::send(
        ts.client
            .request(
                Method::POST,
                &format!("{TEST_WS}/wikis/{}/pages/import", wiki.id),
            )
            .multipart(Form::new().text("title", "No file")),
    )
    .await;
    no_file.check_bad_request();

    // Oversized upload -> 413 file_too_large.
    let oversized = vec![b'x'; 300 * 1024];
    let too_big = import_doc(&ts.client, &wiki.id, "huge.docx", oversized, None, None).await;
    too_big.check_status(StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(too_big.error_reason(), "file_too_large");
}

#[tokio::test]
async fn rejects_comment_bombs_row_floods_and_trailing_xml_with_422() {
    let ts = Setup::native().start().await.init_basic().await;
    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "DoS Wiki").await;

    let mut comment_bomb = String::with_capacity(34 * 1024 * 1024 + 256);
    comment_bomb.push_str(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><!-- "#,
    );
    comment_bomb.push_str(&"a".repeat(34 * 1024 * 1024));
    comment_bomb.push_str(" --><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>");
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "comment-bomb.docx",
            build_docx(&comment_bomb, &[]),
            None,
            None,
        )
        .await,
        "document_unreadable",
    );

    let row_flood = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl>{}</w:tbl></w:body></w:document>"#,
        "<w:tr></w:tr>".repeat(20_001)
    );
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "row-flood.docx",
            build_docx(&row_flood, &[]),
            None,
            None,
        )
        .await,
        "document_unreadable",
    );

    let trailing = r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>junk"#;
    check_422(
        &import_doc(
            &ts.client,
            &wiki.id,
            "trailing.docx",
            build_docx(trailing, &[]),
            None,
            None,
        )
        .await,
        "document_unreadable",
    );

    let tree: Vec<PageNode> = ts
        .client
        .get(&format!("{TEST_WS}/wikis/{}/pages", wiki.id))
        .await
        .ok_json();
    assert!(tree.is_empty(), "rejected imports must create zero pages");
}

#[tokio::test]
async fn imports_macos_nfd_filename_and_body_as_nfc() {
    let ts = Setup::native().start().await.init_basic().await;
    let wiki = create_wiki(&ts.client, ContainerVisibility::Private, "NFC Wiki").await;
    let nfd_title = "\u{1112}\u{116C}\u{110B}\u{1174}\u{1105}\u{1169}\u{11A8}";
    let nfd_body = "\u{110E}\u{1169}\u{110B}\u{1161}\u{11AB} 본문입니다.";
    let payload = build_simple_hwpx(&[nfd_body]);

    let imported: Page = import_doc(
        &ts.client,
        &wiki.id,
        &format!("{nfd_title}.hwpx"),
        payload,
        None,
        None,
    )
    .await
    .created_json();

    assert_eq!(imported.title, "회의록", "derived wiki page title is NFC");
    let text = imported
        .body
        .as_ref()
        .map_or_default(fvoci_model::Body::text);
    assert!(
        text.contains("초안 본문입니다."),
        "imported body text is normalized to NFC: {text:?}"
    );
    assert!(
        !text.chars().any(|c| ('\u{1100}'..='\u{11FF}').contains(&c)),
        "no Hangul Jamo remain in imported body: {text:?}"
    );
    ts.teardown().await;
}
