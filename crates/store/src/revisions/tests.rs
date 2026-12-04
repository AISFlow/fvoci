use super::*;

const LOGIN: &str = "INSERT INTO sessions (token_hash, id, user_id) VALUES ($1, $2, $3)";
const TOUCH: &str = "UPDATE sessions SET last_used_at = $1 WHERE id = $2 AND last_used_at < $3";
const RENAME: &str = "UPDATE containers SET title = $1 WHERE id = $2";

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn of_account(account: Uuid) -> Declared {
    Declared {
        account: Some(account),
        counter: None,
    }
}

fn account_stamp(revisions: &Revisions, account: Uuid) -> Option<BucketStamp> {
    revisions.account_stamp(account, revisions.clock.now(), Instant::now())
}

fn boards_stamp(revisions: &Revisions, org: Uuid) -> Option<BucketStamp> {
    revisions.boards_stamp(org, revisions.clock.now(), Instant::now())
}

fn account_current(revisions: &Revisions, stamp: BucketStamp) -> bool {
    revisions.accounts.is_current(stamp, Instant::now())
}

fn boards_current(revisions: &Revisions, stamp: BucketStamp) -> bool {
    revisions.boards.is_current(stamp, Instant::now())
}

fn write(revisions: &Revisions, org: Option<Uuid>, text: &str, declared: Declared) {
    let writing = revisions.writing(org);
    writing.statement(text, declared);
    writing.settled();
}

#[test]
fn the_accounts_spread_over_their_buckets() {
    assert_ne!(
        bucket_of(id(1)),
        bucket_of(id(2)),
        "two accounts, two buckets"
    );
    assert!(bucket_of(Uuid::max()) < BUCKETS, "within the buckets");
}

#[test]
fn a_read_made_while_a_write_of_it_is_under_way_is_not_stamped() {
    let revisions = Revisions::default();
    let account = id(1);
    let fence = revisions.clock.now();
    let writing = revisions.writing(None);
    writing.statement(LOGIN, of_account(account));
    assert_eq!(
        revisions.account_stamp(account, fence, Instant::now()),
        None,
        "a writer of the account is under way"
    );
    writing.settled();
    drop(writing);
    assert_eq!(
        revisions.account_stamp(account, fence, Instant::now()),
        None,
        "the write ended after the fence: the read may have missed it"
    );
    assert!(
        account_stamp(&revisions, account).is_some(),
        "a read fenced after the write ended is stamped"
    );
}

#[test]
fn a_stamp_stays_current_until_a_write_of_its_account_starts() {
    let revisions = Revisions::default();
    let (mine, theirs) = (id(1), id(2));
    let stamp = account_stamp(&revisions, mine).expect("idle");
    write(&revisions, None, LOGIN, of_account(theirs));
    assert!(
        account_current(&revisions, stamp),
        "another account's login"
    );
    let writing = revisions.writing(None);
    writing.statement(LOGIN, of_account(mine));
    assert!(!account_current(&revisions, stamp), "my login under way");
    writing.settled();
    drop(writing);
    assert!(!account_current(&revisions, stamp), "my login ended");
    let after = account_stamp(&revisions, mine).expect("idle again");
    assert!(after.newer_or_same(stamp), "the new stamp is the newer");
    assert!(!stamp.newer_or_same(after), "and the old one is not");
}

#[test]
fn a_write_that_names_no_account_moves_every_account() {
    let revisions = Revisions::default();
    let stamps = [id(1), id(2)].map(|account| account_stamp(&revisions, account).expect("idle"));
    write(
        &revisions,
        None,
        "UPDATE users SET deleted_at = $1",
        Declared::default(),
    );
    for stamp in stamps {
        assert!(!account_current(&revisions, stamp), "{stamp:?}");
    }
}

