//! The store's writes and its cached reads, read from its sources: every write it spells
//! names a table the store can place, and every table a cached read reads is one whose
//! writes move a revision its stamp holds ([`fvoci_store::Store::stamp`]).
//!
//! The sources are read as `tenancy_sources` reads them: lines of text, as `cargo fmt`
//! writes them, the unit tests of a file left out. What is read is each string literal
//! of the server's code. A statement whose table is pushed in by the code after its
//! verb (`"DELETE FROM "` and a name) is not placed here; the store places it when it
//! runs, and moves every revision of a text it cannot place.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use fvoci_store::testing::{
    ACCESS_TABLES, ACCOUNT_TABLES, BOARD_TABLES, GLOBAL_TABLES, ORG_TABLES, written_tables,
};

use crate::tenancy_sources::{compiled_lines, rust_sources};

/// The store's sources that a server compiles, by their path below `src`, without the
/// files of unit tests.
fn store_sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths: Vec<PathBuf> = Vec::new();
    rust_sources(&root, &mut paths);
    paths.sort();
    paths
        .into_iter()
        .filter(|path| {
            path.file_name().is_some_and(|name| name != "tests.rs")
                && !path.components().any(|part| part.as_os_str() == "tests")
        })
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("a source file");
            let compiled: Vec<&str> = compiled_lines(&text).collect();
            let name = path
                .strip_prefix(&root)
                .expect("below src")
                .to_string_lossy()
                .into_owned();
            (name, compiled.join("\n"))
        })
        .collect()
}

/// The string literals of Rust code, as the program holds them: escapes and line
/// continuations resolved, raw strings as written.
fn literals(code: &str) -> Vec<String> {
    split_literals(code).0
}

/// The code outside the string literals, char literals and comments of `code`.
fn outside_literals(code: &str) -> String {
    split_literals(code).1
}

