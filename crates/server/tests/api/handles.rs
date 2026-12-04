//! Handles (`username`): an account that chooses none is given the first one made of
//! its address that nobody has and that is not its password, whether it is let in at
//! once or waits for its address to be confirmed; it changes its handle (`patchMe`)
//! to one nobody else has; white space a handle may not hold is refused wherever one
//! is chosen; and the guesses at the password of an account without an address are
//! counted at the account, whatever its handle is or becomes.

use fvoci_model::User;
use fvoci_store::SignupLookup;
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::common::{ApiResponse, PASSWORD, Setup, TestServer};
use crate::email_verification::{SIGNUP_PASSWORD, complete_elsewhere, link_token, verifying};
use crate::fake_smtp::FakeSmtp;

/// Accepts the member link `token` with a new account at `email` that chose no handle.
async fn accepted(th: &TestServer, token: &str, email: &str, password: &str) -> ApiResponse {
    th.anonymous()
        .post(
            "/invitations/accept",
            &json!({"token": token, "account": {"email": email, "password": password}}),
        )
        .await
}

/// The handle of the account at `email`, as its session is told.
async fn handle_at(th: &TestServer, email: &str) -> String {
    th.login(email, PASSWORD).await.me().await.username
}

#[tokio::test]
async fn an_account_that_chooses_no_handle_is_given_the_first_free_one_of_its_address() {
    let th = Setup::native().start().await;
    let first = json!({"email": "Young@a.test", "password": PASSWORD, "organizationName": "Ours"});
    let made: User = th
        .anonymous()
        .post("/register", &first)
        .await
        .created_json();
    assert_eq!(made.username, "young");
    let link = th.member_link().await;
    for email in ["young@b.test", "young+tag@c.test"] {
        accepted(&th, &link, email, PASSWORD).await.check_ok();
    }
    assert_eq!(handle_at(&th, "young@b.test").await, "young-2");
    assert_eq!(handle_at(&th, " YOUNG+tag@c.test ").await, "young-3");

    // A handle that is chosen is the person's as chosen, and the next made one goes
    // past it; one chosen that somebody has, in any letter case, is refused.
    let chosen = json!({"username": "Young-4", "email": "four@d.test", "password": PASSWORD});
    th.anonymous()
        .post(
            "/invitations/accept",
            &json!({"token": link, "account": chosen}),
        )
        .await
        .check_ok();
    assert_eq!(handle_at(&th, "four@d.test").await, "Young-4");
    accepted(&th, &link, "young@e.test", PASSWORD)
        .await
        .check_ok();
    assert_eq!(handle_at(&th, "young@e.test").await, "young-5");
    let taken = json!({"username": "YOUNG", "email": "other@f.test", "password": PASSWORD});
    let refused = th
        .anonymous()
        .post(
            "/invitations/accept",
            &json!({"token": link, "account": taken}),
        )
        .await;
    refused.check_status(StatusCode::CONFLICT);
    assert_eq!(
        refused.error_reason(),
        "username_taken",
        "{}",
        refused.text()
    );

    // An address that is somebody's stays theirs, whatever the handle.
    let refused = accepted(&th, &link, "YOUNG@a.test", PASSWORD).await;
    refused.check_status(StatusCode::CONFLICT);
    assert_eq!(refused.error_reason(), "email_taken", "{}", refused.text());
    th.teardown().await;
}

/// Registrations that wait for their address hold the handles they are given, against
/// accounts and each other, and keep them once confirmed; an address that is taken is
/// still `email_taken`, whatever handle was made.
#[tokio::test]
async fn registrations_that_wait_for_their_address_are_given_handles_of_their_own() {
    let smtp = FakeSmtp::start_on(0).await;
    let th = verifying(&smtp).await;
    let first = json!({
        "email": "kim@a.test", "password": SIGNUP_PASSWORD, "organizationName": "Kim works",
    });
    th.anonymous()
        .post("/register", &first)
        .await
        .check_status(StatusCode::ACCEPTED);
    let token = link_token(&smtp.received(1).await[0]);
    complete_elsewhere(&th, &token, SIGNUP_PASSWORD)
        .await
        .check_status(StatusCode::OK);
    assert_eq!(handle_held(&th, "kim").await, "kim@a.test");

    let link = th.member_link().await;
    for email in ["Kim@b.test", "kim+tag@c.test"] {
        accepted(&th, &link, email, SIGNUP_PASSWORD)
            .await
            .check_status(StatusCode::ACCEPTED);
    }
    let now = fvoci_server::auth::now_millis();
    let mut held = Vec::new();
    for email in ["Kim@b.test", "kim+tag@c.test"] {
        let waiting = th
            .app
            .store()
            .live_signup(SignupLookup::Email(email), now)
            .await
            .expect("read")
            .expect("it waits");
        held.push(waiting.username);
    }
    assert_eq!(held, ["kim-2", "kim-3"]);
    for taken in ["KIM@a.test", "kim@B.test"] {
        let refused = accepted(&th, &link, taken, SIGNUP_PASSWORD).await;
        refused.check_status(StatusCode::CONFLICT);
        assert_eq!(refused.error_reason(), "email_taken", "{taken}");
    }

    let messages = smtp.received(3).await;
    let to_b = messages
        .iter()
        .find(|message| message.recipient.eq_ignore_ascii_case("Kim@b.test"))
        .expect("the link of the second");
    complete_elsewhere(&th, &link_token(to_b), SIGNUP_PASSWORD)
        .await
        .check_status(StatusCode::OK);
    assert_eq!(handle_held(&th, "kim-2").await, "Kim@b.test");
    th.teardown().await;
    smtp.stop().await;
}

