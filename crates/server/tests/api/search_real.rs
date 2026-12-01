//! The search of what cards say against a real search server: Elasticsearch or
//! `OpenSearch` with the nori plugin, or Meilisearch, named by the environment. Ignored
//! unless asked for:
//!
//! ```text
//! FVOCI_SEARCH_TEST_URL=http://127.0.0.1:19207 \
//!   cargo test -p fvoci-server --test api search_real -- --ignored --nocapture
//!
//! FVOCI_SEARCH_TEST_ENGINE=meilisearch FVOCI_SEARCH_TEST_API_KEY=<key> \
//! FVOCI_SEARCH_TEST_URL=http://127.0.0.1:19217 \
//!   cargo test -p fvoci-server --test api search_real -- --ignored --nocapture
//! ```
//!
//! `FVOCI_SEARCH_TEST_ENGINE` is `opensearch` (the default) or `meilisearch`. With
//! `FVOCI_SEARCH_TEST_USERNAME` and `FVOCI_SEARCH_TEST_PASSWORD` the server signs in with
//! them (not to Meilisearch); with `FVOCI_SEARCH_TEST_API_KEY` by a key (`ApiKey` to the
//! first, `Bearer` to the second). The test makes an index of its own name and removes
//! it at the end. It writes cards of a board and pages of a wiki through the API, waits
//! until the server has sent them, and asks the questions of [`QUESTIONS`]: the ones
//! marked as required must find their card or page, and all of them are written, with
//! what they found, to the file `FVOCI_SEARCH_TEST_REPORT` names (a table, for the
//! record of what the search server finds as it is configured here). A card of the
//! root workspace shows that the workspaces are searched apart. Then a page, the boards
//! and the wiki go to the trash, and their documents with them.

use std::fmt::Write as _;
use std::time::Duration;

use fvoci_model::{
    Card, Container, ContainerKind, ContainerVisibility, SearchHit, SearchKind, new_id,
};
use fvoci_server::config::search::SearchSettings;
use serde_json::{Value, json};

use crate::boards::new_board;
use crate::common::{ROOT_WORKSPACE_ID, ROOT_WS, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer};
use crate::content_search::{new_card, search};
use crate::search_pages::{new_page, new_wiki};

/// The titles of [`WRITTEN`] that are pages of a wiki; the others are cards of a board.
const PAGES: [&str; 5] = [
    "고객 응대 안내",
    "휴가 정책",
    "장애 보고서",
    "디자인 시스템",
    "당근마켓 연동",
];

/// What is written: a title and a body.
const WRITTEN: [(&str, &str); 13] = [
    (
        "고객 응대 안내",
        "결제 후 7일이 지나면 환불규정을 따라 처리합니다.",
    ),
    (
        "배포 일정",
        "다음 주 화요일에 서버를 배포합니다. 배포 전 점검표를 확인하세요.",
    ),
    (
        "회의록 11월",
        "검색엔진 도입을 논의했다. 형태소분석기는 nori를 쓴다.",
    ),
    (
        "API 가이드",
        "REST API v2.1의 인증은 OAuth 토큰으로 한다. Rate limit은 분당 60회.",
    ),
    (
        "신입사원 온보딩",
        "입사 첫 주에는 개발환경을 설정하고 팀원들과 점심을 먹습니다.",
    ),
    (
        "휴가 정책",
        "연차휴가는 입사일 기준으로 15일이 주어진다. 반차도 쓸 수 있다.",
    ),
    (
        "장애 보고서",
        "데이터베이스 연결이 끊어져서 로그인할 수 없었습니다. 원인은 커넥션풀 고갈이었다.",
    ),
    (
        "디자인 시스템",
        "버튼의 색상과 글꼴 크기를 정리했다. 다크모드도 지원한다.",
    ),
    (
        "삼성전자 미팅",
        "삼성전자와 서울특별시 강남구에서 미팅. 계약서 초안을 검토했다.",
    ),
    (
        "프로젝트 회고",
        "잘한 점: 일정을 지켰다. 아쉬운 점: 테스트가 부족했다.",
    ),
    (
        "Kubernetes 운영",
        "쿠버네티스 클러스터를 업그레이드했다. Pod가 재시작되었다.",
    ),
    ("맛집 목록", "회사 근처 김치찌개 집과 떡볶이 집."),
    (
        "당근마켓 연동",
        "당근마켓 API로 카카오톡 알림을 보낸다. fvoci 서버와 잇는다.",
    ),
];

