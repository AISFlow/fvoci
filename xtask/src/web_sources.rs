//! The production code of the web app, read for the guards: the TypeScript and Svelte
//! files git tracks under `apps/web/src`, but those a generator writes: the files a
//! script of `apps/web/package.json` names after `-o` (`api:types` writes
//! `src/lib/api/contract.ts`). Tests, stories and tools live outside `src`.
//!
//! The code is lexed just enough to tell code from what is not: [`lex`] blanks the
//! insides of strings, templates, regular expressions and comments, so that a guard that
//! looks for braces or calls in [`Lexed::masked`] is not misled by text.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::names;

/// The directory of the web app's code, from the workspace root.
const SOURCES: &str = "apps/web/src/";

/// The web app, from the workspace root, and its manifest there.
const APP: &str = "apps/web/";
const MANIFEST: &str = "package.json";

/// The words that, after a script's generator, name the file it writes.
const OUTPUT_FLAGS: [&str; 2] = ["-o", "--output"];

/// The keywords after which a `/` starts a regular expression, not a division.
const REGEX_AFTER: [&str; 14] = [
    "return",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "case",
    "do",
    "else",
    "yield",
    "await",
];

/// A production file of the web app.
#[derive(Debug)]
pub(crate) struct WebSource {
    /// The file from the workspace root.
    pub(crate) file: String,
    pub(crate) text: String,
}

impl WebSource {
    /// The script of the file with the line it starts on: the whole of a TypeScript
    /// file, the `<script>` blocks of a Svelte file.
    pub(crate) fn scripts(&self) -> Vec<(usize, &str)> {
        if !self.file.ends_with(".svelte") {
            return vec![(1, self.text.as_str())];
        }
        self.bodies("script")
            .into_iter()
            .map(|body| (line_of(&self.text, body.start), &self.text[body]))
            .collect()
    }

    /// The bodies of the file's `<tag …>…</tag>` elements, as byte ranges.
    fn bodies(&self, tag: &str) -> Vec<std::ops::Range<usize>> {
        let (open_tag, close_tag) = (format!("<{tag}"), format!("</{tag}>"));
        let mut bodies = Vec::new();
        let mut rest = 0;
        while let Some(open) = self.text[rest..].find(&open_tag) {
            let open = rest + open;
            let Some(body) = self.text[open..].find('>').map(|end| open + end + 1) else {
                break;
            };
            let end = self.text[body..]
                .find(&close_tag)
                .map_or(self.text.len(), |end| body + end);
            bodies.push(body..end);
            rest = end;
        }
        bodies
    }

    /// The comments of the file's markup, `<!-- … -->`, with their lines: outside its
    /// `<script>` and `<style>` blocks, where `<!--` is text of the code.
    pub(crate) fn markup_comments(&self) -> Vec<(usize, &str)> {
        if !self.file.ends_with(".svelte") {
            return Vec::new();
        }
        let mut code = self.bodies("script");
        code.extend(self.bodies("style"));
        let mut comments = Vec::new();
        let mut rest = 0;
        while let Some(open) = self.text[rest..].find("<!--") {
            let open = rest + open;
            if let Some(block) = code.iter().find(|block| block.contains(&open)) {
                rest = block.end;
                continue;
            }
            let start = open + 4;
            let end = self.text[start..]
                .find("-->")
                .map_or(self.text.len(), |end| start + end);
            comments.push((line_of(&self.text, start), &self.text[start..end]));
            rest = end;
        }
        comments
    }
}

/// The line (from 1) of a byte of a text.
pub(crate) fn line_of(text: &str, at: usize) -> usize {
    text[..at].bytes().filter(|byte| *byte == b'\n').count() + 1
}