/// The address of the account that has `handle`.
async fn handle_held(th: &TestServer, handle: &str) -> String {
    th.app
        .store()
        .get_user_by_username(handle)
        .await
        .expect("an account has the handle")
        .email
}

#[tokio::test]
async fn an_account_changes_its_handle_to_one_nobody_else_has() {
    let th = Setup::native().start().await.init_basic().await;
    let change = |body: Value| {
        let client = &th.client;
        async move { client.patch("/users/me", &body).await }
    };

    let changed: User = change(json!({"username": "  Ada  "})).await.ok_json();
    assert_eq!(changed.username, "Ada");
    assert_eq!(th.client.me().await.username, "Ada");
    // The address is what signs in, whatever the handle.
    th.login("user1@sample.com", PASSWORD).await;
    let renamed: User = change(json!({"username": "ada.l", "firstName": "Ada"}))
        .await
        .ok_json();
    assert_eq!(
        (renamed.username.as_str(), renamed.name.first_name.as_str()),
        ("ada.l", "Ada")
    );

    // Another account's in any letter case, an address, or what is no handle: refused,
    // naming the member, and nothing changes.
    for (body, status, reason) in [
        (
            json!({"username": "USER2"}),
            StatusCode::CONFLICT,
            "username_taken",
        ),
        (
            json!({"username": "a@b.test"}),
            StatusCode::BAD_REQUEST,
            "invalid_characters",
        ),
        (
            json!({"username": " "}),
            StatusCode::BAD_REQUEST,
            "required",
        ),
        (
            json!({"username": "x".repeat(65)}),
            StatusCode::BAD_REQUEST,
            "too_long",
        ),
        (json!({"username": 7}), StatusCode::BAD_REQUEST, "invalid"),
        (
            json!({"username": null}),
            StatusCode::BAD_REQUEST,
            "invalid",
        ),
    ] {
        let refused = change(body.clone()).await;
        refused.check_status(status);
        assert_eq!(
            refused.refused_at(),
            "/username",
            "{body}: {}",
            refused.text()
        );
        let said = if status == StatusCode::CONFLICT {
            refused.error_reason()
        } else {
            refused.value()["errors"][0]["reason"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(said, reason, "{body}: {}", refused.text());
    }
    // A handle refused with a name refuses the name too.
    let refused = change(json!({"username": "USER2", "firstName": "Grace"})).await;
    refused.check_status(StatusCode::CONFLICT);
    let me = th.client.me().await;
    assert_eq!(
        (me.username.as_str(), me.name.first_name.as_str()),
        ("ada.l", "Ada")
    );
    th.teardown().await;
}

/// White space a handle may not hold (a line break, a tab, a line or paragraph
/// separator, a C1 next line), alone, among spaces or run long, is refused for its
/// characters wherever a handle is chosen: not read as blank and stored as sent.
#[tokio::test]
async fn white_space_a_handle_may_not_hold_is_refused_wherever_one_is_chosen() {
    let smtp = FakeSmtp::start_on(0).await;
    let waits = verifying(&smtp).await;
    let fresh = Setup::native().start().await;
    let th = Setup::native().start().await.init_basic().await;
    let link = th.member_link().await;
    let long = "\n".repeat(100);
    for raw in [
        "\n",
        "\r\n",
        "\t",
        " \n ",
        "\u{0085}",
        "\u{2028}",
        "\u{2029}",
        long.as_str(),
    ] {
        let account = json!({"username": raw, "email": "white@a.test", "password": PASSWORD});
        let mut registration = account.clone();
        registration["organizationName"] = json!("White");
        let accept = json!({"token": link, "account": account});
        let answers = [
            (
                "/username",
                fresh.anonymous().post("/register", &registration).await,
            ),
            (
                "/username",
                waits.anonymous().post("/register", &registration).await,
            ),
            (
                "/account/username",
                th.anonymous().post("/invitations/accept", &accept).await,
            ),
            (
                "/username",
                th.client
                    .patch("/users/me", &json!({"username": raw}))
                    .await,
            ),
        ];
        // Each refused at the handle it was sent, for its characters.
        for (place, refused) in answers {
            refused.check_status(StatusCode::BAD_REQUEST);
            assert_eq!(refused.refused_places(), [place], "{raw:?}");
            assert_eq!(
                refused.value()["errors"][0]["reason"],
                "invalid_characters",
                "{place} {raw:?}: {}",
                refused.text()
            );
        }
    }
    assert_eq!(th.client.me().await.username, "user1", "nothing changed");
    for server in [fresh, th, waits] {
        server.teardown().await;
    }
    smtp.stop().await;
}

/// A registration that waits at `email` and holds the handle `username`, made past the
/// routes.
async fn held_by_a_registration(th: &TestServer, username: &str, email: &str) {
    let now = fvoci_server::auth::now_millis();
    let mut waiting = fvoci_store::Signup {
        id: fvoci_model::new_id(),
        username: username.to_owned(),
        email: email.to_owned(),
        custom_name: String::new(),
        password_hash: "hash".to_owned(),
        language: String::new(),
        start: fvoci_store::SignupStart::Alone,
        browser_hash: String::new(),
        terms_version: None,
        privacy_version: None,
        consented_at: None,
        age_confirmed: false,
        created_at: now,
        expires_at: now + fvoci_store::SIGNUP_LIFETIME_MILLIS,
    };
    th.app
        .store()
        .create_signup(&mut waiting, None, now, None)
        .await
        .expect("it waits");
}

/// The handles held by the registrations that wait at `emails`, in their order.
async fn held(th: &TestServer, emails: &[&str]) -> Vec<String> {
    let now = fvoci_server::auth::now_millis();
    let mut handles = Vec::new();
    for email in emails {
        let waiting = th.app.store().live_signup(SignupLookup::Email(email), now);
        handles.push(waiting.await.expect("read").expect("it waits").username);
    }
    handles
}

/// A password that is the numbered handle an account would be given is passed over as
/// the handle is chosen, not refused (which would tell whether the handles before it
/// are taken): by a registration, an invitation accepted, and a registration that
/// waits for its address, made with an organization or by a link. The handle is free
/// for the next.
#[tokio::test]
async fn a_made_handle_is_never_the_password_it_would_show() {
    let th = Setup::native().start().await;
    held_by_a_registration(&th, "alexander", "alexander@zero.test").await;
    let first = json!({
        "email": "alexander@one.test", "password": "alexander-2", "organizationName": "Ours",
    });
    let made: User = th
        .anonymous()
        .post("/register", &first)
        .await
        .created_json();
    assert_eq!(made.username, "alexander-3");
    let link = th.member_link().await;
    accepted(&th, &link, "alexander@two.test", " Alexander-2 ")
        .await
        .check_ok();
    let signed_in = th.login("alexander@two.test", " Alexander-2 ").await;
    assert_eq!(signed_in.me().await.username, "alexander-4");
    accepted(&th, &link, "alexander@three.test", PASSWORD)
        .await
        .check_ok();
    assert_eq!(handle_at(&th, "alexander@three.test").await, "alexander-2");
    th.teardown().await;

    let smtp = FakeSmtp::start_on(0).await;
    let th = verifying(&smtp).await;
    held_by_a_registration(&th, "kairos", "kairos@zero.test").await;
    let first = json!({
        "email": "kairos@one.test", "password": "kairos-2", "organizationName": "Kairos works",
    });
    th.anonymous()
        .post("/register", &first)
        .await
        .check_status(StatusCode::ACCEPTED);
    assert_eq!(held(&th, &["kairos@one.test"]).await, ["kairos-3"]);
    let token = link_token(&smtp.received(1).await[0]);
    complete_elsewhere(&th, &token, "kairos-2")
        .await
        .check_status(StatusCode::OK);
    // The registration that started nothing went with the server's first account.
    held_by_a_registration(&th, "kairos", "kairos@again.test").await;
    let link = th.member_link().await;
    for (email, password) in [
        ("kairos@two.test", "KAIROS-2"),
        ("kairos@three.test", SIGNUP_PASSWORD),
    ] {
        accepted(&th, &link, email, password)
            .await
            .check_status(StatusCode::ACCEPTED);
    }
    let emails = ["kairos@two.test", "kairos@three.test"];
    assert_eq!(held(&th, &emails).await, ["kairos-4", "kairos-2"]);
    th.teardown().await;
    smtp.stop().await;
}
