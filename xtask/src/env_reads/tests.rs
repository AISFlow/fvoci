use super::*;
use crate::guard::assert_places;

/// What a probe that passes finds.
const NONE: [String; 0] = [];

const DOCUMENTED: &str = "| `FVOCI_PORT` | the port |";

fn places(module: &[&str], text: &str) -> Vec<String> {
    let module = module.iter().map(|name| (*name).to_owned()).collect();
    let source =
        Source::parse("crates/x/src/probe.rs", module, text.to_owned()).expect("the probe parses");
    find(&[source], DOCUMENTED)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_read_outside_the_loader_is_refused() {
    for text in [
        "fn a() { let _ = std::env::var(\"FVOCI_PORT\"); }",
        "fn a() { std::env::var_os(\"X\"); }",
        "use std::env;\nfn a() { env::vars(); }",
        "use std::env::var;\nfn a() {}",
        "fn a() { tracing_subscriber::EnvFilter::try_from_env(\"FVOCI_PORT\"); }",
        "fn a() { let v = vec![std::env::var(\"FVOCI_PORT\")]; }",
        "fn a() { tracing::info!(\"{:?}\", ::std::env::var_os(\"X\")); }",
        "use std::env as process_env;\nfn a() { process_env::var(\"FVOCI_PORT\"); }",
        "fn a() { e::var_os(\"X\"); }\nuse std::{env as e, io};",
        "use std::env::{self as e};\nfn a() { e::vars(); }",
        "use std::env as e;\nfn a() { tracing::info!(\"{:?}\", e::var(\"X\")); }",
    ] {
        let found = places(&["fvoci_server", "app", "probe"], text);
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(
            found[0].starts_with("crates/x/src/probe.rs:")
                && found[0].contains("reads the environment"),
            "{found:?}"
        );
    }
    // The import of a read is one, and the renamed call another.
    assert_places(
        &places(
            &["fvoci_server", "app", "probe"],
            "use std::env::var as v;\nfn a() { v(\"FVOCI_PORT\"); }",
        ),
        &[
            ("crates/x/src/probe.rs:1", "std::env::var"),
            ("crates/x/src/probe.rs:2", "v (std::env::var)"),
        ],
    );
    // A name is bound in its module: another module's binding of it is another name.
    assert_places(
        &places(
            &["fvoci_server", "app", "probe"],
            "mod a {\n    use std::env as m;\n    fn b() { m::var_os(\"X\"); }\n}\n\
             mod c {\n    use std::io as m;\n}\n",
        ),
        &[("crates/x/src/probe.rs:3", "m::var_os (std::env::var_os)")],
    );
}

#[test]
fn a_name_stands_for_what_its_scope_binds() {
    let app = ["fvoci_server", "app", "probe"];
    let elsewhere = "mod a {\n    use std::env as m;\n}\n\
                     mod b {\n    use crate::app as m;\n    fn c() { m::var(\"x\"); }\n}\n";
    assert_eq!(places(&app, elsewhere), NONE, "m is crate::app in b");
    let blocks = "fn a() {\n    use std::env as m;\n    m::var(\"X\");\n}\n\
                  fn b() {\n    m::var(\"X\");\n}\nmod m {\n    pub fn var(_: &str) {}\n}\n";
    assert_places(
        &places(&app, blocks),
        &[("crates/x/src/probe.rs:3", "std::env::var")],
    );
    let inner = "use std::env as e;\nfn a() {\n    if true {\n        \
                 e::var(\"X\");\n    }\n}\n";
    assert_places(
        &places(&app, inner),
        &[("crates/x/src/probe.rs:4", "e::var")],
    );
}

#[test]
fn globs_and_aliases_of_aliases_are_followed() {
    let app = ["fvoci_server", "app", "probe"];
    let glob = "use std::env::*;\nfn a() { var(\"X\"); }\n";
    assert_places(
        &places(&app, glob),
        &[("crates/x/src/probe.rs:2", "var (std::env::var)")],
    );
    let twice = "use std::env as e;\nuse e::var as v;\nfn a() { v(\"X\"); }\n";
    assert_places(
        &places(&app, twice),
        &[
            ("crates/x/src/probe.rs:2", "e::var (std::env::var)"),
            ("crates/x/src/probe.rs:3", "v (std::env::var)"),
        ],
    );
    let cycle = "use a::b as a;\nfn c() { a::var(\"X\"); }\n";
    assert_eq!(places(&app, cycle), NONE, "a name bound to itself ends");
}

#[test]
fn an_item_of_the_scope_hides_what_a_glob_brings() {
    let app = ["fvoci_server", "app", "probe"];
    let shadowed = "use std::env::*;\nfn var(_: &str) {}\nfn f() { var(\"X\"); }\n";
    assert_eq!(places(&app, shadowed), NONE, "var is the module's own");
    let in_block = "use std::env::*;\nfn f() {\n    fn var(_: &str) {}\n    var(\"X\");\n}\n";
    assert_eq!(places(&app, in_block), NONE, "var is the block's own");
    let unit = "use std::env::*;\nstruct var;\nfn f() { var(\"X\"); }\n";
    assert_eq!(
        places(&app, unit),
        NONE,
        "a unit struct's name is a value's"
    );
    // A type, a module or a macro of the name hides no function: a name called is a
    // value's.
    for other in [
        "type var = ();",
        "struct var {}",
        "mod var {}",
        "macro_rules! var { () => {}; }",
    ] {
        let not_shadowed =
            format!("use std::env::*;\n{other}\nfn f() {{ let value = var(\"X\"); }}\n");
        assert_places(
            &places(&app, &not_shadowed),
            &[("crates/x/src/probe.rs:3", "var (std::env::var)")],
        );
    }
    // And a module hides the first name of a longer path.
    let module = "use std::env as e;\nmod child {\n    use super::*;\n    \
                  mod e { pub fn var(_: &str) {} }\n    fn f() { e::var(\"X\"); }\n}\n";
    assert_eq!(places(&app, module), NONE, "e is the child's own module");
}

#[test]
fn super_reads_the_names_of_the_module_around_and_nothing_else_does() {
    let app = ["fvoci_server", "app", "probe"];
    let glob =
        "use std::env as e;\nmod child {\n    use super::*;\n    fn f() { e::var(\"X\"); }\n}\n";
    assert_places(
        &places(&app, glob),
        &[("crates/x/src/probe.rs:4", "e::var (std::env::var)")],
    );
    let named =
        "use std::env as e;\nmod child {\n    use super::e;\n    fn f() { e::var(\"X\"); }\n}\n";
    assert_places(
        &places(&app, named),
        &[("crates/x/src/probe.rs:4", "e::var (std::env::var)")],
    );
    let twice = "use std::env as e;\nmod a {\n    mod b {\n        \
                 fn f() { super::super::e::var(\"X\"); }\n    }\n}\n";
    assert_places(
        &places(&app, twice),
        &[(
            "crates/x/src/probe.rs:4",
            "super::super::e::var (std::env::var)",
        )],
    );
    let unseen = "use std::env as e;\nmod child {\n    fn f() { e::var(\"X\"); }\n}\n";
    assert_eq!(
        places(&app, unseen),
        NONE,
        "a module sees its parent through super alone"
    );
}

#[test]
fn the_loader_a_programs_root_and_tests_may_read() {
    let read = "fn a() { std::env::var(\"FVOCI_PORT\"); }";
    assert_eq!(places(&["fvoci_server", "config"], read), NONE);
    assert_eq!(places(&["fvoci_server", "config", "mail"], read), NONE);
    assert_eq!(places(&["fvoci_server", "main"], read), NONE);
    let tested = "#[cfg(test)]\nmod tests { fn a() { std::env::var(\"X\"); } }";
    assert_eq!(places(&["fvoci_server", "app"], tested), NONE);
    let not_a_read = "fn a() { let env = 1; std::env::temp_dir(); }";
    assert_eq!(places(&["fvoci_server", "app"], not_a_read), NONE);
}

#[test]
fn a_variable_the_document_does_not_name_is_refused() {
    let found = places(
        &["fvoci_server", "config"],
        "const A: &str = \"FVOCI_HIDDEN\";\nfn b() { tracing::info!(\"{}\", \"FVOCI_TOO\"); }",
    );
    assert_places(
        &found,
        &[
            ("crates/x/src/probe.rs:1", "FVOCI_HIDDEN is not in"),
            ("crates/x/src/probe.rs:2", "FVOCI_TOO is not in"),
        ],
    );
    assert_eq!(
        places(
            &["fvoci_server", "config"],
            "const A: &str = \"FVOCI_PORT\";"
        ),
        NONE
    );
    // A part of a documented name is not documented.
    assert_places(
        &places(
            &["fvoci_server", "config"],
            "const A: &str = \"FVOCI_POR\";",
        ),
        &[("crates/x/src/probe.rs:1", "FVOCI_POR is not in")],
    );
    assert_eq!(
        places(
            &["fvoci_server", "config"],
            "const A: &str = \"FVOCI_ is\";"
        ),
        NONE
    );
}
