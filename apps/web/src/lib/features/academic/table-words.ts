/**
 * The table the studio shows and exports, built from its state in two
 * steps: the numbers (`studioNumbers`: the statistics, the correlations, the
 * fitted models), which only the data, the variables and the models change,
 * and the table written from them (`studioTable`) in the reader's language,
 * which the caption, the decimals and the labels change. Kept apart, typing
 * a caption reckons nothing again. The words of each table (headers, notes,
 * captions) are the app's messages; the numbers are the engines'.
 */
import { m } from '$lib/i18n/paraglide/messages.js';

import { codebookTable } from './data/codebook.ts';
import { workOf } from './stats/absorb.ts';
import type { OlsProblem, OlsResult } from './stats/ols.ts';
import { MAX_CORRELATED, type StudioState } from './studio.svelte.ts';
import type { AcademicTable } from './table/model.ts';
import { fitModel, regressionTable, type ModelSpec } from './table/regression-table.ts';
import {
  correlateVariables,
  correlationTable,
  describeVariables,
  descriptiveTable,
  type Correlated,
  type Described,
} from './table/summary-tables.ts';

/**
 * The most work the studio takes on to fit its models on the page, in the
 * units of `regressionWork`. A fit of 100,000 rows and 25 variables is some
 * 70 million of them and takes about a second; the limit is about three, so
 * a normal study (a few models of a few thousand rows) is far inside it, and
 * 100,000 rows with 99 variables in 8 models (some 8 billion, a minute or
 * more with the tab held) is refused instead of fitted.
 */
export const REGRESSION_WORK_LIMIT = 300_000_000;

/**
 * The most work, in cells times sweeps, that absorbing two fixed effects or
 * more may take for all the models of a study together (absorb.ts). It is
 * not in `regressionWork`: how many sweeps a panel takes is not known until
 * it is absorbed (a firm-by-year panel converges in a few, a sparse chain of
 * workers and firms in hundreds), so what is spent is counted as it is, and a
 * study that spends the limit is refused as a whole. Some 25 million of them
 * are a second, so the limit is about three, as `REGRESSION_WORK_LIMIT`'s is;
 * a firm-by-year panel of 100,000 cells takes a million a variable.
 */
export const ABSORB_WORK_LIMIT = 75_000_000;

/**
 * The work of fitting `models` on `rows` rows: for each, the rows times the
 * square of its width (its variables, its fixed effects and the constant),
 * since the QR of its columns, and the errors from it, take that. At most the
 * rows the dataset has: the rows a model leaves out for a missing value are
 * not known before it is fitted. The fixed effects are counted as columns (they
 * are not: they are absorbed, in a pass over the rows each, or for two or more
 * in sweeps over the cells), which keeps this an upper bound; what absorbing
 * two or more takes beyond it is limited by `ABSORB_WORK_LIMIT`.
 */
export function regressionWork(rows: number, models: readonly ModelSpec[]): number {
  return models.reduce((total, model) => {
    const width = model.regressors.length + model.fixedEffects.length + 1;
    return total + rows * width * width;
  }, 0);
}

/** The numbers of the studio's table, by its kind. */
export type StudioNumbers =
  | { kind: 'descriptive'; described: Described[] }
  | { kind: 'correlation'; correlated: Correlated }
  | { kind: 'regression'; models: ModelSpec[]; fits: OlsResult[] }
  /** Models past `REGRESSION_WORK_LIMIT`, or whose fixed effects took more than `ABSORB_WORK_LIMIT`: nothing is shown. */
  | { kind: 'too-large' };

/**
 * The numbers of the table the studio would build now; undefined while there is
 * nothing to build it from. `absorbLimit` is what the models' fixed effects may
 * take together (a test gives a small one rather than wait for the real).
 */
export function studioNumbers(
  state: StudioState,
  absorbLimit: number = ABSORB_WORK_LIMIT,
): StudioNumbers | undefined {
  const dataset = state.dataset;
  if (!dataset) return undefined;
  if (state.kind === 'regression') {
    const models = state.models.filter((model) => model.regressors.length > 0);
    if (models.length === 0) return undefined;
    if (regressionWork(dataset.rows, models) > REGRESSION_WORK_LIMIT) return { kind: 'too-large' };
    const work = workOf(absorbLimit);
    const options = { vce: state.vce, intercept: state.intercept, work };
    const fits: OlsResult[] = [];
    for (const model of models) {
      fits.push(fitModel(dataset, model, options));
      // Given up for want of the work the models before it left: the study is too large, as a whole.
      if (work.refused) return { kind: 'too-large' };
    }
    return { kind: 'regression', models, fits };
  }
  const variables =
    state.kind === 'correlation' ? state.variables.slice(0, MAX_CORRELATED) : state.variables;
  if (variables.length === 0) return undefined;
  return state.kind === 'descriptive'
    ? { kind: 'descriptive', described: describeVariables(dataset, variables) }
    : {
        kind: 'correlation',
        correlated: correlateVariables(dataset, variables, state.spearmanAbove),
      };
}

