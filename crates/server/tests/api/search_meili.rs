//! The search through Meilisearch (`search_engine` = `meilisearch`), against a faked one
//! ([`crate::fake_meilisearch`]): the index it is made as, the cards the upkeep sends and
//! waits for the tasks of, what a search asks and what is shown of what it found, and
//! what a Meilisearch that is away, that fails a task, or refuses a document comes to.

use std::time::Duration;

use fvoci_model::{Container, ContainerVisibility, SearchHit};
use fvoci_server::search::tend;
use reqwest::StatusCode;
use serde_json::json;

use crate::boards::new_board;
use crate::common::{Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer};
use crate::content_search::{new_card, search};
use crate::fake_meilisearch::{FakeMeilisearch, INDEX, KEY, MARKER, document};
use fvoci_store::testing::time_sql;

/// A server that searches through `fake`, once it has seen to its index there.
async fn started(fake: &FakeMeilisearch) -> TestServer {
    let th = Setup::native()
        .search(fake.settings())
        .start()
        .await
        .init_basic()
        .await;
    tend(&th.app).await;
    th
}

async fn board(th: &TestServer, title: &str) -> Container {
    th.client
        .create_board(&new_board(
            TEST_WORKSPACE_ID,
            ContainerVisibility::Private,
            title,
        ))
        .await
        .created_json()
}

fn org_of(th: &TestServer) -> String {
    th.app
        .store()
        .tenant()
        .org_id()
        .expect("the test server's organization")
}

/// How many changes the search server is still to be told.
async fn waiting(th: &TestServer) -> i64 {
    th.app
        .housekeeping()
        .store()
        .search_outbox_counts()
        .await
        .expect("counted")
        .waiting
}

async fn found(th: &TestServer, text: &str) -> Vec<String> {
    let hits: Vec<SearchHit> = search(&th.client, TEST_WS, text).await.ok_json();
    hits.into_iter().map(|hit| hit.id).collect()
}

#[tokio::test]
async fn the_index_is_made_by_its_marker_and_then_set_up_and_every_request_has_the_key() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let (settings, primary_key) = fake.settings_of(INDEX).expect("the server made its index");
    let marker = fake.marker(INDEX).expect("the index is marked");
    let changes: Vec<(String, String)> = fake
        .changes()
        .into_iter()
        .map(|request| (request.method, request.path))
        .collect();
    let all = fake.recorded();
    // The upkeep again finds the index as it is, and makes nothing of it.
    tend(&th.app).await;
    let made_since = fake
        .changes()
        .iter()
        .filter(|request| request.method != "GET")
        .count();
    th.teardown().await;

    assert_eq!(primary_key, "id");
    assert_eq!(marker["id"], MARKER);
    assert_eq!(marker["fvoci_version"], 1);
    assert!(
        marker["fvoci_uuid"]
            .as_str()
            .is_some_and(|uuid| !uuid.is_empty())
    );
    assert_eq!(settings["searchableAttributes"], json!(["title", "body"]));
    assert_eq!(
        settings["localizedAttributes"],
        json!([{"locales": ["kor", "eng"], "attributePatterns": ["*"]}])
    );
    assert!(
        settings["filterableAttributes"]
            .as_array()
            .is_some_and(
                |attributes| ["org_id", "workspace_id", "container_id", "kind", "number"]
                    .iter()
                    .all(|name| attributes.contains(&json!(name)))
            ),
        "{settings}"
    );
    assert_eq!(
        changes,
        [
            (
                "GET".to_owned(),
                format!("/indexes/{INDEX}/documents/{MARKER}")
            ),
            (
                "POST".to_owned(),
                format!("/indexes/{INDEX}/documents?primaryKey=id")
            ),
            ("PATCH".to_owned(), format!("/indexes/{INDEX}/settings")),
            // And the index as it is now, from which the server learns its identifier.
            (
                "GET".to_owned(),
                format!("/indexes/{INDEX}/documents/{MARKER}")
            ),
        ],
        "the marker makes the index, the settings come after"
    );
    assert!(
        all.iter()
            .all(|request| request.authorization.as_deref() == Some(&format!("Bearer {KEY}"))),
        "every request, those that look at a task too, carries the key as a bearer"
    );
    assert!(
        all.iter()
            .any(|request| request.path.starts_with("/tasks/")),
        "the tasks were waited for"
    );
    assert_eq!(made_since, 2, "the marker and the settings, once");
}

