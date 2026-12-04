//! The guesses at the password of an account without an address of its own (one made
//! through a provider, or whose address was taken back) are counted at the account by
//! its identifier: not at its handle, which it changes at will and which anybody can
//! send to the login as an address.

use fvoci_model::User;
use reqwest::StatusCode;
use serde_json::json;

use crate::common::{ApiResponse, PASSWORD, Setup, TestServer};

/// Takes the address of the fixture's first account away, as a provider's account or
/// one whose address was taken back has none, and returns the account.
async fn without_address(th: &TestServer) -> User {
    let me = th.client.me().await;
    th.app
        .store()
        .execute_unchecked(&format!(
            "UPDATE users SET email = '' WHERE id = '{}'",
            me.id
        ))
        .await
        .expect("the address is taken away");
    me
}

/// Confirms the password of the fixture's first account in its session.
async fn confirm(th: &TestServer, password: &str) -> ApiResponse {
    th.client
        .post("/users/me/password/confirm", &json!({"password": password}))
        .await
}

/// A new handle starts no new count of guesses.
#[tokio::test]
async fn a_new_handle_starts_no_new_count_of_guesses() {
    let th = Setup::native()
        .configure(|config| {
            config.login_pair_free_failures = 2;
            config.login_pair_base_delay_seconds = 30;
        })
        .start()
        .await
        .init_basic()
        .await;
    without_address(&th).await;
    for round in ["renamed-once", "renamed-twice"] {
        for _ in 0..3 {
            let wrong = confirm(&th, "a wrong guess").await;
            if wrong.status == StatusCode::TOO_MANY_REQUESTS {
                break;
            }
            assert_eq!(wrong.error_reason(), "invalid_credentials", "{round}");
        }
        let held = confirm(&th, "a wrong guess").await;
        held.check_status(StatusCode::TOO_MANY_REQUESTS);
        th.client
            .patch("/users/me", &json!({"username": round}))
            .await
            .check_ok();
        let still = confirm(&th, PASSWORD).await;
        still.check_status(StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(th.client.me().await.username, round);
    }
    th.teardown().await;
}

/// Logins at the handle or the identifier of the account, which anybody may send as an
/// address, are counted where an address is: the account's own session confirms its
/// password still, however many failed.
#[tokio::test]
async fn logins_at_a_handle_hold_up_no_account_without_an_address() {
    let th = Setup::native()
        .configure(|config| {
            config.login_pair_free_failures = 2;
            config.login_pair_base_delay_seconds = 30;
            config.login_account_max_failures = 4;
            config.login_account_lock_seconds = 600;
        })
        .start()
        .await
        .init_basic()
        .await;
    let me = without_address(&th).await;
    for name in [&me.username, &me.id] {
        for _ in 0..6 {
            let refused = th
                .anonymous()
                .post(
                    "/login",
                    &json!({"email": name, "password": "Attacker-Wrong-1!"}),
                )
                .await;
            assert!(
                [StatusCode::UNAUTHORIZED, StatusCode::TOO_MANY_REQUESTS].contains(&refused.status),
                "{name}: {}",
                refused.text()
            );
        }
    }
    let confirmed = confirm(&th, PASSWORD).await;
    assert!(confirmed.status.is_success(), "{}", confirmed.text());
    th.teardown().await;
}