#[test]
fn a_recorded_use_moves_no_account_and_more_than_one_moves_it() {
    let revisions = Revisions::default();
    let account = id(1);
    let stamp = account_stamp(&revisions, account).expect("idle");
    let touch = Declared {
        account: None,
        counter: Some(Counter::Use),
    };
    write(&revisions, None, TOUCH, touch);
    write(
        &revisions,
        None,
        "UPDATE api_tokens SET last_used_at = $1, last_used_address = $2 WHERE id = $3",
        touch,
    );
    assert!(account_current(&revisions, stamp), "a touch moves nothing");
    write(&revisions, None, TOUCH, Declared::default());
    assert!(
        !account_current(&revisions, stamp),
        "the same statement unmarked is a write as any other"
    );
}

#[test]
#[should_panic(expected = "sets more")]
fn a_statement_marked_as_a_use_that_sets_more_is_caught_in_debug() {
    let revisions = Revisions::default();
    let writing = revisions.writing(None);
    writing.statement(
        "UPDATE sessions SET last_used_at = $1, token_hash = $2 WHERE id = $3",
        Declared {
            account: None,
            counter: Some(Counter::Use),
        },
    );
}

#[test]
fn a_write_of_boards_moves_its_organization_only() {
    let revisions = Revisions::default();
    let (mine, theirs) = (id(1), id(2));
    let stamp = boards_stamp(&revisions, mine).expect("idle");
    write(&revisions, Some(theirs), RENAME, Declared::default());
    write(
        &revisions,
        Some(mine),
        "UPDATE containers SET next_card_number = next_card_number + 1 WHERE id = $1",
        Declared {
            account: None,
            counter: Some(Counter::CardNumber),
        },
    );
    assert!(
        boards_current(&revisions, stamp),
        "theirs, and a card number"
    );
    write(&revisions, Some(mine), RENAME, Declared::default());
    assert!(!boards_current(&revisions, stamp), "my rename");
    let stamp = boards_stamp(&revisions, mine).expect("idle");
    write(&revisions, None, RENAME, Declared::default());
    assert!(
        !boards_current(&revisions, stamp),
        "a write of boards of no organization moves every organization"
    );
}

#[test]
fn a_text_that_cannot_be_placed_moves_everything() {
    let revisions = Revisions::default();
    let account = account_stamp(&revisions, id(1)).expect("idle");
    let boards = boards_stamp(&revisions, id(1)).expect("idle");
    write(
        &revisions,
        Some(id(1)),
        "DO $$ BEGIN DELETE FROM sessions; END $$",
        of_account(id(1)),
    );
    assert!(!account_current(&revisions, account), "every account");
    assert!(!boards_current(&revisions, boards), "every board");
    assert!(
        account_stamp(&revisions, id(2)).is_some_and(|stamp| stamp.all > account.all),
        "through the count every stamp includes"
    );
}

#[test]
fn an_abandoned_write_leaves_its_bucket_uncached_until_it_settles() {
    let revisions = Revisions::settling_for(Duration::from_millis(30));
    let (mine, theirs) = (id(1), id(2));
    let writing = revisions.writing(None);
    writing.statement(LOGIN, of_account(mine));
    drop(writing);
    assert_eq!(account_stamp(&revisions, mine), None, "unsettled");
    assert!(
        account_stamp(&revisions, theirs).is_some(),
        "another bucket"
    );
    std::thread::sleep(Duration::from_millis(40));
    assert!(account_stamp(&revisions, mine).is_some(), "settled");
}

#[test]
fn one_write_moves_each_count_once_and_ends_each() {
    let revisions = Revisions::default();
    let writing = revisions.writing(Some(id(1)));
    for _ in 0..3 {
        writing.statement(LOGIN, of_account(id(1)));
        writing.statement(RENAME, Declared::default());
    }
    assert_eq!(writing.started.lock().expect("unpoisoned").len(), 2);
    writing.settled();
    drop(writing);
    assert!(account_stamp(&revisions, id(1)).is_some(), "no writer left");
    assert!(boards_stamp(&revisions, id(1)).is_some(), "no writer left");
}