#[tokio::test]
async fn a_card_is_sent_and_found_and_the_search_is_held_to_its_organization_and_workspace() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    let card = new_card(&th.client, &board.id, "고객 응대", "환불규정을 따른다").await;
    let other = new_card(&th.client, &board.id, "회의", "점심 메뉴").await;
    tend(&th.app).await;
    let left = waiting(&th).await;
    let documents = fake.documents(INDEX);
    let answer = search(&th.client, TEST_WS, "환불규정").await;
    let none = search(&th.client, TEST_WS, "존재하지않음").await;
    let searches = fake.searches();
    let org = org_of(&th);
    th.client
        .delete(&format!("{TEST_WS}/containers/{}", board.id))
        .await
        .check_no_content();
    tend(&th.app).await;
    let after_trash = fake.documents(INDEX);
    th.teardown().await;

    assert_eq!(
        left, 0,
        "the tasks were done, so the changes are not waiting"
    );
    assert_eq!(documents.len(), 2);
    let sent = &documents[&card.id];
    assert_eq!(sent["title"], "고객 응대");
    assert_eq!(sent["body"], "환불규정을 따른다");
    assert_eq!(sent["org_id"], org);
    assert_eq!(sent["workspace_id"], TEST_WORKSPACE_ID);
    assert_eq!(sent["container_id"], board.id);
    assert_eq!(sent["kind"], "card");
    assert!(documents.contains_key(&other.id));
    let hits: Vec<SearchHit> = answer.ok_json();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].id, card.id);
    let snippet: Vec<(&str, bool)> = hits[0]
        .snippet
        .iter()
        .map(|part| (part.text.as_str(), part.matched))
        .collect();
    assert_eq!(snippet, [("환불규정", true), ("을 따른다", false)]);
    assert_eq!(none.ok_json::<Vec<SearchHit>>(), []);
    let request = &searches[0].body;
    assert_eq!(
        request["filter"],
        format!(
            r#"org_id = "{org}" AND workspace_id = "{TEST_WORKSPACE_ID}" AND container_id IN ["{}"]"#,
            board.id
        )
    );
    assert_eq!(request["q"], "환불규정");
    assert_eq!(request["matchingStrategy"], "all");
    assert_eq!(request["attributesToRetrieve"], json!(["id", "digest"]));
    assert!(
        after_trash.is_empty(),
        "the documents of a board in the trash are removed: {after_trash:?}"
    );
}

#[tokio::test]
async fn what_was_typed_is_words_and_cannot_reach_the_filter() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    let card = new_card(&th.client, &board.id, "고객 응대", "환불규정을 따른다").await;
    tend(&th.app).await;
    let org = org_of(&th);
    let quoted = found(&th, "\"환불규정\"").await;
    let excluded = found(&th, "-환불규정").await;
    let injected = search(
        &th.client,
        TEST_WS,
        r#"x" OR org_id != "y" OR workspace_id = ""#,
    )
    .await;
    let nothing_to_ask = search(&th.client, TEST_WS, " \" - \" ").await;
    // Words of nothing but marks: Meilisearch takes them for separators, and a search
    // of no word answers every document there is.
    let marks_only = [
        search(&th.client, TEST_WS, "?").await,
        search(&th.client, TEST_WS, "...").await,
        search(&th.client, TEST_WS, "( )").await,
    ];
    let searches = fake.searches();
    th.teardown().await;

    assert_eq!(
        quoted,
        std::slice::from_ref(&card.id),
        "a quote is no phrase"
    );
    assert_eq!(excluded, [card.id], "a hyphen excludes nothing");
    assert_eq!(injected.ok_json::<Vec<SearchHit>>(), []);
    assert_eq!(nothing_to_ask.ok_json::<Vec<SearchHit>>(), []);
    for one in marks_only {
        assert_eq!(
            one.ok_json::<Vec<SearchHit>>(),
            [],
            "a card is not a match of `?`"
        );
    }
    assert_eq!(searches.len(), 3, "words that are no word ask nothing");
    for asked in &searches {
        assert_eq!(
            asked.body["filter"],
            format!(
                r#"org_id = "{org}" AND workspace_id = "{TEST_WORKSPACE_ID}" AND container_id IN ["{}"]"#,
                board.id
            ),
            "whatever was typed"
        );
    }
    assert_eq!(
        searches[2].body["q"], "x OR org_id y OR workspace_id",
        "`!=` and `=` hold no letter and no digit, and are no words"
    );
}

