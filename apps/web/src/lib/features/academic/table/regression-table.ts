/**
 * The multi-model regression table (다중회귀분석 3선 표): one column per
 * model, (1) … (k), the dependent variable named under each; per regressor
 * its coefficient with stars and, under it in parentheses, its t statistic
 * or standard error; the constant; a row per fixed effect saying which
 * models absorb it; then N, R², adjusted R² and F.
 */
import { labelOf, type Codebook } from '../data/codebook.ts';
import { columnNamed, isMissingText, type Dataset } from '../data/dataset.ts';
import type { Work } from '../stats/absorb.ts';
import { ols, type Coefficient, type OlsResult, type Vce } from '../stats/ols.ts';
import { starsOf } from '../stats/stars.ts';

import { count, fixed, parenthesized, type Decimals } from './format.ts';
import { cell, statisticsAlign, type AcademicTable, type TableCell } from './model.ts';

export interface ModelSpec {
  id: string;
  dependent: string;
  regressors: string[];
  fixedEffects: string[];
}

/** How the models are fitted. */
export interface FitOptions {
  vce: Vce;
  intercept: boolean;
  /** What absorbing fixed effects may take, shared by the models fitted with it (absorb.ts). */
  work?: Work | undefined;
}

/** How the table prints them. */
export interface RegressionOptions {
  /** What the parentheses hold. */
  show: 't' | 'se';
  decimals: Decimals;
  stars: boolean;
}

export interface RegressionWords {
  caption: string;
  dependent: string;
  constant: string;
  fixedEffect: (label: string) => string;
  yes: string;
  no: string;
  observations: string;
  r2: string;
  adjR2: string;
  f: string;
  omitted: string;
  /** Under the table: what the parentheses hold, the errors, and the stars. */
  parenthesesNote: string;
  vceNote: string;
  starsNote: string;
}

/** Fits one model on the dataset. */
export function fitModel(dataset: Dataset, model: ModelSpec, options: FitOptions): OlsResult {
  const numbers = (name: string) => columnNamed(dataset, name)?.values ?? [];
  return ols({
    y: numbers(model.dependent),
    regressors: model.regressors.map((name) => ({ name, values: numbers(name) })),
    fixedEffects: model.fixedEffects.map((name) => ({
      name,
      values: (columnNamed(dataset, name)?.text ?? []).map((text) =>
        isMissingText(text) ? null : text,
      ),
    })),
    intercept: options.intercept,
    vce: options.vce,
    work: options.work,
  });
}

/** Every name of `lists`, once each, in the order first met. */
const union = (lists: readonly (readonly string[])[]): string[] => [...new Set(lists.flat())];

/** Which coefficient of a model a row shows. */
type Pick = (coefficient: Coefficient) => boolean;

/** A regressor's row: the coefficient of that name that is not the constant (a column may be named `_cons`). */
const regressorNamed =
  (name: string): Pick =>
  (coefficient) =>
    !coefficient.intercept && coefficient.name === name;

/** The constant's row. */
const isConstant: Pick = (coefficient) => coefficient.intercept;

/** The two rows of one coefficient across the models: the estimates, then the parentheses. */
function coefficientRows(
  pick: Pick,
  label: string,
  fits: readonly OlsResult[],
  options: RegressionOptions,
  words: RegressionWords,
): TableCell[][] {
  const top: TableCell[] = [cell(label)];
  const under: TableCell[] = [cell('')];
  for (const fit of fits) {
    const found = fit.ok ? fit.coefficients.find(pick) : undefined;
    if (!found) {
      top.push(cell(''));
      under.push(cell(''));
    } else if (found.omitted) {
      top.push(cell(words.omitted));
      under.push(cell(''));
    } else {
      const stars = options.stars ? starsOf(found.p) : undefined;
      top.push(cell(fixed(found.estimate, options.decimals), stars));
      under.push(cell(parenthesized(options.show === 't' ? found.t : found.se, options.decimals)));
    }
  }
  return [top, under];
}

/** The rows under the coefficients: N, R², adjusted R² and F. */
function statisticRows(fits: readonly OlsResult[], decimals: Decimals, words: RegressionWords) {
  const row = (label: string, value: (fit: OlsResult) => string): TableCell[] => [
    cell(label),
    ...fits.map((fit) => cell(value(fit))),
  ];
  return [
    row(words.observations, (fit) => count(fit.n)),
    row(words.r2, (fit) => (fit.ok ? fixed(fit.r2, decimals) : '')),
    row(words.adjR2, (fit) => (fit.ok ? fixed(fit.adjR2, decimals) : '')),
    row(words.f, (fit) => (fit.ok ? fixed(fit.f, decimals) : '')),
  ];
}

/**
 * The table of `models` side by side, from their `fits` (one each, by
 * `fitModel`), headed by their `numbers` (from 1; their places when not
 * given): the numbers the reader gave them, kept when a model before is
 * left out.
 */
export function regressionTable(
  models: readonly ModelSpec[],
  fits: readonly OlsResult[],
  codebook: Codebook,
  options: RegressionOptions,
  words: RegressionWords,
  numbers: readonly number[] = models.map((_, index) => index + 1),
): AcademicTable {
  const regressors = union(models.map((model) => model.regressors));
  const effects = union(models.map((model) => model.fixedEffects));
  const hasConstant = fits.some((fit) => fit.ok && fit.coefficients.some(isConstant));
  const body: TableCell[][] = [
    ...regressors.flatMap((name) =>
      coefficientRows(regressorNamed(name), labelOf(codebook, name), fits, options, words),
    ),
    ...(hasConstant ? coefficientRows(isConstant, words.constant, fits, options, words) : []),
    ...effects.map((name) => [
      cell(words.fixedEffect(labelOf(codebook, name))),
      ...models.map((model) => cell(model.fixedEffects.includes(name) ? words.yes : words.no)),
    ]),
    ...statisticRows(fits, options.decimals, words),
  ];
  return {
    caption: words.caption,
    head: [
      [cell(''), ...models.map((_, index) => cell(`(${numbers[index] ?? index + 1})`))],
      [cell(words.dependent), ...models.map((model) => cell(labelOf(codebook, model.dependent)))],
    ],
    body,
    align: statisticsAlign(models.length + 1),
    notes: [
      `${words.parenthesesNote} ${words.vceNote}`,
      ...(options.stars ? [words.starsNote] : []),
    ],
  };
}
