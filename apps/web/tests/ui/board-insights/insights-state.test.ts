/**
 * The part whose cards the insights list (`insights-state.svelte.ts`),
 * looked up again in what is counted: on the bars and on the donut alike,
 * whatever the keys of the options are ("other", "folded", "(all)"), and
 * gone where its part is gone. The numbers' table keys its lines apart from
 * the parts' keys too (`NumbersTable.svelte`).
 */
import { render } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';

import { donutKey, FOLDED_KEY } from '$lib/features/board-insights/insights-chart.ts';
import type { InsightsCard } from '$lib/features/board-insights/insights-math.ts';
import {
  InsightsState,
  type Selection,
} from '$lib/features/board-insights/insights-state.svelte.ts';
import { statsOf } from '$lib/features/board-insights/insights-stats.ts';
import { formatsOf } from '$lib/features/board-insights/insights-texts.ts';
import NumbersTable from '$lib/features/board-insights/NumbersTable.svelte';
import type { PropertyTemplate } from '$lib/logic/wire.ts';

import { BOARD, card, NAMES, OWNER, STATUS } from '../../logic/board-insights/fixtures.ts';

const CLOCK = { nowMs: Date.UTC(2026, 11, 16, 3), timeZone: 'UTC', weekStart: 1 as const };

/** Ten options, two keyed as the donut's fold once was ("other") and as it is now ("folded"). */
const STAGE: PropertyTemplate = {
  id: 'stage',
  name: 'Stage',
  type: 'select',
  options: ['other', 'folded', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'].map((id) => ({
    id,
    label: `Stage ${id}`,
    color: 'blue',
  })),
};

/** The insights of `cards`, all of them counted, by `grouping`, with `selection` chosen. */
function insightsOf(
  cards: InsightsCard[],
  grouping: PropertyTemplate,
  selection?: Selection,
): InsightsState {
  const properties = [grouping, STATUS, OWNER];
  const insights = new InsightsState(() => ({
    board: { ...BOARD, properties },
    allCards: cards,
    viewCards: cards,
    viewGroupBy: grouping.id,
    clock: CLOCK,
    names: NAMES,
    parents: new Set(cards.map((one) => one.id)),
    other: 'Other',
  }));
  insights.scope = 'all';
  insights.selection = selection;
  return insights;
}

/** Cards of each stage: one of each of `fewest`, two of the others. */
function stagedCards(fewest = ['other', 'folded']): InsightsCard[] {
  return STAGE.options.flatMap((option) =>
    (fewest.includes(option.id) ? [1] : [1, 2]).map((n) =>
      card(`${option.id}${String(n)}`, { stage: option.id }),
    ),
  );
}

describe('the part listed of a distribution', () => {
  it('tells the donut\'s "Other" from an option keyed "other", folded or kept', () => {
    // "other" and "folded" kept whole beside the fold: their keys and its never meet.
    const kept = insightsOf(stagedCards(['g', 'h']), STAGE);
    kept.chart = 'donut';
    expect(kept.donutParts.map((part) => part.key)).toEqual([
      donutKey('other'),
      donutKey('folded'),
      ...['a', 'b', 'c', 'd', 'e'].map(donutKey),
      FOLDED_KEY,
    ]);
    kept.choose('distribution', donutKey('other'));
    expect(kept.drill?.cardIds).toEqual(['other1', 'other2']);

    const insights = insightsOf(stagedCards(), STAGE);
    insights.chart = 'donut';
    const keys = insights.donutParts.map((part) => part.key);
    expect(new Set(keys).size).toBe(keys.length);
    expect(keys.at(-1)).toBe(FOLDED_KEY);

    insights.choose('distribution', FOLDED_KEY);
    expect(insights.drill?.label).toBe('Other');
    expect(insights.drill?.cardIds).toEqual(['other1', 'folded1', 'h1', 'h2']);
    expect(insights.drill?.filters).toEqual([]);

    insights.choose('distribution', donutKey('a'));
    expect(insights.drill?.cardIds).toEqual(['a1', 'a2']);
    expect(insights.drill?.filters).toEqual([
      { propertyId: 'stage', condition: 'includes', values: ['a'] },
    ]);
  });

  it('lists an option keyed "other" on the bars, and never the donut\'s fold', () => {
    const insights = insightsOf(stagedCards(), STAGE);
    insights.choose('distribution', 'other');
    expect(insights.drill?.label).toBe('Stage other');
    expect(insights.drill?.cardIds).toEqual(['other1']);
    // On the bars, "folded" is an option like any other.
    insights.choose('distribution', FOLDED_KEY);
    expect(insights.drill?.label).toBe('Stage folded');
    // A part pressed on the donut lists nothing once the bars are drawn, nor one of the bars' on it.
    insights.selection = { section: 'distribution', key: FOLDED_KEY, donut: true };
    expect(insights.drill).toBeUndefined();
    insights.chart = 'donut';
    insights.selection = { section: 'distribution', key: 'other' };
    expect(insights.drill).toBeUndefined();
  });
});

describe('the part listed of the workload', () => {
  const owned = (status: string) => [
    card('a', { owner: 'ada', status }),
    card('b', { owner: 'ada', status: 'doing' }),
  ];
  const doneOfAda: Selection = { section: 'workload', key: 'ada', part: 'done' };

  it('lists one status of a person, narrowed by both', () => {
    const drill = insightsOf(owned('done'), STATUS, doneOfAda).drill;
    expect(drill?.cardIds).toEqual(['a']);
    expect(drill?.filters.map((one) => one.propertyId)).toEqual(['owner', 'status']);
  });

  it('closes where the status listed is gone, rather than list the whole person', () => {
    expect(insightsOf(owned('planned'), STATUS, doneOfAda).drill).toBeUndefined();
    const whole = insightsOf(owned('planned'), STATUS, { section: 'workload', key: 'ada' });
    expect(whole.drill?.cardIds).toEqual(['a', 'b']);
  });

  it('offers no filter for a status no filter can say (an option deleted since)', () => {
    const gone = { section: 'workload' as const, key: 'ada', part: '' };
    const drill = insightsOf(owned('deleted-option'), STATUS, gone).drill;
    expect(drill?.cardIds).toEqual(['a']);
    expect(drill?.filters).toEqual([]);
  });
});

describe('the numbers table', () => {
  it('draws a line per part, a part keyed "(all)" or "summary" too', () => {
    const stats = statsOf([1, 2], 2);
    const line = (key: string) => ({ key, label: `Part ${key}`, color: 'option-blue', stats });
    const { container } = render(NumbersTable, {
      numbers: { name: 'Hours', overall: stats, lines: [line('(all)'), line('summary')] },
      format: formatsOf('en-US'),
    });
    const heads = [...container.querySelectorAll('tbody th')].map((one) => one.textContent.trim());
    expect(heads).toEqual(['All', 'Part (all)', 'Part summary']);
  });
});
