/**
 * The counts of the insights (`insights-math.ts`): what done and due mean
 * on a board, the headline counts and the parts a property splits the cards
 * into, the workload, and the deadlines' horizon, worked out for readers in
 * UTC, Seoul and Los Angeles from one moment, a minute either side of
 * midnight, at the end of the week and 30 days out.
 */
import { describe, expect, it } from 'vitest';

import {
  completionOf,
  defaultGrouping,
  distributionOf,
  doneByRuleOf,
  duePropertyOf,
  horizonFor,
  horizonOf,
  kpisOf,
  todayAndWeekEnd,
  workloadOf,
  workloadStatuses,
  type Bucket,
  type InsightsClock,
} from '$lib/features/board-insights/insights-math.ts';
import {
  MAX_FILTER_DEPTH,
  narrowedFilter,
  showsEvery,
} from '$lib/features/board-insights/insights-filter.ts';
import type { CalendarDate } from '$lib/logic/dates.ts';
import { isClauseMet } from '$lib/logic/filter.ts';
import { applyQuickFilters } from '$lib/logic/quick-filter.ts';
import type { Card, FilterGroup, PropertyTemplate } from '$lib/logic/wire.ts';

import {
  BOARD,
  card,
  DUE,
  FLAG,
  HELPERS,
  NAMES,
  OWNER,
  PROPERTIES,
  START,
  STATUS,
  TAGS,
  sixCards,
} from './fixtures.ts';

/** Noon of Wednesday 16 December 2026 in Seoul: 03:00 UTC, and 19:00 of the 15th in Los Angeles. */
const NOON_SEOUL = Date.UTC(2026, 11, 16, 3, 0);
const clock = (timeZone: string, nowMs = NOON_SEOUL): InsightsClock => ({
  nowMs,
  timeZone,
  weekStart: 1,
});
const ids = (cards: { cardIds: string[] }[]) => cards.map((part) => part.cardIds);

/** The cards a part's filter lets through, where it has one: they must be the part's own. */
const filtered = (cards: readonly Card[], bucket: Bucket, properties: PropertyTemplate[]) =>
  bucket.filter &&
  cards
    .filter(
      (one) => bucket.filter && isClauseMet(bucket.filter, properties, one, { timeZone: 'UTC' }),
    )
    .map((one) => one.id);
const day = (text: string) => text as CalendarDate;

describe('what a board says', () => {
  it('counts by the view grouping, else the first select, else any that can count', () => {
    expect(defaultGrouping(PROPERTIES, 'owner')?.id).toBe('owner');
    expect(defaultGrouping(PROPERTIES, 'due')?.id).toBe('status');
    expect(defaultGrouping([DUE, FLAG, OWNER], undefined)?.id).toBe('flag');
    expect(defaultGrouping([DUE, START], undefined)).toBeUndefined();
  });

  it('reads done by the rule, else by the status, and has none without either', () => {
    const done = completionOf(BOARD);
    expect(done?.(card('x', { status: 'done' }))).toBe(true);
    expect(done?.(card('x', { status: 'doing' }))).toBe(false);
    const byStatus = completionOf({ properties: [STATUS] });
    expect(byStatus?.(card('x', { status: 'done' }))).toBe(true);
    expect(completionOf({ properties: [TAGS, OWNER, DUE] })).toBeUndefined();
    // A rule on a property deleted since says nothing; the status then reads it.
    const stale = completionOf({
      properties: [FLAG],
      doneWhen: { kind: 'option', propertyId: 'gone', optionIds: ['x'] },
    });
    expect(stale?.(card('x', { flag: 'true' }))).toBe(true);
  });

  it('finds the due date the board names, else its first date property', () => {
    expect(duePropertyOf(BOARD)?.id).toBe('due');
    expect(duePropertyOf({ properties: PROPERTIES })?.id).toBe('start');
    expect(duePropertyOf({ properties: [STATUS] })).toBeUndefined();
  });
});

