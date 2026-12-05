//! Read-token HTTP paths use the token's board or wiki and never reveal people.

use reqwest::multipart::{Form, Part};
use serde_json::json;

use super::Case;

pub(super) async fn exercise(case: &mut Case) {
    let made = case
        .run(
            "createBoard",
            &[],
            json!({"title": format!("{} shared", case.label), "visibility": "private"}),
        )
        .await
        .value();
    let board = case.remember(&made, "id");
    let at = &[("boardId", board.as_str())];
    let made = case
        .run(
            "createCard",
            at,
            // A text, so that the card has a preview.
            json!({"title": format!("{} shared card", case.label), "body": {"type": "doc",
                "content": [{"type": "paragraph", "content": [{"type": "text", "text": "seen"}]}]}}),
        )
        .await
        .value();
    let card = case.remember(&made, "id");
    let sharing = case
        .run("setPublicLink", at, json!({"enabled": true}))
        .await
        .value();
    let token = sharing["token"].as_str().expect("read token");
    for (operation, expected) in [
        ("getSharedContainer", &board),
        ("getSharedBlocks", &card),
        ("getSharedCards", &card),
        ("getSharedCardPreviews", &card),
    ] {
        let mut request = super::with_query(case.request(operation, at), "readToken", token);
        if operation == "getSharedBlocks" {
            // A link reads its blocks a shape at a time: here the card by itself.
            request = super::with_query(request, "blockId", &card);
        }
        let response = case.send(operation, request).await;
        assert!(
            response.text().contains(expected),
            "{operation} returns its own content"
        );
        assert!(
            !response.text().contains(&case.user),
            "{operation} hides user IDs even with a session"
        );
        assert!(
            !response.text().contains(&case.workspace),
            "{operation} hides the workspace"
        );
    }
    let payload = format!("{} shared file", case.label).into_bytes();
    let name = format!("{}-shared.txt", case.label);
    let request = case
        .request("uploadFile", at)
        .multipart(Form::new().part("file", Part::bytes(payload.clone()).file_name(name.clone())));
    let uploaded = case.send("uploadFile", request).await.value();
    let file = case.remember(&uploaded, "fileId");
    let at = &[("boardId", board.as_str()), ("fileId", file.as_str())];
    let request = super::with_query(case.request("getSharedFile", at), "readToken", token);
    let read = case.send("getSharedFile", request).await;
    assert_eq!(
        read.body, payload,
        "public file belongs to this organization"
    );
    let request = super::with_query(case.request("getSharedFileRecord", at), "readToken", token);
    let info = case.send("getSharedFileRecord", request).await.value();
    assert_eq!(info["name"], name, "public file metadata names this upload");
}

/// A wiki's link reads its tree and its pages, of this organization, naming nobody.
pub(super) async fn exercise_wiki(case: &mut Case) {
    let made = case
        .run(
            "createWiki",
            &[],
            json!({"title": format!("{} shared wiki", case.label), "visibility": "private"}),
        )
        .await
        .value();
    let wiki = case.remember(&made, "id");
    let made = case
        .run(
            "createPage",
            &[("wikiId", wiki.as_str())],
            json!({"title": format!("{} shared page", case.label)}),
        )
        .await
        .value();
    let page = case.remember(&made, "id");
    let at = &[("containerId", wiki.as_str())];
    let sharing = case
        .run("setPublicLink", at, json!({"enabled": true}))
        .await
        .value();
    let token = sharing["token"].as_str().expect("read token");
    let of_page = &[("containerId", wiki.as_str()), ("pageId", page.as_str())];
    for (operation, params, expected) in [
        ("getSharedPageTree", &at[..], &page),
        ("getSharedPage", &of_page[..], &page),
    ] {
        let request = super::with_query(case.request(operation, params), "readToken", token);
        let response = case.send(operation, request).await;
        assert!(
            response.text().contains(expected.as_str()),
            "{operation} returns its own content"
        );
        assert!(
            !response.text().contains(&case.user),
            "{operation} hides user IDs even with a session"
        );
        assert!(
            !response.text().contains(&case.workspace),
            "{operation} hides the workspace"
        );
    }
}

