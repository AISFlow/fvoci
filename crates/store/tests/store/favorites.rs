//! A person's stars in a workspace (`favorites`): their order, the most a workspace
//! keeps, and what takes them away, also when it runs at the same time as a star is
//! put.

use std::future::Future;

use fvoci_model::{
    Block, BlockType, Container, ContainerMember, ContainerRole, ContainerVisibility, FavoriteKind,
    MAX_FAVORITES, WorkspaceRole, new_id,
};
use fvoci_store::{
    DbType, Departure, Erasing, ErasureStart, FavoriteAdded, Joining, MembershipChange, Store,
    StoredFavorite,
};

use crate::common::{self, TestStore, db_type};
use crate::lock_gate::{Gate, ended};

fn on(kind: FavoriteKind) -> StoredFavorite {
    StoredFavorite {
        target_id: new_id(),
        kind,
    }
}

async fn starred(store: &Store, user_id: &str, workspace_id: &str) -> Vec<String> {
    store
        .favorites_of(user_id, workspace_id)
        .await
        .expect("the stars are read")
        .into_iter()
        .map(|favorite| favorite.target_id)
        .collect()
}

#[tokio::test]
async fn stars_keep_their_order_and_a_workspace_holds_a_hundred() {
    let test = common::setup().await;
    let store = &test.store;
    let user_id = common::user(store, "starrer").await;
    let workspace_id = test.workspace_id.clone();
    common::works_in(store, &workspace_id, &user_id).await;

    let first = on(FavoriteKind::Container);
    let second = on(FavoriteKind::Card);
    for favorite in [&first, &second] {
        assert_eq!(
            store
                .add_favorite(&workspace_id, &user_id, favorite, 1)
                .await
                .expect("put on"),
            FavoriteAdded::Added
        );
    }
    assert_eq!(
        store
            .add_favorite(&workspace_id, &user_id, &first, 2)
            .await
            .expect("asked again"),
        FavoriteAdded::AlreadyThere
    );
    assert_eq!(
        starred(store, &user_id, &workspace_id).await,
        [first.target_id.clone(), second.target_id.clone()]
    );
    store
        .reorder_favorites(
            &workspace_id,
            &user_id,
            &[second.target_id.clone(), new_id()],
        )
        .await
        .expect("put in order");
    assert_eq!(
        starred(store, &user_id, &workspace_id).await,
        [second.target_id.clone(), first.target_id.clone()]
    );

    for _ in 2..MAX_FAVORITES {
        let added = store
            .add_favorite(&workspace_id, &user_id, &on(FavoriteKind::Page), 3)
            .await
            .expect("put on");
        assert_eq!(added, FavoriteAdded::Added);
    }
    assert_eq!(
        store
            .add_favorite(&workspace_id, &user_id, &on(FavoriteKind::Unit), 4)
            .await
            .expect("asked"),
        FavoriteAdded::Full
    );
    assert_eq!(
        starred(store, &user_id, &workspace_id).await.len(),
        MAX_FAVORITES
    );

    assert!(
        store
            .remove_favorite(&workspace_id, &user_id, &first.target_id)
            .await
            .expect("taken off")
    );
    assert!(
        !store
            .remove_favorite(&workspace_id, &user_id, &first.target_id)
            .await
            .expect("asked again")
    );
    test.teardown().await;
}

