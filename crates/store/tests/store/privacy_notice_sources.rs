//! Where an account's data came from (PIPA Article 20), as the store reads it from how
//! the account was made and the identities tied to it: a sign-up, a link given to
//! anyone, the link a mailed link made for an address, and an organization's provider.

use fvoci_model::{CollectionSource, ContainerRole, Session, User, new_id};
use fvoci_store::{Acceptor, Identity, MailedTo, NewLink, OidcAccount, Store};

use crate::common;
use crate::invitations::{LATER, NOW, accept, link, newcomer};
use crate::oidc::ISSUER;
use crate::privacy_notices::{DAY, SWEEP, account};

async fn sources(store: &Store, user_id: &str) -> Vec<CollectionSource> {
    store
        .personal_data_package(user_id, SWEEP)
        .await
        .expect("the package is read")
        .collection_notice
        .sources
}

/// An account its person made has one source, themselves, since it was made, and so
/// has one made through a link they were given, which takes the address they type, even
/// a link mailed to another address; one made through the link a mailed link made for
/// its address, which a person of the organization entered, names the organization, as
/// it was named then, and when that link was made.
#[tokio::test]
async fn the_sources_tell_a_sign_up_from_an_invitation_and_name_the_organization() {
    let test = common::setup().await;
    let made = SWEEP - 400 * DAY;
    let own = account(&test, "own_ada", made).await;
    assert_eq!(sources(&test, &own).await, [CollectionSource::direct(made)]);

    let org_id = test.org_id.clone();
    test.execute_unchecked(&format!(
        "UPDATE organizations SET name = 'Acme' WHERE id = '{org_id}'"
    ))
    .await
    .expect("the organization is named");
    let maker = common::user(&test, "acme_maker").await;
    let boards = common::create_test_boards(&test, &test.workspace_id, &maker, 1).await;
    let guest_of = Some((boards[0].id.as_str(), ContainerRole::Viewer));
    let made_for_all = link(&test, &maker, "acme-link", guest_of, None).await;
    let made_for_one = NOW - DAY;
    test.create_invitation(&NewLink {
        workspace_id: &test.workspace_id,
        guest_of,
        token_hash: "acme-mailed",
        created_by: &maker,
        now: made_for_one,
        expires_at: LATER,
        max_uses: Some(1),
        mailed: Some(MailedTo {
            parent_id: &made_for_all.id,
            recipient: "invited_bea@example.com",
        }),
    })
    .await
    .expect("the link for one recipient is stored");
    test.create_invitation(&NewLink {
        workspace_id: &test.workspace_id,
        guest_of,
        token_hash: "acme-forwarded",
        created_by: &maker,
        now: made_for_one,
        expires_at: LATER,
        max_uses: Some(1),
        mailed: Some(MailedTo {
            parent_id: &made_for_all.id,
            recipient: "someone_else@example.com",
        }),
    })
    .await
    .expect("the link for another recipient is stored");
    let accepting = async |token_hash: &str, username: &str| {
        let mut user = newcomer(username);
        accept(
            &test,
            token_hash,
            Acceptor::NewAccount {
                user: &mut user,
                skip_handle: None,
            },
            NOW,
        )
        .await
        .expect("the acceptance is stored")
        .expect("the link is live");
        user
    };
    let given = accepting("acme-link", "given_cy").await;
    let invited = accepting("acme-mailed", "invited_bea").await.id;
    let forwarded = accepting("acme-forwarded", "forwarded_dee").await;
    assert_eq!(
        sources(&test, &given.id).await,
        [CollectionSource::direct(given.created_at)],
        "a link given to anyone takes the address its person types"
    );
    assert_eq!(
        sources(&test, &forwarded.id).await,
        [CollectionSource::direct(forwarded.created_at)],
        "a link mailed to another address takes the one its person types"
    );
    assert_eq!(
        sources(&test, &invited).await,
        [CollectionSource::invitation(
            Some("Acme".to_owned()),
            made_for_one
        )],
        "the organization that invited, and when the link for the address was made"
    );
    test.execute_unchecked(&format!(
        "UPDATE organizations SET name = 'Acme Korea' WHERE id = '{org_id}'"
    ))
    .await
    .expect("the organization is renamed");
    assert_eq!(
        sources(&test, &invited).await,
        [CollectionSource::invitation(
            Some("Acme".to_owned()),
            made_for_one
        )],
        "the name it had when the data was collected"
    );
    test.teardown().await;
}

/// An account a provider made names that provider's organization once, by the identity
/// that made it, while that identity is tied: another identity of an organization of
/// the same name, tied later, is a source of its own from when it was tied; and once
/// the identity that made the account is untied, the account still names the
/// organization it was made through, from when it was made.
#[tokio::test]
async fn an_account_a_provider_made_keeps_its_first_source_once_its_identity_is_untied() {
    let test = common::setup().await;
    let (_, _, provider) = crate::oidc::known_account_and_provider(&test).await;
    test.execute_unchecked(&format!(
        "UPDATE organizations SET name = 'Acme' WHERE id = '{}'",
        test.org_id
    ))
    .await
    .expect("the organization is named");
    let mut user = User {
        id: new_id(),
        username: "made_by_a_provider".to_owned(),
        ..User::default()
    };
    let mut session = Session {
        id: new_id(),
        created_at: 1,
        expires_at: i64::MAX,
        ..Session::default()
    };
    let made = OidcAccount::New {
        user: &mut user,
        identity: Identity {
            issuer: ISSUER,
            subject: "the-maker",
        },
        provider_email: "maker@example.com",
    };
    let joined = test
        .finish_oidc_sign_in(&provider, 1, made, &mut session, &new_id())
        .await
        .expect("the sign-in is stored");
    assert_eq!(joined, Ok(true), "the account is made");
    let made_at = user.created_at;
    let through = |subject_tied: bool, at: i64| {
        CollectionSource::oidc(
            subject_tied.then(|| ISSUER.to_owned()),
            Some("Acme".to_owned()),
            at,
        )
    };
    assert_eq!(
        sources(&test, &user.id).await,
        [through(true, made_at)],
        "one source while the identity that made the account is tied"
    );

    let later = made_at + DAY;
    test.add_identity_at(
        &user.id,
        Identity {
            issuer: ISSUER,
            subject: "a-later-one",
        },
        "",
        later,
    )
    .await
    .expect("another identity is tied");
    assert_eq!(
        sources(&test, &user.id).await,
        [through(true, made_at), through(true, later)]
    );
    test.execute_unchecked(&format!(
        "DELETE FROM user_identities WHERE user_id = '{}' AND subject = 'the-maker'",
        user.id
    ))
    .await
    .expect("the identity that made the account is untied");
    assert_eq!(
        sources(&test, &user.id).await,
        [through(false, made_at), through(true, later)],
        "where the account was made, and from when, is not lost"
    );
    test.teardown().await;
}
