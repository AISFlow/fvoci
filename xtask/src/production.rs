//! The production Rust of the workspace: what a server built for release compiles, read
//! for the guards.
//!
//! The sources are those of [`crate::layers::CRATES`], found from their roots along the
//! `mod` declarations. Code for tests is left out structurally, by its attributes: an
//! item, a module or a whole file under `#[cfg(test)]`, `#[cfg(feature = "test-util")]`,
//! or a condition that holds only when one of those does ([`is_for_tests`]). There is no
//! list of files let pass.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;

use anyhow::{Context as _, Result};
use syn::spanned::Spanned as _;
use syn::visit_mut::{self, VisitMut};

use crate::files;
use crate::layers::scan::Declared;
use crate::layers::walk::{self, ModuleFile};

/// The feature under which the crates keep what other crates' tests use.
const TEST_FEATURE: &str = "test-util";

/// Whether a module is compiled into a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kept {
    InRelease,
    ForTests,
}

impl Kept {
    /// How a module declared under `self` with `attributes` is kept.
    fn of_declared(self, attributes: &[syn::Attribute]) -> Self {
        if self == Self::ForTests || is_for_tests(attributes) {
            Self::ForTests
        } else {
            Self::InRelease
        }
    }
}

/// A production source file.
pub(crate) struct Source {
    /// The file from the workspace root, with `/`.
    pub(crate) file: String,
    /// Its module, from the crate's name: `fvoci_server::config`. A program's `main.rs`
    /// is the module `main` of its crate.
    pub(crate) module: Vec<String>,
    /// The file's syntax with the items for tests taken out.
    pub(crate) syntax: syn::File,
    /// The text of the file, every line of it.
    pub(crate) text: String,
    /// The lines of the items for tests, which [`Source::syntax`] leaves out.
    pub(crate) test_lines: Vec<RangeInclusive<usize>>,
}

impl std::fmt::Debug for Source {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The syntax tree has no `Debug` without syn's feature `extra-traits`.
        formatter
            .debug_struct("Source")
            .field("file", &self.file)
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl Source {
    /// Reads a source as the module `module`, from its text.
    ///
    /// # Errors
    ///
    /// Fails if the text is not Rust that parses.
    pub(crate) fn parse(file: &str, module: Vec<String>, text: String) -> Result<Self> {
        let mut syntax = syn::parse_file(&text).map_err(|error| {
            let line = error.span().start().line;
            anyhow::Error::new(error).context(format!("{file}:{line}"))
        })?;
        let mut stripper = Stripper::default();
        stripper.visit_file_mut(&mut syntax);
        Ok(Self {
            file: file.to_owned(),
            module,
            syntax,
            text,
            test_lines: stripper.removed,
        })
    }

    /// Whether the line (from 1) is code for tests.
    pub(crate) fn is_test_line(&self, line: usize) -> bool {
        self.test_lines.iter().any(|lines| lines.contains(&line))
    }

    /// Whether the module is `module` or inside it: `["fvoci_server", "config"]`.
    pub(crate) fn is_in(&self, module: &[&str]) -> bool {
        self.module.len() >= module.len()
            && self
                .module
                .iter()
                .zip(module)
                .all(|(own, name)| own == name)
    }
}

/// Every production source of the workspace's crates.
///
/// # Errors
///
/// Fails if a source cannot be read or parsed, or a crate's modules cannot be walked.
pub(crate) fn read(root: &Path) -> Result<Vec<Source>> {
    let mut sources = Vec::new();
    for (name, directory) in crate::layers::CRATES {
        read_crate(root, name, &root.join(directory), &mut sources)
            .with_context(|| format!("reading the crate {name}"))?;
    }
    Ok(sources)
}

fn read_crate(root: &Path, name: &str, directory: &Path, sources: &mut Vec<Source>) -> Result<()> {
    // How a module is kept, set when the module that declares it is read.
    let mut kept: BTreeMap<Vec<String>, Kept> = BTreeMap::new();
    walk::walk_crate(name, directory, &mut |module_file: &ModuleFile| {
        let text = std::fs::read_to_string(&module_file.file)
            .with_context(|| format!("reading {}", module_file.file.display()))?;
        let file = files::shown_path(root, &module_file.file);
        let syntax = syn::parse_file(&text).map_err(|error| {
            let line = error.span().start().line;
            anyhow::Error::new(error).context(format!("{file}:{line}"))
        })?;
        let this = kept
            .get(&module_file.module)
            .copied()
            .unwrap_or(Kept::InRelease);
        let mut declared = Vec::new();
        declarations(&module_file.module, &[], &syntax.items, this, &mut declared);
        for (module, how) in &declared {
            kept.insert(module.module.clone(), *how);
        }
        if this == Kept::InRelease {
            sources.push(Source::parse(&file, module_file.module.clone(), text)?);
        }
        Ok(declared.into_iter().map(|(module, _)| module).collect())
    })
}

/// The modules that `items` declare and keep in other files, and how each is kept: for
/// tests under a module for tests, or under a condition for tests of its own.
fn declarations(
    module: &[String],
    inline_parents: &[String],
    items: &[syn::Item],
    around: Kept,
    found: &mut Vec<(Declared, Kept)>,
) {
    for item in items {
        let syn::Item::Mod(declared) = item else {
            continue;
        };
        let name = declared.ident.to_string();
        let how = around.of_declared(&declared.attrs);
        if let Some((_, inner)) = &declared.content {
            let mut parents = inline_parents.to_vec();
            parents.push(name);
            declarations(module, &parents, inner, how, found);
        } else {
            let mut path = module.to_vec();
            path.extend(inline_parents.iter().cloned());
            path.push(name);
            let path_attribute = declared.attrs.iter().find_map(files::path_attribute);
            let inline_parents = inline_parents.to_vec();
            found.push((
                Declared {
                    module: path,
                    inline_parents,
                    path_attribute,
                },
                how,
            ));
        }
    }
}

/// Whether attributes keep an item for tests alone: a `#[cfg(…)]` whose condition can
/// hold only under `test` or the feature `test-util`.
pub(crate) fn is_for_tests(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Meta>()
                .is_ok_and(|condition| holds_only_for_tests(&condition))
    })
}