/// Two stars put at once are put one after the other: the same one once, and none past
/// the most a workspace keeps. Without that, on PostgreSQL, both would find no star
/// there, and the second would fail on the first's key.
#[tokio::test]
async fn stars_put_at_once_are_put_once_and_never_past_the_most() {
    let test = common::setup().await;
    let store = &test.store;
    let user_id = common::user(store, "hurried").await;
    let workspace_id = test.workspace_id.clone();
    common::works_in(store, &workspace_id, &user_id).await;

    let one = on(FavoriteKind::Card);
    let both = tokio::join!(
        store.add_favorite(&workspace_id, &user_id, &one, 1),
        store.add_favorite(&workspace_id, &user_id, &one, 1),
    );
    let both = (both.0.expect("put on"), both.1.expect("put on"));
    assert!(
        matches!(
            both,
            (FavoriteAdded::Added, FavoriteAdded::AlreadyThere)
                | (FavoriteAdded::AlreadyThere, FavoriteAdded::Added)
        ),
        "{both:?}"
    );
    for at in 1..MAX_FAVORITES - 1 {
        let at = i64::try_from(at).expect("a small number");
        store
            .add_favorite(&workspace_id, &user_id, &on(FavoriteKind::Page), at)
            .await
            .expect("put on");
    }
    let (last, past) = (on(FavoriteKind::Unit), on(FavoriteKind::Unit));
    let both = tokio::join!(
        store.add_favorite(&workspace_id, &user_id, &last, 200),
        store.add_favorite(&workspace_id, &user_id, &past, 200),
    );
    let both = (both.0.expect("put on"), both.1.expect("asked"));
    assert!(
        matches!(
            both,
            (FavoriteAdded::Added, FavoriteAdded::Full)
                | (FavoriteAdded::Full, FavoriteAdded::Added)
        ),
        "{both:?}"
    );
    assert_eq!(
        starred(store, &user_id, &workspace_id).await.len(),
        MAX_FAVORITES
    );
}

#[tokio::test]
async fn the_stars_go_with_the_users_leaving_the_workspace() {
    let test = common::setup().await;
    let store = &test.store;
    let admin = common::user(store, "admin").await;
    let user_id = common::user(store, "leaver").await;
    let workspace_id = test.workspace_id.clone();
    common::works_in(store, &workspace_id, &admin).await;
    common::works_in(store, &workspace_id, &user_id).await;
    store
        .add_favorite(&workspace_id, &user_id, &on(FavoriteKind::Card), 1)
        .await
        .expect("put on");
    store
        .remove_workspace_member(&workspace_id, &user_id, &admin)
        .await
        .expect("taken out");
    assert_eq!(
        starred(store, &user_id, &workspace_id).await,
        Vec::<String>::new()
    );
    test.teardown().await;
}

/// A star is put for a member of the workspace alone, asked under the hold of their
/// membership: who never was one, and who was taken out after what they star was read,
/// get none, for no leaving would take it away.
#[tokio::test]
async fn no_star_is_put_for_who_is_no_member_of_the_workspace() {
    let test = common::setup().await;
    let store = &test.store;
    let admin = common::user(store, "admin").await;
    let stranger = common::user(store, "stranger").await;
    let removed = common::user(store, "removed").await;
    let workspace_id = test.workspace_id.clone();
    common::works_in(store, &workspace_id, &admin).await;
    common::works_in(store, &workspace_id, &removed).await;
    // A new account may be let into the test workspace: the stranger is in none of it.
    store
        .execute_unchecked(&format!(
            "DELETE FROM workspace_members WHERE user_id = '{stranger}' \
             AND workspace_id = '{workspace_id}'"
        ))
        .await
        .expect("the stranger is out of the workspace");
    store
        .remove_workspace_member(&workspace_id, &removed, &admin)
        .await
        .expect("taken out");

    for user_id in [&stranger, &removed] {
        assert_eq!(
            store
                .add_favorite(&workspace_id, user_id, &on(FavoriteKind::Container), 1)
                .await
                .expect("asked"),
            FavoriteAdded::NotAMember,
            "{user_id}"
        );
        assert_eq!(
            starred(store, user_id, &workspace_id).await,
            Vec::<String>::new(),
            "no star of {user_id} is stored"
        );
    }
    let count = store
        .texts_unchecked(&format!(
            "SELECT CAST(COUNT(*) AS TEXT) FROM favorites WHERE workspace_id = '{workspace_id}'"
        ))
        .await
        .expect("counted");
    assert_eq!(count, ["0"], "nothing is in the table");
    test.teardown().await;
}

