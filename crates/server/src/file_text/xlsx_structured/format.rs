//! How a cell's number format shows its number: the kind of each section of the format
//! code, and the section a value takes.
//!
//! A format code has up to four sections split by `;`: for positive numbers, negative
//! ones, zero, and text. One section is for every number; two are for zero and above, and
//! below zero. A section may have a condition (`[<1]`); where one of the first two has,
//! they are tried in turn, and the third takes what neither does.

use super::NumberKind;

/// The most sections of a format code that are for numbers (the fourth is for text).
const NUMBER_SECTIONS: usize = 3;

/// A style's number format, as the kinds of its sections for numbers.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct NumberFormat {
    /// One at least.
    sections: Vec<Section>,
}

/// One section of a format code.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Section {
    condition: Option<Condition>,
    kind: NumberKind,
}

/// A section's condition: a comparison with a number (`[>=100]`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Condition {
    compare: Compare,
    bound: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compare {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

impl Condition {
    /// The condition a bracketed part of a section states, if it is one (`<1`, `>=100`).
    fn of(bracket: &str) -> Option<Self> {
        let (compare, rest) = [
            ("<=", Compare::LessOrEqual),
            (">=", Compare::GreaterOrEqual),
            ("<>", Compare::NotEqual),
            ("<", Compare::Less),
            (">", Compare::Greater),
            ("=", Compare::Equal),
        ]
        .into_iter()
        .find_map(|(sign, compare)| bracket.strip_prefix(sign).map(|rest| (compare, rest)))?;
        let bound = rest.trim().parse::<f64>().ok()?;
        Some(Self { compare, bound })
    }

    fn holds(self, value: f64) -> bool {
        match self.compare {
            Compare::Less => value < self.bound,
            Compare::LessOrEqual => value <= self.bound,
            Compare::Greater => value > self.bound,
            Compare::GreaterOrEqual => value >= self.bound,
            Compare::Equal => (value - self.bound).abs() < f64::EPSILON,
            Compare::NotEqual => (value - self.bound).abs() >= f64::EPSILON,
        }
    }
}

impl NumberFormat {
    /// A format of one kind for every number.
    fn single(kind: NumberKind) -> Self {
        Self {
            sections: vec![Section {
                condition: None,
                kind,
            }],
        }
    }

    /// A built-in format by its identifier (each has one section).
    pub(super) fn builtin(id: u32) -> Self {
        Self::single(builtin_kind(id))
    }

    /// A format by its code.
    pub(super) fn custom(code: &str) -> Self {
        let sections: Vec<Section> = sections_of(code)
            .into_iter()
            .take(NUMBER_SECTIONS)
            .map(|section| Section {
                condition: condition_of(section),
                kind: custom_kind(section),
            })
            .collect();
        if sections.is_empty() {
            return Self::single(NumberKind::Number);
        }
        Self { sections }
    }

    /// How the number `raw` (as a cell's `<v>` holds it) is shown: by the section it
    /// takes; by the first for what is no number.
    pub(super) fn kind_for(&self, raw: &str) -> NumberKind {
        let first = self.sections[0].kind;
        let Ok(value) = raw.parse::<f64>() else {
            return first;
        };
        self.section_for(value)
            .map_or(first, |section| section.kind)
    }

    fn section_for(&self, value: f64) -> Option<&Section> {
        let sections = &self.sections;
        let tested = &sections[..sections.len().min(2)];
        if tested.iter().any(|section| section.condition.is_some()) {
            return tested
                .iter()
                .find(|section| {
                    section
                        .condition
                        .is_none_or(|condition| condition.holds(value))
                })
                .or_else(|| sections.get(2))
                .or_else(|| sections.last());
        }
        let at = match sections.len() {
            1 => 0,
            2 => usize::from(value < 0.0),
            _ if value > 0.0 => 0,
            _ if value < 0.0 => 1,
            _ => 2,
        };
        sections.get(at)
    }
}

/// The sections of a format code: split at each `;` that is not quoted, escaped or in
/// brackets.
fn sections_of(code: &str) -> Vec<&str> {
    let mut sections = Vec::new();
    let (mut start, mut quoted, mut bracketed, mut escaped) = (0, false, false, false);
    for (at, character) in code.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '"' if !bracketed => quoted = !quoted,
            '\\' if !quoted => escaped = true,
            '[' if !quoted => bracketed = true,
            ']' if !quoted => bracketed = false,
            ';' if !quoted && !bracketed => {
                sections.push(&code[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    sections.push(&code[start..]);
    sections
}

/// The condition a section states in its brackets, if any.
fn condition_of(section: &str) -> Option<Condition> {
    let mut rest = section;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let close = after.find(']')?;
        if let Some(condition) = Condition::of(&after[..close]) {
            return Some(condition);
        }
        rest = &after[close + 1..];
    }
    None
}

/// How a built-in number format shows a number: 14–17 are days, 22 a day and its time,
/// 18–21, 45 and 47 times, 46 (`[h]:mm:ss`) a span of time; of East Asian locales,
/// 27–31, 34–36 and 50–58 days and 32–33 times.
pub(super) fn builtin_kind(id: u32) -> NumberKind {
    match id {
        14..=17 | 27..=31 | 34..=36 | 50..=58 => NumberKind::Date,
        22 => NumberKind::DateTime,
        18..=21 | 32 | 33 | 45 | 47 => NumberKind::Time,
        46 => NumberKind::Elapsed,
        _ => NumberKind::Number,
    }
}

/// How a format code shows a number: as a span of time where a bracketed part is `h`,
/// `m` or `s` alone (`[h]`, `[mm]`); else as a day where, past its quoted text, escaped
/// characters and bracketed parts (colors, locales), it has
/// `y` or `d` (with its time where it has `h` or `s` too); as a time where it has `h`
/// or `s` alone; as a day where it has only `m`, a month.
pub(super) fn custom_kind(code: &str) -> NumberKind {
    let mut tokens = String::with_capacity(code.len());
    let mut chars = code.chars();
    while let Some(character) = chars.next() {
        match character {
            '"' => {
                for inner in chars.by_ref() {
                    if inner == '"' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let bracket: String = chars.by_ref().take_while(|inner| *inner != ']').collect();
                let lower = bracket.to_ascii_lowercase();
                if !lower.is_empty() && lower.chars().all(|inner| matches!(inner, 'h' | 'm' | 's'))
                {
                    return NumberKind::Elapsed;
                }
            }
            other => tokens.push(other.to_ascii_lowercase()),
        }
    }
    let clock = tokens.contains(['h', 's']);
    if tokens == "general" {
        NumberKind::Number
    } else if tokens.contains(['y', 'd']) {
        if clock {
            NumberKind::DateTime
        } else {
            NumberKind::Date
        }
    } else if clock {
        NumberKind::Time
    } else if tokens.contains('m') {
        NumberKind::Date
    } else {
        NumberKind::Number
    }
}
