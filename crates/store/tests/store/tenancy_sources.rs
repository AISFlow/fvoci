//! The files that may reach past the wall between organizations: the sources are read,
//! and those that ask for the system's reach, name an organization for a handle, or
//! connect as a superuser are the few listed here.
//!
//! The sources are read as lines of text, as `cargo fmt` writes them, not as Rust. What
//! these tests therefore do not see: the enum under a `type` of another name, the
//! variant as `Self::System` in an `impl` for it, a function of a listed file that
//! hands the reach on to a caller elsewhere, and code among the lines of a text that
//! looks like the start of a file's tests. They hold a reach that is taken in the
//! open to the files that take it; they are no proof against one that is hidden.

use std::path::Path;

/// The Rust files below a directory.
pub(crate) fn rust_sources(directory: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("a source directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            rust_sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The lines of a source file that are compiled into a server: all but its comments
/// and the unit tests it holds, an inline `mod tests { ... }` that is compiled for
/// tests alone.
///
/// Such a module begins at a line that is `mod tests {` and nothing more, under a
/// `#[cfg(test)]` or a `#[cfg(all(test, ...))]` with nothing between them but other
/// attributes and comments. It is passed over while its lines stand farther from the
/// margin than its `mod`. The first line that does not ends it, and is read as any
/// other unless it is the brace that closes the module (`}`, or `} // ...`).
///
/// Whatever is not that is read, as the server's. A `mod tests;` ends nothing: it
/// names the tests of a file of their own, and the rest of this file is the server's.
/// A `mod tests` under a `#[cfg(...)]` that only names tests (`not(test)`,
/// `any(test, ...)`) or names none is compiled into a server. So is one that an item
/// parts from a `#[cfg(test)]` above it, which is that item's.
///
/// What the reader cannot tell, it reads, though it be a file's tests: a module that
/// an empty line parts from its `#[cfg(test)]`, one of another name or written
/// another way (`pub mod tests {`), and a module of tests from the first of its lines
/// that stands at the margin of its `mod` (a text written there).
pub(crate) fn compiled_lines(text: &str) -> impl Iterator<Item = &str> {
    // How far from the margin the `mod` of the inline tests being passed over stands,
    // and whether what stands above the line being read says that the item it is over
    // is compiled for tests alone.
    let mut tests_at: Option<usize> = None;
    let mut for_tests = false;
    text.lines().filter(move |line| {
        let code = line.trim_start();
        let margin = line.len() - code.len();
        if let Some(at) = tests_at {
            if code.is_empty() || margin > at {
                return false;
            }
            tests_at = None;
            if code == "}" || code.starts_with("} //") {
                return false;
            }
        }
        let opens_tests = for_tests && code == "mod tests {";
        if is_for_tests_alone(code) {
            for_tests = true;
        } else if !(is_an_attribute(code) || code.starts_with("//")) {
            for_tests = false;
        }
        if opens_tests {
            tests_at = Some(margin);
        }
        !opens_tests && !code.starts_with("//")
    })
}

/// Whether a line is an attribute that leaves what it stands over out of every
/// server: `#[cfg(test)]`, or `#[cfg(all(test, ...))]`, which asks for more besides.
/// One that names tests another way (`not(test)`, `any(test, ...)`) does not.
fn is_for_tests_alone(code: &str) -> bool {
    code == "#[cfg(test)]" || (code.starts_with("#[cfg(all(test,") && is_an_attribute(code))
}

/// Whether a line is an attribute and nothing after it: with an item after it on the
/// line (`#[allow(dead_code)] fn helper() {}`), the line is that item's.
fn is_an_attribute(code: &str) -> bool {
    code.starts_with("#[") && code.ends_with(']')
}

/// Whether what a server compiles of a file asks for the system's reach.
fn file_asks(text: &str) -> bool {
    compiled_lines(text).any(asks_for_the_systems_reach)
}

/// How many times what a server compiles of a file takes the housekeeping's reach.
fn file_takes(text: &str) -> usize {
    compiled_lines(text).map(housekeeping_takings).sum()
}

/// A source file of the lines given, for the tests of what is read of one.
fn source(lines: &[&str]) -> String {
    lines.join("\n")
}

/// The files that may ask for the system's reach, by which a handle reaches the rows of
/// every organization: the store itself, the directory (and the two reads of it that a
/// transaction of one organization makes of all, each named for what it asks:
/// `directory/every_organization.rs`), the records of the server's
/// operator in each organization of a person, the deleting of a person's account (whose
/// memberships are of several organizations), and the one function of the server that its housekeeping works through;
/// the revisions of the cached checks, which name it to tell what its writes move;
/// what a person was told (`notifications.rs`, and its sorting as an inbox,
/// `notification_triage.rs`), which is theirs in whichever organization it was made, of
/// those their session opens; and a person's time entries (`time_entries.rs`), where one
/// active timer per account spans organizations and every statement names the person and
/// excludes closed organizations, never touching another user's rows.
/// Asked by the handle or by the setting of a transaction alike. Anywhere else, a
/// request would be let past the wall it is there to be held by. (The system
/// organization, which holds the built-in templates, is an
/// organization like another to the wall: `Tenant::org(SYSTEM_ORG_ID)` is not this.)
#[test]
fn the_systems_reach_is_asked_for_in_few_places() {
    const ALLOWED: [&str; 18] = [
        "store/src/lib.rs",
        "store/src/db.rs",
        "store/src/api_tokens.rs",
        "store/src/notifications.rs",
        "store/src/notification_triage.rs",
        "store/src/time_entries.rs",
        "store/src/account_deletion.rs",
        "store/src/account_erasure.rs",
        "store/src/directory.rs",
        "store/src/directory/board_forms.rs",
        "store/src/directory/every_organization.rs",
        "store/src/directory/sign_in.rs",
        "store/src/operator_compliance.rs",
        "store/src/operator_records.rs",
        "store/src/signups.rs",
        "store/src/visibility.rs",
        // Its unit tests, in a file of their own: writes of no organization's handle.
        "store/src/visibility/tests.rs",
        "server/src/app/housekeeping.rs",
    ];
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    for source in ["store/src", "server/src"] {
        rust_sources(&crates.join(source), &mut files);
    }
    assert!(files.len() > 50, "the sources are found: {}", files.len());
    let mut asking = Vec::new();
    for file in files {
        let name = file
            .strip_prefix(crates)
            .expect("under the crates directory")
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&file).expect("a source file");
        // A file's unit tests are compiled into no server; an item that is
        // `#[cfg(test)]` alone among the rest is still read.
        let asks = file_asks(&text);
        // The test support is compiled into no server.
        if asks && name != "store/src/testing.rs" {
            asking.push(name);
        }
    }
    asking.sort();
    let mut allowed = ALLOWED.map(str::to_owned).to_vec();
    allowed.sort();
    assert_eq!(asking, allowed, "the files that ask for the system's reach");
}

/// Whether a line of code asks for the system's reach: by the variant; by an import
/// under which the variant goes by its bare name or the enum by another (its variants
/// by a list, which may name the variant on a later line, or all of them, or the enum
/// `as` something else); by the method, called or handed on by its path; by the
/// setting, by its name or by the constant that holds it; and by the opening of a
/// transaction's wall (`directory::open_wall`), which sets it for whoever calls,
/// under whatever name it is imported. A raw identifier and a qualified path are read
/// as their plain spelling ([`plainly`]).
fn asks_for_the_systems_reach(line: &str) -> bool {
    let line = plainly(line);
    let line = line.as_str();
    line.contains("Tenant::System")
        || line.contains("Tenant::{")
        || line.contains("Tenant::*")
        || line.contains("Tenant as ")
        || line.contains(".system()")
        || names_path(line, "system")
        || line.contains("fvoci.system")
        || line.contains("SYSTEM_SETTING")
        || line.contains("open_wall")
}

/// A line as the checks read it: a raw identifier without its `r#` (`r#system`,
/// `Tenant::r#System`, `App::r#housekeeping`) and the enum's path without the angle
/// brackets that may qualify it (`<Tenant>::System`, `<crate::Tenant>::System`,
/// `<fvoci_store::Tenant>::System`), each the name it spells.
fn plainly(line: &str) -> String {
    line.replace("r#", "").replace("Tenant>::", "Tenant::")
}

/// Whether a line names the function `name` by its path ([`paths_named`]).
fn names_path(line: &str, name: &str) -> bool {
    paths_named(line, name) > 0
}

/// How many times a line names the function `name` by its path: called
/// (`Type::name(`) or handed on (`.map(Type::name)`, as clippy asks a closure that
/// only calls it to be written). A module of that name (`name::Item`) and a longer
/// name (`Type::name_of`) are not this.
fn paths_named(line: &str, name: &str) -> usize {
    line.match_indices(name)
        .filter(|&(at, _)| {
            let after = line[at + name.len()..].chars().next();
            line[..at].ends_with("::")
                && !after.is_some_and(|next| next.is_alphanumeric() || next == '_' || next == ':')
        })
        .count()
}

/// Each of the ways of asking for the system's reach is found on its own (no line here
/// is found by another of them), and the system organization is not the system's
/// reach, nor is a module or a longer name that only begins as the method does.
#[test]
fn every_way_of_asking_for_the_systems_reach_is_found() {
    for line in [
        "    let tenant = Tenant::System;",
        // The first line of a list that names the variant on a later one.
        "use fvoci_store::Tenant::{",
        "use fvoci_store::Tenant::*;",
        "use fvoci_store::Tenant as Reach;",
        "        self.system().begin().await?",
        "    let scope = Scope::system(conn);",
        "        .map(fvoci_store::Store::system)",
        "    let reach = Store::system;",
        "    \"SELECT set_config('fvoci.system', 'on', true)\"",
        "    sql.push(SYSTEM_SETTING);",
        "    let wall = directory::open_wall(scope).await?;",
        "use crate::directory::open_wall as open;",
        // A raw identifier, and the enum by a qualified path.
        "    let tenant = Tenant::r#System;",
        "        self.r#system().begin().await?",
        "    let tenant = <Tenant>::System;",
        "    let tenant = <crate::Tenant>::System;",
        "    let tenant = <fvoci_store::Tenant>::System;",
    ] {
        assert!(asks_for_the_systems_reach(line), "{line}");
    }
    for line in [
        "Tenant::org(SYSTEM_ORG_ID)",
        "    let tenant: Tenant = Tenant::Org(org_id);",
        "use crate::system::Clock;",
        "    let limits = Store::system_limits(conn);",
        "    let order = Order::systematic(rows);",
        "    let part = subsystem();",
    ] {
        assert!(!asks_for_the_systems_reach(line), "{line}");
    }
}

/// What is read of a file goes on past the tests it names or holds: the server's code
/// that follows a `mod tests;` or the end of an inline `mod tests` asks for the system's
/// reach as any other does, and so does a `mod tests` that is compiled into the server.
#[test]
fn what_follows_the_tests_of_a_file_is_read() {
    let declared = [
        "#[cfg(test)]",
        "mod tests;",
        "",
        "fn reach(store: &Store) -> Store {",
        "    store.system()",
        "}",
    ]
    .join("\n");
    assert!(file_asks(&declared), "the code after a `mod tests;`");
    let inline = [
        "fn before() {}",
        "",
        "#[cfg(test)]",
        "mod tests {",
        "    const ONE: Tenant = Tenant::System;",
        "",
        "    fn helper() {",
        "    }",
        "}",
        "",
        "// store.system()",
        "fn after(store: &Store) -> Store {",
        "    store.system()",
        "}",
    ]
    .join("\n");
    assert_eq!(
        compiled_lines(&inline).collect::<Vec<_>>(),
        [
            "fn before() {}",
            "",
            "#[cfg(test)]",
            "",
            "fn after(store: &Store) -> Store {",
            "    store.system()",
            "}",
        ],
        "all but the comments and the inline tests"
    );
    let nested = [
        "mod inner {",
        "    #[cfg(all(test, debug_assertions))]",
        "    mod tests {",
        "        fn helper() {",
        "        }",
        "    }",
        "",
        "    fn after() {}",
        "}",
    ]
    .join("\n");
    assert_eq!(
        compiled_lines(&nested).collect::<Vec<_>>(),
        [
            "mod inner {",
            "    #[cfg(all(test, debug_assertions))]",
            "",
            "    fn after() {}",
            "}",
        ],
        "a module ends where its own brace closes"
    );
    let compiled = [
        "mod tests {",
        "    const ONE: Tenant = Tenant::System;",
        "}",
    ]
    .join("\n");
    assert!(file_asks(&compiled), "a `mod tests` that is no test's");
}

/// A `mod tests` that is not plainly a file's tests is read. One a server holds:
/// under a `#[cfg(...)]` that names no tests or only names them, or under a
/// `#[cfg(test)]` that is another item's, on its own line or on the attribute's. And
/// one the reader cannot tell: parted from its `#[cfg(test)]` by an empty line, of a
/// name that only begins as `tests` does, or written another way than `mod tests {`.
#[test]
fn a_module_that_is_not_plainly_tests_is_read() {
    let body = [
        "mod tests {",
        "    fn reach(app: &App) -> Store {",
        "        app.housekeeping().store().system()",
        "    }",
        "}",
    ];
    for above in [
        &["#[cfg(unix)]"][..],
        &["#[cfg(not(test))]"],
        &["#[cfg(any(test, debug_assertions))]"],
        &["#[cfg(any(test, feature = \"test-util\"))]"],
        &["#[cfg(test)]", "fn helper() {}"],
        &["#[cfg(test)]", "#[allow(dead_code)] fn helper() {}"],
        &["#[cfg(all(test, unix))] fn helper() {}"],
        &["#[cfg(test)] fn helper() {}"],
        &["#[cfg(test)]", ""],
        &["#[cfg(test)]", "const ONE: u8 = 1;", "#[allow(dead_code)]"],
    ] {
        let text = source(&[above, &body[..]].concat());
        assert!(file_asks(&text), "the system's reach under {above:?}");
        assert_eq!(file_takes(&text), 1, "the housekeeping's under {above:?}");
    }
    for line in ["mod tests_of_reach {", "pub(crate) mod tests {"] {
        let other = source(&[
            "#[cfg(test)]",
            line,
            "    const ONE: Tenant = Tenant::System;",
            "}",
        ]);
        assert!(file_asks(&other), "a module that begins `{line}`");
    }
}

/// The tests of a file are passed over under a `#[cfg(test)]` or a
/// `#[cfg(all(test, ...))]` that other attributes and comments part from the module,
/// to their last line: an empty line in them ends nothing, and nothing of them is
/// counted as the server's.
#[test]
fn the_tests_of_a_file_are_passed_over_under_other_attributes() {
    let body = [
        "mod tests {",
        "    const ONE: Tenant = Tenant::System;",
        "",
        "    fn reach(app: &App) -> Store {",
        "        app.housekeeping().store().system()",
        "    }",
        "}",
        "",
        "fn after() {}",
    ];
    for above in [
        &["#[cfg(test)]"][..],
        &["#[cfg(test)]", "#[allow(dead_code)]"],
        &["#[cfg(test)]", "// The tests of the reach."],
        &[
            "#[cfg(test)]",
            "/// The tests of the reach.",
            "#[allow(dead_code)]",
        ],
        &["#[cfg(all(test, debug_assertions))]"],
        &[
            "#[cfg(all(test, debug_assertions))]",
            "#[expect(clippy::too_many_lines, reason = \"one table\")]",
        ],
        &["#[allow(dead_code)]", "#[cfg(test)]"],
    ] {
        let text = source(&[above, &body[..]].concat());
        assert!(!file_asks(&text), "the system's reach under {above:?}");
        assert_eq!(file_takes(&text), 0, "the housekeeping's under {above:?}");
        assert_eq!(
            compiled_lines(&text).last(),
            Some("fn after() {}"),
            "what follows the tests under {above:?}"
        );
    }
}

/// A module of tests ends at the first line that stands no farther from the margin
/// than its `mod`, and what follows is the server's: after a closing brace that a
/// comment follows, after a module that opens and closes on one line, and from a line
/// of the module itself that stands at the margin, which is then read too.
#[test]
fn a_module_of_tests_ends_at_the_first_line_at_its_margin() {
    let commented = source(&[
        "mod inner {",
        "    #[cfg(all(test, debug_assertions))]",
        "    mod tests {",
        "        const ONE: Tenant = Tenant::System;",
        "    } // tests",
        "",
        "    fn reach(app: &App) -> Store {",
        "        app.housekeeping().store().system()",
        "    }",
        "}",
    ]);
    assert_eq!(
        compiled_lines(&commented).collect::<Vec<_>>(),
        [
            "mod inner {",
            "    #[cfg(all(test, debug_assertions))]",
            "",
            "    fn reach(app: &App) -> Store {",
            "        app.housekeeping().store().system()",
            "    }",
            "}",
        ],
        "a closing brace that a comment follows"
    );
    assert!(file_asks(&commented), "after `}} // tests`");
    assert_eq!(file_takes(&commented), 1, "after `}} // tests`");

    let one_line = source(&[
        "#[cfg(all(test, debug_assertions))]",
        "mod tests {} // {",
        "",
        "impl App {",
        "    fn reach(&self) -> Store {",
        "        self.housekeeping().store().system()",
        "    }",
        "}",
    ]);
    assert!(file_asks(&one_line), "after `mod tests {{}} // {{`");
    assert_eq!(file_takes(&one_line), 1, "after `mod tests {{}} // {{`");

    // A text of a test written at the margin: the reader takes the module to end
    // there, and reads that line and the rest of the tests as the server's.
    let at_the_margin = source(&[
        "#[cfg(test)]",
        "mod tests {",
        "    const TEXT: &str = \"",
        "store.system()",
        "\";",
        "",
        "    fn reach(app: &App) -> App {",
        "        app.housekeeping()",
        "    }",
        "}",
    ]);
    assert_eq!(
        compiled_lines(&at_the_margin).collect::<Vec<_>>(),
        [
            "#[cfg(test)]",
            "store.system()",
            "\";",
            "",
            "    fn reach(app: &App) -> App {",
            "        app.housekeeping()",
            "    }",
            "}",
        ],
        "from the line at the margin on"
    );
}

/// A transaction's wall is moved to another organization in one place: where an
/// account's own space is stored with the account, under an identifier made there.
/// Anywhere else, moving it would put rows into an organization the request did not
/// name, or read them from it. The setting is found by its constant and by its name
/// (`fvoci.org`) alike, and a setting the store makes is one of the few it knows.
#[test]
fn the_wall_of_a_transaction_is_moved_in_one_place() {
    // What a statement of the store may set: its time limits (of a statement, of a wait
    // for a lock, of a transaction left open), the organization of the transaction (by
    // the constant), and the system's reach (by the constant, or by name where
    // `the_systems_reach_is_asked_for_in_few_places` holds it). A setting named another
    // way, by a parameter or a built string, would hide either. Each setting of a line
    // is looked at, not the first alone.
    const SETTINGS: [&str; 7] = [
        "'statement_timeout'",
        "'lock_timeout'",
        "'idle_in_transaction_session_timeout'",
        "'\", crate::ORG_SETTING,",
        "'{ORG_SETTING}'",
        "'{SYSTEM_SETTING}'",
        "'fvoci.system'",
    ];
    let store = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_sources(&store, &mut files);
    let mut callers = Vec::new();
    let mut setting = Vec::new();
    let mut unknown = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        let name = file
            .strip_prefix(&store)
            .expect("under the sources")
            .to_string_lossy()
            .replace('\\', "/");
        for line in compiled_lines(&text) {
            let code = line.trim_start();
            if !code.starts_with("pub(crate) async fn in_new_organization") {
                for _ in code.matches("in_new_organization(") {
                    callers.push(name.clone());
                }
            }
            // The setting by its constant or by its name in a literal, which would move
            // the wall as well; reading it (`current_setting`) moves nothing.
            let reads_alone = code.contains("current_setting(") && !code.contains("set_config(");
            if !code.starts_with("pub(crate) const ORG_SETTING") && !reads_alone {
                for _ in code.matches("ORG_SETTING") {
                    setting.push(name.clone());
                }
                for _ in code.matches("fvoci.org") {
                    setting.push(name.clone());
                }
            }
            for (at, _) in code.match_indices("set_config(") {
                let set = &code[at + "set_config(".len()..];
                if !SETTINGS.iter().any(|known| set.starts_with(known)) {
                    unknown.push(format!("{name}: {code}"));
                }
            }
        }
    }
    callers.sort();
    setting.sort();
    // One caller (`accounts.rs`) and two uses of the setting: where a transaction begins
    // (`lib.rs`) and where `in_new_organization` moves it (`db.rs`).
    assert_eq!(
        callers,
        ["accounts.rs"],
        "call sites of in_new_organization"
    );
    assert_eq!(
        setting,
        ["db.rs", "lib.rs"],
        "uses of the organization's setting"
    );
    assert_eq!(
        unknown,
        Vec::<String>::new(),
        "settings made but those known"
    );
}