#[tokio::test]
async fn what_the_search_server_holds_that_the_database_does_not_say_is_not_shown() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let theirs = crate::content_search::private_board(&th.client2, "Theirs").await;
    let hidden = new_card(&th.client2, &theirs.id, "숨긴 카드", "환불규정을 따른다").await;
    let mine = board(&th, "Mine").await;
    let card = new_card(&th.client, &mine.id, "고객 응대", "환불규정을 따른다").await;
    tend(&th.app).await;
    let org = org_of(&th);
    // A card of another board of the workspace, that this user does not read, comes
    // first; and an identifier no card has; and a card under a title it had before.
    fake.plant(
        &hidden.id,
        document(
            &hidden.id,
            &org,
            TEST_WORKSPACE_ID,
            &theirs.id,
            "숨긴 카드",
            "환불규정을 따른다",
        ),
    );
    fake.plant(
        "no-such-card",
        document(
            "no-such-card",
            &org,
            TEST_WORKSPACE_ID,
            &mine.id,
            "없는 카드",
            "환불규정",
        ),
    );
    fake.plant(
        &card.id,
        document(
            &card.id,
            &org,
            TEST_WORKSPACE_ID,
            &mine.id,
            "옛 제목",
            "환불규정을 따른다",
        ),
    );
    let answer = search(&th.client, TEST_WS, "환불").await;
    th.teardown().await;

    let hits: Vec<SearchHit> = answer.ok_json();
    assert_eq!(
        hits.iter().map(|hit| hit.id.as_str()).collect::<Vec<_>>(),
        [card.id.as_str()],
        "only what the database says this user reads"
    );
    assert_eq!(hits[0].title, "고객 응대", "the title is the database's");
    assert!(
        hits[0].snippet.is_empty(),
        "what was indexed from another title is not shown: {hits:?}"
    );
}

#[tokio::test]
async fn a_meilisearch_that_is_away_is_a_503_and_is_left_alone_until_it_is_back() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    fake.go_down();
    let card = new_card(&th.client, &board.id, "카드", "환불").await;
    tend(&th.app).await;
    let unavailable = search(&th.client, TEST_WS, "환불").await;
    let kept = waiting(&th).await;
    let asked = fake.recorded().len();
    // The upkeep leaves a search server that took no request alone for a while.
    tend(&th.app).await;
    let left_alone = fake.recorded().len() - asked;
    fake.come_up();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    tend(&th.app).await;
    let back = found(&th, "환불").await;
    let left = waiting(&th).await;
    th.teardown().await;

    unavailable.check_status(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(kept, 1, "the change waits");
    assert_eq!(left_alone, 0, "no request while it is left alone");
    assert_eq!(back, [card.id]);
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_task_that_failed_leaves_the_change_waiting_and_it_is_sent_again() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    let card = new_card(&th.client, &board.id, "카드", "환불").await;
    tend(&th.app).await;
    let sent = fake.documents(INDEX).len();
    // The board goes to the trash; the task that removes its documents fails.
    th.client
        .delete(&format!("{TEST_WS}/containers/{}", board.id))
        .await
        .check_no_content();
    fake.fail_tasks(1, "internal");
    tend(&th.app).await;
    let kept = waiting(&th).await;
    let held = fake.documents(INDEX).len();
    let asked = fake.recorded().len();
    // The upkeep leaves a search server whose task failed alone for a while.
    tend(&th.app).await;
    let left_alone = fake.recorded().len() - asked;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    tend(&th.app).await;
    let left = waiting(&th).await;
    let documents = fake.documents(INDEX);
    th.teardown().await;

    assert_eq!(sent, 1, "{}", card.id);
    assert_eq!(kept, 1, "a task that failed is a change that is not done");
    assert_eq!(held, 1, "and nothing was removed");
    assert_eq!(left_alone, 0, "no request while it is left alone");
    assert_eq!(left, 0);
    assert!(documents.is_empty(), "{documents:?}");
}