describe('the headline counts', () => {
  it('counts what the board has, and nothing it does not', () => {
    const cards = sixCards();
    const kpis = kpisOf(cards, BOARD, clock('Asia/Seoul'), new Set(cards.map((one) => one.id)));
    expect(kpis).toEqual({
      total: 6,
      completed: { count: 1, ratio: 1 / 6 },
      overdue: 1,
      unassigned: 2,
      subcards: { total: 2, done: 0 },
      checklist: { total: 4, done: 1 },
    });
  });

  it('leaves out what a bare board cannot count, and is all zeros without cards', () => {
    const bare = { properties: [] };
    const kpis = kpisOf([card('x')], bare, clock('UTC'), new Set(['x']));
    expect(kpis).toEqual({ total: 1 });
    const none = kpisOf([], BOARD, clock('UTC'), new Set());
    expect(none.total).toBe(0);
    expect(none.completed).toEqual({ count: 0, ratio: 0 });
    expect(none.subcards).toBeUndefined();
    expect(none.checklist).toBeUndefined();
  });

  it('counts as overdue on a board without a rule what the quick filter does, ticked or not', () => {
    // No rule of done, and a checkbox that is no status: the quick filter leaves none out.
    const milestone: PropertyTemplate = { ...FLAG, name: 'Milestone' };
    const board = { properties: [DUE, milestone], dueDatePropertyId: 'due' };
    const late = [
      card('x', { due: { from: '2026-12-01' }, flag: 'true' }),
      card('y', { due: { from: '2026-12-02' } }),
    ];
    expect(doneByRuleOf(board)).toBeUndefined();
    expect(completionOf(board)?.(late[0] as Card)).toBe(true);
    for (const timeZone of ['UTC', 'Asia/Seoul', 'America/Los_Angeles']) {
      const chips = applyQuickFilters(
        late,
        ['overdue'],
        { cardProperties: board.properties, doneWhen: undefined, dueDatePropertyId: 'due' },
        { timeZone, weekStart: 1, now: NOON_SEOUL },
      );
      expect(chips.map((one) => one.id)).toEqual(['x', 'y']);
      expect(kpisOf(late, board, clock(timeZone), new Set()).overdue).toBe(2);
    }
  });

  it('counts as overdue the cards the quick filter "Overdue" lets through', () => {
    const cards = sixCards();
    for (const timeZone of ['UTC', 'Asia/Seoul', 'America/Los_Angeles']) {
      const kpis = kpisOf(cards, BOARD, clock(timeZone), new Set());
      const chips = applyQuickFilters(
        cards,
        ['overdue'],
        { cardProperties: PROPERTIES, doneWhen: BOARD.doneWhen, dueDatePropertyId: 'due' },
        { timeZone, weekStart: 1, now: NOON_SEOUL },
      );
      expect(kpis.overdue).toBe(chips.length);
    }
  });
});

