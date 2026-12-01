/**
 * The key sets, the placeholders and the use of the message files, held
 * against the base locale.
 *
 * A locale may lack keys: the compiled message falls back to the base locale.
 * It may not have a key the base locale lacks, because nothing can call such
 * a message. The locales named as complete may not lack any key either. A key
 * both locales have puts the same placeholders in at run time, and every key
 * the base locale has is referred to by a source file, so no message is left
 * behind to rot untranslated and uncalled.
 */

/** The locales that have to have every key the base locale has. */
export const COMPLETE_LOCALES = ['ko'];

export interface KeyDifference {
  /** In the base locale, not in the other. */
  missing: string[];
  /** In the other, not in the base locale. */
  extra: string[];
}

export function compareKeys(base: Iterable<string>, other: Iterable<string>): KeyDifference {
  const baseKeys = new Set(base);
  const otherKeys = new Set(other);
  return {
    missing: [...baseKeys].filter((key) => !otherKeys.has(key)),
    extra: [...otherKeys].filter((key) => !baseKeys.has(key)),
  };
}

/**
 * The messages of a parsed message file by key. A string or an array is a
 * message; an object nests messages, whose keys are joined with a dot, as
 * the message format plugin does. `$schema` is not a message.
 */
export function messagesByKey(file: unknown, prefix = ''): Map<string, unknown> {
  const messages = new Map<string, unknown>();
  if (typeof file !== 'object' || file === null || Array.isArray(file)) return messages;
  for (const [key, value] of Object.entries(file)) {
    if (prefix === '' && key === '$schema') continue;
    const name = prefix + key;
    const nests = typeof value === 'object' && value !== null && !Array.isArray(value);
    if (nests) {
      for (const [nested, message] of messagesByKey(value, `${name}.`))
        messages.set(nested, message);
    } else {
      messages.set(name, value);
    }
  }
  return messages;
}

/** The message keys of a parsed message file, in its order. */
export function messageKeys(file: unknown): string[] {
  return [...messagesByKey(file).keys()];
}

/** The texts of a message: the message itself, or every text among its variants. */
export function messageTexts(message: unknown): string[] {
  if (typeof message === 'string') return [message];
  if (typeof message === 'object' && message !== null) {
    return Object.values(message).flatMap(messageTexts);
  }
  return [];
}

export interface Placeholders {
  /** The names of the values put in at run time: `{name}`, `{count: number}`. */
  values: Set<string>;
  /** The names of the tags: `{#b}…{/b}`, `{#br/}`. */
  tags: Set<string>;
  /** Every placeholder as written, `{...}`: what two locales have to share. */
  tokens: Set<string>;
  /** What paraglide cannot read: an escaped, unclosed or stray brace, or a tag that closes nothing. */
  problems: string[];
}

/**
 * The placeholders of a text in the inlang message format, and what is not
 * one. A brace is a placeholder unless it is not closed, closes nothing, or
 * is escaped: escaping a placeholder is refused because the text then shows
 * `{name}` as letters and no value is put in, which is almost never wanted.
 */
export function placeholdersOf(text: string): Placeholders {
  const values = new Set<string>();
  const tags = new Set<string>();
  const tokens = new Set<string>();
  const problems: string[] = [];
  const open: string[] = [];
  for (let index = 0; index < text.length; index += 1) {
    const character = text[index];
    if (character === '\\') {
      const escaped = text[index + 1];
      if (escaped === '{' || escaped === '}') {
        problems.push(
          `an escaped brace "\\${escaped}" at ${index}; write it without the backslash`,
        );
      }
      index += 1;
    } else if (character === '}') {
      problems.push(`a "}" that closes nothing at ${index}`);
    } else if (character === '{') {
      const end = text.indexOf('}', index);
      const next = text.indexOf('{', index + 1);
      if (end === -1 || (next !== -1 && next < end)) {
        problems.push(`a "{" that is not closed at ${index}`);
        continue;
      }
      const inside = text.slice(index + 1, end).trim();
      tokens.add(`{${inside}}`);
      index = end;
      if (inside.startsWith('#')) {
        const standalone = inside.endsWith('/');
        const name = inside.slice(1, standalone ? -1 : undefined).trim();
        tags.add(name);
        if (!standalone) open.push(name);
      } else if (inside.startsWith('/')) {
        const name = inside.slice(1).trim();
        if (open.pop() !== name) problems.push(`{/${name}} closes no {#${name}}`);
      } else {
        values.add(inside.split(/[\s:]/)[0] ?? inside);
      }
    }
  }
  for (const name of open) problems.push(`{#${name}} is not closed`);
  return { values, tags, tokens, problems };
}

