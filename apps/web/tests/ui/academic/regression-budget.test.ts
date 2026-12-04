/**
 * The studio fits its models on the page, in one go, so the work it takes on
 * is bounded: rows × variables × models, each model's cost growing with the
 * square of its width (the QR of its columns). Past the budget it fits
 * nothing and says so (a 100,000-row file with 99 variables in 8 models would
 * hold the tab for a minute); within it, a normal study is as fast as before.
 * What absorbing two fixed effects takes is counted as it is spent, for all the
 * models together (how many sweeps a panel needs is not known before), and a
 * study that spends the limit is refused as a whole.
 */
import { cleanup, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import TablePanel from '$lib/features/academic/TablePanel.svelte';
import { exampleCsv } from '$lib/features/academic/data/example.ts';
import { StudioState } from '$lib/features/academic/studio.svelte.ts';
import {
  REGRESSION_WORK_LIMIT,
  regressionWork,
  studioNumbers,
  studioTable,
} from '$lib/features/academic/table-words.ts';
import { fitModel, type ModelSpec } from '$lib/features/academic/table/regression-table.ts';

afterEach(() => {
  cleanup();
});

let made = 0;
const model = (regressors: number, fixedEffects = 0): ModelSpec => ({
  id: `model-${String((made += 1))}`,
  dependent: 'y',
  regressors: Array.from({ length: regressors }, (_, at) => `x${at}`),
  fixedEffects: Array.from({ length: fixedEffects }, (_, at) => `g${at}`),
});

/**
 * A studio on a dataset that says it has `rows` rows and holds none of them:
 * fitting it is instant, so a fit that should not have run shows as a table.
 */
function studioOf(rows: number, models: ModelSpec[]): StudioState {
  const studio = new StudioState();
  studio.raw = { rows, columns: [] };
  studio.setKind('regression');
  studio.models = models;
  return studio;
}

describe('the work of a set of models', () => {
  it('is the rows times each model’s width (its variables, effects and constant), squared', () => {
    expect(regressionWork(0, [model(3)])).toBe(0);
    expect(regressionWork(1000, [])).toBe(0);
    expect(regressionWork(1000, [model(3)])).toBe(1000 * 4 ** 2);
    expect(regressionWork(1000, [model(3), model(9, 2)])).toBe(1000 * (4 ** 2 + 12 ** 2));
  });
});

describe('the studio before it fits', () => {
  it('fits nothing for 100,000 rows, 99 variables and 8 models, and says it is too large', () => {
    const studio = studioOf(
      100_000,
      Array.from({ length: 8 }, () => model(99)),
    );
    const numbers = studioNumbers(studio);
    expect(numbers).toEqual({ kind: 'too-large' });
    expect(studioTable(studio, numbers)).toBeUndefined();
  });

  it('refuses one model that is wide enough alone, though no more than one is asked', () => {
    expect(studioNumbers(studioOf(100_000, [model(99)]))?.kind).toBe('too-large');
  });

  it('takes work up to the limit and refuses what is past it by one row', () => {
    const rows = Math.floor(REGRESSION_WORK_LIMIT / 4 ** 2);
    expect(studioNumbers(studioOf(rows, [model(3)]))?.kind).toBe('regression');
    expect(studioNumbers(studioOf(rows + 1, [model(3)]))?.kind).toBe('too-large');
  });

  it('fits a normal study as before: the example, with three models and fixed effects', () => {
    const studio = new StudioState();
    expect(studio.load(exampleCsv(), 'example.csv')).toBe(true);
    studio.setKind('regression');
    studio.addModel();
    studio.addModel();
    const first = studio.models[0];
    if (first) first.fixedEffects = ['industry'];
    const numbers = studioNumbers(studio);
    expect(numbers?.kind).toBe('regression');
    expect(studioTable(studio, numbers)?.failed).toEqual([]);
  });

  it('takes a long file of a modest model: 100,000 rows and 24 variables is 62.5 million, well within', () => {
    expect(studioNumbers(studioOf(100_000, [model(24)]))?.kind).toBe('regression');
  });
});

describe('the table tab, over the budget', () => {
  it('says the table is too large, and offers no table, while the models stay to be cut down', () => {
    const studio = studioOf(
      100_000,
      Array.from({ length: 8 }, () => model(99)),
    );
    render(TablePanel, { props: { studio, editor: undefined, onSaid: vi.fn() } });
    const note = screen.getByTestId('academic-reg-too-large');
    expect(note).toHaveAttribute('role', 'alert');
    expect(note.textContent).toMatch(/too large/i);
    expect(screen.queryByTestId('academic-table-actions')).toBeNull();
  });
});

const noise = (row: number, salt: number): number => Math.sin(row * 12.9898 + salt * 78.233);

/** A studio on a file of `y`, `x` and two effects, `firm` and `year`, whose levels are given row by row. */
function panelStudio(levels: readonly (readonly [string, string])[], models: number): StudioState {
  const studio = new StudioState();
  const lines = levels.map(
    ([firm, year], row) =>
      `${noise(row, 99).toFixed(6)},${noise(row, 1).toFixed(6)},${firm},${year}`,
  );
  expect(studio.load(['y,x,firm,year', ...lines].join('\n'), 'panel.csv')).toBe(true);
  studio.setKind('regression');
  studio.models = Array.from({ length: models }, () => ({
    ...model(1, 0),
    regressors: ['x'],
    fixedEffects: ['firm', 'year'],
  }));
  return studio;
}

/** Two effects in one chain (see absorb-budget.test.ts), two rows to an edge: absorbing them takes sweeps by the hundred. */
const chained = (edges: number): [string, string][] =>
  Array.from({ length: edges * 2 }, (_, row): [string, string] => {
    const edge = Math.floor(row / 2);
    return [`a${String(Math.floor(edge / 2) + (edge % 2))}`, `b${String(Math.floor(edge / 2))}`];
  });

describe('the studio, where its models absorb two fixed effects', () => {
  const options = { vce: 'hc1', intercept: true } as const;

  /** The cell-sweeps one model of the chain takes, read off a budget too big to bind. */
  function spentByOne(studio: StudioState): number {
    const dataset = studio.dataset;
    const first = studio.models[0];
    if (!dataset || !first) throw new Error('no model');
    const work = { left: 1e12, refused: false };
    expect(fitModel(dataset, first, { ...options, work }).ok).toBe(true);
    return 1e12 - work.left;
  }

  it('fits every model while the effects of all of them are within the limit', () => {
    const studio = panelStudio(chained(400), 3);
    const spent = spentByOne(studio);
    const numbers = studioNumbers(studio, spent * 3 + 1000);
    expect(numbers?.kind).toBe('regression');
    expect(studioTable(studio, numbers)?.failed).toEqual([]);
  });

  it('fits nothing, and says it is too large, once all of them together are past it', () => {
    const studio = panelStudio(chained(400), 3);
    const spent = spentByOne(studio);
    // Two of three fit: what is allowed is more than each, less than all.
    const numbers = studioNumbers(studio, Math.floor(spent * 2.5));
    expect(numbers).toEqual({ kind: 'too-large' });
    expect(studioTable(studio, numbers)).toBeUndefined();
  });

  it('refuses a study with nothing allowed, though one model alone would have been fitted', () => {
    expect(studioNumbers(panelStudio(chained(400), 1), 0)).toEqual({ kind: 'too-large' });
  });

  it('does not charge a model with one effect, which is one pass over the rows', () => {
    const studio = panelStudio(chained(400), 2);
    for (const each of studio.models) each.fixedEffects = ['firm'];
    expect(studioNumbers(studio, 0)?.kind).toBe('regression');
  });

  it('fits a firm-by-year panel, which converges in a few sweeps, eight models of it, by the limit it has', () => {
    const firms = 50;
    const years = 40;
    const levels = Array.from({ length: firms * years }, (_, row): [string, string] => [
      `f${String(Math.floor(row / years))}`,
      `y${String(row % years)}`,
    ]);
    const studio = panelStudio(levels, 8);
    const numbers = studioNumbers(studio);
    expect(numbers?.kind).toBe('regression');
    expect(studioTable(studio, numbers)?.failed).toEqual([]);
  });
});
