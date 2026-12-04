/**
 * The figures of a section and how they changed: each line of a table (its
 * cells parted by tabs, by `|`, or by two spaces or more) or each line
 * `label: amount` whose label has letters and whose cells hold an amount
 * (amounts.ts) is a figure. A table's header names its columns: a column of
 * notes (`주석`) or of years (`만기`) holds no amount and is skipped, and the
 * current year's (`당기`, the latest `FY 2026`, `제57기`) is read before the
 * others, alone: a current year's cell left empty is no amount, never the
 * year before's. A second row of a header (`\t\t2026.12.31\t2025.12.31`)
 * names the columns it stands over, and a line naming a category of the
 * rows (`유동자산`, `Current assets:`) leaves the columns as they were; a
 * blank line, a sentence, a unit or a label's amount ends the table. With
 * no header, a line's first amount is the year's own (a filing puts its
 * current year first). A currency or a mark written in a cell of its own
 * (`$` | `100`, `(100` | `)`) is read with its amount. The figures of the
 * two years are paired by their labels, in order where a label repeats, and
 * each pair gives the prior year's amount (`전기`), the current year's
 * (`당기`), the change (`증감`) and the change in percent (`증감률`), none
 * from nothing.
 *
 * The unit is what the text says above the table (`(단위: 백만원)`,
 * `(in millions)`), each table its own, or what a cell does (`500억원`),
 * and the prior year's amount is read in the current year's unit
 * (units.ts); a change is given in that unit, or none when the units do
 * not convert. An amount per share is never in a table's thousands or
 * millions (`in millions, except per share data`, `(단위: 백만원)`): it
 * is compared as written. A percentage is compared only with one, its
 * change in points.
 */
import { amountOf, formatAmount, formatChange, percentChange, type Amount } from './amounts.ts';
import { sameUnit, scales, unitRatio } from './units.ts';

/** A figure of a section. */
export interface Figure {
  label: string;
  amount: Amount;
  /** The unit the text names above it, for its table; undefined when none. */
  unit: string | undefined;
}

/** A figure of the two years. */
export interface FigureChange {
  label: string;
  prior: Amount | undefined;
  current: Amount | undefined;
  /** In the current year's unit; undefined from nothing, or between units that do not convert. */
  change: number | undefined;
  percent: number | undefined;
  /** The digits after the point of the two years' amounts. */
  decimals: number;
  /** The digits after the point of the change: more when the prior year's unit was the smaller. */
  changeDecimals: number;
  /** The units of the tables it was read from, in each year. */
  units: Units;
}

/** The units the two years name for a figure's amounts. */
export interface Units {
  prior: string | undefined;
  current: string | undefined;
}

/** The most figures one section gives. */
export const MAX_FIGURES = 60;

const LABEL_VALUE = /^(.{2,40}?)\s*[:：]\s*(\S.{0,40})$/;
const HEADER_WORDS =
  /^(?:구\s*분|과\s*목|계정\s*과목|내\s*역|항\s*목|당\s*기|전\s*기|주\s*석|segment|item|description|fy\s*\d{4}|\d{4})$/i;
const UNIT =
  /\(\s*단위\s*[:：]\s*([^)\n]{1,16})\)|\(\s*(in\s+(?:millions|thousands|billions)[^)\n]{0,30})\)/i;
/** A row of an amount per share, which no table's thousands or millions scale. */
const PER_SHARE = /per\s+share|\beps\b|주당/i;
/** A currency written in a cell of its own, before the amount's. */
const CURRENCY_CELL = /^(?:US\$|[$₩€£¥]|KRW|USD)$/i;
/** A mark written in a cell of its own, after the amount's: its closing parenthesis, its percent. */
const MARK_CELL = /^(?:\)%?|%)$/;
/** The most characters of a line that names a category of a table's rows. */
const CATEGORY_CHARS = 40;

/** What a column of a table holds, by its header: skipped, or amounts ranked by their year. */
type Column = 'skipped' | { rank: number } | undefined;