/// A course's link reads its outline and its units, of this organization, naming nobody.
pub(super) async fn exercise_course(case: &mut Case) {
    let made = case
        .run(
            "createCourse",
            &[],
            json!({"title": format!("{} shared course", case.label), "visibility": "private"}),
        )
        .await
        .value();
    let course = case.remember(&made, "id");
    let made = case
        .run(
            "createUnit",
            &[("courseId", course.as_str())],
            json!({"title": format!("{} shared unit", case.label)}),
        )
        .await
        .value();
    let unit = case.remember(&made, "id");
    let at = &[("containerId", course.as_str())];
    let sharing = case
        .run("setPublicLink", at, json!({"enabled": true}))
        .await
        .value();
    let token = sharing["token"].as_str().expect("read token");
    let of_unit = &[("containerId", course.as_str()), ("unitId", unit.as_str())];
    for (operation, params, expected) in [
        ("getSharedUnitTree", &at[..], &unit),
        ("getSharedUnit", &of_unit[..], &unit),
    ] {
        let request = super::with_query(case.request(operation, params), "readToken", token);
        let response = case.send(operation, request).await;
        assert!(
            response.text().contains(expected.as_str()),
            "{operation} returns its own content"
        );
        assert!(
            !response.text().contains(&case.user),
            "{operation} hides user IDs even with a session"
        );
        assert!(
            !response.text().contains(&case.workspace),
            "{operation} hides the workspace"
        );
    }
}

/// An intake form of a board of the founder's: made, listed and changed by its admin,
/// read and filled in by its address, which names nothing of the workspace or of who
/// made it, agreeing to its words, which the admin reads with the card; then given a
/// new address and deleted.
pub(super) async fn exercise_forms(case: &mut Case) {
    let made = case
        .run(
            "createBoard",
            &[],
            json!({"title": format!("{} intake", case.label), "visibility": "private"}),
        )
        .await
        .value();
    let board = case.remember(&made, "id");
    let at = &[("boardId", board.as_str())];
    let made = case
        .run(
            "createBoardForm",
            at,
            json!({"title": format!("{} intake form", case.label),
                "consentRequired": true, "consentText": "I agree"}),
        )
        .await
        .value();
    let form = case.remember(&made, "id");
    let token = made["token"].as_str().expect("the form's token").to_owned();
    case.present("listBoardForms", at, &form).await;
    let of_form = &[("boardId", board.as_str()), ("formId", form.as_str())];
    case.run(
        "updateBoardForm",
        of_form,
        json!({"description": "Tell us"}),
    )
    .await;
    let address = &[("token", token.as_str())];
    let read = case.run("getPublicForm", address, json!({})).await;
    for named in [&case.workspace, &case.user, &board] {
        assert!(
            !read.text().contains(named.as_str()),
            "a form's address names nothing of its board"
        );
    }
    let digest = read.value()["consentDigest"]
        .as_str()
        .expect("the digest of the form's words")
        .to_owned();
    case.run(
        "submitPublicForm",
        address,
        json!({"title": format!("{} sent by the form", case.label),
            "consentAccepted": true, "consentDigest": digest}),
    )
    .await;
    let cards = case.run("getCards", at, json!({})).await.value();
    let card = cards
        .as_array()
        .and_then(|cards| cards.first())
        .and_then(|card| card["id"].as_str())
        .expect("the card the form took")
        .to_owned();
    let of_card = &[("boardId", board.as_str()), ("cardId", card.as_str())];
    let agreed = case.run("getCardFormConsent", of_card, json!({})).await;
    assert_eq!(
        agreed.value()["consentText"],
        json!("I agree"),
        "the admin reads the words the card was sent agreeing to"
    );
    case.run("rotateBoardFormToken", of_form, json!({})).await;
    case.run("deleteBoardForm", of_form, json!({})).await;
}