/// What a question is to find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The card of this title, or the test fails: what the search was built for.
    Required(&'static str),
    /// The card of this title, if nori reads the words as hoped: recorded either way.
    Hoped(&'static str),
    /// No card, or the test fails: the words are in none.
    Nothing,
}

/// The questions: what is typed, what it is to find, and what it tries.
const QUESTIONS: [(&str, Expect, &str); 34] = [
    (
        "환불 규정",
        Expect::Required("고객 응대 안내"),
        "붙여 쓴 낱말과 조사",
    ),
    (
        "환불규정",
        Expect::Required("고객 응대 안내"),
        "붙여 쓴 그대로",
    ),
    (
        "환불",
        Expect::Required("고객 응대 안내"),
        "복합어의 앞 낱말",
    ),
    (
        "규정을",
        Expect::Required("고객 응대 안내"),
        "조사를 단 질문",
    ),
    ("배포", Expect::Required("배포 일정"), "제목과 본문의 명사"),
    ("배포하다", Expect::Hoped("배포 일정"), "용언의 다른 활용"),
    (
        "검색 엔진",
        Expect::Required("회의록 11월"),
        "붙여 쓴 복합어를 띄어서",
    ),
    ("검색엔진", Expect::Required("회의록 11월"), "복합어 그대로"),
    (
        "형태소 분석",
        Expect::Hoped("회의록 11월"),
        "세 낱말 복합어의 일부",
    ),
    (
        "nori",
        Expect::Required("회의록 11월"),
        "한글 사이의 영어 낱말",
    ),
    (
        "API 인증",
        Expect::Required("API 가이드"),
        "영어와 한국어 섞임",
    ),
    ("v2.1", Expect::Required("API 가이드"), "판 번호"),
    ("oauth", Expect::Required("API 가이드"), "소문자로 친 영어"),
    ("rate limit", Expect::Required("API 가이드"), "영어 두 낱말"),
    (
        "개발 환경",
        Expect::Required("신입사원 온보딩"),
        "붙여 쓴 복합어와 조사",
    ),
    (
        "먹었다",
        Expect::Hoped("신입사원 온보딩"),
        "용언의 다른 시제",
    ),
    ("휴가", Expect::Required("휴가 정책"), "복합어의 뒤 낱말"),
    ("연차", Expect::Hoped("휴가 정책"), "복합어의 앞 낱말"),
    ("로그인", Expect::Required("장애 보고서"), "외래어와 용언"),
    (
        "커넥션 풀",
        Expect::Hoped("장애 보고서"),
        "사전에 없을 외래어 복합어",
    ),
    ("다크 모드", Expect::Hoped("디자인 시스템"), "외래어 복합어"),
    ("삼성", Expect::Hoped("삼성전자 미팅"), "고유 명사의 일부"),
    (
        "강남",
        Expect::Hoped("삼성전자 미팅"),
        "행정 구역 이름의 일부",
    ),
    (
        "쿠버네티스",
        Expect::Required("Kubernetes 운영"),
        "외래어 한글 표기",
    ),
    (
        "kubernetes",
        Expect::Required("Kubernetes 운영"),
        "제목의 영어, 소문자로",
    ),
    ("김치 찌개", Expect::Hoped("맛집 목록"), "붙여 쓴 음식 이름"),
    (
        "당근마켓",
        Expect::Required("당근마켓 연동"),
        "사전에 없는 상호",
    ),
    (
        "당근",
        Expect::Hoped("당근마켓 연동"),
        "사전에 없는 상호의 일부",
    ),
    (
        "fvoci",
        Expect::Required("당근마켓 연동"),
        "사전에 없는 영어 이름",
    ),
    (
        "카톡",
        Expect::Hoped("당근마켓 연동"),
        "줄임말(동의어가 있어야 찾는다)",
    ),
    ("환급", Expect::Nothing, "글자가 비슷한 다른 낱말"),
    ("배", Expect::Nothing, "낱말의 첫 글자"),
    (
        "?",
        Expect::Nothing,
        "낱말 없이 부호뿐: 낱말이 없는 질의는 모든 문서를 돌려주면 안 된다",
    ),
    ("...", Expect::Nothing, "낱말 없이 부호뿐(여럿)"),
];

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Which search server the test is run against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Engine {
    OpenSearch,
    Meilisearch,
}

impl Engine {
    fn from_env() -> Self {
        match env("FVOCI_SEARCH_TEST_ENGINE").as_deref() {
            None | Some("opensearch") => Self::OpenSearch,
            Some("meilisearch") => Self::Meilisearch,
            Some(other) => {
                panic!("FVOCI_SEARCH_TEST_ENGINE is opensearch or meilisearch, not {other:?}")
            }
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::OpenSearch => "opensearch",
            Self::Meilisearch => "meilisearch",
        }
    }
}

/// A request to the search server itself, signed in as the server is.
fn direct(
    settings: &SearchSettings,
    method: reqwest::Method,
    path: &str,
) -> reqwest::RequestBuilder {
    let request = reqwest::Client::new()
        .request(method, format!("{}{path}", settings.search_url))
        .timeout(Duration::from_secs(30));
    if !settings.search_api_key.is_empty() {
        let scheme = if settings.search_engine == "meilisearch" {
            "Bearer"
        } else {
            "ApiKey"
        };
        request.header(
            "authorization",
            format!("{scheme} {}", settings.search_api_key),
        )
    } else if settings.search_username.is_empty() {
        request
    } else {
        request.basic_auth(&settings.search_username, Some(&settings.search_password))
    }
}

/// What the search server says it is: its distribution and version.
async fn flavor(settings: &SearchSettings, engine: Engine) -> String {
    match engine {
        Engine::OpenSearch => {
            let version: Value = direct(settings, reqwest::Method::GET, "/")
                .send()
                .await
                .expect("the search server answers")
                .json()
                .await
                .expect("what it is");
            format!(
                "{} {}",
                version["version"]["distribution"]
                    .as_str()
                    .unwrap_or("elasticsearch"),
                version["version"]["number"].as_str().unwrap_or("?")
            )
        }
        Engine::Meilisearch => {
            let version: Value = direct(settings, reqwest::Method::GET, "/version")
                .send()
                .await
                .expect("the search server answers")
                .json()
                .await
                .expect("what it is");
            format!(
                "meilisearch {}",
                version["pkgVersion"].as_str().unwrap_or("?")
            )
        }
    }
}

/// Has the upkeep send what changed until nothing is left, and the index show it.
async fn sent_and_shown(th: &TestServer, settings: &SearchSettings, engine: Engine) {
    let everyone = th.app.housekeeping();
    for _ in 0..50 {
        fvoci_server::search::tend(&th.app).await;
        let counts = everyone.store().search_outbox_counts().await;
        if counts.expect("counted").waiting == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Meilisearch shows a write when its task has succeeded, which the upkeep waits for.
    if engine == Engine::OpenSearch {
        let index = &settings.search_index;
        direct(
            settings,
            reqwest::Method::POST,
            &format!("/{index}/_refresh"),
        )
        .send()
        .await
        .expect("the index is refreshed");
    }
}

/// How many documents of cards and pages the index of the test holds.
async fn count(settings: &SearchSettings, engine: Engine) -> usize {
    let index = &settings.search_index;
    match engine {
        Engine::OpenSearch => {
            let counted: Value =
                direct(settings, reqwest::Method::GET, &format!("/{index}/_count"))
                    .send()
                    .await
                    .expect("the search server counts")
                    .json()
                    .await
                    .expect("a count");
            usize::try_from(counted["count"].as_u64().expect("a number")).expect("a count")
        }
        Engine::Meilisearch => {
            let stats: Value = direct(
                settings,
                reqwest::Method::GET,
                &format!("/indexes/{index}/stats"),
            )
            .send()
            .await
            .expect("the search server counts")
            .json()
            .await
            .expect("the statistics");
            let all = usize::try_from(stats["numberOfDocuments"].as_u64().expect("a number"))
                .expect("a count");
            // The document that marks the index is no card and no page.
            all.checked_sub(1).expect("the marker is there")
        }
    }
}

/// Removes the index of the test, and waits until it is gone.
async fn remove_index(settings: &SearchSettings, engine: Engine) {
    let index = &settings.search_index;
    match engine {
        Engine::OpenSearch => {
            let removed = direct(settings, reqwest::Method::DELETE, &format!("/{index}"))
                .send()
                .await
                .expect("the index of the test is removed");
            assert!(removed.status().is_success(), "{}", removed.status());
        }
        Engine::Meilisearch => {
            let queued: Value = direct(
                settings,
                reqwest::Method::DELETE,
                &format!("/indexes/{index}"),
            )
            .send()
            .await
            .expect("the index of the test is removed")
            .json()
            .await
            .expect("a task");
            let task = queued["taskUid"].as_u64().expect("a task number");
            for _ in 0..100 {
                let state: Value =
                    direct(settings, reqwest::Method::GET, &format!("/tasks/{task}"))
                        .send()
                        .await
                        .expect("the task is asked about")
                        .json()
                        .await
                        .expect("its state");
                match state["status"].as_str() {
                    Some("succeeded") => return,
                    Some("failed" | "canceled") => panic!("the index was not removed: {state}"),
                    _ => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
            panic!("the index of the test was not removed in time");
        }
    }
}

/// A snippet with what matched between brackets.
fn shown(hit: &SearchHit) -> String {
    hit.snippet.iter().fold(String::new(), |mut text, part| {
        if part.matched {
            let _ = write!(text, "[{}]", part.text);
        } else {
            text.push_str(&part.text);
        }
        text
    })
}

/// The titles of what a search found.
fn titles(hits: &[SearchHit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.title.as_str()).collect()
}

/// The cards of a board and the pages of a wiki that [`WRITTEN`] lists, through the API:
/// the identifier of the first page, which the test trashes by itself.
async fn write_the_world(th: &TestServer, board: &Container, wiki: &str) -> String {
    let mut first_page = String::new();
    for (title, text) in WRITTEN {
        if PAGES.contains(&title) {
            let page = new_page(&th.client, wiki, "", title, text).await;
            if first_page.is_empty() {
                first_page = page.id;
            }
        } else {
            new_card(&th.client, &board.id, title, text).await;
        }
    }
    first_page
}

/// A card with a body as long as one may be, whose last word is [`END_OF_THE_LONGEST`].
async fn write_the_longest_body(th: &TestServer, board: &Container) {
    // A body as long as one may be: longer than what the highlighter of either search
    // server reads unless the index says otherwise.
    let word = format!(" {END_OF_THE_LONGEST}");
    let line = "refund policy words ";
    // The JSON around the text of a body of one paragraph.
    let frame =
        r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":""}]}]}"#;
    let room = fvoci_model::BODY_MAX_BYTES - frame.len() - word.len();
    let long = format!(
        "{}{}{word}",
        line.repeat(room / line.len()),
        "x".repeat(room % line.len())
    );
    assert_eq!(
        long.len() + frame.len(),
        fvoci_model::BODY_MAX_BYTES,
        "a body as long as one may be"
    );
    new_card(&th.client, &board.id, "긴 본문", &long).await;
}

/// The last word of the longest body.
const END_OF_THE_LONGEST: &str = "zyzzyva";

/// The word that a card of each of two workspaces holds.
const ISOLATED: &str = "격리실험";

/// A card of the root workspace and a card of the test workspace that hold the same
/// word, each found in its own workspace and never in the other. The root workspace's
/// board: for the test to trash.
async fn write_two_workspaces(th: &TestServer, board: &Container) -> Container {
    let root = th
        .create_board(ROOT_WORKSPACE_ID, ContainerVisibility::Private)
        .await;
    let body = json!({"type": "doc", "content": [
        {"type": "paragraph", "content": [{"type": "text", "text": ISOLATED}]},
    ]});
    let _: Card = th
        .client
        .post(
            &format!("{ROOT_WS}/boards/{}/cards", root.id),
            &json!({"title": "다른 워크스페이스의 카드", "body": body}),
        )
        .await
        .created_json();
    new_card(&th.client, &board.id, "이 워크스페이스의 카드", ISOLATED).await;
    root
}

/// Asks the questions of [`QUESTIONS`]: the table of what they found, and the questions
/// that missed what they were required to find.
async fn ask_the_questions(th: &TestServer, flavor: &str) -> (String, Vec<&'static str>) {
    let mut table = format!(
        "### {flavor}\n\n| 질문 | 보려는 것 | 찾을 것 | 바란 대로인가 | 찾은 것(순서대로) | 조각 |\n|---|---|---|---|---|---|\n"
    );
    let mut missed = Vec::new();
    for (question, expect, tries) in QUESTIONS {
        let hits: Vec<SearchHit> = search(&th.client, TEST_WS, question).await.ok_json();
        let found = titles(&hits);
        let (wanted, required) = match expect {
            Expect::Required(title) => (title, true),
            Expect::Hoped(title) => (title, false),
            Expect::Nothing => {
                if !hits.is_empty() {
                    missed.push(question);
                }
                let _ = writeln!(
                    table,
                    "| {question} | {tries} | (없음) | {} | {} | |",
                    if hits.is_empty() { "예" } else { "아니오" },
                    found.join(", "),
                );
                continue;
            }
        };
        let (kind, word) = if PAGES.contains(&wanted) {
            (SearchKind::Page, "페이지")
        } else {
            (SearchKind::Card, "카드")
        };
        let hit = hits
            .iter()
            .find(|hit| hit.title == wanted && hit.kind == kind);
        if required && hit.is_none() {
            missed.push(question);
        }
        let _ = writeln!(
            table,
            "| {question} | {tries} | {wanted} ({word}){} | {} | {} | {} |",
            if required { "" } else { ", 바람" },
            if hit.is_some() { "예" } else { "아니오" },
            found.join(", "),
            hit.map_or_default(shown),
        );
    }
    (table, missed)
}

#[tokio::test]
#[ignore = "needs a search server, named by FVOCI_SEARCH_TEST_URL"]
#[expect(
    clippy::too_many_lines,
    reason = "one run against one search server: write, wait, ask, record"
)]
async fn korean_questions_find_their_cards_on_a_real_search_server() {
    let engine = Engine::from_env();
    let url = env("FVOCI_SEARCH_TEST_URL").expect("FVOCI_SEARCH_TEST_URL names the search server");
    let settings = SearchSettings {
        search_url: url,
        search_engine: engine.name().to_owned(),
        search_username: env("FVOCI_SEARCH_TEST_USERNAME").unwrap_or_default(),
        search_password: env("FVOCI_SEARCH_TEST_PASSWORD").unwrap_or_default(),
        search_api_key: env("FVOCI_SEARCH_TEST_API_KEY").unwrap_or_default(),
        search_index: format!("fvoci-test-{}", &new_id()[24..]),
        search_requests_per_second: 0,
        upkeep_by_hand: true,
        ..SearchSettings::default()
    };
    let flavor = flavor(&settings, engine).await;
    let th = Setup::native()
        .search(settings.clone())
        .start()
        .await
        .init_basic()
        .await;
    fvoci_server::search::tend(&th.app).await;
    let board: Container = th
        .client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Private,
            "한국어",
        ))
        .await
        .created_json();
    let wiki = new_wiki(&th.client).await;
    let refund_page = write_the_world(&th, &board, &wiki).await;
    write_the_longest_body(&th, &board).await;
    let root_board = write_two_workspaces(&th, &board).await;
    sent_and_shown(&th, &settings, engine).await;
    let at_the_end: Vec<SearchHit> = search(&th.client, TEST_WS, END_OF_THE_LONGEST)
        .await
        .ok_json();
    let at_the_start: Vec<SearchHit> = search(&th.client, TEST_WS, "refund").await.ok_json();
    let here: Vec<SearchHit> = search(&th.client, TEST_WS, ISOLATED).await.ok_json();
    let there: Vec<SearchHit> = search(&th.client, ROOT_WS, ISOLATED).await.ok_json();

    let (mut table, missed) = ask_the_questions(&th, &flavor).await;
    // The case the search was asked for, with the piece of the body that matched.
    let refund: Vec<SearchHit> = search(&th.client, TEST_WS, "환불 규정").await.ok_json();
    // Its page goes to the trash, and then the boards and the wiki with the others: the
    // search server holds none of them any more.
    th.client
        .delete(&format!("{TEST_WS}/wikis/{wiki}/pages/{refund_page}"))
        .await
        .check_no_content();
    sent_and_shown(&th, &settings, engine).await;
    let trashed: Vec<SearchHit> = search(&th.client, TEST_WS, "환불 규정").await.ok_json();
    let others = count(&settings, engine).await;
    for container in [&board.id, &wiki] {
        th.client
            .delete(&format!("{TEST_WS}/containers/{container}"))
            .await
            .check_no_content();
    }
    th.client
        .delete(&format!("{ROOT_WS}/containers/{}", root_board.id))
        .await
        .check_no_content();
    sent_and_shown(&th, &settings, engine).await;
    let none = count(&settings, engine).await;
    remove_index(&settings, engine).await;
    th.teardown().await;

    table.push_str("\nThe longest body and the workspaces:\n\n| search | found |\n|---|---|\n");
    for (what, hits) in [
        ("refund (the start of the longest body)", &at_the_start),
        ("zyzzyva (the last word of the longest body)", &at_the_end),
        (ISOLATED, &here),
        ("(the same, searched in the root workspace)", &there),
    ] {
        let _ = writeln!(table, "| {what} | {} |", titles(hits).join(", "));
    }
    if let Some(report) = env("FVOCI_SEARCH_TEST_REPORT") {
        std::fs::write(&report, &table).expect("the table is written");
    }
    // The first words of the longest body are found, and shown in a piece of it.
    assert_eq!(titles(&at_the_start), ["긴 본문"], "on {flavor}");
    assert!(
        at_the_start[0].snippet.iter().any(|part| part.matched),
        "and marked in its piece"
    );
    let shown_chars: usize = at_the_start[0]
        .snippet
        .iter()
        .map(|part| part.text.chars().count())
        .sum();
    assert!(
        shown_chars < 1000,
        "a piece, not the body: {shown_chars} characters"
    );
    match engine {
        Engine::OpenSearch => {
            assert_eq!(
                titles(&at_the_end),
                ["긴 본문"],
                "a word at the end of the longest body is found, and the search answered"
            );
            assert!(
                at_the_end[0].snippet.iter().any(|part| part.matched),
                "and marked in its piece"
            );
        }
        // Meilisearch indexes the first 65,535 words of an attribute: the search is
        // answered, and finds the word where it is within them only.
        Engine::Meilisearch => assert!(at_the_end.len() <= 1, "{at_the_end:?}"),
    }
    assert_eq!(titles(&here), ["이 워크스페이스의 카드"], "on {flavor}");
    assert_eq!(titles(&there), ["다른 워크스페이스의 카드"], "on {flavor}");
    assert_eq!(trashed, [], "a page in the trash is found no more");
    assert_eq!(
        others,
        WRITTEN.len() + 2,
        "the document of the page in the trash was removed, and no other: the longest \
         body and the two of the workspaces are the two more"
    );
    assert_eq!(
        none, 0,
        "the documents of what is in the trash were removed"
    );
    assert_eq!(missed, Vec::<&str>::new(), "on {flavor}:\n{table}");
    let refund = refund.first().expect("the page of the refund rules");
    assert_eq!(refund.title, "고객 응대 안내");
    assert_eq!(
        (refund.kind, refund.container_kind, &refund.container_id),
        (SearchKind::Page, ContainerKind::Wiki, &wiki)
    );
    assert!(
        refund
            .snippet
            .iter()
            .any(|part| part.matched && part.text.contains("환불")),
        "the piece of the body marks what matched: {:?}",
        refund.snippet
    );
}