/// The stars of an account erased from the organization go with what else it has in
/// it, at once: not only once the erasing ends (`finish_account_erasure`).
#[tokio::test]
async fn the_stars_go_with_the_account_erased_from_the_organization() {
    let test = common::setup().await;
    let founder = crate::account_erasure::founder(&test).await;
    let user_id = common::user(&test, "erased").await;
    let workspace_id = test.workspace_id.clone();
    common::works_in(&test, &workspace_id, &founder).await;
    common::works_in(&test, &workspace_id, &user_id).await;
    // On a board and a card that are there: a star on nothing goes with the sweep of
    // what is gone (`forget_gone_targets`), whoever leaves.
    let (board_id, card_id) =
        crate::account_erasure::board_of(&test, &workspace_id, &founder).await;
    for (target_id, kind) in [
        (board_id, FavoriteKind::Container),
        (card_id, FavoriteKind::Card),
    ] {
        let star = StoredFavorite { target_id, kind };
        test.add_favorite(&workspace_id, &user_id, &star, 1)
            .await
            .expect("put on");
    }
    assert_eq!(starred(&test, &user_id, &workspace_id).await.len(), 2);

    assert!(
        matches!(
            test.begin_account_erasure(&user_id, crate::account_erasure::T0, Erasing::AtOnce)
                .await
                .expect("begun"),
            ErasureStart::Begun(_)
        ),
        "the erasing begins"
    );
    crate::account_erasure::erase_from_organizations(&test, &user_id, Erasing::AtOnce).await;

    let left = test
        .texts_unchecked(&format!(
            "SELECT CAST(target_id AS TEXT) FROM favorites WHERE user_id = '{user_id}'"
        ))
        .await
        .expect("read");
    assert_eq!(left, Vec::<String>::new(), "no star of theirs is left");
    test.teardown().await;
}

/// A board of the workspace made by `admin`, open to the workspace or for its members
/// alone, and a card on it.
async fn board_and_card(
    store: &Store,
    workspace_id: &str,
    admin: &str,
    visibility: ContainerVisibility,
) -> (String, String) {
    let mut board = Container {
        id: new_id(),
        workspace_id: workspace_id.to_owned(),
        visibility,
        title: "a board".to_owned(),
        ..Container::default()
    };
    store
        .insert_container_with_admin(&mut board, admin)
        .await
        .expect("the board is stored");
    let card = card_on(store, &board.id, admin).await;
    (board.id, card)
}

/// A card made on the board, by its identifier.
async fn card_on(store: &Store, board_id: &str, by: &str) -> String {
    let mut card = Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::Card,
        title: "a card".to_owned(),
        ..Block::default()
    };
    store
        .insert_block(&mut card, by)
        .await
        .expect("the card is stored");
    card.id
}

/// Lets `user_id` onto the board as an editor, as a guest may be.
async fn invite(store: &Store, board_id: &str, user_id: &str) {
    store
        .add_member(&ContainerMember::new(
            board_id,
            user_id,
            ContainerRole::Editor,
        ))
        .await
        .expect("the user is let onto the board");
}

/// Puts a star of `user_id` on `target_id` in the workspace, and what came of it.
async fn put(
    store: &Store,
    workspace_id: &str,
    user_id: &str,
    target_id: &str,
    kind: FavoriteKind,
) -> FavoriteAdded {
    let star = StoredFavorite {
        target_id: target_id.to_owned(),
        kind,
    };
    store
        .add_favorite(workspace_id, user_id, &star, 1)
        .await
        .expect("asked")
}

