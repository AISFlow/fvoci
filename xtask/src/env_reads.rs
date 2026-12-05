//! `cargo xtask check`, in the step "layers": where the server reads its environment.
//!
//! A variable read deep in the code is a setting nobody can find: the operator's
//! document (`docs/configuration.md`) does not list it, and the tests do not set it. So
//! the production code ([`crate::production`]) reads the process's environment in two
//! kinds of module alone: the configuration loader, `fvoci_server::config`, and the root
//! of a program (`main.rs`), where the process starts. Everything else is handed the
//! value. And every `"FVOCI_…"` text in the production code is a variable that
//! `docs/configuration.md` names. (That the loader's keys are listed with their
//! variables, the configuration's own tests hold.)

use std::collections::{HashMap, HashSet};

use anyhow::{Context as _, Result};
use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};
use crate::production::Source;

pub(crate) const GUARD: Guard = Guard {
    name: "environment reads",
    switch: Switch::On,
    fix: "read the variable in fvoci_server::config (or the program's main.rs), pass the \
          value down, and name it in docs/configuration.md",
};

/// The operator's document of the settings, from the workspace root.
const DOCUMENT: &str = "docs/configuration.md";

/// The loader of the configuration, the one module of a library that reads the
/// environment.
const LOADER: &[&str] = &["fvoci_server", "config"];

/// The prefix of the variables the server reads.
const PREFIX: &str = "FVOCI_";

/// The paths that read the environment, by their last names: the standard library's
/// and those of `tracing_subscriber`'s filter.
const READS: [&[&str]; 8] = [
    &["env", "var"],
    &["env", "var_os"],
    &["env", "vars"],
    &["env", "vars_os"],
    &["EnvFilter", "from_env"],
    &["EnvFilter", "try_from_env"],
    &["EnvFilter", "from_default_env"],
    &["EnvFilter", "try_from_default_env"],
];

/// The guard's places in the workspace.
///
/// # Errors
///
/// Fails if a source or the document cannot be read.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let sources = workspace.rust()?;
    let document = std::fs::read_to_string(workspace.root().join(DOCUMENT))
        .with_context(|| format!("reading {DOCUMENT}"))?;
    Ok((
        format!("{} sources", sources.len()),
        find(sources, &document),
    ))
}

/// The places of `sources` that read the environment where they may not, or name a
/// variable that `document` does not.
pub(crate) fn find(sources: &[Source], document: &str) -> Vec<Place> {
    let documented: HashSet<&str> = document
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| word.starts_with(PREFIX))
        .collect();
    let mut places = Vec::new();
    for source in sources {
        let mut reader = Reader::default();
        reader.visit_file(&source.syntax);
        if !may_read(source) {
            places.extend(reader.reads.iter().map(|(line, path)| {
                Place::new(
                    &source.file,
                    *line,
                    format!("reads the environment: {path}"),
                )
            }));
        }
        places.extend(
            reader
                .names
                .iter()
                .filter(|(_, name)| !documented.contains(name.as_str()))
                .map(|(line, name)| {
                    Place::new(&source.file, *line, format!("{name} is not in {DOCUMENT}"))
                }),
        );
    }
    places
}

/// Whether a source may read the environment: the loader, or a program's root.
fn may_read(source: &Source) -> bool {
    source.is_in(LOADER) || (source.module.len() == 2 && source.module[1] == "main")
}

/// The names the `use` declarations of one scope bring in, a module or a block, each
/// with every path it stands for there (`use std::env as process_env;` makes
/// `process_env` stand for `std::env`), the paths its globs (`use std::env::*;`) open,
/// and the names of the items it declares, which hide what a glob brings: those of
/// values (a function, a constant) hide a name called, those of types and modules the
/// first name of a longer path. A block sees the names of the scope around it; a module
/// does not.
#[derive(Default)]
struct Scope {
    names: HashMap<String, Vec<Vec<String>>>,
    globs: Vec<Vec<String>>,
    values: HashSet<String>,
    types: HashSet<String>,
    sees_outer: bool,
}

impl Scope {
    /// The scope of `items` as a module's, which does not see the scope around it.
    fn of<'a>(items: impl Iterator<Item = &'a syn::Item>) -> Self {
        let mut scope = Self::default();
        for item in items {
            if let syn::Item::Use(used) = item {
                scope.gather(&mut Vec::new(), &used.tree);
            } else if let Some((name, namespace)) = declared(item) {
                if namespace != Namespace::Types {
                    scope.values.insert(name.to_string());
                }
                if namespace != Namespace::Values {
                    scope.types.insert(name.to_string());
                }
            }
        }
        scope
    }

    /// The names of a `use` tree under `prefix`, gathered.
    fn gather(&mut self, prefix: &mut Vec<String>, tree: &syn::UseTree) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.gather(prefix, &path.tree);
                prefix.pop();
            }
            syn::UseTree::Name(name) => self.add(prefix, &name.ident, None),
            syn::UseTree::Rename(rename) => self.add(prefix, &rename.ident, Some(&rename.rename)),
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.gather(prefix, tree);
                }
            }
            syn::UseTree::Glob(_) => self.globs.push(prefix.clone()),
        }
    }

    /// `prefix::name`, or `prefix::name as alias`; `self` is the prefix itself.
    fn add(&mut self, prefix: &[String], name: &syn::Ident, alias: Option<&syn::Ident>) {
        let mut path = prefix.to_vec();
        if name != "self" {
            path.push(name.to_string());
        }
        let alias = alias
            .map(ToString::to_string)
            .or_else(|| path.last().cloned());
        if let Some(alias) = alias.filter(|alias| alias != "_") {
            self.names.entry(alias).or_default().push(path);
        }
    }
}