/// The string literals of `code`, and the code outside them and its comments, each
/// literal and comment a space.
fn split_literals(code: &str) -> (Vec<String>, String) {
    let chars: Vec<char> = code.chars().collect();
    let mut found = Vec::new();
    let mut outside = String::new();
    let mut at = 0;
    while at < chars.len() {
        match chars[at] {
            '/' if chars.get(at + 1) == Some(&'/') => {
                while at < chars.len() && chars[at] != '\n' {
                    at += 1;
                }
                outside.push(' ');
            }
            '\'' => {
                let end = past_char_literal(&chars, at);
                if end == at + 1 {
                    outside.push('\'');
                } else {
                    outside.push(' ');
                }
                at = end;
            }
            'r' if matches!(chars.get(at + 1), Some('"' | '#'))
                && (at == 0 || !is_word(chars[at - 1])) =>
            {
                let hashes = chars[at + 1..].iter().take_while(|c| **c == '#').count();
                let open = at + 1 + hashes;
                if chars.get(open) != Some(&'"') {
                    at += 1;
                    continue;
                }
                let mut end = open + 1;
                while end < chars.len()
                    && !(chars[end] == '"'
                        && chars[end + 1..].iter().take(hashes).all(|c| *c == '#')
                        && chars.len() >= end + 1 + hashes)
                {
                    end += 1;
                }
                found.push(chars[open + 1..end].iter().collect());
                outside.push(' ');
                at = end + 1 + hashes;
            }
            '"' => {
                let (literal, end) = quoted(&chars, at);
                found.push(literal);
                outside.push(' ');
                at = end;
            }
            other => {
                outside.push(other);
                at += 1;
            }
        }
    }
    (found, outside)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Past a char literal (`'x'`, `'\n'`, `'"'`) or a lifetime (`'a`) that starts at `at`.
fn past_char_literal(chars: &[char], at: usize) -> usize {
    match (chars.get(at + 1), chars.get(at + 2)) {
        (Some('\\'), _) => {
            let close = chars[at + 2..].iter().position(|c| *c == '\'');
            close.map_or(at + 1, |close| at + 3 + close)
        }
        (Some(_), Some('\'')) => at + 3,
        _ => at + 1,
    }
}

/// A `"…"` literal that starts at `at`, and the index after it.
fn quoted(chars: &[char], at: usize) -> (String, usize) {
    let mut literal = String::new();
    let mut end = at + 1;
    while end < chars.len() && chars[end] != '"' {
        if chars[end] == '\\' {
            match chars.get(end + 1) {
                Some('\n') => {
                    end += 2;
                    while end < chars.len() && chars[end].is_whitespace() {
                        end += 1;
                    }
                    continue;
                }
                Some('n') => literal.push('\n'),
                Some('t') => literal.push('\t'),
                Some(other) => literal.push(*other),
                None => {}
            }
            end += 2;
            continue;
        }
        literal.push(chars[end]);
        end += 1;
    }
    (literal, end + 1)
}

/// The verbs of SQL that write a table, as the store spells them.
const VERBS: [&str; 7] = [
    "INSERT", "UPDATE", "DELETE", "REPLACE", "MERGE", "TRUNCATE", "COPY",
];

/// The words before a verb that make it no write of its own: a lock (`FOR UPDATE`,
/// `FOR NO KEY UPDATE`), what a key does (`ON DELETE`), what a conflict or a match does
/// (`DO UPDATE`, `THEN DELETE`), and a conflict clause (`OR REPLACE`).
const NOT_A_WRITE_AFTER: [&str; 6] = ["FOR", "KEY", "ON", "DO", "THEN", "OR"];

/// The writes a literal spells: each from its verb on. A verb is one of a statement
/// where what follows it is what follows it in SQL (`INSERT INTO`, `DELETE FROM`, the
/// table of an `UPDATE`), and not where it is named among others (`GRANT INSERT,
/// UPDATE`, `has_table_privilege(c.oid, 'DELETE')`) or in a sentence.
fn writes_in(literal: &str) -> Vec<&str> {
    const PROSE: [&str; 6] = ["and", "or", "on", "of", "to", "the"];
    let all: Vec<(usize, &str)> = words(literal).collect();
    let mut found = Vec::new();
    for (index, &(at, word)) in all.iter().enumerate() {
        let previous = index.checked_sub(1).map(|before| all[before].1);
        let next = all.get(index + 1).map(|&(_, next)| next);
        let spaced = literal[at + word.len()..].starts_with(char::is_whitespace)
            || at + word.len() == literal.len();
        let followed = match word {
            "INSERT" => next.is_some_and(|next| next == "INTO" || next == "OR"),
            "DELETE" => next == Some("FROM"),
            "REPLACE" | "MERGE" => next == Some("INTO"),
            "UPDATE" | "TRUNCATE" | "COPY" => {
                spaced && next.is_none_or(|next| !PROSE.contains(&next))
            }
            _ => false,
        };
        if VERBS.contains(&word)
            && followed
            && !previous.is_some_and(|word| NOT_A_WRITE_AFTER.contains(&word))
        {
            found.push(&literal[at..]);
        }
    }
    found
}

/// The words of a text and where each starts.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = None;
    text.char_indices()
        .chain(std::iter::once((text.len(), ' ')))
        .filter_map(move |(at, c)| {
            if is_word(c) {
                start.get_or_insert(at);
                None
            } else {
                start.take().map(|from| (from, &text[from..at]))
            }
        })
}

/// Whether a write's text ends where its table would be named: the code names it.
fn names_its_table_later(write: &str) -> bool {
    const LEAD: [&str; 12] = [
        "INSERT", "UPDATE", "DELETE", "REPLACE", "MERGE", "TRUNCATE", "COPY", "INTO", "FROM",
        "ONLY", "TABLE", "OR",
    ];
    words(write).all(|(_, word)| LEAD.contains(&word) || word.chars().all(char::is_uppercase))
        && !write.contains(['(', ',', '='])
}

#[test]
fn every_write_the_store_spells_names_a_table_it_can_place() {
    let mut placed = 0;
    let mut later = 0;
    let mut unplaced = Vec::new();
    for (file, code) in store_sources() {
        for literal in literals(&code) {
            for write in writes_in(&literal) {
                match written_tables(write) {
                    Some(tables) if !tables.is_empty() => placed += 1,
                    _ if names_its_table_later(write) => later += 1,
                    other => unplaced.push(format!("{file}: {write:?} -> {other:?}")),
                }
            }
        }
    }
    assert!(placed > 150, "the store's writes are found: {placed}");
    assert!(later < 20, "few writes name their table in code: {later}");
    assert!(
        unplaced.is_empty(),
        "writes whose table the store cannot place:\n{}",
        unplaced.join("\n")
    );
}

/// What a cached read's stamp holds.
#[derive(Debug, Clone, Copy)]
enum Revision {
    /// Who may see what in an organization.
    Access,
    /// An account's credentials.
    Account,
    /// An organization's boards.
    Boards,
}

