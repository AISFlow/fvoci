//! `cargo xtask check`, in the step "names": comments that tell the story of an edit.
//!
//! A comment says why the code is as it is. One that opens with how it came to be
//! (`// Added this because…`, `// Now…`, `// Previously…`, `// 이전에는…`) is a note
//! from the session that wrote it: it is wrong as soon as the next change lands, and the
//! commit message is where it belongs. The guard reads the first line of every comment
//! block of the production code, Rust ([`crate::production`]) and the web app
//! ([`crate::web_sources`]), doc comments and Svelte's `<!-- … -->` included, and
//! refuses one that opens with [`OPENINGS`] or [`KOREAN_OPENINGS`], or holds
//! [`KOREAN_EDITS`].

use std::ops::RangeInclusive;

use anyhow::Result;
use proc_macro2::{TokenStream, TokenTree};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};
use crate::production::Source;
use crate::web_sources::{self, WebSource};

pub(crate) const GUARD: Guard = Guard {
    name: "comments that narrate an edit",
    switch: Switch::On,
    fix: "say why the code is as it is (or delete the comment); the story of the change \
          goes in the commit message",
};

/// How a comment that narrates an edit opens, in lowercase. A bare "Changed" or
/// "Added" is no such opening here: the comments of this code open with past
/// participles that tell the state of the data ("Changed by another request since it
/// was read"), so the openings carry the words that make them a story of the code.
const OPENINGS: [&str; 30] = [
    "added this",
    "added because",
    "added to fix",
    "changed this",
    "changed to ",
    "changed because",
    "now we ",
    "now uses ",
    "now returns ",
    "now handles ",
    "now calls ",
    "now takes ",
    "now reads ",
    "now checks ",
    "now also ",
    "we now ",
    "updated to ",
    "previously,",
    "previously this",
    "previously we",
    "no longer needed",
    "no longer used",
    "no longer necessary",
    "fix:",
    "fixed:",
    "bugfix:",
    "hotfix:",
    "this used to ",
    "it used to ",
    "used to be ",
];

/// The same in Korean: how the comment opens.
const KOREAN_OPENINGS: [&str; 5] = ["이전에는", "예전에는", "기존에는", "이제는", "수정:"];

/// The past forms of the verbs of editing that a comment of this code, written in the
/// present, has no other use for: found anywhere in a comment's first line.
const KOREAN_EDITS: [&str; 7] = [
    "추가했",
    "수정했",
    "바꿨",
    "고쳤",
    "변경했",
    "제거했",
    "추가함",
];

/// The guard's places in the workspace.
///
/// # Errors
///
/// Fails if a source cannot be read.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let rust = workspace.rust()?;
    let web = workspace.web()?;
    let mut places: Vec<Place> = rust.iter().flat_map(rust_places).collect();
    places.extend(web.iter().flat_map(web_places));
    Ok((
        format!("{} Rust and {} web sources", rust.len(), web.len()),
        places,
    ))
}

/// Whether the first line of a comment narrates an edit.
pub(crate) fn narrates(first_line: &str) -> bool {
    let text = first_line
        .trim_start_matches(['/', '!', '*', ' ', '\t'])
        .trim()
        .to_lowercase();
    OPENINGS
        .iter()
        .chain(&KOREAN_OPENINGS)
        .any(|opening| text.starts_with(opening))
        || KOREAN_EDITS.iter().any(|edit| text.contains(edit))
}

/// The comment blocks of a Rust source that narrate an edit: lines that are a comment
/// alone (`//`, or the opening line of a `/* … */`), outside the code for tests and
/// outside a literal, the first of each block.
pub(crate) fn rust_places(source: &Source) -> Vec<Place> {
    let in_literals = lines_in_literals(&source.text);
    let mut places = Vec::new();
    let mut previous_was_comment = false;
    for (index, line) in source.text.lines().enumerate() {
        let number = index + 1;
        let is_comment = (line.trim_start().starts_with("//")
            || line.trim_start().starts_with("/*"))
            && !in_literals.iter().any(|lines| lines.contains(&number));
        if is_comment && !previous_was_comment && !source.is_test_line(number) && narrates(line) {
            places.push(place(&source.file, number, line));
        }
        previous_was_comment = is_comment;
    }
    places
}

/// The lines of a Rust text that begin inside a literal that spans lines, a string, a
/// byte string or a raw string: a `//` there is text, not a comment. The lexer of
/// `proc_macro2` tells the literals apart, char literals and lifetimes included. A
/// text it cannot read has none (syn, which has read the source, uses the same lexer).
fn lines_in_literals(text: &str) -> Vec<RangeInclusive<usize>> {
    fn gather(tokens: TokenStream, lines: &mut Vec<RangeInclusive<usize>>) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => gather(group.stream(), lines),
                TokenTree::Literal(literal) => {
                    let span = literal.span();
                    let (start, end) = (span.start().line, span.end().line);
                    if end > start {
                        lines.push(start + 1..=end);
                    }
                }
                TokenTree::Ident(_) | TokenTree::Punct(_) => {}
            }
        }
    }
    let mut lines = Vec::new();
    if let Ok(tokens) = text.parse::<TokenStream>() {
        gather(tokens, &mut lines);
    }
    lines
}

