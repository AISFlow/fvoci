use super::*;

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

fn web(text: &str) -> Vec<String> {
    let source = WebSource {
        file: "apps/web/src/a.ts".to_owned(),
        text: text.to_owned(),
    };
    web_places(&source)
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn markup_characters_and_entities_are_told() {
    for text in [
        "&",
        "<",
        "\"",
        "[<>&]",
        "[&<>\\\"]",
        "&amp;",
        "a &#39; b",
        "&lt;",
    ] {
        assert!(is_markup(text), "{text}");
    }
    for text in ["", "~", "/", " ", "[a-z]", "& b", "&;", "\\r\\n", "\\\\"] {
        assert!(!is_markup(text), "{text}");
    }
}

#[test]
fn a_rust_chain_that_escapes_markup_is_refused_once() {
    let found = rust(
        "fn escape(text: &str) -> String {\n    text.replace('&', \"&amp;\")\n        \
         .replace('<', \"&lt;\")\n        .replace('>', \"&gt;\")\n}\n",
    );
    assert_eq!(
        found,
        ["crates/x/src/a.rs:2: markup escaped by a chain of replace calls"]
    );
    assert_eq!(
        rust("fn a(s: &str) -> String { s.replace(\"&lt;\", \"<\").replacen(\"x\", \"y\", 1) }")
            .len(),
        1
    );
    assert_eq!(
        rust("fn a(h: &str) -> String { format!(\"<{}>\", h.replace('<', \"\\\\<\").replace('>', \"\\\\>\")) }")
            .len(),
        1,
        "a chain in the arguments of a macro"
    );
}

#[test]
fn other_rust_replaces_pass() {
    for text in [
        "fn a(s: &str) -> String { s.replace('~', \"~0\").replace('/', \"~1\") }",
        "fn a(s: &str) -> String { s.replace('&', \"&amp;\") }",
        "fn a(s: &str) -> String { s.replace(\"\\r\\n\", \"\\r\").replace('\\n', \"\\r\") }",
        "#[cfg(test)]\nmod tests { fn a(s: &str) -> String { s.replace('<', \"&lt;\").replace('>', \"&gt;\") } }",
        "fn a(s: &str) -> String { s.replace('&', \" and \").replace('<', \" \") }",
    ] {
        assert_eq!(rust(text), NONE, "{text}");
    }
}

#[test]
fn a_web_chain_that_escapes_markup_is_refused() {
    let found = web(
        "export const escape = (text: string) =>\n  text\n    .replace(/&/g, '&amp;')\n    \
         .replace(/</g, '&lt;');\n",
    );
    assert_eq!(
        found,
        ["apps/web/src/a.ts:3: markup escaped by a chain of replace calls"]
    );
    assert_eq!(
        web("const a = b.replaceAll('&lt;', '<').replaceAll('&gt;', '>');\n").len(),
        1
    );
}

#[test]
fn a_web_regex_over_tags_is_refused() {
    let found = web("const body = /<body[^>]*>([\\s\\S]*)<\\/body>/i.exec(page);\n");
    assert_eq!(
        found,
        ["apps/web/src/a.ts:1: a regular expression reads markup"]
    );
}

#[test]
fn other_web_code_passes() {
    for text in [
        "const a = b.replace(/\\s+/g, ' ').replace(/^-|-$/g, '');\n",
        "const a = b.replace(/&/g, '&amp;');\n",
        "const s = '/<a> .replace(\"&\", \"&amp;\").replace(\"<\", \"&lt;\")';\n",
        "// .replace('<', '&lt;').replace('>', '&gt;')\nconst a = x / 2 < y;\n",
        "const pointer = member.replaceAll('~', '~0').replaceAll('/', '~1');\n",
        "const key = name.replaceAll('&', ' and ').replace(/\\(kam\\)/g, ' ');\n",
        "const text = s.replace(/\\\\/g, '\\\\\\\\').replace(/;/g, '\\\\;');\n",
    ] {
        assert_eq!(web(text), NONE, "{text}");
    }
}
