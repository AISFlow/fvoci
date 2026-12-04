/**
 * Delimited text read in the browser: a `.csv` or `.tsv` file, or cells
 * pasted from a spreadsheet (tab-separated). Quoted fields follow RFC 4180
 * (a doubled quote inside quotes is a quote; delimiters and line breaks
 * inside quotes are text). The delimiter is the one of tab, comma and
 * semicolon that the first line has most of outside quotes.
 *
 * Held to `LIMITS` so a large file cannot freeze the page.
 */

export const LIMITS = { bytes: 20 * 1024 * 1024, rows: 100_000, columns: 200 } as const;

export type Delimiter = '\t' | ',' | ';';

export interface Delimited {
  header: string[];
  rows: string[][];
  delimiter: Delimiter;
}

export type DelimitedProblem = 'empty' | 'too-large' | 'too-many-rows' | 'too-many-columns';

export type DelimitedResult = ({ ok: true } & Delimited) | { ok: false; problem: DelimitedProblem };

/** The delimiter the first line has most of, outside quotes; tab on a tie, as a spreadsheet pastes. */
export function detectDelimiter(text: string): Delimiter {
  const counts: Record<Delimiter, number> = { '\t': 0, ',': 0, ';': 0 };
  let quoted = false;
  for (const char of text) {
    if (char === '"') quoted = !quoted;
    else if (!quoted && (char === '\n' || char === '\r')) break;
    else if (!quoted && (char === '\t' || char === ',' || char === ';')) counts[char] += 1;
  }
  const order: Delimiter[] = ['\t', ',', ';'];
  return order.reduce((best, next) => (counts[next] > counts[best] ? next : best), '\t');
}

/** The records of `text`, each a list of fields; stops past `maxRows` records. */
function records(text: string, delimiter: Delimiter, maxRows: number): string[][] {
  const out: string[][] = [];
  let record: string[] = [];
  let field = '';
  let quoted = false;
  let at = 0;
  const endRecord = (): void => {
    record.push(field);
    field = '';
    if (record.length > 1 || record[0] !== '') out.push(record);
    record = [];
  };
  while (at < text.length && out.length <= maxRows) {
    const char = text[at] ?? '';
    if (quoted) {
      if (char === '"' && text[at + 1] === '"') {
        field += '"';
        at += 1;
      } else if (char === '"') quoted = false;
      else field += char;
    } else if (char === '"' && field === '') quoted = true;
    else if (char === delimiter) {
      record.push(field);
      field = '';
    } else if (char === '\n' || char === '\r') {
      if (char === '\r' && text[at + 1] === '\n') at += 1;
      endRecord();
    } else field += char;
    at += 1;
  }
  if (field !== '' || record.length > 0) endRecord();
  return out;
}

/** Header names made unique and never empty: `V3` for a blank third, `roa_2` for a second `roa`. */
export function uniqueNames(names: readonly string[]): string[] {
  const seen = new Set<string>();
  return names.map((raw, index) => {
    const base = raw.trim() || `V${index + 1}`;
    let name = base;
    for (let n = 2; seen.has(name); n += 1) name = `${base}_${n}`;
    seen.add(name);
    return name;
  });
}

/** Reads delimited text whose first record is the header. */
export function parseDelimited(input: string, delimiter?: Delimiter): DelimitedResult {
  if (input.length > LIMITS.bytes) return { ok: false, problem: 'too-large' };
  const text = input.startsWith('\uFEFF') ? input.slice(1) : input;
  const chosen = delimiter ?? detectDelimiter(text);
  const all = records(text, chosen, LIMITS.rows + 1);
  const [first, ...rest] = all;
  if (!first || rest.length === 0) return { ok: false, problem: 'empty' };
  if (rest.length > LIMITS.rows) return { ok: false, problem: 'too-many-rows' };
  // Not `Math.max(...rows)`: an engine may refuse that many arguments (JavaScriptCore past 65,536).
  const width = rest.reduce((widest, row) => Math.max(widest, row.length), first.length);
  if (width > LIMITS.columns) return { ok: false, problem: 'too-many-columns' };
  const pad = (row: string[]): string[] =>
    Array.from({ length: width }, (_, index) => (row[index] ?? '').trim());
  return { ok: true, header: uniqueNames(pad(first)), rows: rest.map(pad), delimiter: chosen };
}
