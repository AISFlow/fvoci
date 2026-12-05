//! `cargo xtask check`, in the step "layers": markup escaped or parsed by hand.
//!
//! A chain of `replace` calls that swaps `&`, `<`, `>` or quotes for entities is an
//! escaper written again, one character short of the last one that was; a regular
//! expression run over HTML or XML is a parser that the first nested tag breaks. The
//! guard refuses, in the production code of Rust ([`crate::production`]) and of the web
//! app ([`crate::web_sources`]):
//!
//! * a chain of two or more `replace`, `replacen` or `replaceAll` calls where one
//!   replaces a markup character ([`is_markup`]) with an escape (`&…;`, `\<`, `%3C`),
//!   or reads or writes an entity;
//! * in the web app, a regular expression that matches a tag: one that opens with `<`
//!   and something after it (`/<body[^>]*>/`, not `/</g`).

use anyhow::Result;
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};
use crate::production::Source;
use crate::web_sources::{self, WebSource};

pub(crate) const GUARD: Guard = Guard {
    name: "markup escaped or parsed by hand",
    switch: Switch::Off,
    fix: "escape with one shared escaper (Rust: `quick_xml::escape`, with `quick-xml` \
          added as a direct dependency; the web: the DOM or the module that owns the format) and parse markup with a \
          parser (`DOMParser`, the editor's schema), not regular expressions",
};

/// The characters that markup gives a meaning.
const MARKUP: [char; 5] = ['&', '<', '>', '"', '\''];

/// The names of the calls that replace text.
const REPLACES: [&str; 3] = ["replace", "replacen", "replaceAll"];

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

/// Whether the text of a literal is a markup character, a class of them, or holds an
/// entity (`&lt;`, `&#39;`).
pub(crate) fn is_markup(text: &str) -> bool {
    let class = text
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(text);
    let mut characters = class.chars().filter(|c| *c != '\\').peekable();
    let one_or_class = characters.peek().is_some() && characters.all(|c| MARKUP.contains(&c));
    one_or_class || holds_entity(text)
}

/// Whether one link of a chain escapes markup: it replaces a markup character with an
/// escape, or reads or writes an entity.
fn escapes(pattern: &str, with: &str) -> bool {
    let escape = with.starts_with('&') || with.starts_with('\\') || with.starts_with('%');
    (is_markup(pattern) && escape) || holds_entity(pattern) || holds_entity(with)
}

fn holds_entity(text: &str) -> bool {
    text.match_indices('&').any(|(at, _)| {
        let rest = &text[at + 1..];
        let name = rest.strip_prefix('#').unwrap_or(rest);
        let length = name.chars().take_while(char::is_ascii_alphanumeric).count();
        length > 0 && name[length..].starts_with(';')
    })
}

/// The chains of a Rust source that escape markup by hand.
pub(crate) fn rust_places(source: &Source) -> Vec<Place> {
    let mut finder = Chains::default();
    finder.visit_file(&source.syntax);
    finder
        .lines
        .into_iter()
        .map(|line| {
            Place::new(
                &source.file,
                line,
                "markup escaped by a chain of replace calls",
            )
        })
        .collect()
}

#[derive(Default)]
struct Chains {
    lines: Vec<usize>,
}

impl Chains {
    /// The calls of a chain of replaces that ends at `call`, from the last.
    fn chain(call: &syn::ExprMethodCall) -> Vec<&syn::ExprMethodCall> {
        let mut chain = vec![call];
        let mut receiver = &*call.receiver;
        while let syn::Expr::MethodCall(inner) = receiver {
            if !REPLACES.iter().any(|name| inner.method == name) {
                break;
            }
            chain.push(inner);
            receiver = &inner.receiver;
        }
        chain
    }

    fn literal(argument: &syn::Expr) -> Option<String> {
        match argument {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(text),
                ..
            }) => Some(text.value()),
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Char(c),
                ..
            }) => Some(c.value().to_string()),
            _ => None,
        }
    }
}

