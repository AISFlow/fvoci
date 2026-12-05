//! One message through a real way of sending, for whoever holds its keys: ignored
//! unless asked for, and then sent only when the environment names the way.
//!
//! ```sh
//! FVOCI_MAIL_SMOKE_MAIL_TRANSPORT=ses FVOCI_MAIL_SMOKE_SES_REGION=… \
//! FVOCI_MAIL_SMOKE_SES_ACCESS_KEY_ID=… FVOCI_MAIL_SMOKE_SES_SECRET_ACCESS_KEY=… \
//! FVOCI_MAIL_SMOKE_MAIL_FROM=sender@your.domain FVOCI_MAIL_SMOKE_TO=you@your.domain \
//! cargo test -p fvoci-server --test api -- --ignored mail_smoke --nocapture
//! ```
//!
//! Each key of the configuration is read as `FVOCI_MAIL_SMOKE_<KEY>` instead of
//! `FVOCI_<KEY>` (`MAIL_TRANSPORT`, `MAIL_FROM`, the provider's keys, `SMTP_*`);
//! `FVOCI_MAIL_SMOKE_TO` is the one recipient. An invitation to the test's workspace is
//! mailed there, and the test passes when the way took it: nothing given up, the way
//! not closed.

use std::time::Duration;

use fvoci_model::Invitation;
use fvoci_server::config::Configuration;
use serde_json::json;

use crate::common::{ROOT_WORKSPACE_ID, Setup};
use crate::metrics::{sample, scrape};

/// The prefix of the environment variables of this test.
const PREFIX: &str = "FVOCI_MAIL_SMOKE_";

#[tokio::test]
#[ignore = "sends real mail: needs a way's keys in FVOCI_MAIL_SMOKE_*"]
async fn mail_smoke_one_invitation_leaves_through_the_way_of_the_environment() {
    let smoke = |name: &str| std::env::var(format!("{PREFIX}{name}")).ok();
    let (Some(transport), Some(to)) = (smoke("MAIL_TRANSPORT"), smoke("TO")) else {
        eprintln!("{PREFIX}MAIL_TRANSPORT and {PREFIX}TO are not set: nothing is sent");
        return;
    };
    let read = Configuration::parse("{}", |name| {
        name.strip_prefix("FVOCI_")
            .and_then(|key| std::env::var(format!("{PREFIX}{key}")).ok())
    })
    .expect("the keys of the environment are read");
    let mut smtp = read.smtp.clone();
    // One message: no pace to keep but the provider's.
    smtp.mail_per_second = 1;
    let th = Setup::native()
        .mail((smtp, read.mail.clone()))
        .metrics_at("127.0.0.1:0")
        .start()
        .await
        .init_basic()
        .await;
    let path = format!("/w/{ROOT_WORKSPACE_ID}/invitations");
    let link: Invitation = th
        .client
        .post(&path, &json!({"role":"member"}))
        .await
        .created_json();
    th.client
        .post(
            &format!("{path}/mail"),
            &json!({"token":link.token,"recipients":[to]}),
        )
        .await
        .check_no_content();
    let finished = th.app.finish_background(Duration::from_secs(60)).await;
    let body = scrape(&th).await;
    assert_eq!(
        sample(&body, "fvoci_mail_path_down", &[]),
        Some(0.0),
        "{transport}: the way refuses the keys or cannot be reached (the log says the code)"
    );
    assert!(
        finished,
        "{transport}: the message is neither sent nor given up within a minute"
    );
    for class in ["permanent", "temporary"] {
        assert_eq!(
            sample(
                &body,
                "fvoci_mail_failed_total",
                &[("class", class), ("kind", "invitation")]
            ),
            Some(0.0),
            "{transport}: nothing was given up ({class}); the log says the code"
        );
    }
    eprintln!("{transport}: the invitation left for the recipient");
    th.teardown().await;
}