/// The comments of a web source that narrate an edit: the first of each block in its
/// scripts, and those of its markup.
pub(crate) fn web_places(source: &WebSource) -> Vec<Place> {
    let mut places = Vec::new();
    for (first_line, script) in source.scripts() {
        for comment in web_sources::lex(script).comments {
            let text = comment
                .text
                .lines()
                .map(|line| line.trim_start_matches(['*', ' ', '\t']))
                .find(|line| !line.trim().is_empty())
                .unwrap_or("");
            if !comment.goes_on && narrates(text) {
                places.push(place(&source.file, first_line + comment.line - 1, text));
            }
        }
    }
    for (line, comment) in source.markup_comments() {
        let text = comment
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("");
        if narrates(text) {
            places.push(place(&source.file, line, text));
        }
    }
    places
}

fn place(file: &str, line: usize, text: &str) -> Place {
    let shown: String = text.trim().chars().take(60).collect();
    Place::new(file, line, format!("a comment narrates an edit: {shown}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::assert_places;

    /// What a probe that passes finds.
    const NONE: [String; 0] = [];

    fn rust(text: &str) -> Vec<String> {
        let source = Source::parse("crates/x/src/a.rs", vec!["x".to_owned()], text.to_owned())
            .expect("the probe parses");
        rust_places(&source)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn web(file: &str, text: &str) -> Vec<String> {
        let source = WebSource {
            file: file.to_owned(),
            text: text.to_owned(),
        };
        web_places(&source)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn openings_that_narrate_an_edit_are_found() {
        for line in [
            "// added this param because the caller needed it",
            "// Added to fix the retry",
            "// Now we read the row first",
            "/// Updated to the new API",
            "// Changed to sort once",
            "// Previously, the list was sorted twice",
            "// No longer needed after the move",
            "// Fix: the lock is taken first",
            "//! This used to live in app.rs",
            "// 이전에는 두 번 읽었다",
            "// 줄을 하나 추가했다",
            "// 이제는 먼저 잠근다",
        ] {
            assert!(narrates(line), "{line}");
        }
        for line in [
            "// The lock is taken first, so that two writers wait in order.",
            "// Nowhere else is the row read.",
            "// Additional rows are refused.",
            "// Changes the order of the checks.",
            "// 먼저 잠근다: 두 쓰기가 차례로 기다린다.",
            "// No row is read twice.",
            "// Changed by another request since it was read here.",
            "/// Changed hunks with surrounding context.",
            "// Added unless already there, in one step.",
            "// No longer the reader's to add to (403).",
        ] {
            assert!(!narrates(line), "{line}");
        }
    }

    #[test]
    fn only_the_first_line_of_a_rust_block_outside_tests_counts() {
        let found = rust(
            "fn a() {\n    // Added this to make the borrow end.\n    // now uses the known one\n}\n\
             #[cfg(test)]\nmod tests {\n    // Added this for the probe.\n}\n",
        );
        assert_places(&found, &[("crates/x/src/a.rs:2", "// Added this")]);
    }

    #[test]
    fn rust_literals_hold_no_comment() {
        let text = concat!(
            "const RAW: &str = r#\"\n// Now we read the row first\n\"#;\n",
            "const PLAIN: &str = \"line\n    // Added this to fix\n\";\n",
            "const BYTES: &[u8] = br\"\n// Previously, two\n\";\n",
            "const ESCAPED: &str = \"a \\\" quote\n// Fix: inside\n\";\n",
            "fn a<'a>(x: &'a str) -> char { let _ = x; '\"' }\n",
            "// Now we read the row first\n",
            "const AFTER: &str = \"x\";\n",
        );
        assert_places(&rust(text), &[("crates/x/src/a.rs:14", "// Now we read")]);
    }

    #[test]
    fn a_rust_block_comment_is_read_by_its_first_line() {
        let text = "fn a() {}\n/* Now we read the row first,\n   then the rest. */\n\
                    const B: &str = \"/* Added in a string */\";\n/* Why: the row is locked. */\n";
        assert_places(&rust(text), &[("crates/x/src/a.rs:2", "/* Now we read")]);
    }

    #[test]
    fn web_comments_are_read_past_strings_and_in_markup() {
        let found = web(
            "apps/web/src/A.svelte",
            "<script lang=\"ts\">\nconst a = '// Added in a string';\n/**\n * Now handles both.\n */\n\
             // Keeps the order.\n// changed to below\n</script>\n<!-- Previously, a list -->\n",
        );
        assert_eq!(
            found,
            [
                "apps/web/src/A.svelte:3: a comment narrates an edit: Now handles both.",
                "apps/web/src/A.svelte:9: a comment narrates an edit: Previously, a list",
            ]
        );
        assert_eq!(
            web(
                "apps/web/src/a.ts",
                "// Reads the row.\nconst url = 'http://x';\n"
            ),
            NONE
        );
    }
}
