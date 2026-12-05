use super::*;

#[test]
fn strings_templates_regexes_and_comments_are_blanked() {
    let code = "const a = 'x{'; // c {\nconst b = `t${ {k: 1}.k }{`;\nconst r = /}{/g; x / 2;\n";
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
                return returned / 2 / x.in / 3;\n}\nconst half = of / 2; // Now halves\n\
                // after\n";
    let lexed = lex(code);
    assert_eq!(lexed.regexes.len(), 2, "{lexed:?}");
    let comments: Vec<(usize, &str)> = lexed
        .comments
        .iter()
        .map(|comment| (comment.line, comment.text.as_str()))
        .collect();
    assert_eq!(comments, [(5, " Now halves"), (6, " after")]);
}

#[test]
fn the_of_of_a_for_of_starts_a_regular_expression_and_a_variable_of_divides() {
    for header in [
        "for (const x of /`/.exec(input) ?? []) {",
        "for (const x /* ( */ of /`/.exec(input) ?? []) {",
        "for (const [x = \"(\"] of /`/.exec(input) ?? []) {",
        "for (const 값 of /`/.exec(input) ?? []) {",
        "for await ([a, b] of /`/g.exec(s) ?? []) {",
    ] {
        let code = format!("{header}\n  try {{ run(); }} catch {{}}\n}}\n");
        let lexed = lex(&code);
        assert_eq!(lexed.regexes.len(), 1, "{header}: {lexed:?}");
        assert!(
            lexed.masked.contains("catch {}"),
            "{header}: {}",
            lexed.masked
        );
    }
    let code = "for (let i = of / 2; i < of / 3; i++) {}\nconst half = of / 2; // Now halves\n\
                for (const x of xs) { y = x.of / 2; } // After\n";
    let lexed = lex(code);
    assert!(lexed.regexes.is_empty(), "{lexed:?}");
    let comments: Vec<(usize, &str)> = lexed
        .comments
        .iter()
        .map(|comment| (comment.line, comment.text.as_str()))
        .collect();
    assert_eq!(comments, [(2, " Now halves"), (3, " After")]);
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
