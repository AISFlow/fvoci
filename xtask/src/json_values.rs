//! `cargo xtask check`, in the step "layers": untyped JSON in the shapes of the domain.
//!
//! A `serde_json::Value` in a signature or a field is a dictionary on the side: every
//! reader has to know its keys, and the compiler checks none of them. In the model, the
//! store, and the server's `api` and `app`, the guard refuses `serde_json`'s `Value`,
//! `Map` and `RawValue` in what other code is handed ([`Shape`]): the parameters and the
//! result of a function that is not private, every field of a struct or an enum, and a
//! type alias. A payload that is JSON by nature (a document of the client's, a body of
//! the protocol) is held by a named newtype, a struct of one unnamed field, which the
//! guard lets pass: its name says what the JSON is, and the type is where its bounds are
//! checked.

use std::collections::BTreeSet;

use anyhow::Result;
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};
use crate::production::Source;

pub(crate) const GUARD: Guard = Guard {
    name: "untyped JSON in signatures",
    switch: Switch::Off,
    fix: "give the JSON a struct or an enum, or hold a payload that is JSON by nature in a \
          named newtype (`struct Payload(serde_json::Value);`)",
};

/// The modules whose shapes are checked.
const MODULES: [&[&str]; 4] = [
    &["fvoci_model"],
    &["fvoci_store"],
    &["fvoci_server", "api"],
    &["fvoci_server", "app"],
];

/// The types of `serde_json` that hold JSON of any shape.
const UNTYPED: [&str; 3] = ["Value", "Map", "RawValue"];

/// The guard's places in the workspace.
///
/// # Errors
///
/// Fails if a source cannot be read.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let sources: Vec<&Source> = workspace
        .rust()?
        .iter()
        .filter(|source| MODULES.iter().any(|module| source.is_in(module)))
        .collect();
    let places = sources.iter().flat_map(|source| find(source)).collect();
    Ok((format!("{} sources", sources.len()), places))
}

/// The places of a source that hand untyped JSON on.
pub(crate) fn find(source: &Source) -> Vec<Place> {
    let mut finder = Finder {
        names: imported_names(&source.syntax),
        found: Vec::new(),
        in_trait_impl: false,
    };
    finder.visit_file(&source.syntax);
    finder
        .found
        .into_iter()
        .map(|(line, shape)| Place::new(&source.file, line, format!("serde_json in {shape}")))
        .collect()
}

/// The names a file gives the untyped types with `use serde_json::…`.
fn imported_names(file: &syn::File) -> BTreeSet<String> {
    struct Uses(BTreeSet<String>);
    impl<'ast> Visit<'ast> for Uses {
        fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
            collect(&item.tree, &mut self.0);
        }
    }
    /// The names under a `use` path outside `serde_json`.
    fn collect(tree: &syn::UseTree, names: &mut BTreeSet<String>) {
        match tree {
            syn::UseTree::Path(path) if path.ident == "serde_json" => {
                collect_json(&path.tree, names);
            }
            syn::UseTree::Path(path) => collect(&path.tree, names),
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    collect(tree, names);
                }
            }
            _ => {}
        }
    }
    /// The names under a `use serde_json::` path.
    fn collect_json(tree: &syn::UseTree, names: &mut BTreeSet<String>) {
        match tree {
            syn::UseTree::Path(path) => collect_json(&path.tree, names),
            syn::UseTree::Name(name) if is_untyped(&name.ident) => {
                names.insert(name.ident.to_string());
            }
            syn::UseTree::Rename(rename) if is_untyped(&rename.ident) => {
                names.insert(rename.rename.to_string());
            }
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    collect_json(tree, names);
                }
            }
            _ => {}
        }
    }
    let mut uses = Uses(BTreeSet::new());
    uses.visit_file(file);
    uses.0
}

fn is_untyped(name: &syn::Ident) -> bool {
    UNTYPED.iter().any(|untyped| name == untyped)
}

/// Where untyped JSON was handed on.
#[derive(Debug, Clone, Copy)]
enum Shape {
    Parameter,
    Result,
    Field,
    Alias,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Self::Parameter => "a parameter of a function that is not private",
            Self::Result => "the result of a function that is not private",
            Self::Field => "a field",
            Self::Alias => "a type alias",
        }
    }
}

struct Finder {
    /// The names the file imported the untyped types under.
    names: BTreeSet<String>,
    found: Vec<(usize, &'static str)>,
    /// Inside `impl Trait for Type`, where the trait decides the signatures.
    in_trait_impl: bool,
}

impl Finder {
    fn ty(&mut self, ty: &syn::Type, shape: Shape) {
        if self.holds_untyped(ty) {
            self.found.push((ty.span().start().line, shape.name()));
        }
    }