/// Which of a scope's names an item's is: a value's, a type's or module's, or both (a
/// tuple or unit struct, whose name is also its constructor's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Namespace {
    Values,
    Types,
    Both,
}

/// The name an item declares in its scope, and of what, if it declares one there; a
/// macro's is in a namespace of its own, which no path read here is in.
fn declared(item: &syn::Item) -> Option<(&syn::Ident, Namespace)> {
    match item {
        syn::Item::Const(item) => Some((&item.ident, Namespace::Values)),
        syn::Item::Fn(item) => Some((&item.sig.ident, Namespace::Values)),
        syn::Item::Static(item) => Some((&item.ident, Namespace::Values)),
        syn::Item::Struct(item) => Some((
            &item.ident,
            match item.fields {
                syn::Fields::Named(_) => Namespace::Types,
                _ => Namespace::Both,
            },
        )),
        syn::Item::Enum(item) => Some((&item.ident, Namespace::Types)),
        syn::Item::ExternCrate(item) => Some((
            item.rename.as_ref().map_or(&item.ident, |(_, name)| name),
            Namespace::Types,
        )),
        syn::Item::Mod(item) => Some((&item.ident, Namespace::Types)),
        syn::Item::Trait(item) => Some((&item.ident, Namespace::Types)),
        syn::Item::TraitAlias(item) => Some((&item.ident, Namespace::Types)),
        syn::Item::Type(item) => Some((&item.ident, Namespace::Types)),
        syn::Item::Union(item) => Some((&item.ident, Namespace::Types)),
        _ => None,
    }
}

/// Whether the globs of the scopes are asked for the first name of a path: they are for
/// a path as it is written, and not for the path of a `use` or of a glob, which would
/// open itself under itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Globs {
    Asked,
    Not,
}

/// How many `use` names deep a path is followed (`use e::var as v;` after
/// `use std::env as e;` is two): past it, a name bound to itself ends.
const ALIAS_DEPTH: usize = 8;

/// What a source reads of the environment and the variables it names.
#[derive(Default)]
struct Reader {
    /// The scopes the visit is in, the innermost last, so that a renamed read is read.
    scopes: Vec<Scope>,
    /// The line and the path of every read.
    reads: Vec<(usize, String)>,
    /// The line and the name of every `"FVOCI_…"` text.
    names: Vec<(usize, String)>,
}

impl Reader {
    /// The scopes whose names a path written in the scope `at` sees, the innermost
    /// first, each with its place in [`Reader::scopes`].
    fn in_view(&self, at: usize) -> impl Iterator<Item = (usize, &Scope)> {
        let mut outer = true;
        let scopes = self.scopes.get(..=at).unwrap_or_default();
        scopes
            .iter()
            .enumerate()
            .rev()
            .take_while(move |(_, scope)| {
                let seen = outer;
                outer = scope.sees_outer;
                seen
            })
    }

    /// The scope of the module around the module that the scope `at` is in: what
    /// `super` names there.
    fn parent_module(&self, at: usize) -> Option<usize> {
        let mut modules = (0..=at).rev().filter(|index| {
            self.scopes
                .get(*index)
                .is_some_and(|scope| !scope.sees_outer)
        });
        modules.next()?;
        modules.next()
    }

    /// What `names`, written in the scope `at`, may stand for, followed `depth` names
    /// deep. The scopes in view are asked from the innermost out: in the first where its
    /// first name is a `use` name, it stands for each path the `use` binds it to; where
    /// it is an item the scope declares, for itself; and each glob of a scope asked
    /// before either opens it under the glob's path, as Rust lets a scope's own names
    /// hide its globs'. A leading `super` is read in the module around (`use super::*;`
    /// too, as a glob of `super`), and nowhere else does a module see another's names.
    fn resolve(&self, names: &[String], depth: usize, at: usize, globs: Globs) -> Vec<Vec<String>> {
        let Some((first, rest)) = names.split_first() else {
            return Vec::new();
        };
        if depth >= ALIAS_DEPTH {
            return vec![names.to_vec()];
        }
        if first == "super" {
            return match self.parent_module(at) {
                Some(parent) => self.resolve(rest, depth + 1, parent, globs),
                None => vec![names.to_vec()],
            };
        }
        let mut paths = Vec::new();
        for (index, scope) in self.in_view(at) {
            if let Some(bound) = scope.names.get(first) {
                for path in bound {
                    let path = [path.as_slice(), rest].concat();
                    paths.extend(self.resolve(&path, depth + 1, index, Globs::Not));
                }
                return paths;
            }
            let own = if rest.is_empty() {
                &scope.values
            } else {
                &scope.types
            };
            if own.contains(first) {
                paths.push(names.to_vec());
                return paths;
            }
            if globs == Globs::Not {
                continue;
            }
            for glob in &scope.globs {
                // `use super::*;` opens the names of the module around, read there; any
                // other glob, its path as read here, under which the names go as written.
                if glob.first().is_some_and(|name| name == "super") {
                    let path = [glob.as_slice(), names].concat();
                    paths.extend(self.resolve(&path, depth + 1, index, Globs::Asked));
                } else {
                    for prefix in self.resolve(glob, depth + 1, index, Globs::Not) {
                        paths.push([prefix.as_slice(), names].concat());
                    }
                }
            }
        }
        paths.push(names.to_vec());
        paths
    }