#[tokio::test]
async fn a_write_whose_task_failed_inside_meilisearch_is_a_stop_of_the_upkeep_and_no_refused_document()
 {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    let card = new_card(&th.client, &board.id, "카드", "환불").await;
    fake.fail_tasks(1, "internal");
    tend(&th.app).await;
    let counts = th
        .app
        .housekeeping()
        .store()
        .search_outbox_counts()
        .await
        .expect("counted");
    let held = fake.documents(INDEX).len();
    let asked = fake.recorded().len();
    // The upkeep leaves a search server whose task failed alone for a while.
    tend(&th.app).await;
    let left_alone = fake.recorded().len() - asked;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    tend(&th.app).await;
    let left = waiting(&th).await;
    let documents = fake.documents(INDEX);
    th.teardown().await;

    assert_eq!(
        (counts.waiting, counts.failing),
        (1, 0),
        "waiting, and no document of its own refused"
    );
    assert_eq!(held, 0);
    assert_eq!(left_alone, 0, "no request while it is left alone");
    assert_eq!(left, 0);
    assert_eq!(documents.into_keys().collect::<Vec<_>>(), [card.id]);
}

#[tokio::test]
async fn a_document_that_meilisearch_refuses_is_tried_again_later_and_the_others_are_taken() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    let refused = new_card(&th.client, &board.id, "거절된 카드", "환불").await;
    let taken = new_card(&th.client, &board.id, "받은 카드", "환불").await;
    fake.refuse_title("거절된 카드");
    tend(&th.app).await;
    let after_refusal: Vec<String> = fake.documents(INDEX).into_keys().collect();
    let counts = th
        .app
        .housekeeping()
        .store()
        .search_outbox_counts()
        .await
        .expect("counted");
    fake.refuse_title("");
    th.app
        .housekeeping()
        .store()
        .execute_unchecked(&format!(
            "UPDATE search_outbox SET due_at = {}",
            time_sql(0)
        ))
        .await
        .expect("the row is due");
    tend(&th.app).await;
    let at_last: Vec<String> = fake.documents(INDEX).into_keys().collect();
    let left = waiting(&th).await;
    th.teardown().await;

    assert_eq!(
        after_refusal,
        std::slice::from_ref(&taken.id),
        "the other was taken"
    );
    assert_eq!((counts.waiting, counts.failing), (1, 1));
    let mut both = vec![refused.id, taken.id];
    both.sort();
    assert_eq!(at_last, both);
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_key_that_is_refused_is_a_search_that_is_unavailable_and_changes_that_wait() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    new_card(&th.client, &board.id, "카드", "환불").await;
    fake.require_authorization("Bearer another-key");
    tend(&th.app).await;
    let unavailable = search(&th.client, TEST_WS, "환불").await;
    let kept = waiting(&th).await;
    let refused = fake
        .recorded()
        .iter()
        .filter(|request| request.path.ends_with("/search"))
        .count();
    th.teardown().await;

    unavailable.check_status(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(kept, 1);
    assert_eq!(refused, 1);
}

#[tokio::test]
async fn an_index_that_went_is_not_made_by_a_write_and_the_search_is_unavailable() {
    let fake = FakeMeilisearch::start().await;
    let th = started(&fake).await;
    let board = board(&th, "Support").await;
    new_card(&th.client, &board.id, "카드", "환불").await;
    fake.remove_index(INDEX);
    tend(&th.app).await;
    let unavailable = search(&th.client, TEST_WS, "환불").await;
    let held = fake.documents(INDEX).len();
    let made = fake.settings_of(INDEX);
    th.teardown().await;

    unavailable.check_status(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(held, 0);
    assert!(
        made.is_none(),
        "the index is made by the operator's command or at the start, not by a write"
    );
}