    fn holds_untyped(&self, ty: &syn::Type) -> bool {
        struct Paths<'names> {
            names: &'names BTreeSet<String>,
            found: bool,
        }
        impl<'ast> Visit<'ast> for Paths<'_> {
            fn visit_path(&mut self, path: &'ast syn::Path) {
                let segments: Vec<&syn::Ident> =
                    path.segments.iter().map(|segment| &segment.ident).collect();
                let qualified = segments.first().is_some_and(|first| *first == "serde_json")
                    && segments.last().is_some_and(|last| is_untyped(last));
                let imported = segments.len() == 1
                    && self.names.iter().any(|name| segments[0] == name.as_str());
                self.found |= qualified || imported;
                visit::visit_path(self, path);
            }
        }
        let mut paths = Paths {
            names: &self.names,
            found: false,
        };
        paths.visit_type(ty);
        paths.found
    }

    fn signature(&mut self, signature: &syn::Signature) {
        for input in &signature.inputs {
            if let syn::FnArg::Typed(typed) = input {
                self.ty(&typed.ty, Shape::Parameter);
            }
        }
        if let syn::ReturnType::Type(_, ty) = &signature.output {
            self.ty(ty, Shape::Result);
        }
    }

    fn fields(&mut self, fields: &syn::Fields) {
        for field in fields {
            self.ty(&field.ty, Shape::Field);
        }
    }
}

fn is_private(visibility: &syn::Visibility) -> bool {
    matches!(visibility, syn::Visibility::Inherited)
}

impl<'ast> Visit<'ast> for Finder {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_private(&item.vis) {
            self.signature(&item.sig);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let outer = self.in_trait_impl;
        self.in_trait_impl = item.trait_.is_some();
        visit::visit_item_impl(self, item);
        self.in_trait_impl = outer;
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !self.in_trait_impl && !is_private(&item.vis) {
            self.signature(&item.sig);
        }
    }

    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        if !is_private(&item.vis) {
            for inner in &item.items {
                if let syn::TraitItem::Fn(function) = inner {
                    self.signature(&function.sig);
                }
            }
        }
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let newtype =
            matches!(&item.fields, syn::Fields::Unnamed(fields) if fields.unnamed.len() == 1);
        if !newtype {
            self.fields(&item.fields);
        }
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        for variant in &item.variants {
            self.fields(&variant.fields);
        }
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        self.ty(&item.ty, Shape::Alias);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a probe that passes finds.
    const NONE: [String; 0] = [];

    fn places(text: &str) -> Vec<String> {
        let source = Source::parse(
            "crates/model/src/probe.rs",
            vec!["fvoci_model".to_owned(), "probe".to_owned()],
            text.to_owned(),
        )
        .expect("the probe parses");
        find(&source).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn untyped_json_in_a_shape_is_refused() {
        let cases = [
            ("pub fn a(value: serde_json::Value) {}", "a parameter"),
            (
                "pub(crate) fn a() -> Option<serde_json::Value> { None }",
                "the result",
            ),
            (
                "use serde_json::Value;\npub struct A {\n    pub data: Value,\n}",
                "a field",
            ),
            (
                "use serde_json::{Map, Value as Json};\nstruct A(Json, u8);",
                "a field",
            ),
            (
                "enum A { B { data: serde_json::Map<String, serde_json::Value> } }",
                "a field",
            ),
            ("pub type Json = serde_json::Value;", "a type alias"),
            (
                "struct A;\nimpl A { pub fn a(&self) -> serde_json::Value { todo!() } }",
                "the result",
            ),
            (
                "pub trait T { fn a(&self, v: &serde_json::value::RawValue); }",
                "a parameter",
            ),
        ];
        for (text, shape) in cases {
            let found = places(text);
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert!(
                found[0].starts_with("crates/model/src/probe.rs:")
                    && found[0].contains(&format!("serde_json in {shape}")),
                "{text}: {found:?}"
            );
        }
    }

    #[test]
    fn a_named_newtype_private_code_and_trait_impls_pass() {
        for text in [
            "pub struct Payload(pub serde_json::Value);",
            "fn private(value: serde_json::Value) -> serde_json::Value { value }",
            "impl serde::Serialize for A { fn serialize(&self, v: serde_json::Value) {} }",
            "pub fn a() { let value: serde_json::Value = serde_json::json!({}); }",
            "use other::Value;\npub fn a(value: Value) {}",
            "#[cfg(test)]\nmod tests { pub fn a(value: serde_json::Value) {} }",
        ] {
            assert_eq!(places(text), NONE, "{text}");
        }
    }
}