impl Revision {
    fn tables(self) -> &'static [&'static str] {
        match self {
            Self::Access => &ACCESS_TABLES,
            Self::Account => &ACCOUNT_TABLES,
            Self::Boards => &BOARD_TABLES,
        }
    }
}

/// The reads of the store whose answers a server keeps, by the items of the sources
/// that spell them, and the revisions their stamps hold (`crates/server/src/auth/cache.rs`,
/// `crates/server/src/app/request_wall.rs`).
/// A cached read: what it is, the items of the store that make it (file and name), and
/// the revisions its stamp holds.
type CachedRead = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [Revision],
);

const CACHED_READS: [CachedRead; 6] = [
    (
        "a session",
        &[("sessions.rs", "get_session")],
        &[Revision::Account],
    ),
    (
        "a token",
        &[("api_tokens.rs", "live_api_token")],
        &[Revision::Account],
    ),
    (
        "a token's reach",
        &[("api_tokens.rs", "api_token_reach")],
        &[Revision::Access, Revision::Account],
    ),
    (
        "a workspace entry",
        &[("directory.rs", "resolve_workspace")],
        &[Revision::Access, Revision::Account],
    ),
    (
        "a shared link",
        &[("directory.rs", "shared_container")],
        &[Revision::Access, Revision::Account],
    ),
    (
        "a board and its access",
        &[
            ("container_team_access.rs", "container_access_facts"),
            ("teams.rs", "present_members"),
        ],
        &[Revision::Access, Revision::Boards],
    ),
];

/// The lines of the item `name` of `code`: a function, to the brace that closes it at
/// its margin, or a constant, to its `;`.
fn item<'a>(code: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let lines: Vec<&str> = code.lines().collect();
    let start = lines.iter().position(|line| {
        line.contains(&format!("fn {name}(")) || line.contains(&format!("const {name}:"))
    })?;
    let margin = lines[start].len() - lines[start].trim_start().len();
    let is_const = lines[start].contains("const ");
    let mut taken = Vec::new();
    for line in &lines[start..] {
        taken.push(*line);
        let at_margin = line.len() - line.trim_start().len() == margin;
        if (is_const && line.trim_end().ends_with(';'))
            || (!is_const && at_margin && line.trim() == "}")
        {
            return Some(taken);
        }
    }
    Some(taken)
}

/// Where an item is: a source of the store, by its path below `src`, and its name.
type Place<'a> = (&'a str, &'a str);

/// The tables the literals of an item name, and of the string constants it names,
/// followed into whichever source of the store defines them. A name in capitals in the
/// code (outside its literals) that no source defines as a constant is noted in
/// `unresolved`: what it holds could not be read.
fn tables_read(
    sources: &[(String, String)],
    (file, name): Place<'_>,
    seen: &mut BTreeSet<String>,
    found: &mut (BTreeSet<String>, Vec<String>),
) {
    if !seen.insert(format!("{file}::{name}")) {
        return;
    }
    let code = &sources
        .iter()
        .find(|(path, _)| path == file)
        .unwrap_or_else(|| panic!("{file} is a source"))
        .1;
    let item = item(code, name).unwrap_or_else(|| panic!("{name} is in {file}"));
    let text = item.join("\n");
    for literal in literals(&text) {
        for (_, word) in words(&literal) {
            let word = word.to_ascii_lowercase();
            if GLOBAL_TABLES.contains(&word.as_str()) || ORG_TABLES.contains(&word.as_str()) {
                found.0.insert(word);
            }
        }
    }
    let outside = outside_literals(&text);
    for (at, word) in words(&outside) {
        // An associated constant of a type (`ContainerKinds::LINKED`) is no text of SQL.
        let of_a_type = outside[..at].strip_suffix("::").is_some_and(|before| {
            let segment: String = before.chars().rev().take_while(|c| is_word(*c)).collect();
            segment.chars().last().is_some_and(char::is_uppercase)
        });
        let capitals = !of_a_type
            && word.len() > 2
            && word.chars().any(|c| c.is_ascii_uppercase())
            && word
                .chars()
                .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit());
        if !capitals || word == name {
            continue;
        }
        let defined: Vec<(&str, bool)> = sources
            .iter()
            .filter_map(|(path, code)| {
                let strings = code.contains(&format!("const {word}: &str"));
                (strings || code.contains(&format!("const {word}:")))
                    .then_some((path.as_str(), strings))
            })
            .collect();
        if defined.is_empty() {
            found.1.push(format!("{file}::{name} names {word}"));
        }
        for (path, strings) in defined {
            if strings {
                tables_read(sources, (path, word), seen, found);
            }
        }
    }
}