/// Who becomes a guest of the workspace keeps the stars on what they are invited to: a
/// board and its card, and such a board in the trash with its card. They lose at once
/// those on what a guest is not let into: an open board they never joined, its card,
/// its card in the trash, and such a board in the trash with its card. A star on a
/// board for its members alone that they are none of stays, live or in the trash, as
/// it does for whoever is not on it now (left out of the list until they are), and so
/// does one on nothing of the workspace, for the sweep of what is gone. As a guest, a
/// star on the open board is refused, and one on what they are invited to is put.
#[tokio::test]
async fn becoming_a_guest_takes_the_stars_on_what_a_guest_is_not_invited_to() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let starrer = common::user(&test, "starrer").await;
    let ws = test.workspace_id.clone();
    common::works_in(&test, &ws, &admin).await;
    common::works_in(&test, &ws, &starrer).await;
    let (open, open_card) = board_and_card(&test, &ws, &admin, ContainerVisibility::Open).await;
    let open_card_trashed = card_on(&test, &open, &admin).await;
    let (open_trashed, open_trashed_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Open).await;
    let (invited, invited_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Private).await;
    let (invited_trashed, invited_trashed_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Private).await;
    for board in [&invited, &invited_trashed] {
        invite(&test, board, &starrer).await;
    }
    let (closed, closed_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Private).await;
    let (closed_trashed, closed_trashed_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Private).await;
    let nothing = new_id();
    let stars = [
        (&open, FavoriteKind::Container, false),
        (&open_card, FavoriteKind::Card, false),
        (&open_card_trashed, FavoriteKind::Card, false),
        (&open_trashed, FavoriteKind::Container, false),
        (&open_trashed_card, FavoriteKind::Card, false),
        (&invited, FavoriteKind::Container, true),
        (&invited_card, FavoriteKind::Card, true),
        (&invited_trashed, FavoriteKind::Container, true),
        (&invited_trashed_card, FavoriteKind::Card, true),
        (&closed, FavoriteKind::Container, true),
        (&closed_card, FavoriteKind::Card, true),
        (&closed_trashed, FavoriteKind::Container, true),
        (&closed_trashed_card, FavoriteKind::Card, true),
        (&nothing, FavoriteKind::Page, true),
    ];
    for (target, kind, _) in &stars {
        assert_eq!(
            put(&test, &ws, &starrer, target, *kind).await,
            FavoriteAdded::Added
        );
    }
    test.delete_block(&open_card_trashed, &admin)
        .await
        .expect("the card goes to the trash");
    for board in [&open_trashed, &invited_trashed, &closed_trashed] {
        test.delete_container(board, &admin)
            .await
            .expect("the board goes to the trash");
    }

    let change = test
        .change_workspace_role(
            &ws,
            &starrer,
            (WorkspaceRole::Member, WorkspaceRole::Guest),
            &admin,
        )
        .await
        .expect("made a guest");
    assert!(
        matches!(change, MembershipChange::Done { .. }),
        "{change:?}"
    );
    let kept: Vec<String> = stars
        .iter()
        .filter(|(_, _, kept)| *kept)
        .map(|(target, _, _)| (*target).clone())
        .collect();
    assert_eq!(starred(&test, &starrer, &ws).await, kept);

    assert_eq!(
        put(&test, &ws, &starrer, &open, FavoriteKind::Container).await,
        FavoriteAdded::NotInvited,
        "a guest is not invited to the open board"
    );
    assert_eq!(
        put(&test, &ws, &starrer, &open_card, FavoriteKind::Card).await,
        FavoriteAdded::NotInvited,
        "nor to its card"
    );
    let more = card_on(&test, &invited, &admin).await;
    assert_eq!(
        put(&test, &ws, &starrer, &more, FavoriteKind::Card).await,
        FavoriteAdded::Added,
        "a card of the board they are invited to"
    );
    test.teardown().await;
}