/** The placeholders of every text of a message, together. */
export function messagePlaceholders(message: unknown): Placeholders {
  const all: Placeholders = { values: new Set(), tags: new Set(), tokens: new Set(), problems: [] };
  for (const text of messageTexts(message)) {
    const one = placeholdersOf(text);
    for (const value of one.values) all.values.add(value);
    for (const tag of one.tags) all.tags.add(tag);
    for (const token of one.tokens) all.tokens.add(token);
    all.problems.push(...one.problems);
  }
  return all;
}

/**
 * One line per problem a text has, and per locale and key whose placeholders
 * differ from the base locale's. Keys only one locale has are a key-set
 * difference, not this one: here both have the key, and the values put in at
 * run time have to match so that neither text leaves a value out or asks for
 * one the other does not.
 */
export function placeholderErrors(
  locales: ReadonlyMap<string, ReadonlyMap<string, unknown>>,
  baseLocale: string,
): string[] {
  const errors: string[] = [];
  const base = locales.get(baseLocale) ?? new Map<string, unknown>();
  for (const [locale, messages] of locales) {
    for (const [key, message] of messages) {
      const own = messagePlaceholders(message);
      for (const problem of own.problems) errors.push(`${locale} ${key}: ${problem}`);
      if (locale === baseLocale || !base.has(key)) continue;
      const expected = messagePlaceholders(base.get(key));
      const missing = [...expected.tokens].filter((token) => !own.tokens.has(token));
      const extra = [...own.tokens].filter((token) => !expected.tokens.has(token));
      if (missing.length > 0) {
        errors.push(`${locale} ${key}: missing ${missing.join(', ')} of the base locale`);
      }
      if (extra.length > 0) {
        errors.push(`${locale} ${key}: extra ${extra.join(', ')} the base locale lacks`);
      }
    }
  }
  return errors;
}

interface Scan {
  readonly source: string;
  /** The message names found so far. */
  readonly names: Set<string>;
  /** The source with comments and the inside of strings and templates blanked out. */
  readonly cleaned: string[];
  /** The last non-space characters written, to know a quote is a message key of `m[`. */
  tail: string;
}

/** Write text to the cleaned source, keeping the tail of what was written. */
function emit(scan: Scan, text: string): void {
  scan.cleaned.push(text);
  for (const character of text) {
    if (!/\s/.test(character)) scan.tail = (scan.tail + character).slice(-8);
  }
}

/**
 * Skip a quoted string. A string right after `m[` is the id of a message, so
 * it is kept as a reference; every other string is blanked out, since a
 * message named inside one is not a call of it.
 */
function scanString(scan: Scan, start: number, quote: string): number {
  let index = start + 1;
  while (index < scan.source.length) {
    const character = scan.source[index];
    if (character === '\\') index += 2;
    else if (character === quote) {
      index += 1;
      break;
    } else if (character === '\n') break;
    else index += 1;
  }
  const closed = scan.source[index - 1] === quote;
  if (scan.tail.endsWith('m[')) {
    const key = scan.source.slice(start + 1, closed ? index - 1 : index);
    if (key !== '') scan.names.add(key.replace(/\\(.)/g, '$1'));
  }
  emit(scan, ' ');
  return index;
}

/**
 * Skip a quoted markup attribute, keeping the `{...}` expressions inside it:
 * Svelte writes `aria-label="{name} — {m.key()}"`, where the call is source
 * even though it sits in an attribute.
 */
function scanAttribute(scan: Scan, start: number, quote: string): number {
  let index = start + 1;
  emit(scan, ' ');
  while (index < scan.source.length) {
    const character = scan.source[index];
    if (character === quote) {
      emit(scan, ' ');
      return index + 1;
    }
    if (character === '{') {
      emit(scan, '{');
      index = scanExpression(scan, index + 1);
    } else {
      index += 1;
    }
  }
  return index;
}

function scanLineComment(scan: Scan, start: number): number {
  let index = start + 2;
  while (index < scan.source.length && scan.source[index] !== '\n') index += 1;
  emit(scan, ' ');
  return index;
}

function scanBlockComment(scan: Scan, start: number): number {
  const end = scan.source.indexOf('*/', start + 2);
  const index = end === -1 ? scan.source.length : end + 2;
  emit(scan, ' ');
  return index;
}

function scanHtmlComment(scan: Scan, start: number): number {
  const end = scan.source.indexOf('-->', start + 4);
  const index = end === -1 ? scan.source.length : end + 3;
  emit(scan, ' ');
  return index;
}