/// Every production file of the web app.
///
/// # Errors
///
/// Fails if git cannot list the files or a file cannot be read.
pub(crate) fn read(root: &Path) -> Result<Vec<WebSource>> {
    let manifest = format!("{APP}{MANIFEST}");
    let generated = generated(
        &std::fs::read_to_string(root.join(&manifest))
            .with_context(|| format!("reading {manifest}"))?,
    )
    .with_context(|| format!("reading the scripts of {manifest}"))?;
    let mut sources = Vec::new();
    for file in names::tracked_files(root)? {
        let code = [".ts", ".svelte", ".js"]
            .iter()
            .any(|extension| file.ends_with(extension));
        if !file.starts_with(SOURCES) || !code || generated.contains(&file) {
            continue;
        }
        let text =
            std::fs::read_to_string(root.join(&file)).with_context(|| format!("reading {file}"))?;
        sources.push(WebSource { file, text });
    }
    Ok(sources)
}

/// The files, from the workspace root, that the scripts of the web app's
/// `package.json` write: the word after `-o` or `--output`.
///
/// # Errors
///
/// Fails if the manifest is not JSON with `scripts` of text.
pub(crate) fn generated(manifest: &str) -> Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Manifest {
        scripts: std::collections::BTreeMap<String, String>,
    }
    let manifest: Manifest = serde_json::from_str(manifest)?;
    let mut files: Vec<String> = manifest
        .scripts
        .values()
        .flat_map(|script| {
            let words: Vec<&str> = script.split_whitespace().collect();
            words
                .windows(2)
                .filter(|pair| OUTPUT_FLAGS.contains(&pair[0]))
                .map(|pair| format!("{APP}{}", pair[1].trim_start_matches("./")))
                .collect::<Vec<_>>()
        })
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// A comment of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Comment {
    /// The line of its start, from 1 within the script.
    pub(crate) line: usize,
    /// Its text, without `//`, `/*` and `*/`.
    pub(crate) text: String,
    /// Whether it is alone on its line, not after code.
    pub(crate) alone: bool,
    /// Whether it goes on a comment alone on the lines above: not the first of a block.
    pub(crate) goes_on: bool,
}

/// A script with the insides of its strings, templates, regular expressions and
/// comments blanked, and its comments.
#[derive(Debug)]
pub(crate) struct Lexed {
    /// The script, byte for byte and line for line, with spaces for what is not code.
    pub(crate) masked: String,
    pub(crate) comments: Vec<Comment>,
    /// The regular expressions: the byte of the opening `/` and the byte after the flags.
    pub(crate) regexes: Vec<(usize, usize)>,
}

/// What the lexer is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Code,
    /// A template's text; the code of its `${…}` is code with its own braces.
    Template,
}

/// Lexes a script of TypeScript.
pub(crate) fn lex(code: &str) -> Lexed {
    let bytes = code.as_bytes();
    let mut masked = bytes.to_vec();
    let mut comments: Vec<Comment> = Vec::new();
    let mut regexes = Vec::new();
    // The open templates, with the depth of braces of their `${…}`.
    let mut templates: Vec<usize> = Vec::new();
    let mut state = State::Code;
    let mut last_code: u8 = b'\n';
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        if state == State::Template {
            let end = template_text_end(bytes, at);
            blank(&mut masked, at, end);
            if bytes.get(end) == Some(&b'`') {
                templates.pop();
                at = end + 1;
                last_code = b'`';
                state = State::Code;
            } else {
                // `${`: code until its closing brace.
                at = end + 2;
                state = State::Code;
            }
            continue;
        }
        match byte {
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                let end = code[at..].find('\n').map_or(code.len(), |end| at + end);
                push_comment(&mut comments, code, at, &code[at + 2..end]);
                blank(&mut masked, at, end);
                at = end;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                let end = code[at + 2..]
                    .find("*/")
                    .map_or(code.len(), |end| at + 2 + end);
                push_comment(&mut comments, code, at, &code[at + 2..end]);
                let close = (end + 2).min(code.len());
                blank(&mut masked, at, close);
                at = close;
            }
            b'\'' | b'"' => {
                let end = string_end(bytes, at);
                blank(&mut masked, at + 1, end.saturating_sub(1).max(at + 1));
                at = end;
                last_code = byte;
            }
            b'`' => {
                templates.push(0);
                at += 1;
                state = State::Template;
            }
            b'/' if starts_expression(last_code) || follows_keyword(bytes, at) => {
                let end = regex_end(bytes, at);
                regexes.push((at, end));
                blank(&mut masked, at + 1, end.saturating_sub(1).max(at + 1));
                at = end;
                last_code = b'/';
            }
            b'{' => {
                if let Some(depth) = templates.last_mut() {
                    *depth += 1;
                }
                at += 1;
                last_code = byte;
            }
            b'}' => {
                match templates.last_mut() {
                    Some(0) => state = State::Template,
                    Some(depth) => *depth -= 1,
                    None => {}
                }
                at += 1;
                last_code = byte;
            }
            _ => {
                if !byte.is_ascii_whitespace() {
                    last_code = byte;
                }
                at += 1;
            }
        }
    }
    Lexed {
        masked: String::from_utf8_lossy(&masked).into_owned(),
        comments,
        regexes,
    }
}