/// Whether a `cfg` condition can hold only under `test` or the feature `test-util`.
fn holds_only_for_tests(condition: &syn::Meta) -> bool {
    match condition {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::NameValue(pair) => {
            pair.path.is_ident("feature")
                && matches!(
                    &pair.value,
                    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(name), .. })
                        if name.value() == TEST_FEATURE
                )
        }
        syn::Meta::List(list) => {
            let Ok(parts) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            if list.path.is_ident("any") {
                !parts.is_empty() && parts.iter().all(holds_only_for_tests)
            } else if list.path.is_ident("all") {
                parts.iter().any(holds_only_for_tests)
            } else {
                false
            }
        }
    }
}

/// Takes the items for tests out of a file, and keeps their lines.
#[derive(Default)]
struct Stripper {
    removed: Vec<RangeInclusive<usize>>,
}

impl Stripper {
    /// Whether to keep an item, keeping the lines of one that goes.
    fn keep(&mut self, attributes: &[syn::Attribute], span: proc_macro2::Span) -> bool {
        if is_for_tests(attributes) {
            self.removed.push(span.start().line..=span.end().line);
            return false;
        }
        true
    }
}

impl VisitMut for Stripper {
    fn visit_file_mut(&mut self, file: &mut syn::File) {
        file.items
            .retain(|item| self.keep(item_attributes(item), item.span()));
        visit_mut::visit_file_mut(self, file);
    }

    fn visit_item_mod_mut(&mut self, module: &mut syn::ItemMod) {
        if let Some((_, items)) = &mut module.content {
            items.retain(|item| self.keep(item_attributes(item), item.span()));
        }
        visit_mut::visit_item_mod_mut(self, module);
    }

    fn visit_item_impl_mut(&mut self, block: &mut syn::ItemImpl) {
        block.items.retain(|item| {
            let attributes = match item {
                syn::ImplItem::Const(item) => &item.attrs,
                syn::ImplItem::Fn(item) => &item.attrs,
                syn::ImplItem::Type(item) => &item.attrs,
                syn::ImplItem::Macro(item) => &item.attrs,
                _ => return true,
            };
            self.keep(attributes, item.span())
        });
        visit_mut::visit_item_impl_mut(self, block);
    }

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        block.stmts.retain(|statement| match statement {
            syn::Stmt::Item(item) => self.keep(item_attributes(item), item.span()),
            syn::Stmt::Local(local) => self.keep(&local.attrs, local.span()),
            _ => true,
        });
        visit_mut::visit_block_mut(self, block);
    }
}