/// The files of the server that say whose rows a handle reaches: the way into a
/// workspace, the templates (as the system organization), the start (the one
/// organization of the routes that name no workspace), the housekeeping, the
/// application's own `scoped`, the erasing of an account (each organization the store
/// says it has something in), the asking to delete one and the first password of one (the account's own space), and the documents of bodies edited together, which the
/// server writes to their cards as the organization of each when it starts and stops;
/// and the notifications, which ask as the organization a stored row is of whether its
/// person reads what it is about (the row is the server's own, read by its person or
/// off the list of whom to tell). All of them are the logic's; no handler names one. A handler that named an organization by what a request
/// says, past the extractor, would open the wall from the inside.
#[test]
fn the_server_names_an_organization_for_a_handle_in_few_places() {
    const NAMING: &str = ".scoped( for_org( Tenant::org( Tenant::Org( .in_organization(";
    const ALLOWED: [&str; 10] = [
        // The space of the account that asks what goes with it: named by its owner.
        "app/account_deletion.rs",
        "app/account_erasure.rs",
        // The start, which names no organization (`Tenant::Unset`).
        "app/assembly.rs",
        // The organization of a card whose assignee is reminded of its due date, as
        // the sweep of the housekeeping's reach read it.
        "app/due_reminders.rs",
        "app/housekeeping.rs",
        "app/notifications.rs",
        // The application's own `App::scoped`.
        "app/reach.rs",
        "app/templates.rs",
        // And the space of the account that set its first password, named by its
        // owner: what the session followed of it ends there (`App::shut_own_space_to`).
        "app/workspaces.rs",
        "collab/mod.rs",
    ];
    let server = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory")
        .join("server/src");
    let mut files = Vec::new();
    rust_sources(&server, &mut files);
    let mut naming = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        let names = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .any(|line| NAMING.split(' ').any(|naming| line.contains(naming)));
        if names {
            naming.push(
                file.strip_prefix(&server)
                    .expect("under the server's sources")
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    naming.sort();
    assert_eq!(
        naming, ALLOWED,
        "the files that name an organization for a handle"
    );
}

/// The files of the server that take the housekeeping's reach (`App::housekeeping`),
/// which is the system's, behind a name `the_systems_reach_is_asked_for_in_few_places`
/// does not look for: the jobs the server runs by itself (the start and the schedule
/// in `lib.rs`, the housekeeping, the upkeep of the search index, the list of whom to
/// tell and the notifications read long ago, the meetings that come up, the reminders
/// of due dates, the yearly privacy notice), the erasing
/// of an account, which is of several organizations, and the operator's command on the
/// administration socket. Nothing that answers the request of a session or a token is
/// among them: a handler that took it would read every organization for whoever asked.
///
/// Each file is held to the number of times it takes the reach today. Three of them
/// (`app/account_erasure.rs`, `app/course_events.rs`, `app/notifications.rs`) hold
/// what answers a session beside their jobs, and one more taking in any of them would
/// be as a handler's: it fails here, to be counted in by whoever read it.
#[test]
fn the_housekeepings_reach_is_taken_in_few_places() {
    const TAKEN: [(&str, usize); 9] = [
        ("api/admin.rs", 1),
        ("app/account_erasure.rs", 2),
        ("app/course_events.rs", 1),
        ("app/due_reminders.rs", 1),
        ("app/housekeeping.rs", 2),
        ("app/notifications.rs", 2),
        ("app/privacy_notice.rs", 1),
        ("lib.rs", 7),
        ("search/upkeep.rs", 3),
    ];
    let server = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory")
        .join("server/src");
    let mut files = Vec::new();
    rust_sources(&server, &mut files);
    assert!(files.len() > 50, "the sources are found: {}", files.len());
    let mut taking = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        let times = file_takes(&text);
        if times > 0 {
            let name = file
                .strip_prefix(&server)
                .expect("under the server's sources")
                .to_string_lossy()
                .replace('\\', "/");
            taking.push((name, times));
        }
    }
    taking.sort();
    let taken = TAKEN.map(|(file, times)| (file.to_owned(), times));
    assert_eq!(
        taking, taken,
        "the files that take the housekeeping's reach, and how many times each does"
    );
}

/// How many times a line of code takes the housekeeping's reach: by the method, and
/// by its path, called or handed on ([`paths_named`]).
fn housekeeping_takings(line: &str) -> usize {
    let line = plainly(line);
    let line = line.as_str();
    line.matches(".housekeeping()").count() + paths_named(line, "housekeeping")
}

/// Each way of taking the housekeeping's reach is found on its own, and each taking of
/// a line is counted; the module of that name, a longer name, and a word of a message
/// take nothing.
#[test]
fn every_way_of_taking_the_housekeepings_reach_is_found() {
    for line in [
        "        let app = self.housekeeping();",
        "    let everyone = App::housekeeping(&app);",
        "        .map(Self::housekeeping)",
        "    let take = App::housekeeping;",
        "        let app = self.r#housekeeping();",
        // At the end of a line, handed on to the next.
        "    let take = App::housekeeping",
    ] {
        assert_eq!(housekeeping_takings(line), 1, "{line}");
    }
    for line in [
        "    both(&one.housekeeping(), &other.housekeeping());",
        "    both(&App::housekeeping(&one), &other.housekeeping());",
        // Two paths on one line.
        "    both(App::housekeeping(&one), App::r#housekeeping(&other));",
    ] {
        assert_eq!(housekeeping_takings(line), 2, "{line}");
    }
    for line in [
        "mod housekeeping;",
        "pub use housekeeping::TrashPurged;",
        "use super::housekeeping::TrashPurged;",
        "    let job = Job::housekeeping_of(&app);",
        "    \"the housekeeping stops and the server goes down\"",
    ] {
        assert_eq!(housekeeping_takings(line), 0, "{line}");
    }
}

/// What is counted of a file is each taking a server compiles of it, after the tests
/// it names as before them: two of one line are two, and one in a comment is none.
/// (Those of its inline tests are none either:
/// `the_tests_of_a_file_are_passed_over_under_other_attributes`.)
#[test]
fn the_takings_of_a_file_are_those_a_server_compiles() {
    let text = source(&[
        "fn before(app: &App) -> App {",
        "    app.housekeeping()",
        "}",
        "",
        "#[cfg(test)]",
        "mod tests;",
        "",
        "impl App {",
        "    fn both(&self) -> (Self, Self) {",
        "        (self.housekeeping(), App::housekeeping(self))",
        "    }",
        "    // self.housekeeping()",
        "}",
    ]);
    assert_eq!(file_takes(&text), 3);
}

/// The tests that connect to PostgreSQL as a superuser, whom no policy holds: those of
/// what the server and the store make of such a role, and nothing else. A test that
/// took that connection for convenience would show nothing of the wall.
#[test]
fn few_tests_connect_as_a_superuser() {
    // The harnesses that make the databases, the tests of a role that owns the tables or
    // is past the wall and of the databases the store refuses (`common::empty_database`),
    // and this file, which names what it looks for.
    const ALLOWED: [&str; 10] = [
        "server/tests/api/common.rs",
        "server/tests/api/organizations.rs",
        "server/tests/api/table_owner.rs",
        "store/src/testing.rs",
        "store/src/testing/databases.rs",
        "store/tests/store/common.rs",
        "store/tests/store/postgres_catalog_security.rs",
        "store/tests/store/table_owner.rs",
        "store/tests/store/tenancy_sources.rs",
        "store/tests/store/tenancy_tables.rs",
    ];
    let connecting = files_naming(&[
        "create_as_superuser",
        "create_as_role_with_bypassrls",
        "create_owned_apart",
        "connecting_as_superuser",
        "SUPERUSER_CONN_STRING_ENV",
    ]);
    assert_eq!(connecting, ALLOWED, "the files that connect as a superuser");
}

/// The tests that act as the owner of a test database's tables (a superuser, whom no
/// policy holds) beside the role of the tests: for what that role may not do, such as
/// changing or analyzing a table, installing a trigger or writing the record of the
/// migrations, and never to read or write rows past the wall.
#[test]
fn few_tests_act_as_the_owner_of_the_tables() {
    // The harnesses that hand the owner's connection out, the tests named in
    // `few_tests_connect_as_a_superuser`, and those that make a database fail or wait on
    // purpose, analyze it, or read its catalog past the wall; and this file.
    const ALLOWED: [&str; 20] = [
        "server/tests/api/common.rs",
        "server/tests/api/email_verification_again.rs",
        "server/tests/api/metrics_work.rs",
        "server/tests/api/privacy_notice_outcomes.rs",
        "server/tests/api/readiness.rs",
        "server/tests/api/rooms_access.rs",
        "server/tests/api/rooms_review.rs",
        "server/tests/api/table_owner.rs",
        "store/src/testing/databases.rs",
        "store/tests/store/body_versions_budget.rs",
        "store/tests/store/common.rs",
        "store/tests/store/diary_schema.rs",
        "store/tests/store/lock_gate.rs",
        "store/tests/store/oidc_audit.rs",
        "store/tests/store/postgres_catalog_security.rs",
        "store/tests/store/setup.rs",
        "store/tests/store/table_owner.rs",
        "store/tests/store/tenancy_sources.rs",
        "store/tests/store/tenancy_tables.rs",
        "store/tests/store/trash_file_race.rs",
    ];
    let acting = files_naming(&["owner_database_connection", "execute_as_owner"]);
    assert_eq!(
        acting, ALLOWED,
        "the files that act as the owner of the tables"
    );
}

/// The source files under `crates/` that name any of `names`, by their paths from there.
fn files_naming(names: &[&str]) -> Vec<String> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    let mut files = Vec::new();
    rust_sources(crates, &mut files);
    let mut naming: Vec<String> = files
        .iter()
        .filter(|file| {
            let text = std::fs::read_to_string(file).expect("a source file");
            names.iter().any(|name| text.contains(name))
        })
        .map(|file| {
            file.strip_prefix(crates)
                .expect("under the crates directory")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    naming.sort();
    naming
}

/// What leaves the server for an address its operator chose, the webhooks of
/// `block_change_webhooks`, is posted from one place in the server
/// (`App::tell_webhooks`), which posts nothing of an account's own space. A second
/// place that posted would post what the first holds back.
#[test]
fn the_operators_webhooks_are_posted_from_one_place() {
    let server = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory")
        .join("server/src");
    let mut files = Vec::new();
    rust_sources(&server, &mut files);
    let mut posting = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        let name = file
            .strip_prefix(&server)
            .expect("under the server's sources")
            .to_string_lossy()
            .replace('\\', "/");
        for line in text.lines() {
            let code = line.trim_start();
            if code.starts_with("//") || code.starts_with("pub async fn notify_update(") {
                continue;
            }
            if code.contains("notify_update(") || code.contains("inner.webhook") {
                posting.push(name.clone());
            }
        }
    }
    posting.dedup();
    assert_eq!(
        posting,
        ["app/webhooks.rs"],
        "the lines that reach the webhook client"
    );
}

/// Every `store/src` module that reaches across the organization wall (`system()`) and
/// reads from an organization-scoped table (`ORG_TABLES`) must explicitly bind a scoping
/// predicate (`org_id`, `workspace_id`, `container_id`, `recipient_id`, `user_id`,
/// `owner_id`, `actor_id`, `subject_id`, `created_by`, `written_by`, or `token`) so
/// personal spaces and shared organizations cannot mix (`1.4.3 H-5`).
#[test]
fn system_queries_on_org_tables_scope_by_caller_or_open_organization() {
    const SYSTEM_READERS: [&str; 13] = [
        "notifications.rs",
        "notification_triage.rs",
        "time_entries.rs",
        "account_deletion.rs",
        "account_erasure.rs",
        "directory.rs",
        "directory/board_forms.rs",
        "directory/every_organization.rs",
        "directory/sign_in.rs",
        "operator_compliance.rs",
        "operator_compliance/package.rs",
        "operator_records.rs",
        "visibility.rs",
    ];
    const SCOPING_KEYS: [&str; 12] = [
        "org_id",
        "workspace_id",
        "container_id",
        "recipient_id",
        "user_id",
        "owner_id",
        "actor_id",
        "subject_id",
        "created_by",
        "written_by",
        "token",
        "id = ",
    ];
    let store_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for rel in SYSTEM_READERS {
        let text = std::fs::read_to_string(store_src.join(rel)).expect("system reader source");
        let prod: String = compiled_lines(&text).collect::<Vec<_>>().join("\n");
        let mentions_org_table = fvoci_store::testing::ORG_TABLES.iter().any(|table| {
            prod.contains(&format!("FROM {table} "))
                || prod.contains(&format!("FROM {table}\n"))
                || prod.contains(&format!("JOIN {table} "))
        });
        if mentions_org_table {
            assert!(
                SCOPING_KEYS.iter().any(|key| prod.contains(key)),
                "{rel} queries ORG_TABLES under system() without an explicit scoping predicate"
            );
        }
    }
}
