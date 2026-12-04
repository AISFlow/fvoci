/**
 * The tables of the studio built from a dataset: descriptive statistics and
 * the correlation matrix. The numbers are reckoned first, by the engines
 * (stats/), and the table written from them after, so a table written again
 * (a caption typed, the decimals changed) reckons nothing again. The words
 * (headers, notes) come from the caller in the reader's language.
 */
import { labelOf, type Codebook } from '../data/codebook.ts';
import { columnNamed, type Dataset } from '../data/dataset.ts';
import { correlationMatrix, type Correlation } from '../stats/correlation.ts';
import { describe, type Descriptive } from '../stats/descriptive.ts';
import type { Cell } from '../stats/numeric.ts';
import { starsOf } from '../stats/stars.ts';

import { count, fixed, type Decimals } from './format.ts';
import { cell, statisticsAlign, type AcademicTable, type TableCell } from './model.ts';

export interface DescriptiveWords {
  caption: string;
  variable: string;
  /** N, Mean, SD, Min, P25, Median, P75, Max. */
  statistics: readonly [string, string, string, string, string, string, string, string];
}

/** The values of `variables` that the dataset has, by name. */
function valuesOf(
  dataset: Dataset,
  variables: readonly string[],
): { name: string; values: Cell[] }[] {
  return variables.flatMap((name) => {
    const column = columnNamed(dataset, name);
    return column?.numeric ? [{ name, values: column.values }] : [];
  });
}

/** The descriptive statistics of one variable. */
export interface Described {
  name: string;
  stats: Descriptive;
}

/** The descriptive statistics of `variables` that the dataset has as numbers, in order. */
export const describeVariables = (dataset: Dataset, variables: readonly string[]): Described[] =>
  valuesOf(dataset, variables).map(({ name, values }) => ({ name, stats: describe(values) }));

export function descriptiveTable(
  described: readonly Described[],
  codebook: Codebook,
  decimals: Decimals,
  words: DescriptiveWords,
): AcademicTable {
  const body = described.map(({ name, stats }) => {
    const numbers = [
      stats.mean,
      stats.sd,
      stats.min,
      stats.p25,
      stats.median,
      stats.p75,
      stats.max,
    ];
    return [
      cell(labelOf(codebook, name)),
      cell(count(stats.n)),
      ...numbers.map((value) => cell(fixed(value, decimals))),
    ];
  });
  return {
    caption: words.caption,
    head: [[words.variable, ...words.statistics].map((text) => cell(text))],
    body,
    align: statisticsAlign(9),
    notes: [],
  };
}

export interface CorrelationWords {
  caption: string;
  variable: string;
  /** Under the table: what lies below the diagonal, and above it when it is filled. */
  note: string;
  stars: string;
}

export interface CorrelationOptions {
  stars: boolean;
  decimals: Decimals;
}

/** The correlations of the variables of a matrix: Pearson's, and Spearman's when the upper triangle holds them. */
export interface Correlated {
  names: string[];
  pearson: Correlation[][];
  spearman?: Correlation[][];
}

/** The correlations of the numeric `variables`, Spearman's too when `spearmanAbove`. */
export function correlateVariables(
  dataset: Dataset,
  variables: readonly string[],
  spearmanAbove: boolean,
): Correlated {
  const chosen = valuesOf(dataset, variables);
  const columns = chosen.map((each) => each.values);
  const names = chosen.map((each) => each.name);
  const pearson = correlationMatrix(columns, 'pearson');
  return spearmanAbove
    ? { names, pearson, spearman: correlationMatrix(columns, 'spearman') }
    : { names, pearson };
}

/** The cell of one coefficient, with its stars where they are wanted. */
function coefficientCell(r: number, p: number, options: CorrelationOptions): TableCell {
  const text = fixed(r, options.decimals);
  return cell(text, options.stars && text ? starsOf(p) : undefined);
}

/** The matrix, Pearson's r below the diagonal and Spearman's ρ above it when reckoned. */
export function correlationTable(
  correlated: Correlated,
  codebook: Codebook,
  options: CorrelationOptions,
  words: CorrelationWords,
): AcademicTable {
  const { names, pearson, spearman } = correlated;
  const one = fixed(1, options.decimals);
  const body = names.map((name, i) => [
    cell(`(${i + 1}) ${labelOf(codebook, name)}`),
    ...names.map((_, j) => {
      if (i === j) return cell(Number.isNaN(pearson[i]?.[j]?.r) ? '' : one);
      const found = i > j ? pearson[i]?.[j] : spearman?.[i]?.[j];
      return found ? coefficientCell(found.r, found.p, options) : cell('');
    }),
  ]);
  return {
    caption: words.caption,
    head: [[cell(words.variable), ...names.map((_, i) => cell(`(${i + 1})`))]],
    body,
    align: statisticsAlign(names.length + 1),
    notes: options.stars ? [words.note, words.stars] : [words.note],
  };
}