/// A guest let off an open board loses at once their stars on it and on its card,
/// which they read no more; those on a board for its members alone that they are let
/// off stay, as they do for anybody (left out of the list until they are on it again),
/// and so do those on the boards they are still on. A member let off an open board
/// still reads it, and keeps them.
#[tokio::test]
async fn a_guest_let_off_an_open_board_loses_the_stars_on_it() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let guest = common::user(&test, "guest").await;
    let member = common::user(&test, "member").await;
    let ws = test.workspace_id.clone();
    for user in [&admin, &guest, &member] {
        common::works_in(&test, &ws, user).await;
    }
    let (open, open_card) = board_and_card(&test, &ws, &admin, ContainerVisibility::Open).await;
    let (private, private_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Private).await;
    let (still_on, still_on_card) =
        board_and_card(&test, &ws, &admin, ContainerVisibility::Open).await;
    let stars = [
        (&open, FavoriteKind::Container),
        (&open_card, FavoriteKind::Card),
        (&private, FavoriteKind::Container),
        (&private_card, FavoriteKind::Card),
        (&still_on, FavoriteKind::Container),
        (&still_on_card, FavoriteKind::Card),
    ];
    for user in [&guest, &member] {
        for board in [&open, &private, &still_on] {
            invite(&test, board, user).await;
        }
        for (target, kind) in stars {
            assert_eq!(
                put(&test, &ws, user, target, kind).await,
                FavoriteAdded::Added
            );
        }
    }
    test.change_workspace_role(
        &ws,
        &guest,
        (WorkspaceRole::Member, WorkspaceRole::Guest),
        &admin,
    )
    .await
    .expect("made a guest");
    let all: Vec<String> = stars.iter().map(|(target, _)| (*target).clone()).collect();
    assert_eq!(
        starred(&test, &guest, &ws).await,
        all,
        "invited to all three"
    );

    for user in [&guest, &member] {
        for board in [&open, &private] {
            test.remove_member(board, user).await.expect("let off");
        }
    }
    let rows = async |user: &str| {
        let mut rows = test
            .system()
            .texts_unchecked(&format!(
                "SELECT CAST(target_id AS TEXT) FROM favorites \
                 WHERE CAST(user_id AS TEXT) = '{user}'"
            ))
            .await
            .expect("read");
        rows.sort_unstable();
        rows
    };
    let mut kept = vec![
        private.clone(),
        private_card.clone(),
        still_on.clone(),
        still_on_card.clone(),
    ];
    kept.sort_unstable();
    assert_eq!(rows(&guest).await, kept, "the open board's stars are gone");
    let mut every = all.clone();
    every.sort_unstable();
    assert_eq!(rows(&member).await, every, "a member keeps them all");
    assert_eq!(
        put(&test, &ws, &guest, &open, FavoriteKind::Container).await,
        FavoriteAdded::NotInvited,
        "nor can the guest star it again"
    );
    test.teardown().await;
}

/// An administrator of the organization who is a guest of a workspace joins it as its
/// administrator and stars an open board there, and its card: once the joining ends and
/// they are a guest again, those stars go, as becoming a guest takes them. One who was a
/// member before keeps theirs, for a member reads the open boards.
#[tokio::test]
async fn the_end_of_a_joining_takes_the_stars_of_who_is_a_guest_again() {
    let test = common::setup().await;
    let admin = common::user(&test, "admin").await;
    let ws = test.workspace_id.clone();
    common::works_in(&test, &ws, &admin).await;
    let (open, card) = board_and_card(&test, &ws, &admin, ContainerVisibility::Open).await;
    for (name, prior, kept) in [
        ("guest", WorkspaceRole::Guest, Vec::new()),
        (
            "member",
            WorkspaceRole::Member,
            vec![open.clone(), card.clone()],
        ),
    ] {
        // A user of the organization works in its workspace from the start.
        let joiner = common::user(&test, name).await;
        test.execute_unchecked(&format!(
            "UPDATE workspace_members SET role = '{}' \
             WHERE workspace_id = '{ws}' AND user_id = '{joiner}'",
            prior.as_str()
        ))
        .await
        .expect("what they are in the workspace");
        test.execute_unchecked(&format!(
            "UPDATE organization_members SET role = 'admin' WHERE user_id = '{joiner}'"
        ))
        .await
        .expect("an administrator of the organization");
        assert_eq!(
            test.join_workspace_as_org_admin(&ws, &joiner)
                .await
                .expect("asked"),
            Joining::Joined,
            "{name}"
        );
        for (target, kind) in [
            (&open, FavoriteKind::Container),
            (&card, FavoriteKind::Card),
        ] {
            assert_eq!(
                put(&test, &ws, &joiner, target, kind).await,
                FavoriteAdded::Added,
                "{name}"
            );
        }
        assert!(
            test.leave_workspace_as_org_admin(&ws, &joiner)
                .await
                .expect("asked"),
            "{name} had joined"
        );
        assert_eq!(starred(&test, &joiner, &ws).await, kept, "{name}");
    }
    test.teardown().await;
}

