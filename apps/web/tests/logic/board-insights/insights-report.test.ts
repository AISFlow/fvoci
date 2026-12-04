/**
 * The insights as words (`insights-texts.ts`) and as a Markdown report
 * (`insights-report.ts`): the headline counts a board has and none it has
 * not, numbers in the reader's locale, and tables that no label breaks.
 */
import { describe, expect, it } from 'vitest';

import {
  completionOf,
  distributionOf,
  horizonFor,
  kpisOf,
  workloadOf,
} from '$lib/features/board-insights/insights-math.ts';
import {
  cell,
  heading,
  markdownReport,
  markdownTable,
} from '$lib/features/board-insights/insights-report.ts';
import { cardStats, statsByBucket } from '$lib/features/board-insights/insights-stats.ts';
import { formatsOf, kpiTiles, namesOf } from '$lib/features/board-insights/insights-texts.ts';
import type { UserNames } from '$lib/logic/users.ts';

import { BOARD, DUE, NAMES, OWNER, sixCards, STATUS } from './fixtures.ts';

const NOON_SEOUL = Date.UTC(2026, 11, 16, 3, 0);
const CLOCK = { nowMs: NOON_SEOUL, timeZone: 'Asia/Seoul', weekStart: 1 as const };
const EN = formatsOf('en-US');

describe('numbers in words', () => {
  it('formats counts, shares and numbers in the locale, a missing one as a dash', () => {
    expect(EN.count(12345)).toBe('12,345');
    expect(EN.percent(1 / 6)).toBe('16.7%');
    expect(EN.number(31.555)).toBe('31.56');
    expect(EN.number(Number.NaN)).toBe('—');
    expect(EN.number(Number.POSITIVE_INFINITY)).toBe('∞');
    expect(formatsOf('ko-KR').percent(0.5)).toBe('50%');
    expect(formatsOf('de-DE').number(1234.5)).toBe('1.234,5');
  });

  it('names a person as a person property does: deleted where gone, unknown where not known', () => {
    const users: Record<string, UserNames> = {
      ada: { username: 'ada', displayName: 'Ada Lovelace' },
      grace: { username: 'grace', displayName: '' },
      gone: { username: '', displayName: '' },
    };
    const names = namesOf((id) => users[id]);
    expect(names.person('ada')).toBe('Ada Lovelace (@ada)');
    expect(names.person('grace')).toBe('grace');
    expect(names.person('gone')).toBe('Deleted user');
    expect(names.person('stranger')).toBe('Unknown user');
  });

  it('shows only the headline counts the board has', () => {
    const cards = sixCards();
    const tiles = kpiTiles(kpisOf(cards, BOARD, CLOCK, new Set(cards.map((c) => c.id))), EN);
    expect(tiles.map((tile) => [tile.key, tile.value, tile.detail])).toEqual([
      ['total', '6', undefined],
      ['completed', '16.7%', '1 of 6'],
      ['overdue', '1', undefined],
      ['unassigned', '2', undefined],
      ['subcards', '0%', '0 of 2'],
      ['checklist', '25%', '1 of 4'],
    ]);
    expect(kpiTiles({ total: 0 }, EN).map((tile) => tile.key)).toEqual(['total']);
    expect(kpiTiles({ total: 3, subcards: { total: 2, done: undefined } }, EN)[1]).toEqual({
      key: 'subcards',
      label: 'Sub-cards',
      value: '2',
    });
  });
});

describe('a cell of Markdown', () => {
  it('escapes pipes and backslashes and joins lines in a cell', () => {
    expect(cell('a|b')).toBe('a\\|b');
    expect(cell('C:\\path')).toBe('C:\\\\path');
    expect(cell('two\nlines\r\n here ')).toBe('two lines here');
    expect(markdownTable(['Name', 'Cards'], [['x|y', '1']], [1])).toBe(
      '| Name | Cards |\n| --- | ---: |\n| x\\|y | 1 |',
    );
  });
});