/** Headers of columns that hold no amount: notes' numbers, years of maturity. */
const SKIPPED_COLUMN = /^(?:주\s*석|notes?|연\s*도|년\s*도|만\s*기(?:\s*일)?|years?|maturity)$/i;
const CURRENT_COLUMN = /^(?:당\s*기(?:\s*말)?|current(?:\s+year)?)$/i;
const PRIOR_COLUMN = /^(?:전\s*기(?:\s*말)?|prior(?:\s+year)?)$/i;
const AMOUNT_COLUMN = /^(?:금\s*액|amounts?)$/i;
/** A year's column: `2026`, `FY 2026`, `2026년`, `2026.12.31`. */
const YEAR_COLUMN = /^(?:fy\s*)?((?:19|20)\d{2})(?:\s*년|[.\-/]\d{1,2}[.\-/]\d{1,2})?$/i;
/** A term's column, as a Korean filing numbers its years: `제57기`, `제57기말`. */
const TERM_COLUMN = /^제\s*(\d{1,3})\s*기(?:\s*말)?$/;

/** The column a header's cell names; undefined for one it does not. */
function columnOf(header: string): Column {
  const cell = header.trim();
  if (SKIPPED_COLUMN.test(cell)) return 'skipped';
  if (CURRENT_COLUMN.test(cell)) return { rank: Number.MAX_SAFE_INTEGER };
  if (PRIOR_COLUMN.test(cell)) return { rank: -1 };
  if (AMOUNT_COLUMN.test(cell)) return { rank: 0 };
  const year = YEAR_COLUMN.exec(cell)?.[1] ?? TERM_COLUMN.exec(cell)?.[1];
  return year === undefined ? undefined : { rank: Number(year) };
}

/** A line's cells, and whether they are a table's (else a label and its amount). */
interface Cells {
  cells: string[];
  table: boolean;
}

/**
 * The cells of a line of a table, or its label and amount; undefined for a line of prose. A
 * line of tabs keeps its first cells when they are empty (`\t\t2026.12.31`): each cell in its
 * column.
 */
function cellsOf(line: string): Cells | undefined {
  const trimmed = line.trim();
  const split = (cells: string[]): Cells => ({
    cells: cells.map((cell) => cell.trim()),
    table: true,
  });
  if (trimmed.includes('\t')) return split(line.trimEnd().split('\t'));
  if (trimmed.includes('|')) return split(trimmed.replace(/^\|/, '').replace(/\|$/, '').split('|'));
  if (/\S\s{2,}\S/.test(trimmed)) return split(trimmed.split(/\s{2,}/));
  const pair = LABEL_VALUE.exec(trimmed);
  return pair ? { cells: [pair[1] ?? '', pair[2] ?? ''], table: false } : undefined;
}

/** Whether a line names a category of a table's rows (`유동자산`, `Current assets:`): short, of letters, no unit, no sentence. */
function categoryLine(line: string): boolean {
  const text = line.trim();
  return (
    text !== '' &&
    text.length <= CATEGORY_CHARS &&
    /\p{L}/u.test(text) &&
    !/[.。!?]$|다$/.test(text) &&
    unitOf(text) === undefined
  );
}

/** Whether a header's cell names its column by a year alone (`2027`, `제57기`), as a bond's maturity also reads. */
const yearAlone = (cell: string): boolean => YEAR_COLUMN.test(cell) || TERM_COLUMN.test(cell);

/**
 * The columns a line of a table names when it is a header: a cell or more names a column and
 * none holds an amount. A year alone is a row's, a bond's maturity, and no header's: beside
 * the row's label (`회사채 B\t2027\tn/a`), or under a column of years (`\t2027\tn/a` under
 * `만기`, its label spanning rows above). An empty cell of a header spans the column before it (`colspan`:
 * a currency's cell and its amount's). A header whose first cells are empty
 * (`\t\t2026.12.31`) or cut (`2026.12.31\t2025.12.31`, its first cell a column's name) stands
 * under the header `above` it, the last of its columns, and names the columns over its cells,
 * the others kept.
 */
function headerOf(
  cells: readonly string[],
  above: readonly Column[] | undefined,
): Column[] | undefined {
  const [first = '', ...rest] = cells;
  if (rest.some((cell) => amountOf(cell) !== undefined)) return undefined;
  const named = cells.map(columnOf);
  const found = cells.filter((_, at) => named[at] !== undefined);
  const own = first !== '' && named[0] === undefined;
  if (found.length === 0) return undefined;
  if (own && found.length === 1 && !HEADER_WORDS.test(first) && yearAlone(found[0] ?? '')) {
    return undefined;
  }
  // A header cut short names two columns or more: a row labelled by a year alone is a row.
  if (first !== '' && !own && found.length < 2) return undefined;
  const under = own ? undefined : above;
  const from = first === '' || own ? 0 : Math.max(1, (above?.length ?? 0) - cells.length);
  const maturity = (cell: string, at: number) =>
    named[at] === undefined || (yearAlone(cell) && under?.[from + at] === 'skipped');
  if (under && cells.every(maturity)) return undefined;
  const columns: Column[] = [];
  for (let at = 0; at < Math.max(under?.length ?? 0, from + cells.length); at += 1) {
    const cell = cells[at - from];
    if (cell === '') columns.push(under?.[at] ?? columns[at - 1]);
    else if (cell === undefined) columns.push(under?.[at]);
    else columns.push(at === 0 ? undefined : (named[at - from] ?? under?.[at]));
  }
  return columns;
}