/// Who leaves the organization takes their stars along at once, as the erasing of an
/// account does (`the_stars_go_with_the_account_erased_from_the_organization`): both go
/// through the leaving of the organization that the eviction runs too.
#[tokio::test]
async fn the_stars_go_with_the_users_leaving_the_organization() {
    let test = common::setup().await;
    let founder = crate::account_erasure::founder(&test).await;
    let leaver = common::user(&test, "leaver").await;
    let ws = test.workspace_id.clone();
    common::works_in(&test, &ws, &founder).await;
    common::works_in(&test, &ws, &leaver).await;
    // Who leaves signs in with a password: one made through a provider does not leave.
    test.execute_unchecked(&format!(
        "UPDATE users SET password_hash = '$argon2id$stub' WHERE id = '{leaver}'"
    ))
    .await
    .expect("a password");
    let (board, card) = board_and_card(&test, &ws, &founder, ContainerVisibility::Open).await;
    put(&test, &ws, &leaver, &board, FavoriteKind::Container).await;
    put(&test, &ws, &leaver, &card, FavoriteKind::Card).await;

    let departure = test.leave_organization(&leaver).await.expect("asked");
    assert!(matches!(departure, Departure::Left(_)), "{departure:?}");
    let left = test
        .texts_unchecked(&format!(
            "SELECT CAST(target_id AS TEXT) FROM favorites WHERE user_id = '{leaver}'"
        ))
        .await
        .expect("read");
    assert_eq!(left, Vec::<String>::new(), "no star of theirs is left");
    test.teardown().await;
}

/// Runs two writes one after the other, the first first. On PostgreSQL the first stops
/// at a gate before its `event` of a row of `table` (a trigger, with all it held until
/// then held still), the second starts on a store of its own and is seen waiting for
/// the first, and then the gate opens: the second reads what the first committed. On
/// SQLite, which takes one write at a time, the first ends before the second begins.
async fn first_then<A, B, RA, RB>(
    test: &TestStore,
    (event, table): (&str, &str),
    first: impl FnOnce(Store) -> RA,
    second: impl FnOnce(Store) -> RB,
) -> (A, B)
where
    RA: Future<Output = A> + Send + 'static,
    RB: Future<Output = B> + Send + 'static,
    A: Send + 'static,
    B: Send + 'static,
{
    if db_type() != DbType::Postgres {
        let first = first(test.store.clone()).await;
        return (first, second(test.store.clone()).await);
    }
    let mut gate = Gate::before(test, event, table, "true").await;
    let second_store = gate.second_store(test).await;
    let first = tokio::spawn(first(test.store.clone()));
    let holder = gate.stopped(&first).await;
    let second = tokio::spawn(second(second_store));
    gate.waits_for(holder, &second).await;
    gate.open().await;
    (ended(first).await, ended(second).await)
}

/// Runs two writes that hold nothing the other does, the second whole while the first
/// is stopped. On PostgreSQL the first stops at a gate before its `event` of a row of
/// `table` (with all it read and held until then held still), the second runs on a
/// store of its own to its end, and then the gate opens: the first writes after the
/// second committed, by what it read before. On SQLite, which takes one write at a
/// time, the second ends before the first begins.
async fn first_around<A, B, RA, RB>(
    test: &TestStore,
    (event, table): (&str, &str),
    first: impl FnOnce(Store) -> RA,
    second: impl FnOnce(Store) -> RB,
) -> (A, B)
where
    RA: Future<Output = A> + Send + 'static,
    RB: Future<Output = B> + Send + 'static,
    A: Send + 'static,
    B: Send + 'static,
{
    if db_type() != DbType::Postgres {
        let second = second(test.store.clone()).await;
        return (first(test.store.clone()).await, second);
    }
    let mut gate = Gate::before(test, event, table, "true").await;
    let second_store = gate.second_store(test).await;
    let first = tokio::spawn(first(test.store.clone()));
    gate.stopped(&first).await;
    // It waits for nothing the first holds: were it to, it would not end in time.
    let second = ended(tokio::spawn(second(second_store))).await;
    gate.open().await;
    (ended(first).await, second)
}