#[test]
fn every_table_a_cached_read_reads_moves_a_revision_its_stamp_holds() {
    let sources = store_sources();
    for (read, items, revisions) in CACHED_READS {
        let mut found = (BTreeSet::new(), Vec::new());
        let mut seen = BTreeSet::new();
        for place in items {
            tables_read(&sources, *place, &mut seen, &mut found);
        }
        let (tables, unresolved) = found;
        assert!(
            unresolved.is_empty(),
            "{read}: names whose text could not be read: {unresolved:?}"
        );
        assert!(!tables.is_empty(), "{read} reads tables");
        let uncovered: Vec<&String> = tables
            .iter()
            .filter(|table| {
                !revisions
                    .iter()
                    .any(|revision| revision.tables().contains(&table.as_str()))
            })
            .collect();
        assert!(
            uncovered.is_empty(),
            "{read} reads {uncovered:?}, whose writes move no revision its stamp holds \
             ({revisions:?}); it reads {tables:?}"
        );
    }
}

/// The statements that say whose account they write, or that they move a counter alone,
/// each in the function that makes it: what they say, their text is held to
/// (`Sql::of_account` by its `WHERE user_id = …` or the row it inserts, and
/// `Sql::moving_only` by the store, as it runs).
const DECLARING: [(&str, &str, &str); 7] = [
    ("sessions.rs", "of_account", "delete_session"),
    ("sessions.rs", "of_account", "delete_sessions_where_user"),
    ("sessions.rs", "of_account", "insert_session"),
    ("api_tokens.rs", "of_account", "revoke_of_user"),
    ("sessions.rs", "moving_only", "touch_session"),
    ("api_tokens.rs", "moving_only", "record_api_token_use"),
    ("card_numbers.rs", "moving_only", "take_numbers"),
];

#[test]
fn statements_say_whose_account_they_write_in_few_places() {
    let mut found = Vec::new();
    for (file, code) in store_sources() {
        let mut function = "";
        for line in code.lines() {
            if let Some(at) = line.find("fn ") {
                let name: String = line[at + 3..].chars().take_while(|c| is_word(*c)).collect();
                if !name.is_empty() && line.split_whitespace().any(|w| w == "fn") {
                    function = &line[at + 3..at + 3 + name.len()];
                }
            }
            for marker in ["of_account", "moving_only"] {
                if line.contains(&format!(".{marker}(")) {
                    found.push((file.clone(), marker, function.to_owned()));
                }
            }
        }
    }
    let expected: Vec<(String, &str, String)> = DECLARING
        .iter()
        .map(|(file, marker, function)| ((*file).to_owned(), *marker, (*function).to_owned()))
        .collect();
    found.sort();
    let mut expected_sorted = expected;
    expected_sorted.sort();
    assert_eq!(
        found, expected_sorted,
        "the statements that declare what they write"
    );
}

/// A row locked is no row written: the store moves no revision for it.
#[test]
fn what_is_only_locked_is_no_write() {
    for text in [
        "SELECT id FROM users WHERE id = $1 FOR UPDATE",
        "SELECT id FROM users FOR NO KEY UPDATE OF users SKIP LOCKED",
        "SELECT id FROM sessions FOR SHARE",
        "SELECT id FROM containers WHERE id = $1 FOR KEY SHARE",
    ] {
        assert_eq!(written_tables(text), Some(Vec::new()), "{text}");
    }
}

#[test]
fn the_reader_of_the_sources_finds_literals_and_writes() {
    let code = "let a = \"UPDATE x SET \\\n     y = 1\"; // \"DELETE FROM z\"\n\
                let b = r#\"INSERT INTO \"q\" (a)\"#; let c = '\"'; let d: &'static str = \"SELECT 1 FOR UPDATE\";";
    assert_eq!(
        literals(code),
        [
            "UPDATE x SET y = 1",
            "INSERT INTO \"q\" (a)",
            "SELECT 1 FOR UPDATE"
        ]
    );
    assert_eq!(writes_in("SELECT 1 FOR UPDATE"), Vec::<&str>::new());
    assert_eq!(
        writes_in("INSERT INTO t (a) ON CONFLICT DO UPDATE SET a = 1"),
        ["INSERT INTO t (a) ON CONFLICT DO UPDATE SET a = 1"]
    );
    assert!(names_its_table_later("DELETE FROM "), "the code names it");
    assert!(!names_its_table_later("DELETE FROM sessions"), "named here");
}