/**
 * The amount of the cell at `at`, with a currency written in it alone before the amount's cell
 * (`$` | `100`) or a mark after it (`(1,234` | `)`), as EDGAR parts them.
 */
function cellAmount(cells: readonly string[], at: number): Amount | undefined {
  let cell = cells[at] ?? '';
  let next = at + 1;
  if (CURRENCY_CELL.test(cell)) {
    cell += cells[next] ?? '';
    next += 1;
  }
  const after = cells[next] ?? '';
  return amountOf(MARK_CELL.test(after) ? `${cell}${after}` : cell, true);
}

/**
 * The amount of a line's cells in a table's columns, of the cells from `from` on (those after
 * its label): the first amount of the column the header ranks highest (the first of those),
 * across the cells it spans (the last column's, to the line's end), and none when they hold
 * none, never another year's. With no column ranked, the first amount of a column not skipped.
 */
function rankedAmount(
  cells: readonly string[],
  columns: readonly Column[],
  from: number,
): Amount | undefined {
  let top: { rank: number } | undefined;
  let chosen = -1;
  columns.forEach((column, at) => {
    if (at < from || column === undefined || column === 'skipped') return;
    if (!top || column.rank > top.rank) {
      top = column;
      chosen = at;
    }
  });
  if (chosen !== -1) {
    for (
      let at = chosen;
      at < cells.length && (at >= columns.length || columns[at] === top);
      at += 1
    ) {
      const amount = cellAmount(cells, at);
      if (amount) return amount;
    }
    return undefined;
  }
  for (let at = from; at < cells.length; at += 1) {
    const amount = columns[at] === 'skipped' ? undefined : amountOf(cells[at] ?? '');
    if (amount) return amount;
  }
  return undefined;
}

/**
 * The figure a line's cells are, in `unit` (an amount per share in none that scales it);
 * undefined for any other, a header among them.
 */
function figureOf(
  cells: readonly string[],
  columns: readonly Column[] | undefined,
  unit: string | undefined,
): Figure | undefined {
  // A row's first cells left empty hold none of it: columns a label above spans, read in their
  // places, or a tab before its label in a row wider than its header, read from its label.
  const lead = cells.findIndex((cell) => cell !== '');
  const row = columns && lead > 0 && cells.length > columns.length ? cells.slice(lead) : cells;
  const at = row.findIndex((cell) => cell !== '');
  const label = row[at] ?? '';
  if (!/\p{L}/u.test(label) || label.length > 60 || HEADER_WORDS.test(label)) return undefined;
  const amount = columns
    ? rankedAmount(row, columns, at + 1)
    : row
        .slice(at + 1)
        .filter((cell) => cell !== '')
        .map((cell) => amountOf(cell))
        .find((found) => found !== undefined);
  return (
    amount && {
      label: label.replace(/\s+/g, ' ').trim(),
      amount,
      unit: unit !== undefined && PER_SHARE.test(label) && scales(unit) ? undefined : unit,
    }
  );
}

/**
 * The figures of a section's text, at most `MAX_FIGURES`: a table's header read for its
 * columns, and each figure in the unit last named above it.
 */
export function figuresOf(text: string): Figure[] {
  const figures: Figure[] = [];
  /** The columns of the table the line is in, while its header holds. */
  let columns: Column[] | undefined;
  /** The unit named last, which the tables under it are written in. */
  let unit: string | undefined;
  for (const line of text.split('\n')) {
    unit = unitOf(line) ?? unit;
    const read = cellsOf(line);
    // A blank line, a sentence, a unit or a label's amount ends a table; a category of its rows does not.
    if (read ? !read.table : !categoryLine(line)) columns = undefined;
    if (!read || read.cells.length < 2) continue;
    const header = read.table ? headerOf(read.cells, columns) : undefined;
    if (header) {
      columns = header;
      continue;
    }
    const figure = figureOf(read.cells, columns, unit);
    if (figure) figures.push(figure);
    if (figures.length >= MAX_FIGURES) break;
  }
  return figures;
}