describe('the Markdown report', () => {
  it('reports every part the board has, as lists and tables', () => {
    const cards = sixCards();
    const distribution = distributionOf(cards, STATUS, NAMES);
    const report = markdownReport(
      {
        board: 'Launch | 2027',
        scope: 'All board cards',
        today: '2026-12-16',
        kpis: kpisOf(cards, BOARD, CLOCK, new Set(cards.map((c) => c.id))),
        distribution,
        workload: workloadOf(cards, OWNER, STATUS, NAMES),
        horizon: horizonFor(cards, DUE, completionOf(BOARD), CLOCK),
        numbers: {
          name: 'Hours',
          overall: cardStats(cards, 'hours'),
          lines: statsByBucket(cards, 'hours', distribution.buckets),
        },
      },
      EN,
    );
    expect(report).toBe(
      [
        '# Launch \\| 2027 — insights',
        '',
        'Cards counted: All board cards · Today: 2026-12-16',
        '',
        '## Summary',
        '',
        '- Cards: 6',
        '- Done: 16.7% (1 of 6)',
        '- Overdue: 1',
        '- Unassigned: 2',
        '- Sub-cards done: 0% (0 of 2)',
        '- Tasks done: 25% (1 of 4)',
        '',
        '## Distribution: Status',
        '',
        '| Value | Cards | Share |',
        '| --- | ---: | ---: |',
        '| Planned | 2 | 33.3% |',
        '| In progress | 1 | 16.7% |',
        '| In review | 0 | 0% |',
        '| Blocked | 1 | 16.7% |',
        '| Done | 1 | 16.7% |',
        '| No value | 1 | 16.7% |',
        '',
        '## Workload: Owner × Status',
        '',
        '| Owner | Cards | Planned | In progress | Blocked | Done | No value |',
        '| --- | ---: | ---: | ---: | ---: | ---: | ---: |',
        '| Ada | 2 | 0 | 1 | 0 | 1 | 0 |',
        '| Grace | 2 | 1 | 0 | 1 | 0 | 0 |',
        '| Unassigned | 2 | 1 | 0 | 0 | 0 | 1 |',
        '',
        '## Deadlines: Due',
        '',
        '| Due date | Cards |',
        '| --- | ---: |',
        '| Overdue | 1 |',
        '| Today | 1 |',
        '| This week | 1 |',
        '| Next 30 days | 1 |',
        '| Later | 0 |',
        '| No date | 1 |',
        '',
        'Done cards left out: 1',
        '',
        '## Numbers: Hours',
        '',
        '| Part | Count | Missing | Sum | Mean | Median | P25–P75 (IQR) | Min | Max |',
        '| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |',
        '| All | 4 | 2 | 126 | 31.5 | 21 | 10–42.5 | 4 | 80 |',
        '| Planned | 1 | 1 | 80 | 80 | 80 | 80–80 | 80 | 80 |',
        '| In progress | 1 | 0 | 30 | 30 | 30 | 30–30 | 30 | 30 |',
        '| In review | 0 | 0 | — | — | — | — | — | — |',
        '| Blocked | 0 | 1 | — | — | — | — | — | — |',
        '| Done | 1 | 0 | 12 | 12 | 12 | 12–12 | 12 | 12 |',
        '| No value | 1 | 0 | 4 | 4 | 4 | 4–4 | 4 | 4 |',
        '',
      ].join('\n'),
    );
  });

  it('keeps each heading on one line, and a "#" at its end its own', () => {
    expect(heading('Release #')).toBe('Release \\#');
    expect(heading('C#')).toBe('C\\#');
    expect(heading('Two\nlines ## ')).toBe('Two lines \\#\\#');
    expect(heading('A # in the middle')).toBe('A # in the middle');
    const cards = sixCards();
    const report = markdownReport(
      {
        board: 'Plan\nB',
        scope: 'All board cards',
        today: '2026-12-16',
        kpis: { total: 6 },
        distribution: distributionOf(cards, { ...STATUS, name: 'Stage\r\nof work' }, NAMES),
        workload: workloadOf(cards, { ...OWNER, name: 'Lead #' }, { ...STATUS, name: 'C#' }, NAMES),
        horizon: horizonFor(cards, { ...DUE, name: 'Release #' }, undefined, CLOCK),
        numbers: { name: 'Hours\n#', overall: cardStats(cards, 'hours'), lines: [] },
      },
      EN,
    );
    expect(report.split('\n').filter((line) => line.startsWith('#'))).toEqual([
      '# Plan B — insights',
      '## Summary',
      '## Distribution: Stage of work',
      '## Workload: Lead # × C\\#',
      '## Deadlines: Release \\#',
      '## Numbers: Hours \\#',
    ]);
  });

  it('reports the summary alone for a board with nothing else to count', () => {
    const report = markdownReport(
      { board: 'Empty', scope: 'Current view filter', today: '2026-12-16', kpis: { total: 0 } },
      EN,
    );
    expect(report).toBe(
      '# Empty — insights\n\nCards counted: Current view filter · Today: 2026-12-16\n\n## Summary\n\n- Cards: 0\n',
    );
  });
});