const withWinsorNote = (state: StudioState, table: AcademicTable): AcademicTable =>
  state.winsorize ? { ...table, notes: [...table.notes, m.academic_note_winsor()] } : table;

function descriptive(state: StudioState, described: readonly Described[]): AcademicTable {
  const table = descriptiveTable(described, state.codebook, state.decimals, {
    caption: state.caption.trim() || m.academic_caption_descriptive(),
    variable: m.academic_head_variable(),
    statistics: [
      m.academic_stat_n(),
      m.academic_stat_mean(),
      m.academic_stat_sd(),
      m.academic_stat_min(),
      m.academic_stat_p25(),
      m.academic_stat_median(),
      m.academic_stat_p75(),
      m.academic_stat_max(),
    ],
  });
  return withWinsorNote(state, table);
}

function correlation(state: StudioState, correlated: Correlated): AcademicTable {
  const table = correlationTable(
    correlated,
    state.codebook,
    { stars: state.stars, decimals: state.decimals },
    {
      caption: state.caption.trim() || m.academic_caption_correlation(),
      variable: m.academic_head_variable(),
      note: correlated.spearman
        ? m.academic_note_correlation_both()
        : m.academic_note_correlation_pearson(),
      stars: m.academic_note_stars(),
    },
  );
  return withWinsorNote(state, table);
}

function regression(
  state: StudioState,
  models: readonly ModelSpec[],
  fits: readonly OlsResult[],
): StudioTable {
  const failed = state.models.flatMap((model, index): FailedModel[] => {
    const fit = fits[models.indexOf(model)];
    return fit && !fit.ok ? [{ number: index + 1, problem: fit.problem }] : [];
  });
  const table = regressionTable(
    models,
    fits,
    state.codebook,
    { show: state.show, decimals: state.decimals, stars: state.stars },
    {
      caption: state.caption.trim() || m.academic_caption_regression(),
      dependent: m.academic_reg_dependent(),
      constant: m.academic_reg_constant(),
      fixedEffect: (label) => m.academic_reg_fe({ label }),
      yes: m.academic_yes(),
      no: m.academic_no(),
      observations: m.academic_stat_n(),
      r2: m.academic_reg_r2(),
      adjR2: m.academic_reg_adj_r2(),
      f: m.academic_reg_f(),
      omitted: m.academic_reg_omitted(),
      parenthesesNote: state.show === 't' ? m.academic_note_t() : m.academic_note_se(),
      vceNote: state.vce === 'hc1' ? m.academic_note_hc1() : m.academic_note_classical(),
      starsNote: m.academic_note_stars(),
    },
    // Each model keeps the number the editor shows it under, an empty one before it left out.
    models.map((model) => state.models.indexOf(model) + 1),
  );
  return { table: withWinsorNote(state, table), failed };
}

/** A model that could not be fitted: its number (from 1), and why. */
export interface FailedModel {
  number: number;
  problem: OlsProblem;
}

/** The table of the studio, and the models that could not be fitted. */
export interface StudioTable {
  table: AcademicTable;
  failed: FailedModel[];
}

/** The table of the studio written from `numbers` (`studioNumbers`). */
export function studioTable(
  state: StudioState,
  numbers: StudioNumbers | undefined,
): StudioTable | undefined {
  if (!numbers || numbers.kind === 'too-large') return undefined;
  if (numbers.kind === 'regression') return regression(state, numbers.models, numbers.fits);
  const table =
    numbers.kind === 'descriptive'
      ? descriptive(state, numbers.described)
      : correlation(state, numbers.correlated);
  return { table, failed: [] };
}

/** The tables an export holds: the studio's, and the codebook's when it is asked for. */
export function exportedTables(state: StudioState, table: AcademicTable): AcademicTable[] {
  if (!state.withCodebook || state.codebook.length === 0) return [table];
  return [
    table,
    codebookTable(state.codebook, {
      caption: m.academic_codebook_caption(),
      variable: m.academic_codebook_variable(),
      label: m.academic_codebook_label(),
      unit: m.academic_codebook_unit(),
      definition: m.academic_codebook_definition(),
    }),
  ];
}