/// A write of a race, run on the store it is handed.
type Write<T> = std::pin::Pin<Box<dyn Future<Output = T> + Send>>;

/// A workspace member, who is to star an open board they never joined, and an admin.
struct Race {
    test: TestStore,
    admin: String,
    starrer: String,
    workspace_id: String,
    open: String,
}

impl Race {
    async fn new() -> Self {
        let test = common::setup().await;
        let admin = common::user(&test, "admin").await;
        let starrer = common::user(&test, "starrer").await;
        let workspace_id = test.workspace_id.clone();
        common::works_in(&test, &workspace_id, &admin).await;
        common::works_in(&test, &workspace_id, &starrer).await;
        let (open, _) =
            board_and_card(&test, &workspace_id, &admin, ContainerVisibility::Open).await;
        Self {
            test,
            admin,
            starrer,
            workspace_id,
            open,
        }
    }

    /// Puts the star on the open board, on `store`.
    fn star(&self) -> impl FnOnce(Store) -> Write<FavoriteAdded> {
        let (ws, user, target) = (
            self.workspace_id.clone(),
            self.starrer.clone(),
            self.open.clone(),
        );
        move |store: Store| {
            Box::pin(async move { put(&store, &ws, &user, &target, FavoriteKind::Container).await })
        }
    }

    /// Takes the member out of the workspace, on `store`.
    fn removal(&self) -> impl FnOnce(Store) -> Write<MembershipChange> {
        let (ws, user, by) = (
            self.workspace_id.clone(),
            self.starrer.clone(),
            self.admin.clone(),
        );
        move |store: Store| {
            Box::pin(async move {
                store
                    .remove_workspace_member(&ws, &user, &by)
                    .await
                    .expect("taken out")
            })
        }
    }

    /// Makes the member a guest of the workspace, on `store`.
    fn demotion(&self) -> impl FnOnce(Store) -> Write<MembershipChange> {
        let (ws, user, by) = (
            self.workspace_id.clone(),
            self.starrer.clone(),
            self.admin.clone(),
        );
        move |store: Store| {
            Box::pin(async move {
                store
                    .change_workspace_role(
                        &ws,
                        &user,
                        (WorkspaceRole::Member, WorkspaceRole::Guest),
                        &by,
                    )
                    .await
                    .expect("made a guest")
            })
        }
    }

    /// Puts the open board in the trash, on `store`.
    fn trashing(&self) -> impl FnOnce(Store) -> Write<()> {
        let (board, by) = (self.open.clone(), self.admin.clone());
        move |store: Store| {
            Box::pin(async move {
                store
                    .delete_container(&board, &by)
                    .await
                    .expect("the board goes to the trash");
            })
        }
    }

    /// The star stays on the board in the trash, as every star on what is there does
    /// (the server leaves it out of the list until the board is back), and goes once the
    /// board goes for good.
    async fn star_goes_with_the_board_for_good(&self) {
        assert_eq!(
            self.stars().await,
            std::slice::from_ref(&self.open),
            "kept while the board is in the trash"
        );
        self.test.purge_trash(i64::MAX).await.expect("purged");
        assert_eq!(
            self.stars().await,
            Vec::<String>::new(),
            "gone with the board"
        );
    }

    /// The stars of the member as the table holds them, whatever they read.
    async fn stars(&self) -> Vec<String> {
        self.test
            .texts_unchecked(&format!(
                "SELECT CAST(target_id AS TEXT) FROM favorites WHERE user_id = '{}'",
                self.starrer
            ))
            .await
            .expect("read")
    }
}

