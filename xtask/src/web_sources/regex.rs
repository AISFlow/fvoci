//! The reader of what a `/` in a script is: a division, or the start of a regular
//! expression, from the code read before it ([`Before`]); and where a regular
//! expression ends ([`regex_end`]).

/// The keywords after which a `/` starts a regular expression, not a division. `of` is
/// not one, for it is also a variable's name (`of / 2`): only the `of` of a `for … of`
/// header is ([`Before::opens_regex`]). `await` and `yield` are reserved in the modules
/// of `src`.
const REGEX_AFTER: [&str; 13] = [
    "return",
    "typeof",
    "instanceof",
    "in",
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

/// Whether a `/` after `last` starts a regular expression rather than divides.
fn starts_expression(last: u8) -> bool {
    !(last.is_ascii_alphanumeric()
        || matches!(last, b')' | b']' | b'}' | b'_' | b'$' | b'\'' | b'"' | b'`'))
}

/// Whether `byte` is of a name: ASCII letters and digits, `_`, `$`, and every byte of
/// a character beyond ASCII (`값`).
pub(super) fn is_name(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || !byte.is_ascii()
}

/// What the code read so far says of a `/` that comes next, read forward with it, so
/// that a string, a comment or a template is never taken for code.
#[derive(Default)]
pub(super) struct Before {
    /// The last byte of code: not of white space or a comment; 0 before any, where a
    /// `/` starts an expression as after an operator.
    last: u8,
    /// The word the code ends with, if it ends with one.
    word: Option<Word>,
    /// Whether that word is `for`, or `await` after one: a `(` next opens its header.
    for_next: bool,
    /// How many parentheses are open.
    depth: usize,
    /// The `for (…)` headers open, by the depth inside their parenthesis, each with
    /// whether a `;` there has made it a counting `for`.
    headers: Vec<(usize, bool)>,
}

/// A word of the code: where it is, whether a `.` comes before it (a property,
/// `x.in`), and whether a name or a pattern bound comes before it (`x`, `]`, `}`).
struct Word {
    start: usize,
    end: usize,
    after_dot: bool,
    after_name: bool,
}

impl Before {
    /// The word of the code from `start` to `end`.
    pub(super) fn word(&mut self, bytes: &[u8], start: usize, end: usize) {
        let word = Word {
            start,
            end,
            after_dot: self.last == b'.',
            after_name: is_name(self.last) || matches!(self.last, b']' | b'}'),
        };
        let text = &bytes[start..end];
        self.for_next = !word.after_dot && (text == b"for" || text == b"await" && self.for_next);
        self.word = Some(word);
        self.last = bytes[end - 1];
    }

    /// A byte of code that is neither a name's nor white space.
    pub(super) fn punct(&mut self, byte: u8) {
        match byte {
            b'(' => {
                self.depth += 1;
                if self.for_next {
                    self.headers.push((self.depth, false));
                }
            }
            b')' => {
                if self
                    .headers
                    .last()
                    .is_some_and(|&(depth, _)| depth == self.depth)
                {
                    self.headers.pop();
                }
                self.depth = self.depth.saturating_sub(1);
            }
            b';' => {
                if let Some((depth, counting)) = self.headers.last_mut()
                    && *depth == self.depth
                {
                    *counting = true;
                }
            }
            _ => {}
        }
        self.word = None;
        self.for_next = false;
        self.last = byte;
    }

    /// Whether a `/` next starts a regular expression rather than divides: after a
    /// word, only after one of [`REGEX_AFTER`] that is no property, or after the `of`
    /// of a `for … of`, which follows the name or pattern bound in its header's own
    /// parenthesis, with no `;` before it there (`for (let i = of / 2; …)` divides).
    pub(super) fn opens_regex(&self, bytes: &[u8]) -> bool {
        let Some(word) = &self.word else {
            return starts_expression(self.last);
        };
        let text = &bytes[word.start..word.end];
        !word.after_dot
            && (REGEX_AFTER.iter().any(|keyword| keyword.as_bytes() == text)
                || text == b"of"
                    && word.after_name
                    && self
                        .headers
                        .last()
                        .is_some_and(|&(depth, counting)| depth == self.depth && !counting))
    }
}

/// Where a regular expression that starts at `at` ends: after its flags.
pub(super) fn regex_end(bytes: &[u8], at: usize) -> usize {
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