    /// A path, read when any path it may stand for ends in one of [`READS`].
    fn path(&mut self, line: usize, written: &[String]) {
        let reads = |names: &Vec<String>| {
            READS.iter().any(|read| {
                names.len() >= read.len()
                    && names[names.len() - read.len()..]
                        .iter()
                        .zip(read.iter())
                        .all(|(name, wanted)| name == wanted)
            })
        };
        let here = self.scopes.len().saturating_sub(1);
        if let Some(names) = self
            .resolve(written, 0, here, Globs::Asked)
            .iter()
            .find(|names| reads(names))
        {
            let mut path = written.join("::");
            if names != written {
                path = format!("{path} ({})", names.join("::"));
            }
            self.reads.push((line, path));
        }
    }

    fn text(&mut self, line: usize, text: &str) {
        let is_variable = text.strip_prefix(PREFIX).is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        });
        if is_variable {
            self.names.push((line, text.to_owned()));
        }
    }

    /// The paths and texts among the tokens of a macro, which syn leaves unparsed: a
    /// path is names joined by `::`.
    fn tokens(&mut self, tokens: TokenStream) {
        let mut path = Vec::new();
        let mut line = 0;
        let mut colons = 0;
        for token in tokens {
            match token {
                TokenTree::Ident(name) => {
                    if colons != 2 || path.is_empty() {
                        self.end_path(line, &mut path);
                        line = name.span().start().line;
                    }
                    path.push(name.to_string());
                    colons = 0;
                }
                TokenTree::Punct(punct) if punct.as_char() == ':' => colons += 1,
                other => {
                    self.end_path(line, &mut path);
                    colons = 0;
                    match other {
                        TokenTree::Group(group) => self.tokens(group.stream()),
                        TokenTree::Literal(literal) => self.literal(&literal),
                        TokenTree::Ident(_) | TokenTree::Punct(_) => {}
                    }
                }
            }
        }
        self.end_path(line, &mut path);
    }

    /// Reads a path gathered from the tokens of a macro, and starts the next.
    fn end_path(&mut self, line: usize, path: &mut Vec<String>) {
        if !path.is_empty() {
            self.path(line, path);
            path.clear();
        }
    }

    /// A literal among the tokens of a macro, read if it is a string.
    fn literal(&mut self, literal: &proc_macro2::Literal) {
        if let Ok(syn::Lit::Str(text)) = syn::parse_str::<syn::Lit>(&literal.to_string()) {
            self.text(literal.span().start().line, &text.value());
        }
    }

    /// The paths a `use` names, each with its names.
    fn use_tree(&mut self, line: usize, prefix: &mut Vec<String>, tree: &syn::UseTree) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.use_tree(line, prefix, &path.tree);
                prefix.pop();
            }
            syn::UseTree::Name(name) => {
                prefix.push(name.ident.to_string());
                self.path(line, prefix);
                prefix.pop();
            }
            syn::UseTree::Rename(rename) => {
                prefix.push(rename.ident.to_string());
                self.path(line, prefix);
                prefix.pop();
            }
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.use_tree(line, prefix, tree);
                }
            }
            syn::UseTree::Glob(_) => {}
        }
    }
}

impl<'ast> Visit<'ast> for Reader {
    fn visit_file(&mut self, file: &'ast syn::File) {
        self.scopes.push(Scope::of(file.items.iter()));
        visit::visit_file(self, file);
        self.scopes.pop();
    }

    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        let items = module.content.iter().flat_map(|(_, items)| items);
        self.scopes.push(Scope::of(items));
        visit::visit_item_mod(self, module);
        self.scopes.pop();
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let items = block.stmts.iter().filter_map(|statement| match statement {
            syn::Stmt::Item(item) => Some(item),
            _ => None,
        });
        self.scopes.push(Scope {
            sees_outer: true,
            ..Scope::of(items)
        });
        visit::visit_block(self, block);
        self.scopes.pop();
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let names: Vec<String> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.path(path.span().start().line, &names);
        visit::visit_path(self, path);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.use_tree(item.span().start().line, &mut Vec::new(), &item.tree);
    }

    fn visit_lit_str(&mut self, text: &'ast syn::LitStr) {
        self.text(text.span().start().line, &text.value());
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        self.tokens(called.tokens.clone());
        visit::visit_macro(self, called);
    }
}

#[cfg(test)]
mod tests;