/// The attributes of an item.
pub(crate) fn item_attributes(item: &syn::Item) -> &[syn::Attribute] {
    match item {
        syn::Item::Const(item) => &item.attrs,
        syn::Item::Enum(item) => &item.attrs,
        syn::Item::ExternCrate(item) => &item.attrs,
        syn::Item::Fn(item) => &item.attrs,
        syn::Item::ForeignMod(item) => &item.attrs,
        syn::Item::Impl(item) => &item.attrs,
        syn::Item::Macro(item) => &item.attrs,
        syn::Item::Mod(item) => &item.attrs,
        syn::Item::Static(item) => &item.attrs,
        syn::Item::Struct(item) => &item.attrs,
        syn::Item::Trait(item) => &item.attrs,
        syn::Item::TraitAlias(item) => &item.attrs,
        syn::Item::Type(item) => &item.attrs,
        syn::Item::Union(item) => &item.attrs,
        syn::Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::testing::{scratch, write};

    fn source(text: &str) -> Source {
        Source::parse("a.rs", vec!["a".to_owned()], text.to_owned()).expect("the probe parses")
    }

    #[test]
    fn conditions_for_tests_are_told_from_the_others() {
        let cases = [
            ("#[cfg(test)] fn a() {}", true),
            ("#[cfg(feature = \"test-util\")] fn a() {}", true),
            ("#[cfg(any(test, feature = \"test-util\"))] fn a() {}", true),
            ("#[cfg(all(unix, test))] fn a() {}", true),
            ("#[cfg(any(test, unix))] fn a() {}", false),
            ("#[cfg(not(feature = \"test-util\"))] fn a() {}", false),
            ("#[cfg(feature = \"s3\")] fn a() {}", false),
            ("#[doc(hidden)] fn a() {}", false),
        ];
        for (text, expected) in cases {
            let item: syn::ItemFn = syn::parse_str(text).expect("the probe parses");
            assert_eq!(is_for_tests(&item.attrs), expected, "{text}");
        }
    }

    #[test]
    fn items_for_tests_are_taken_out_with_their_lines() {
        let probe = source(
            "fn kept() {}\n\
             #[cfg(test)]\n\
             mod tests {\n\
                 fn gone() {}\n\
             }\n\
             impl A {\n\
                 #[cfg(test)]\n\
                 fn gone_too() {}\n\
                 fn kept_too() {}\n\
             }\n",
        );
        let names: Vec<String> = probe
            .syntax
            .items
            .iter()
            .map(|item| quote::ToTokens::to_token_stream(item).to_string())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(!names.iter().any(|name| name.contains("gone")), "{names:?}");
        assert!(
            probe.is_test_line(4) && probe.is_test_line(8),
            "{:?}",
            probe.test_lines
        );
        assert!(!probe.is_test_line(1) && !probe.is_test_line(9));
    }

    #[test]
    fn a_module_for_tests_in_its_own_file_is_left_out() {
        let root = scratch("production-walk");
        write(
            &root,
            "crates/probe/src/lib.rs",
            "mod kept;\n#[cfg(feature = \"test-util\")]\npub mod testing;\n",
        );
        write(&root, "crates/probe/src/kept.rs", "mod inner;\n");
        write(&root, "crates/probe/src/kept/inner.rs", "fn a() {}\n");
        write(&root, "crates/probe/src/testing.rs", "mod deeper;\n");
        write(&root, "crates/probe/src/testing/deeper.rs", "fn b() {}\n");
        let mut sources = Vec::new();
        read_crate(&root, "probe", &root.join("crates/probe/src"), &mut sources)
            .expect("the probe crate is read");
        let mut read: Vec<String> = sources.iter().map(|source| source.file.clone()).collect();
        read.sort();
        assert_eq!(
            read,
            [
                "crates/probe/src/kept.rs",
                "crates/probe/src/kept/inner.rs",
                "crates/probe/src/lib.rs",
            ]
        );
        let inner = sources
            .iter()
            .find(|source| source.file.ends_with("inner.rs"))
            .expect("inner is read");
        assert!(inner.is_in(&["probe", "kept"]) && !inner.is_in(&["probe", "testing"]));
    }
}