describe('the parts of a property', () => {
  const cards = sixCards();

  it('splits by a select in its order, empty options kept, "No value" last', () => {
    const parts = distributionOf(cards, STATUS, NAMES);
    expect(parts.multi).toBe(false);
    expect(parts.total).toBe(6);
    expect(parts.buckets.map((part) => [part.label, part.color])).toEqual([
      ['Planned', 'option-gray'],
      ['In progress', 'option-blue'],
      ['In review', 'option-purple'],
      ['Blocked', 'option-red'],
      ['Done', 'option-green'],
      ['No value', 'input-border'],
    ]);
    // "In review" holds no card, and keeps its place.
    expect(ids(parts.buckets)).toEqual([['c', 'd'], ['b'], [], ['e'], ['a'], ['f']]);
    expect(parts.buckets[0]?.filter).toEqual({
      propertyId: 'status',
      condition: 'includes',
      values: ['planned'],
    });
    expect(parts.buckets[2]?.filter?.values).toEqual(['review']);
    expect(parts.buckets[5]?.filter?.condition).toBe('isEmpty');
  });

  it('counts a card once in each value of a multi-select, which then make no whole', () => {
    const parts = distributionOf(cards, TAGS, NAMES);
    expect(parts.multi).toBe(true);
    expect(ids(parts.buckets)).toEqual([
      ['a', 'b'],
      ['b', 'f'],
      ['c', 'd', 'e'],
    ]);
  });

  it('reads an option deleted since as no value, and a value twice as once', () => {
    const odd = [card('x', { status: 'gone' }), card('y', { tags: ['ui', 'ui'] })];
    expect(distributionOf(odd, STATUS, NAMES).buckets.at(-1)?.cardIds).toEqual(['x', 'y']);
    expect(distributionOf(odd, TAGS, NAMES).buckets[0]?.cardIds).toEqual(['y']);
  });

  it("offers a part a filter only where the filter shows that part's cards and no others", () => {
    const odd = [
      ...cards,
      card('gone', { status: 'deleted-option', owner: [''], flag: 'yes' }),
      card('blank', { status: '', owner: '', flag: '' }),
    ];
    const properties = [STATUS, TAGS, OWNER, HELPERS, FLAG];
    for (const [set, property] of [
      [cards, STATUS],
      [cards, OWNER],
      [cards, FLAG],
      [cards, HELPERS],
      [odd, STATUS],
      [odd, OWNER],
      [odd, FLAG],
    ] as const) {
      for (const bucket of distributionOf(set, property, NAMES).buckets) {
        if (bucket.filter) expect(filtered(set, bucket, properties)).toEqual(bucket.cardIds);
      }
    }
    // A card holding a deleted option is of "No value", which `isEmpty` would hide: no filter.
    const status = distributionOf(odd, STATUS, NAMES).buckets.at(-1);
    expect(status?.cardIds).toEqual(['f', 'gone', 'blank']);
    expect(status?.filter).toBeUndefined();
    expect(distributionOf(odd, OWNER, NAMES).buckets.at(-1)?.filter).toBeUndefined();
    expect(distributionOf(odd, FLAG, NAMES).buckets.map((one) => one.filter)).toEqual([
      undefined,
      undefined,
    ]);
    // Without such a card, "No value" keeps its filter.
    expect(distributionOf(cards, STATUS, NAMES).buckets.at(-1)?.filter?.condition).toBe('isEmpty');
  });

  it('splits by people most cards first, then by name, the unassigned last', () => {
    const owners = distributionOf(cards, OWNER, NAMES);
    expect(owners.buckets.map((part) => [part.label, part.cardIds])).toEqual([
      ['Ada', ['a', 'b']],
      ['Grace', ['c', 'e']],
      ['Unassigned', ['d', 'f']],
    ]);
    const helpers = distributionOf(cards, HELPERS, NAMES);
    expect(helpers.multi).toBe(true);
    expect(helpers.buckets.map((part) => part.label)).toEqual(['Grace', 'Linus', 'Unassigned']);
  });

  it('splits by a checkbox into ticked and not, both always there', () => {
    const flags = distributionOf(cards, FLAG, NAMES);
    expect(ids(flags.buckets)).toEqual([['b'], ['a', 'c', 'd', 'e', 'f']]);
    expect(flags.buckets.map((part) => part.filter?.condition)).toEqual(['isSet', 'isNotSet']);
    expect(ids(distributionOf([], FLAG, NAMES).buckets)).toEqual([[], []]);
  });
});