/** The first unit a text names for its amounts. */
export function unitOf(text: string): string | undefined {
  const found = UNIT.exec(text);
  return (found?.[1] ?? found?.[2])?.trim();
}

/** The digits after the point a number needs, as JavaScript writes it (at most six here). */
const fractionDigits = (value: number): number => String(value).split('.')[1]?.length ?? 0;

/** What figures are paired by: the label's letters and numbers, without a mark it starts with. */
const figureKey = (label: string): string =>
  label
    .normalize('NFKC')
    .toLowerCase()
    .replace(/^(?:\(\d+\)|\d+[.)]|[가-하][.)])\s*/, '')
    .replace(/[^\p{L}\p{N}]/gu, '');

/** The figures by their keys, each with the times its key came before. */
function keyed(figures: readonly Figure[]): Map<string, Figure> {
  const seen = new Map<string, number>();
  const by = new Map<string, Figure>();
  for (const figure of figures) {
    const key = figureKey(figure.label);
    const times = seen.get(key) ?? 0;
    seen.set(key, times + 1);
    by.set(`${key}#${times}`, figure);
  }
  return by;
}

/**
 * The change from the prior year's amount, read in the current year's unit, and the digits it
 * is written with; undefined when they do not compare.
 */
function compared(was: Amount, is: Amount, units: Units) {
  if (was.percent !== is.percent) return undefined;
  const ratio = was.percent ? 1 : unitRatio(was.suffix ?? units.prior, is.suffix ?? units.current);
  if (ratio === undefined) return undefined;
  const prior = was.value * ratio;
  // From thousands into millions, 1,500 is 1.500: up to three more digits after the point.
  const converted = Math.max(0, was.decimals - Math.round(Math.log10(ratio)));
  const decimals = Math.min(6, Math.max(is.decimals, converted));
  // Rounded to the digits the amounts have: 1,231.5 less 1,190.2 is 41.3, not 41.29999.
  const change = Number((is.value - prior).toFixed(decimals));
  return {
    change,
    percent: percentChange(prior, is.value),
    // As many as the amounts are written with, and more only where the change needs them.
    decimals: Math.max(was.decimals, is.decimals, fractionDigits(change)),
  };
}

/** How the figures of a section changed from the prior year's text to the current year's. */
export function figureChanges(prior: string, current: string): FigureChange[] {
  const before = keyed(figuresOf(prior));
  const after = keyed(figuresOf(current));
  const keys = [...after.keys(), ...[...before.keys()].filter((key) => !after.has(key))];
  return keys.slice(0, MAX_FIGURES).map((key) => {
    const units = { prior: before.get(key)?.unit, current: after.get(key)?.unit };
    const was = before.get(key)?.amount;
    const is = after.get(key)?.amount;
    const decimals = Math.max(was?.decimals ?? 0, is?.decimals ?? 0);
    const both = was && is ? compared(was, is, units) : undefined;
    return {
      label: (after.get(key) ?? before.get(key))?.label ?? '',
      prior: was,
      current: is,
      change: both?.change,
      percent: both?.percent,
      decimals,
      changeDecimals: both?.decimals ?? decimals,
      units,
    };
  });
}

/** The units of two years as a reader is told them: `백만원`, or `천원 → 백만원` when they differ. */
export function unitsText(units: Units): string | undefined {
  const { prior, current } = units;
  if (prior !== undefined && current !== undefined && !sameUnit(prior, current)) {
    return `${prior} → ${current}`;
  }
  return current ?? prior;
}

/** An amount as written, with its percent or unit: `14.2%`, `500억원`, `1,231.5`. */
export const amountText = (amount: Amount, decimals: number): string =>
  `${formatAmount(amount.value, decimals)}${amount.suffix ?? ''}`;

/** A figure's change with its sign, in points (`points`) for a percentage, in its unit for an amount with one. */
export function changeText(figure: FigureChange, points: string): string {
  if (figure.change === undefined) return '—';
  const text = formatChange(figure.change, figure.changeDecimals);
  return `${text}${figure.current?.percent ? points : (figure.current?.suffix ?? '')}`;
}

/** A figure's change in percent, one digit after the point. */
export const percentText = (figure: FigureChange): string =>
  figure.percent === undefined ? '—' : `${formatChange(figure.percent, 1)}%`;