/// What SES says of the mail after it left, through SNS to the server, for whoever
/// holds the keys of SES and of an SNS topic: ignored unless asked for.
///
/// ```sh
/// FVOCI_MAIL_SMOKE_MAIL_TRANSPORT=ses FVOCI_MAIL_SMOKE_SES_REGION=… \
/// FVOCI_MAIL_SMOKE_SES_ACCESS_KEY_ID=… FVOCI_MAIL_SMOKE_SES_SECRET_ACCESS_KEY=… \
/// FVOCI_MAIL_SMOKE_MAIL_FROM=sender@your.domain \
/// FVOCI_MAIL_SMOKE_MAIL_EVENTS_SNS_TOPIC_ARNS=arn:aws:sns:<region>:<account>:<topic> \
/// FVOCI_MAIL_SMOKE_SES_EVENTS_PORT=18480 \
/// cargo test -p fvoci-server --test api -- --ignored mail_smoke_ses_events --nocapture
/// ```
///
/// The server listens on `127.0.0.1:<FVOCI_MAIL_SMOKE_SES_EVENTS_PORT>`. A tunnel
/// (cloudflared, ngrok) makes `https://<its host>/api/v1/mail-events/sns` reach it, the
/// topic has an HTTPS subscription of that URL (a pending one is confirmed when SNS
/// sends its confirmation again), and SES publishes the bounces and complaints of the
/// sending identity to the topic. Invitations go to SES's mailbox simulator
/// (`bounce@simulator.amazonses.com`, `complaint@simulator.amazonses.com`); the test
/// passes when both addresses are on the suppression list, within five minutes.
#[tokio::test]
#[ignore = "sends real mail and needs a public HTTPS tunnel: FVOCI_MAIL_SMOKE_*"]
async fn mail_smoke_ses_events_put_the_simulators_bounce_and_complaint_on_the_list() {
    let smoke = |name: &str| std::env::var(format!("{PREFIX}{name}")).ok();
    let Some(raw) = smoke("SES_EVENTS_PORT") else {
        eprintln!("{PREFIX}SES_EVENTS_PORT is not set: nothing is sent");
        return;
    };
    // Set, the port is meant: a typo fails the test rather than passing it unsent.
    let port = match raw.parse::<u16>() {
        Ok(port) if port != 0 => port,
        Ok(_) => panic!("{PREFIX}SES_EVENTS_PORT is 0: a port of 1-65535 is needed"),
        Err(error) => panic!("{PREFIX}SES_EVENTS_PORT={raw:?} is no port of 1-65535: {error}"),
    };
    let read = Configuration::parse("{}", |name| {
        name.strip_prefix("FVOCI_")
            .and_then(|key| std::env::var(format!("{PREFIX}{key}")).ok())
    })
    .expect("the keys of the environment are read");
    assert!(
        !read.mail_events.mail_events_sns_topic_arns.is_empty(),
        "{PREFIX}MAIL_EVENTS_SNS_TOPIC_ARNS names the topic"
    );
    let th = Setup::native()
        .mail((read.smtp.clone(), read.mail.clone()))
        .mail_events(read.mail_events.clone())
        .configure(|config| config.secret_key = Some(crate::oidc::secret_key()))
        .listen_on(port)
        .start()
        .await
        .init_basic()
        .await;
    let path = format!("/w/{ROOT_WORKSPACE_ID}/invitations");
    let link: Invitation = th
        .client
        .post(&path, &json!({"role":"member"}))
        .await
        .created_json();
    let simulators = [
        "bounce@simulator.amazonses.com",
        "complaint@simulator.amazonses.com",
    ];
    th.client
        .post(
            &format!("{path}/mail"),
            &json!({"token":link.token,"recipients":simulators}),
        )
        .await
        .check_no_content();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    let reasons = loop {
        let page = th
            .app
            .store()
            .list_mail_suppressions(10, None)
            .await
            .expect("the list");
        let mut reasons: Vec<&str> = page.entries.iter().map(|e| e.reason.as_str()).collect();
        reasons.sort_unstable();
        if reasons == ["complaint", "hard_bounce"] || tokio::time::Instant::now() >= deadline {
            break reasons;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    };
    assert_eq!(
        reasons,
        ["complaint", "hard_bounce"],
        "SNS brought the simulator's bounce and complaint (the log says what came)"
    );
    eprintln!("ses: the bounce and the complaint reached the suppression list");
    th.teardown().await;
}