/// A star put while its person is taken out of the workspace, after the taking out held
/// their membership: it waits, finds them out, and puts nothing. (MF-2)
#[tokio::test]
async fn a_star_put_as_its_person_is_taken_out_finds_them_out() {
    let race = Race::new().await;
    let (removed, starred) = first_then(
        &race.test,
        ("DELETE", "workspace_members"),
        race.removal(),
        race.star(),
    )
    .await;
    assert!(
        matches!(removed, MembershipChange::Done { .. }),
        "{removed:?}"
    );
    assert_eq!(starred, FavoriteAdded::NotAMember);
    assert_eq!(race.stars().await, Vec::<String>::new());
    race.test.teardown().await;
}

/// A star put before its person is taken out, the taking out waiting for it: the taking
/// out finds it and takes it. (MF-2)
#[tokio::test]
async fn a_star_put_before_its_person_is_taken_out_goes_with_them() {
    let race = Race::new().await;
    let (starred, removed) = first_then(
        &race.test,
        ("INSERT", "favorites"),
        race.star(),
        race.removal(),
    )
    .await;
    assert_eq!(starred, FavoriteAdded::Added);
    assert!(
        matches!(removed, MembershipChange::Done { .. }),
        "{removed:?}"
    );
    assert_eq!(race.stars().await, Vec::<String>::new());
    race.test.teardown().await;
}

/// A star put on an open board as its person becomes a guest, after the change held
/// their membership: it waits, finds a guest not invited to the board, and puts
/// nothing. Without the asking under the hold it would be put after the change took
/// such stars, and stay.
#[tokio::test]
async fn a_star_put_as_its_person_becomes_a_guest_finds_a_guest() {
    let race = Race::new().await;
    let (demoted, starred) = first_then(
        &race.test,
        ("UPDATE", "workspace_members"),
        race.demotion(),
        race.star(),
    )
    .await;
    assert!(
        matches!(demoted, MembershipChange::Done { .. }),
        "{demoted:?}"
    );
    assert_eq!(starred, FavoriteAdded::NotInvited);
    assert_eq!(race.stars().await, Vec::<String>::new());
    race.test.teardown().await;
}

/// A star put on an open board before its person becomes a guest, the change waiting
/// for it: the change finds it and takes it.
#[tokio::test]
async fn a_star_put_before_its_person_becomes_a_guest_goes_with_the_change() {
    let race = Race::new().await;
    let (starred, demoted) = first_then(
        &race.test,
        ("INSERT", "favorites"),
        race.star(),
        race.demotion(),
    )
    .await;
    assert_eq!(starred, FavoriteAdded::Added);
    assert!(
        matches!(demoted, MembershipChange::Done { .. }),
        "{demoted:?}"
    );
    assert_eq!(race.stars().await, Vec::<String>::new());
    race.test.teardown().await;
}

/// A star put on an open board as the board goes to the trash, stopped before it is
/// stored once it found its person a member, while the board goes to the trash whole:
/// neither holds what the other does. The star is put on the board in the trash, and
/// goes with it for good. (MF-2)
#[tokio::test]
async fn a_star_put_as_its_board_goes_to_the_trash_goes_with_the_board_for_good() {
    let race = Race::new().await;
    let (starred, ()) = first_around(
        &race.test,
        ("INSERT", "favorites"),
        race.star(),
        race.trashing(),
    )
    .await;
    assert_eq!(starred, FavoriteAdded::Added);
    race.star_goes_with_the_board_for_good().await;
    race.test.teardown().await;
}

/// A board going to the trash, stopped before it is stored there with its members once
/// it held the board, while a star is put on it whole: the star is put on the board,
/// which goes to the trash with it, and goes with it for good. (MF-2)
#[tokio::test]
async fn a_board_going_to_the_trash_as_a_star_is_put_on_it_takes_the_star_for_good() {
    let race = Race::new().await;
    let ((), starred) = first_around(
        &race.test,
        ("INSERT", "deleted_containers"),
        race.trashing(),
        race.star(),
    )
    .await;
    assert_eq!(starred, FavoriteAdded::Added);
    race.star_goes_with_the_board_for_good().await;
    race.test.teardown().await;
}