impl<'ast> Visit<'ast> for Chains {
    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        // `format!`, `write!`, `vec!`: arguments that are expressions are read as such.
        let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
        if let Ok(arguments) = called.parse_body_with(parser) {
            for argument in &arguments {
                self.visit_expr(argument);
            }
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let is_replace = REPLACES.iter().any(|name| call.method == name);
        let outer_is_last = is_replace;
        if outer_is_last {
            let chain = Self::chain(call);
            let markup = chain.iter().any(|link| {
                let mut arguments = link.args.iter();
                let pattern = arguments.next().and_then(Self::literal).unwrap_or_default();
                let with = arguments.next().and_then(Self::literal).unwrap_or_default();
                escapes(&pattern, &with)
            });
            if chain.len() >= 2 && markup {
                self.lines.push(chain[chain.len() - 1].span().start().line);
                // The links of this chain are not chains of their own.
                let first = chain[chain.len() - 1];
                visit::visit_expr(self, &first.receiver);
                for link in &chain {
                    for argument in &link.args {
                        visit::visit_expr(self, argument);
                    }
                }
                return;
            }
        }
        visit::visit_expr_method_call(self, call);
    }
}

/// The chains and the regular expressions of a web source that handle markup by hand.
pub(crate) fn web_places(source: &WebSource) -> Vec<Place> {
    let mut places = Vec::new();
    for (first_line, script) in source.scripts() {
        let lexed = web_sources::lex(script);
        for (at, what) in web_findings(script, &lexed.masked, &lexed.regexes) {
            let line = first_line + web_sources::line_of(script, at) - 1;
            places.push(Place::new(&source.file, line, what));
        }
    }
    places
}

/// Where a script handles markup by hand: the byte and what is there.
fn web_findings(
    script: &str,
    masked: &str,
    regexes: &[(usize, usize)],
) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(call) = next_replace(masked, at) {
        let mut links = 0;
        let mut markup = false;
        let mut next = Some(call);
        let mut end = call;
        while let Some((open, close)) = next.and_then(|start| arguments(masked, start)) {
            links += 1;
            // The commas of the code: those inside literals are blanked in the mask.
            let comma = masked[open + 1..close]
                .find(',')
                .map_or(close, |at| open + 1 + at);
            let pattern = literal_text(&script[open + 1..comma]);
            let with = literal_text(script.get(comma + 1..close).unwrap_or(""));
            markup |= escapes(pattern, with);
            end = close + 1;
            let after = &masked[end..];
            let skipped = after.len() - after.trim_start().len();
            next = next_replace(masked, end + skipped).filter(|start| *start == end + skipped);
        }
        if links >= 2 && markup {
            found.push((call, "markup escaped by a chain of replace calls"));
        }
        at = end.max(call + 1);
    }
    for &(start, end) in regexes {
        let literal = &script[start..end];
        let body = literal
            .rfind('/')
            .filter(|close| *close > 0)
            .map_or("", |close| &literal[1..close]);
        let tag = body.strip_prefix('^').unwrap_or(body).strip_prefix('<');
        if tag.is_some_and(|rest| !rest.is_empty()) {
            found.push((start, "a regular expression reads markup"));
        }
    }
    found
}

/// The byte of the `.` of the next `.replace(`-like call from `from`.
fn next_replace(masked: &str, from: usize) -> Option<usize> {
    let rest = &masked[from..];
    REPLACES
        .iter()
        .filter_map(|name| {
            rest.match_indices(&format!(".{name}("))
                .next()
                .map(|(at, _)| from + at)
        })
        .min()
}

/// The parentheses of the call whose `.` is at `start`.
fn arguments(masked: &str, start: usize) -> Option<(usize, usize)> {
    let open = start + masked[start..].find('(')?;
    let mut depth = 0_usize;
    for (offset, byte) in masked[open..].bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, open + offset));
                }
            }
            _ => {}
        }
    }
    None
}

/// The text inside a string or a regular expression: `'&'` and `/&/g` are `&`.
fn literal_text(argument: &str) -> &str {
    let argument = argument.trim();
    let quoted = ['\'', '"', '`']
        .iter()
        .find_map(|quote| argument.strip_prefix(*quote)?.strip_suffix(*quote));
    let regex = argument
        .strip_prefix('/')
        .and_then(|inner| inner.rfind('/').map(|end| &inner[..end]));
    quoted.or(regex).unwrap_or("")
}

#[cfg(test)]
mod tests;