describe('the workload', () => {
  it('splits each person cards by status, in the status order, no part empty', () => {
    const load = workloadOf(sixCards(), OWNER, STATUS, NAMES);
    expect(
      load.rows.map((row) => [row.label, row.segments.map((s) => [s.label, s.cardIds])]),
    ).toEqual([
      [
        'Ada',
        [
          ['In progress', ['b']],
          ['Done', ['a']],
        ],
      ],
      [
        'Grace',
        [
          ['Planned', ['c']],
          ['Blocked', ['e']],
        ],
      ],
      [
        'Unassigned',
        [
          ['Planned', ['d']],
          ['No value', ['f']],
        ],
      ],
    ]);
    expect(load.rows[0]?.filter).toEqual({
      propertyId: 'owner',
      condition: 'includes',
      values: ['ada'],
    });
  });

  it('names the statuses held in the status order, "No value" last, each once', () => {
    const load = workloadOf(sixCards(), OWNER, STATUS, NAMES);
    expect(workloadStatuses(load).map((one) => one.key)).toEqual([
      'planned',
      'doing',
      'blocked',
      'done',
      '',
    ]);
    expect(workloadStatuses(workloadOf(sixCards(), OWNER, undefined, NAMES))).toEqual([]);
  });

  it('gives a status part held by a deleted option no filter', () => {
    const load = workloadOf([card('x', { owner: 'ada', status: 'gone' })], OWNER, STATUS, NAMES);
    expect(load.rows[0]?.segments.map((one) => [one.key, one.filter])).toEqual([['', undefined]]);
  });

  it('draws one part per person without a status', () => {
    const load = workloadOf(sixCards(), HELPERS, undefined, NAMES);
    expect(load.rows.map((row) => [row.label, row.segments.length, row.cardIds.length])).toEqual([
      ['Grace', 1, 2],
      ['Linus', 1, 1],
      ['Unassigned', 1, 4],
    ]);
  });
});

describe('the deadlines', () => {
  const done = completionOf(BOARD);
  const horizon = (timeZone: string, nowMs = NOON_SEOUL) =>
    horizonFor(sixCards(), DUE, done, clock(timeZone, nowMs));

  it('puts every open card in one part, the done ones left out (Seoul)', () => {
    const seen = horizon('Asia/Seoul');
    expect(seen.today).toBe('2026-12-16');
    expect(seen.buckets.map((part) => [part.key, part.cardIds])).toEqual([
      ['overdue', ['b']],
      ['today', ['c']],
      ['thisWeek', ['d']],
      ['next30', ['e']],
      ['later', []],
      ['noDate', ['f']],
    ]);
    expect(seen.doneLeftOut).toBe(1);
    const counted = seen.buckets.reduce((sum, part) => sum + part.cardIds.length, 0);
    expect(counted + seen.doneLeftOut).toBe(6);
  });

  it('sees the same moment as another day in UTC and in Los Angeles', () => {
    expect(horizon('UTC').today).toBe('2026-12-16');
    const west = horizon('America/Los_Angeles');
    expect(west.today).toBe('2026-12-15');
    expect(west.buckets.find((part) => part.key === 'today')?.cardIds).toEqual([]);
    expect(west.buckets.find((part) => part.key === 'thisWeek')?.cardIds).toEqual(['c', 'd']);
  });

  it('turns today into overdue at the reader midnight, not at UTC midnight', () => {
    const before = Date.UTC(2026, 11, 16, 14, 59); // 23:59 in Seoul
    const after = Date.UTC(2026, 11, 16, 15, 1); // 00:01 of the 17th in Seoul
    const card16 = [card('x', { due: { from: '2026-12-16' } })];
    const where = (timeZone: string, nowMs: number) =>
      horizonFor(card16, DUE, undefined, clock(timeZone, nowMs)).buckets.find(
        (part) => part.cardIds.length > 0,
      )?.key;
    expect(where('Asia/Seoul', before)).toBe('today');
    expect(where('Asia/Seoul', after)).toBe('overdue');
    expect(where('UTC', after)).toBe('today');
    expect(where('America/Los_Angeles', after)).toBe('today');
  });

  it('reads a due moment as the day it is in the reader zone', () => {
    const late = [card('x', { due: { from: Date.UTC(2026, 11, 16, 20, 0) } })];
    const key = (timeZone: string) =>
      horizonFor(late, DUE, undefined, clock(timeZone)).buckets.find(
        (part) => part.cardIds.length > 0,
      )?.key;
    expect(key('Asia/Seoul')).toBe('thisWeek'); // 05:00 of the 17th
    expect(key('UTC')).toBe('today');
    expect(key('America/Los_Angeles')).toBe('thisWeek'); // noon of the 16th, after today the 15th
  });

  it('ends this week on the last day of the reader week, and the next 30 days on day 30', () => {
    const today = day('2026-12-16');
    const sunday = day('2026-12-20');
    expect(horizonOf(day('2026-12-20'), today, sunday)).toBe('thisWeek');
    expect(horizonOf(day('2026-12-21'), today, sunday)).toBe('next30');
    expect(horizonOf(day('2027-01-15'), today, sunday)).toBe('next30');
    expect(horizonOf(day('2027-01-16'), today, sunday)).toBe('later');
    expect(horizonOf(undefined, today, sunday)).toBe('noDate');
    // A week that starts on Sunday ends on Saturday the 19th.
    const fromSunday = todayAndWeekEnd({ nowMs: NOON_SEOUL, timeZone: 'Asia/Seoul', weekStart: 7 });
    expect(fromSunday.weekEnd).toBe('2026-12-19');
    expect(horizonOf(day('2026-12-20'), today, fromSunday.weekEnd)).toBe('next30');
  });

  it('keeps the done cards where the board has no done', () => {
    const all = horizonFor(sixCards(), DUE, undefined, clock('Asia/Seoul'));
    expect(all.doneLeftOut).toBe(0);
    expect(all.buckets[0]?.cardIds).toEqual(['a', 'b']);
  });
});