/**
 * Scan an expression inside `${...}` of a template, up to its closing brace.
 * What is in it is source and can call a message, unlike the text around it.
 */
function scanExpression(scan: Scan, start: number): number {
  let index = start;
  let depth = 1;
  while (index < scan.source.length) {
    const character = scan.source[index];
    const next = scan.source[index + 1];
    if (character === '/' && next === '/') index = scanLineComment(scan, index);
    else if (character === '/' && next === '*') index = scanBlockComment(scan, index);
    else if (character === '"' || character === "'") index = scanString(scan, index, character);
    else if (character === '`') index = scanTemplate(scan, index);
    else if (character === '{') {
      emit(scan, character);
      depth += 1;
      index += 1;
    } else if (character === '}') {
      depth -= 1;
      index += 1;
      if (depth === 0) {
        emit(scan, ' ');
        return index;
      }
      emit(scan, '}');
    } else {
      emit(scan, character ?? '');
      index += 1;
    }
  }
  return index;
}

/** Skip a template literal, keeping the expressions its `${...}` parts hold. */
function scanTemplate(scan: Scan, start: number): number {
  let index = start + 1;
  emit(scan, ' ');
  while (index < scan.source.length) {
    const character = scan.source[index];
    if (character === '\\') index += 2;
    else if (character === '`') {
      emit(scan, ' ');
      return index + 1;
    } else if (character === '$' && scan.source[index + 1] === '{') {
      emit(scan, '${');
      index = scanExpression(scan, index + 2);
    } else index += 1;
  }
  return index;
}

/**
 * The names a source text refers to messages by: `m.name`, `m['name']`, or
 * `m["name"]`. Comments (JavaScript, and the HTML comments of Svelte markup),
 * the inside of strings and the text of template literals are left out first,
 * so `// m.gone()` or `"m.gone()"` does not keep a message alive. The
 * expressions of a template's `${...}` are source and are read.
 *
 * Paraglide exports every message under its id only: a legacy id with a dot is
 * reached as `m['ContentBlock.Delete']`, and no shorter generated name exists.
 */
export function messageReferences(source: string): string[] {
  const scan: Scan = { source, names: new Set(), cleaned: [], tail: '' };
  let index = 0;
  /** Whether the scan is in an HTML/Svelte tag, where quotes delimit attributes. */
  let inTag = false;
  while (index < source.length) {
    const character = source[index];
    const next = source[index + 1];
    if (character === '/' && next === '/') index = scanLineComment(scan, index);
    else if (character === '/' && next === '*') index = scanBlockComment(scan, index);
    else if (character === '<' && source.startsWith('<!--', index))
      index = scanHtmlComment(scan, index);
    else if (character === '<' && /[A-Za-z/]/.test(next ?? '')) {
      inTag = true;
      emit(scan, character);
      index += 1;
    } else if (character === '>' && inTag) {
      inTag = false;
      emit(scan, character);
      index += 1;
    } else if (character === '{' && inTag) {
      emit(scan, character);
      index = scanExpression(scan, index + 1);
    } else if (character === '"' || character === "'") {
      index = inTag ? scanAttribute(scan, index, character) : scanString(scan, index, character);
    } else if (character === '`') index = scanTemplate(scan, index);
    else {
      emit(scan, character ?? '');
      index += 1;
    }
  }
  for (const match of scan.cleaned.join('').matchAll(/\bm\.([A-Za-z_$][\w$]*)/g)) {
    if (match[1]) scan.names.add(match[1]);
  }
  return [...scan.names];
}

/** The base keys no source text refers to. These are messages nothing can show. */
export function unusedKeys(keys: Iterable<string>, referenced: Iterable<string>): string[] {
  const references = new Set(referenced);
  return [...keys].filter((key) => !references.has(key));
}

/** One line per reason the key sets are not acceptable; none when they are. */
export function keyErrors(
  differences: ReadonlyMap<string, KeyDifference>,
  completeLocales: readonly string[],
): string[] {
  const errors: string[] = [];
  for (const [locale, { missing, extra }] of differences) {
    if (extra.length > 0) {
      errors.push(`${locale}: ${extra.length} key(s) the base locale does not have`);
    }
    if (completeLocales.includes(locale) && missing.length > 0) {
      errors.push(`${locale}: ${missing.length} key(s) missing; this locale has to be complete`);
    }
  }
  for (const locale of completeLocales) {
    if (!differences.has(locale)) errors.push(`${locale}: has to be complete but is not a locale`);
  }
  return errors;
}
