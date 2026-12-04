/**
 * How a cell's number format shows its number, for the in-memory backend, as
 * the server reads it (`crates/server/src/file_text/xlsx_structured/format.rs`):
 * the kind of each section of a format code, and the section a value takes.
 * One section is for every number; two are for zero and above, and below
 * zero; three for positive, negative and zero. Where one of the first two has
 * a condition (`[<1]`), they are tried in turn, and the third takes the rest.
 */

export type Kind = 'number' | 'date' | 'dateTime' | 'time' | 'elapsed';

export function builtinKind(id: number): Kind {
  if (
    (id >= 14 && id <= 17) ||
    (id >= 27 && id <= 31) ||
    (id >= 34 && id <= 36) ||
    (id >= 50 && id <= 58)
  ) {
    return 'date';
  }
  if (id === 22) return 'dateTime';
  if (id === 46) return 'elapsed';
  if ((id >= 18 && id <= 21) || id === 32 || id === 33 || id === 45 || id === 47) return 'time';
  return 'number';
}

export function customKind(code: string): Kind {
  let tokens = '';
  for (let at = 0; at < code.length; at += 1) {
    const character = code[at] ?? '';
    if (character === '"') {
      const end = code.indexOf('"', at + 1);
      at = end === -1 ? code.length : end;
    } else if ('\\_*'.includes(character)) {
      at += 1;
    } else if (character === '[') {
      const end = code.indexOf(']', at + 1);
      const bracket = code.slice(at + 1, end === -1 ? code.length : end).toLowerCase();
      if (/^[hms]+$/.test(bracket)) return 'elapsed';
      at = end === -1 ? code.length : end;
    } else {
      tokens += character.toLowerCase();
    }
  }
  const clock = /[hs]/.test(tokens);
  if (tokens === 'general') return 'number';
  if (/[yd]/.test(tokens)) return clock ? 'dateTime' : 'date';
  if (clock) return 'time';
  return tokens.includes('m') ? 'date' : 'number';
}

interface Section {
  readonly condition: ((value: number) => boolean) | undefined;
  readonly kind: Kind;
}

/** A style's number format, as the kinds of its sections for numbers (one at least). */
export type NumberFormat = readonly [Section, ...Section[]];

const COMPARES: [string, (value: number, bound: number) => boolean][] = [
  ['<=', (value, bound) => value <= bound],
  ['>=', (value, bound) => value >= bound],
  ['<>', (value, bound) => Math.abs(value - bound) >= Number.EPSILON],
  ['<', (value, bound) => value < bound],
  ['>', (value, bound) => value > bound],
  ['=', (value, bound) => Math.abs(value - bound) < Number.EPSILON],
];

/** The condition a section states in its brackets, if any (`[>=100]`). */
function conditionOf(section: string): Section['condition'] {
  for (const [, bracket = ''] of section.matchAll(/\[([^\]]*)\]/g)) {
    for (const [sign, holds] of COMPARES) {
      if (!bracket.startsWith(sign)) continue;
      const rest = bracket.slice(sign.length).trim();
      const bound = /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(rest) ? Number(rest) : NaN;
      if (Number.isFinite(bound)) return (value) => holds(value, bound);
      break;
    }
  }
  return undefined;
}

/** The sections of a format code: split at each `;` not quoted, escaped or in brackets. */
function sectionsOf(code: string): string[] {
  const sections: string[] = [];
  let [start, quoted, bracketed] = [0, false, false];
  for (let at = 0; at < code.length; at += 1) {
    const character = code[at];
    if (character === '"' && !bracketed) quoted = !quoted;
    else if (character === '\\' && !quoted) at += 1;
    else if (character === '[' && !quoted) bracketed = true;
    else if (character === ']' && !quoted) bracketed = false;
    else if (character === ';' && !quoted && !bracketed) {
      sections.push(code.slice(start, at));
      start = at + 1;
    }
  }
  sections.push(code.slice(start));
  return sections;
}

export const builtinFormat = (id: number): NumberFormat => [
  { condition: undefined, kind: builtinKind(id) },
];

export function customFormat(code: string): NumberFormat {
  const [first = '', ...rest] = sectionsOf(code).slice(0, 3);
  const section = (part: string): Section => ({
    condition: conditionOf(part),
    kind: customKind(part),
  });
  return [section(first), ...rest.map(section)];
}

/** How the number `raw` is shown: by the section it takes; by the first for no number. */
export function kindFor(format: NumberFormat, raw: string): Kind {
  const value = raw === '' ? NaN : Number(raw);
  if (!Number.isFinite(value)) return format[0].kind;
  const tested = format.slice(0, 2);
  if (tested.some((section) => section.condition !== undefined)) {
    const taken =
      tested.find((section) => section.condition?.(value) ?? true) ?? format[2] ?? format.at(-1);
    return (taken ?? format[0]).kind;
  }
  const at =
    format.length === 1
      ? 0
      : format.length === 2
        ? Number(value < 0)
        : value > 0
          ? 0
          : value < 0
            ? 1
            : 2;
  return (format[at] ?? format[0]).kind;
}