describe('narrowing a view', () => {
  const clause = { propertyId: 'status', condition: 'includes' as const, values: ['done'] };

  it('adds to conditions that must all hold, and holds a filter of "any" beside it', () => {
    expect(narrowedFilter({ operation: 'and', filters: [] }, [clause])).toEqual({
      operation: 'and',
      filters: [clause],
    });
    const any = {
      operation: 'or' as const,
      filters: [{ propertyId: 'flag', condition: 'isSet' as const, values: [] }],
    };
    expect(narrowedFilter(any, [clause])).toEqual({ operation: 'and', filters: [any, clause] });
    expect(narrowedFilter({ operation: 'or', filters: [] }, [clause])).toEqual({
      operation: 'and',
      filters: [clause],
    });
  });

  it('does not nest a filter of "any" deeper than the server keeps', () => {
    /** A filter of "any" whose groups nest `depth` deep, the outermost at 0. */
    const nested = (depth: number): FilterGroup =>
      depth === 0
        ? { operation: 'or', filters: [clause] }
        : { operation: 'or', filters: [clause, nested(depth - 1)] };
    const deepest = MAX_FILTER_DEPTH - 1;
    expect(narrowedFilter(nested(deepest), [clause])).toEqual({
      operation: 'and',
      filters: [nested(deepest), clause],
    });
    expect(narrowedFilter(nested(MAX_FILTER_DEPTH), [clause])).toBeUndefined();
    // Conditions that must all hold are added beside the others, no deeper.
    const all: FilterGroup = { operation: 'and', filters: [nested(MAX_FILTER_DEPTH - 1)] };
    expect(narrowedFilter(all, [clause])?.filters).toHaveLength(2);
  });

  it('offers it only where the view shows every card listed already', () => {
    // The board's cards, one of them hidden by a quick filter or the search of the reader.
    const shown = [card('a'), card('b')];
    expect(showsEvery(['a', 'b'], shown)).toBe(true);
    expect(showsEvery([], shown)).toBe(true);
    expect(showsEvery(['a', 'done'], shown)).toBe(false);
  });
});