/// Spaces for the bytes from `start` to `end`, but line breaks.
fn blank(masked: &mut [u8], start: usize, end: usize) {
    let end = end.min(masked.len());
    for byte in &mut masked[start..end] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

fn push_comment(comments: &mut Vec<Comment>, code: &str, at: usize, text: &str) {
    let line = line_of(code, at);
    let alone = code[..at]
        .rsplit('\n')
        .next()
        .is_some_and(|before| before.trim().is_empty());
    let goes_on = alone
        && comments
            .last()
            .is_some_and(|last| last.alone && last.line + last.text.lines().count().max(1) == line);
    comments.push(Comment {
        line,
        text: text.to_owned(),
        alone,
        goes_on,
    });
}

/// Where a quoted string that starts at `at` ends: after its closing quote, or at the
/// end of its line.
fn string_end(bytes: &[u8], at: usize) -> usize {
    let quote = bytes[at];
    let mut next = at + 1;
    while let Some(&byte) = bytes.get(next) {
        match byte {
            b'\\' => next += 2,
            b'\n' => return next,
            _ if byte == quote => return next + 1,
            _ => next += 1,
        }
    }
    bytes.len()
}

/// Where the text of a template that goes on at `at` ends: at its closing backtick or
/// at the `$` of a `${`.
fn template_text_end(bytes: &[u8], at: usize) -> usize {
    let mut next = at;
    while let Some(&byte) = bytes.get(next) {
        match byte {
            b'\\' => next += 2,
            b'`' => return next,
            b'$' if bytes.get(next + 1) == Some(&b'{') => return next,
            _ => next += 1,
        }
    }
    bytes.len()
}

/// Whether a `/` after `last` starts a regular expression rather than divides.
fn starts_expression(last: u8) -> bool {
    !(last.is_ascii_alphanumeric()
        || matches!(last, b')' | b']' | b'}' | b'_' | b'$' | b'\'' | b'"' | b'`'))
}

/// Whether the word before the `/` at `at` is one of [`REGEX_AFTER`], and not a
/// property (`x.in`): after `return` or `typeof` a `/` opens a regular expression.
fn follows_keyword(bytes: &[u8], at: usize) -> bool {
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$');
    let end = bytes[..at]
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(0, |last| last + 1);
    let start = bytes[..end]
        .iter()
        .rposition(|byte| !is_name(byte))
        .map_or(0, |before| before + 1);
    let word = &bytes[start..end];
    (start == 0 || bytes[start - 1] != b'.')
        && REGEX_AFTER.iter().any(|keyword| keyword.as_bytes() == word)
}

/// Where a regular expression that starts at `at` ends: after its flags.
fn regex_end(bytes: &[u8], at: usize) -> usize {
    let mut next = at + 1;
    let mut in_class = false;
    while let Some(&byte) = bytes.get(next) {
        match byte {
            b'\\' => next += 2,
            b'\n' => return next,
            b'[' => {
                in_class = true;
                next += 1;
            }
            b']' => {
                in_class = false;
                next += 1;
            }
            b'/' if !in_class => {
                next += 1;
                while bytes.get(next).is_some_and(u8::is_ascii_alphabetic) {
                    next += 1;
                }
                return next;
            }
            _ => next += 1,
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_templates_regexes_and_comments_are_blanked() {
        let code =
            "const a = 'x{'; // c {\nconst b = `t${ {k: 1}.k }{`;\nconst r = /}{/g; x / 2;\n";
        let lexed = lex(code);
        assert_eq!(lexed.masked.len(), code.len());
        assert_eq!(lexed.masked.lines().count(), code.lines().count());
        let braces: String = lexed.masked.chars().filter(|c| "{}".contains(*c)).collect();
        // The `{` of `${` and the braces of the object inside it are code.
        assert_eq!(braces, "{{}}", "{}", lexed.masked);
        assert_eq!(
            lexed.comments,
            [Comment {
                line: 1,
                text: " c {".to_owned(),
                alone: false,
                goes_on: false
            }]
        );
        assert!(lexed.masked.contains("x / 2"), "{}", lexed.masked);
    }

    #[test]
    fn a_comment_under_another_goes_on() {
        let lexed = lex("// one\n// two\nx; // three\n/* four\n five */\n");
        let goes_on: Vec<bool> = lexed.comments.iter().map(|c| c.goes_on).collect();
        assert_eq!(goes_on, [false, true, false, false]);
        assert_eq!(lexed.comments[3].line, 4);
    }

    #[test]
    fn the_scripts_and_markup_comments_of_svelte_are_found() {
        let source = WebSource {
            file: "apps/web/src/A.svelte".to_owned(),
            text: "<script lang=\"ts\">\nlet a = 1;\n</script>\n<!-- note -->\n<p>it's</p>\n"
                .to_owned(),
        };
        assert_eq!(source.scripts(), [(1, "\nlet a = 1;\n")]);
        assert_eq!(source.markup_comments(), [(4, " note ")]);
    }

    #[test]
    fn markup_comments_are_not_read_in_scripts_or_styles() {
        let source = WebSource {
            file: "apps/web/src/A.svelte".to_owned(),
            text: "<script lang=\"ts\">\nconst html = '<!-- in a string -->';\n</script>\n\
                   <style>\n  /* <!-- in a style --> */\n</style>\n<!-- markup -->\n"
                .to_owned(),
        };
        assert_eq!(source.markup_comments(), [(7, " markup ")]);
    }

    #[test]
    fn a_slash_after_a_keyword_starts_a_regular_expression() {
        let code = "function f(s) {\n  if (typeof /`/.test(s)) return /'/.test(s);\n  \
                    return returned / 2 / x.in / 3;\n}\n// after\n";
        let lexed = lex(code);
        assert_eq!(lexed.regexes.len(), 2, "{lexed:?}");
        let comments: Vec<(usize, &str)> = lexed
            .comments
            .iter()
            .map(|comment| (comment.line, comment.text.as_str()))
            .collect();
        assert_eq!(comments, [(5, " after")]);
    }

    #[test]
    fn the_generated_files_are_those_a_script_writes() {
        let manifest = r#"{"scripts": {
            "api:types": "openapi-typescript ../../contracts/openapi.json -o src/lib/api/contract.ts",
            "check": "openapi-typescript x.json -o ./src/lib/api/contract.ts --check && eslint .",
            "other": "tool --output src/gen.ts"
        }}"#;
        assert_eq!(
            generated(manifest).expect("the manifest reads"),
            ["apps/web/src/gen.ts", "apps/web/src/lib/api/contract.ts"]
        );
    }
}
