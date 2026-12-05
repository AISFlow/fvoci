//! Just enough of PostgreSQL's lexical structure to read a migration's statements: its
//! comments, string literals, quoted identifiers and dollar-quoted bodies are blanked
//! (lines kept), and what is left is split into statements at `;`.

/// `text` with its comments, string literals (`'…'`, `E'…'`), quoted identifiers and
/// dollar-quoted bodies (`$$…$$`, `$tag$…$tag$`) blanked and its lines kept, so that
/// neither a word in them nor a `;` is read as part of a statement.
pub(crate) fn code_of(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut code = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        let next = chars.get(at + 1).copied();
        let end = match (chars[at], next) {
            ('-', Some('-')) => chars[at..]
                .iter()
                .position(|&c| c == '\n')
                .map_or(chars.len(), |length| at + length),
            ('/', Some('*')) => comment_end(&chars, at),
            ('\'', _) => quoted_end(&chars, at, '\'', escapes(&chars, at)),
            ('"', _) => quoted_end(&chars, at, '"', Escapes::DoubledQuote),
            ('$', _) if !continues_identifier(&chars, at) => {
                dollar_end(&chars, at).unwrap_or(at + 1)
            }
            (c, _) => {
                code.push(c);
                at += 1;
                continue;
            }
        };
        code.extend(
            chars[at..end]
                .iter()
                .map(|&c| if c == '\n' { '\n' } else { ' ' }),
        );
        at = end;
    }
    code
}

/// The statements of blanked code, each with the line of its first word, trimmed;
/// empty ones are left out. A statement ends at `;`, except inside a SQL-standard body
/// (`BEGIN ATOMIC … END`), whose statements end at `;` too but belong to the one that
/// opens it, up to the `END` that closes it.
pub(crate) fn statements(code: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut lines = Lines::default();
    let mut start = 0;
    let mut atomic = false;
    let ends = code
        .match_indices(';')
        .map(|(at, _)| at)
        .chain([code.len()]);
    let mut piece = 0;
    for end in ends {
        let leading = words(&code[piece..end]);
        piece = end + 1;
        if atomic {
            atomic = leading.first().is_none_or(|word| word != "end");
        } else {
            // A body opens after `BEGIN ATOMIC`, unless `END` closes it at once.
            atomic = leading
                .windows(2)
                .position(|pair| pair == ["begin", "atomic"])
                .is_some_and(|at| leading[at + 2..] != ["end"]);
        }
        if !atomic {
            lines.push(&mut found, code, start..end);
            start = piece;
        }
    }
    if atomic {
        lines.push(&mut found, code, start..code.len());
    }
    found
}

/// The line reached in blanked code, counted forward only.
#[derive(Default)]
struct Lines {
    /// The byte up to which the lines are counted.
    counted: usize,
    /// The number of line breaks before it.
    breaks: usize,
}

impl Lines {
    /// Adds the statement in `range` of `code`, if any, with the line of its first word.
    fn push<'a>(
        &mut self,
        found: &mut Vec<(usize, &'a str)>,
        code: &'a str,
        range: std::ops::Range<usize>,
    ) {
        let text = &code[range.start..range.end];
        let statement = text.trim();
        if statement.is_empty() {
            return;
        }
        let first = range.start + (text.len() - text.trim_start().len());
        self.breaks += code[self.counted..first].matches('\n').count();
        self.counted = first;
        found.push((self.breaks + 1, statement));
    }
}

/// The words of a statement, in lowercase.
pub(crate) fn words(statement: &str) -> Vec<String> {
    statement
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether the `$` at `at` is part of an identifier (`table$a$b`): after a letter,
/// a digit, `_` or `$`, it opens no dollar quote.
fn continues_identifier(chars: &[char], at: usize) -> bool {
    at.checked_sub(1)
        .is_some_and(|before| chars[before].is_alphanumeric() || matches!(chars[before], '_' | '$'))
}

/// Where the block comment that opens at `start` ends; block comments nest.
fn comment_end(chars: &[char], start: usize) -> usize {
    let mut depth = 0_usize;
    let mut at = start;
    while at + 1 < chars.len() {
        match (chars[at], chars[at + 1]) {
            ('/', '*') => {
                depth += 1;
                at += 2;
            }
            ('*', '/') => {
                depth = depth.saturating_sub(1);
                at += 2;
                if depth == 0 {
                    return at;
                }
            }
            _ => at += 1,
        }
    }
    chars.len()
}

/// What escapes a character inside quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escapes {
    /// A doubled quote is one quote: every literal and quoted identifier.
    DoubledQuote,
    /// A backslash also takes the next character with it: an escape string, `E'…'`.
    Backslash,
}

/// What escapes a character in the literal that opens at `start`.
fn escapes(chars: &[char], start: usize) -> Escapes {
    let before = |back: usize| start.checked_sub(back).map(|at| chars[at]);
    if matches!(before(1), Some('e' | 'E'))
        && !before(2).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Escapes::Backslash
    } else {
        Escapes::DoubledQuote
    }
}

/// Where the text quoted by `quote` from `start` ends: a doubled quote is one quote,
/// and in an escape string a backslash takes the next character with it.
fn quoted_end(chars: &[char], start: usize, quote: char, escapes: Escapes) -> usize {
    let mut at = start + 1;
    while at < chars.len() {
        if escapes == Escapes::Backslash && chars[at] == '\\' {
            at += 2;
            continue;
        }
        if chars[at] == quote {
            if chars.get(at + 1) == Some(&quote) {
                at += 2;
                continue;
            }
            return at + 1;
        }
        at += 1;
    }
    chars.len()
}

/// Where the dollar-quoted body that opens at `start` ends, after its closing tag, if
/// a tag (`$$`, `$name$`) opens there; `$1`, a parameter, opens none.
fn dollar_end(chars: &[char], start: usize) -> Option<usize> {
    let name = chars[start + 1..]
        .iter()
        .position(|&c| c == '$')
        .map(|length| &chars[start + 1..start + 1 + length])?;
    let is_tag = name.first().is_none_or(|c| !c.is_ascii_digit())
        && name.iter().all(|&c| c.is_ascii_alphanumeric() || c == '_');
    if !is_tag {
        return None;
    }
    let tag = &chars[start..start + name.len() + 2];
    let body = start + tag.len();
    let closing = chars[body..]
        .windows(tag.len())
        .position(|window| window == tag)
        .map_or(chars.len(), |at| body + at + tag.len());
    Some(closing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_literals_and_bodies_are_blanked_with_their_lines() {
        let text = "/* COMMIT;\nnested /* END; */ */ SELECT 'a; it''s' AS \"x;\", E'\\'; COMMIT;';\n\
                    -- ROLLBACK;\nCREATE FUNCTION f() RETURNS void AS $body$ BEGIN\n  RETURN;\nEND $body$ \
                    LANGUAGE plpgsql;\nSELECT $1, $$;$$;\n";
        let code = code_of(text);
        assert_eq!(code.lines().count(), text.lines().count());
        let found: Vec<(usize, Vec<String>)> = statements(&code)
            .into_iter()
            .map(|(line, statement)| (line, words(statement)))
            .collect();
        assert_eq!(
            found,
            [
                (2, ["select", "as", "e"].map(str::to_owned).to_vec()),
                (
                    4,
                    [
                        "create", "function", "f", "returns", "void", "as", "language", "plpgsql"
                    ]
                    .map(str::to_owned)
                    .to_vec()
                ),
                (7, vec!["select".to_owned(), "1".to_owned()]),
            ]
        );
    }
}
