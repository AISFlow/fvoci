//! `cargo xtask check`, in the step "layers": errors the web app catches and drops.
//!
//! The web app's `ESLint` refuses an empty `catch {}` (`no-empty`) and a promise left floating
//! (`@typescript-eslint/no-floating-promises`), both on through the presets of
//! `apps/web/eslint.config.js`. Neither sees a `catch` whose body is a comment alone, or a
//! `.catch(() => { /* … */ })`: the error is dropped all the same, with a reason
//! nobody checks. The guard refuses those in the web app's production code
//! ([`crate::web_sources`]): a `catch` block, or the block of a function passed to
//! `.catch(`, with no code in it.

use anyhow::Result;

use crate::guard::{Guard, Place, Switch};
use crate::guards::{Found, Workspace};
use crate::web_sources::{self, WebSource};

pub(crate) const GUARD: Guard = Guard {
    name: "errors caught and dropped",
    switch: Switch::On,
    fix: "handle the error (show it, retry, or return a value the caller tells apart from \
          success) or let it propagate; a comment is no handling",
};

/// The guard's places in the workspace.
///
/// # Errors
///
/// Fails if a source cannot be read.
pub(crate) fn places(workspace: &Workspace) -> Result<Found> {
    let web = workspace.web()?;
    let places = web.iter().flat_map(source_places).collect();
    Ok((format!("{} web sources", web.len()), places))
}

/// The catches of a web source with no code in them.
pub(crate) fn source_places(source: &WebSource) -> Vec<Place> {
    let mut places = Vec::new();
    for (first_line, script) in source.scripts() {
        let masked = web_sources::lex(script).masked;
        for at in empty_catches(&masked) {
            let line = first_line + web_sources::line_of(script, at) - 1;
            places.push(Place::new(
                &source.file,
                line,
                "an error is caught and dropped",
            ));
        }
    }
    places
}

/// The bytes of the `catch` of every catch with no code in its block.
fn empty_catches(masked: &str) -> Vec<usize> {
    let bytes = masked.as_bytes();
    let mut found = Vec::new();
    for (at, _) in masked.match_indices("catch") {
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let after = bytes.get(at + 5).copied();
        if before.is_some_and(is_name_byte) || after.is_some_and(is_name_byte) {
            continue;
        }
        let rest = masked[at + 5..].trim_start();
        let start = masked.len() - rest.len();
        let block = if before == Some(b'.') {
            // `.catch(` takes a function: its block is after its `=>`.
            closing(masked, start, b'(', b')')
                .and_then(|close| masked[start..close].find("=>"))
                .and_then(|arrow| block_after(masked, start + arrow + 2))
        } else {
            let after_binding = match rest.strip_prefix('(') {
                Some(_) => closing(masked, start, b'(', b')').map(|close| close + 1),
                None => Some(start),
            };
            after_binding.and_then(|from| block_after(masked, from))
        };
        if let Some((open, close)) = block
            && masked[open + 1..close].trim().is_empty()
        {
            found.push(at);
        }
    }
    found
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// The braces of a block that opens at `from`, after spaces alone.
fn block_after(masked: &str, from: usize) -> Option<(usize, usize)> {
    let rest = &masked[from..];
    let open = from + (rest.len() - rest.trim_start().len());
    if masked.as_bytes().get(open) != Some(&b'{') {
        return None;
    }
    closing(masked, open, b'{', b'}').map(|close| (open, close))
}

/// The byte that closes the bracket at `open`.
fn closing(masked: &str, open: usize, opens: u8, closes: u8) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, byte) in masked.as_bytes()[open..].iter().enumerate() {
        if *byte == opens {
            depth += 1;
        } else if *byte == closes {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(open + offset);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::assert_places;

    /// What a probe that passes finds.
    const NONE: [String; 0] = [];

    fn found(text: &str) -> Vec<String> {
        let source = WebSource {
            file: "apps/web/src/a.ts".to_owned(),
            text: text.to_owned(),
        };
        source_places(&source)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_catch_with_a_comment_alone_is_refused() {
        for text in [
            "try {\n  a();\n} catch {\n  // the storage may be off\n}\n",
            "try { a(); } catch (error) { /* ignored */ }\n",
            "void load().catch(() => {\n  // nothing to do\n});\n",
            "p.catch((error: unknown) => {});\n",
        ] {
            let places = found(text);
            assert_eq!(places.len(), 1, "{text}: {places:?}");
            assert!(
                places[0].starts_with("apps/web/src/a.ts:")
                    && places[0].ends_with("caught and dropped"),
                "{places:?}"
            );
        }
        assert_places(
            &found("try {} catch {\n  // x\n}\n"),
            &[("apps/web/src/a.ts:1", "caught and dropped")],
        );
    }

    #[test]
    fn a_catch_that_handles_the_error_passes() {
        for text in [
            "try { a(); } catch (error) { report(error); }\n",
            "try { a(); } catch { return null; }\n",
            "p.catch((error) => { shown = String(error); });\n",
            "p.catch(report);\nconst f = () => {};\n",
            "const catcher = 1; const text = 'catch {}';\n",
            "// catch { }\nconst a = 1;\n",
        ] {
            assert_eq!(found(text), NONE, "{text}");
        }
    }
}
