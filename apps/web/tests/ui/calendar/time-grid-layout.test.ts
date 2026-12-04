/**
 * Pure time-grid layout, overlap column-packing, DST wall-clock projection,
 * snapping, move/resize math, and label formatting
 * (`features/views/calendar/time-grid-layout.ts` & `time-grid-format.ts`).
 *
 * Runs under three host process time zones (`tools/test-zones.ts`); every case
 * names the reader's IANA time zone explicitly (UTC, Asia/Seoul, America/New_York).
 */
import fc from 'fast-check';
import { describe, expect, it } from 'vitest';

import {
  formatHourLabel,
  formatMinuteLabel,
} from '$lib/features/views/calendar/time-grid-format.ts';
import {
  DEFAULT_DURATION_MS,
  HOUR_HEIGHT_PX,
  blockLabelMinutes,
  buildTimeGridLayout,
  instantAtMinute,
  layAllDay,
  layoutDayBlocks,
  minuteFromOffsetY,
  minutesToPx,
  movedTimeValue,
  nowPosition,
  projectMovedBlock,
  resizedTimeValue,
  slotRangeFromClick,
  slotRangeFromDrag,
  snapMinute,
  type TimedSegmentInput,
} from '$lib/features/views/calendar/time-grid-layout.ts';
import { spansOf } from '$lib/logic/calendar.ts';
import { wallTimeOf } from '$lib/logic/date-entry.ts';
import type { CalendarDate } from '$lib/logic/dates.ts';
import type { Card, PropertyTemplate, PropertyValue } from '$lib/logic/wire.ts';

import { createTestCard } from '../../logic/support/factory.ts';
import { at } from '../../support/zones.ts';

const day = (text: string): CalendarDate => text as CalendarDate;
const DUE: PropertyTemplate = { id: 'due', name: 'Due', type: 'date', options: [] };
const CREATED: PropertyTemplate = { id: 'c', name: 'Created', type: 'createdTime', options: [] };

function cardWith(id: string, value: PropertyValue | undefined): Card {
  const card = createTestCard();
  card.id = id;
  card.title = id;
  card.fields.properties = value === undefined ? {} : { due: value };
  return card;
}

function seg(id: string, startMin: number, endMin: number, order = 0): TimedSegmentInput {
  return {
    id,
    date: day('2026-11-10'),
    startMin,
    endMin,
    startInstant: startMin * 60_000,
    endInstant: endMin * 60_000,
    hasExplicitEnd: true,
    continuesBefore: false,
    continuesAfter: false,
    order,
  };
}

describe('overlap column packing (layoutDayBlocks)', () => {
  it('keeps isolated and back-to-back events (including 15-min blocks) at full width, and packs visually colliding sub-15-min blocks side-by-side', () => {
    const blocks = layoutDayBlocks([
      seg('a', 9 * 60, 10 * 60, 0),
      seg('b', 10 * 60, 11 * 60, 1),
      seg('q1', 12 * 60, 12 * 60 + 15, 2),
      seg('q2', 12 * 60 + 15, 12 * 60 + 30, 3),
      seg('short1', 14 * 60, 14 * 60 + 5, 4),
      seg('short2', 14 * 60 + 5, 14 * 60 + 20, 5),
    ]);
    const byId = new Map(blocks.map((b) => [b.id, b]));
    expect(byId.get('a')).toMatchObject({ column: 0, colSpan: 1, columnCount: 1 });
    expect(byId.get('b')).toMatchObject({ column: 0, colSpan: 1, columnCount: 1 });
    expect(byId.get('q1')).toMatchObject({ column: 0, colSpan: 1, columnCount: 1 });
    expect(byId.get('q2')).toMatchObject({ column: 0, colSpan: 1, columnCount: 1 });
    // Sub-15-min block (`14:00–14:05`) has a 15-min visual minimum (`14:00–14:15`),
    // so `14:05–14:20` splits side-by-side instead of visually overlapping.
    expect(byId.get('short1')).toMatchObject({ column: 0, colSpan: 1, columnCount: 2 });
    expect(byId.get('short2')).toMatchObject({ column: 1, colSpan: 1, columnCount: 2 });
    expect(minutesToPx(60)).toBe(HOUR_HEIGHT_PX);
    expect(minutesToPx(15)).toBe(HOUR_HEIGHT_PX / 4);
  });

  it('splits overlapping events side-by-side and expands into free right columns', () => {
    const blocks = layoutDayBlocks([
      seg('long', 9 * 60, 11 * 60, 0),
      seg('b1', 9 * 60, 10 * 60, 1),
      seg('b2', 9 * 60, 10 * 60, 2),
      seg('after', 10 * 60, 11 * 60, 3),
    ]);
    const byId = new Map(blocks.map((b) => [b.id, b]));
    expect(byId.get('long')).toMatchObject({ column: 0, colSpan: 1, columnCount: 3 });
    expect(byId.get('b1')).toMatchObject({ column: 1, colSpan: 1, columnCount: 3 });
    expect(byId.get('b2')).toMatchObject({ column: 2, colSpan: 1, columnCount: 3 });
    // `after` sits in col 1 and col 2 has no overlap during 10:00–11:00, so it expands to span 2.
    expect(byId.get('after')).toMatchObject({ column: 1, colSpan: 2, columnCount: 3 });
  });

  it('keeps independent overlap clusters isolated from one another', () => {
    const blocks = layoutDayBlocks([
      seg('m1', 9 * 60, 10 * 60, 0),
      seg('m2', 9 * 60 + 30, 10 * 60 + 30, 1),
      seg('solo', 13 * 60, 14 * 60, 2),
    ]);
    const byId = new Map(blocks.map((b) => [b.id, b]));
    expect(byId.get('m1')?.columnCount).toBe(2);
    expect(byId.get('m2')?.columnCount).toBe(2);
    expect(byId.get('solo')).toMatchObject({ column: 0, colSpan: 1, columnCount: 1 });
  });

  it('never places two time-overlapping blocks in the same horizontal column range (property)', () => {
    const eventArb = fc
      .record({
        start: fc.integer({ min: 0, max: 23 * 60 }),
        duration: fc.integer({ min: 15, max: 180 }),
      })
      .map(({ start, duration }) => ({ start, end: Math.min(1440, start + duration) }));

    fc.assert(
      fc.property(fc.array(eventArb, { minLength: 0, maxLength: 20 }), (events) => {
        const inputs = events.map((e, i) => seg(`e${i}`, e.start, e.end, i));
        const placed = layoutDayBlocks(inputs);
        expect(placed).toHaveLength(inputs.length);

        for (const block of placed) {
          expect(block.column).toBeGreaterThanOrEqual(0);
          expect(block.colSpan).toBeGreaterThanOrEqual(1);
          expect(block.column + block.colSpan).toBeLessThanOrEqual(block.columnCount);
        }

        for (let i = 0; i < placed.length; i += 1) {
          for (let j = i + 1; j < placed.length; j += 1) {
            const a = placed[i];
            const b = placed[j];
            if (!a || !b) continue;
            const timeOverlaps = a.startMin < b.endMin && b.startMin < a.endMin;
            if (!timeOverlaps) continue;
            const colDisjoint =
              a.column + a.colSpan <= b.column || b.column + b.colSpan <= a.column;
            expect(colDisjoint).toBe(true);
          }
        }
      }),
      { numRuns: 300 },
    );
  });
});

describe('all-day and timed partitioning (buildTimeGridLayout & layAllDay)', () => {
  const tz = 'Asia/Seoul';
  const days = [day('2026-11-10'), day('2026-11-11'), day('2026-11-12')];

  it('pins Point::Date cards to the all-day strip and defaults Point::Time without `to` to 1 hour', () => {
    const cards = [
      cardWith('allday-multi', { from: '2026-11-09', to: '2026-11-11' }),
      cardWith('timed-1h', { from: at(tz, 2026, 11, 10, 9, 30) }),
      cardWith('timed-range', {
        from: at(tz, 2026, 11, 10, 10, 0),
        to: at(tz, 2026, 11, 10, 12, 15),
      }),
    ];
    const { spans } = spansOf(cards, DUE, tz);
    const layout = buildTimeGridLayout(cards, spans, DUE, days, tz);

    expect(layout.allDay).toEqual([
      {
        id: 'allday-multi',
        lane: 0,
        column: 0,
        length: 2,
        fromBefore: true,
        toAfter: false,
      },
    ]);
    expect(layout.allDayLanes).toBe(1);

    const blocks = layout.byDay.get(day('2026-11-10')) ?? [];
    expect(blocks).toHaveLength(2);
    const byId = new Map(blocks.map((b) => [b.id, b]));
    expect(byId.get('timed-1h')).toMatchObject({
      startMin: 9 * 60 + 30,
      endMin: 10 * 60 + 30,
      hasExplicitEnd: false,
      columnCount: 2,
    });
    expect(byId.get('timed-range')).toMatchObject({
      startMin: 10 * 60,
      endMin: 12 * 60 + 15,
      hasExplicitEnd: true,
      columnCount: 2,
    });
  });

  it('clips overnight timed events cleanly across midnight without phantom slices', () => {
    const cards = [
      cardWith('overnight', {
        from: at(tz, 2026, 11, 10, 22, 0),
        to: at(tz, 2026, 11, 11, 6, 0),
      }),
      cardWith('until-midnight', {
        from: at(tz, 2026, 11, 10, 20, 0),
        to: at(tz, 2026, 11, 11, 0, 0),
      }),
    ];
    const { spans } = spansOf(cards, DUE, tz);
    const layout = buildTimeGridLayout(cards, spans, DUE, days, tz);

    const day1 = new Map((layout.byDay.get(day('2026-11-10')) ?? []).map((b) => [b.id, b]));
    expect(day1.get('overnight')).toMatchObject({
      startMin: 22 * 60,
      endMin: 24 * 60,
      continuesBefore: false,
      continuesAfter: true,
    });
    expect(day1.get('until-midnight')).toMatchObject({
      startMin: 20 * 60,
      endMin: 24 * 60,
      continuesBefore: false,
      continuesAfter: false,
    });

    const day2 = layout.byDay.get(day('2026-11-11')) ?? [];
    expect(day2.map((b) => b.id)).toEqual(['overnight']);
    expect(day2[0]).toMatchObject({
      startMin: 0,
      endMin: 6 * 60,
      continuesBefore: true,
      continuesAfter: false,
    });
  });

  it('places non-writable date properties (createdTime) in the all-day strip', () => {
    const card = cardWith('created-only', undefined);
    card.createdAt = at(tz, 2026, 11, 10, 14, 0);
    const { spans } = spansOf([card], CREATED, tz);
    const layout = buildTimeGridLayout([card], spans, CREATED, days, tz);
    expect(layout.allDay).toHaveLength(1);
    expect(layout.byDay.get(day('2026-11-10'))).toEqual([]);
  });

  it('lays out all-day spans across 1-day, 3-day, and 7-day slices', () => {
    const span = { id: 's1', first: day('2026-11-10'), last: day('2026-11-14') };
    expect(layAllDay([day('2026-11-11')], [span])).toEqual([
      { id: 's1', lane: 0, column: 0, length: 1, fromBefore: true, toAfter: true },
    ]);
    expect(layAllDay([day('2026-11-10'), day('2026-11-11'), day('2026-11-12')], [span])).toEqual([
      { id: 's1', lane: 0, column: 0, length: 3, fromBefore: false, toAfter: true },
    ]);
  });
});

describe('3-TZ (UTC / Asia/Seoul / America/New_York) and DST boundaries', () => {
  it('places the same UTC instant onto each reader zone’s own day and wall-clock minute', () => {
    // 2026-11-09 16:30 UTC -> Seoul: 2026-11-10 01:30, New York (EST, UTC-5): 2026-11-09 11:30
    const instant = Date.UTC(2026, 10, 9, 16, 30);
    const days = [day('2026-11-09'), day('2026-11-10')];

    expect(nowPosition(instant, days, 'UTC')).toEqual({
      dayIndex: 0,
      date: day('2026-11-09'),
      minute: 16 * 60 + 30,
    });
    expect(nowPosition(instant, days, 'Asia/Seoul')).toEqual({
      dayIndex: 1,
      date: day('2026-11-10'),
      minute: 1 * 60 + 30,
    });
    expect(nowPosition(instant, days, 'America/New_York')).toEqual({
      dayIndex: 0,
      date: day('2026-11-09'),
      minute: 11 * 60 + 30,
    });
  });

  it('America/New_York spring-forward (2026-03-08, 23h day): keeps 09:00 EDT aligned to 09:00', () => {
    const ny = 'America/New_York';
    const d = day('2026-03-08');
    const card = cardWith('meeting', {
      from: at(ny, 2026, 3, 8, 9, 0),
      to: at(ny, 2026, 3, 8, 10, 30),
    });
    const { spans } = spansOf([card], DUE, ny);
    const layout = buildTimeGridLayout([card], spans, DUE, [d], ny);
    const block = layout.byDay.get(d)?.[0];
    expect(block).toMatchObject({ startMin: 9 * 60, endMin: 10 * 60 + 30 });

    // Current-time red line at 09:15 EDT lands at 555 min, not 495.
    expect(nowPosition(at(ny, 2026, 3, 8, 9, 15), [d], ny)?.minute).toBe(9 * 60 + 15);

    // Dragging a slot inside the skipped 02:00–02:30 gap always guarantees `to > from`.
    const dragged = slotRangeFromDrag(d, 2 * 60, 2 * 60 + 30, ny);
    expect(dragged.value.from?.instant).toBeDefined();
    expect(dragged.value.to?.instant).toBeGreaterThan(dragged.value.from?.instant ?? 0);

    // Dragging `02:30..03:00` exercises `candidateTo <= from` (`02:30` -> `03:30 EDT`,
    // `03:00` -> `03:00 EDT`) and falls back to `from + 30m` (`03:30..04:00 EDT`).
    const acrossGap = slotRangeFromDrag(d, 2 * 60 + 30, 3 * 60, ny);
    expect(acrossGap.value).toEqual({
      from: { instant: Date.UTC(2026, 2, 8, 7, 30) },
      to: { instant: Date.UTC(2026, 2, 8, 8, 0) },
    });

    // Moving a 1h card from March 7 onto March 8 at 09:00 lands at 09:00–10:00 EDT.
    const moved = movedTimeValue(
      { from: { instant: at(ny, 2026, 3, 7, 9, 0) }, to: { instant: at(ny, 2026, 3, 7, 10, 0) } },
      d,
      9 * 60,
      ny,
    );
    expect(moved).toEqual({
      from: { instant: at(ny, 2026, 3, 8, 9, 0) },
      to: { instant: at(ny, 2026, 3, 8, 10, 0) },
    });
  });

  it('America/New_York fall-back (2026-11-01, 25h day): keeps 09:00 EST aligned, formats repeated 01:30 accurately, and preserves `later` occurrence on resize/move', () => {
    const ny = 'America/New_York';
    const d = day('2026-11-01');
    const morning = cardWith('morning', {
      from: at(ny, 2026, 11, 1, 9, 0),
      to: at(ny, 2026, 11, 1, 10, 0),
    });
    // 01:30 EDT (05:30Z) to 01:30 EST (06:30Z): 60 real minutes with identical wall-clock reading.
    const repeated = cardWith('repeated', {
      from: Date.UTC(2026, 10, 1, 5, 30),
      to: Date.UTC(2026, 10, 1, 6, 30),
    });
    const cards = [morning, repeated];
    const { spans } = spansOf(cards, DUE, ny);
    const layout = buildTimeGridLayout(cards, spans, DUE, [d], ny);
    const byId = new Map((layout.byDay.get(d) ?? []).map((b) => [b.id, b]));

    expect(byId.get('morning')).toMatchObject({ startMin: 9 * 60, endMin: 10 * 60 });
    const repeatedBlock = byId.get('repeated');
    expect(repeatedBlock).toMatchObject({ startMin: 90, endMin: 150 });
    // Visual `endMin` is 150 (60px height), while label minutes stay actual 01:30–01:30.
    expect(repeatedBlock && blockLabelMinutes(repeatedBlock, ny)).toEqual({
      startMin: 90,
      endMin: 90,
    });
    expect(nowPosition(at(ny, 2026, 11, 1, 14, 30), [d], ny)?.minute).toBe(14 * 60 + 30);

    // Resizing `01:00 EST–01:30 EST` (`later`) to `01:45` yields `01:45 EST`, not `01:15 EST`.
    const secondHour = {
      from: { instant: Date.UTC(2026, 10, 1, 6, 0) },
      to: { instant: Date.UTC(2026, 10, 1, 6, 30) },
    };
    expect(resizedTimeValue(secondHour, d, 1 * 60 + 45, ny)).toEqual({
      from: { instant: Date.UTC(2026, 10, 1, 6, 0) },
      to: { instant: Date.UTC(2026, 10, 1, 6, 45) },
    });

    // Resizing `01:00 EST` (no explicit `to`) to `01:45` also preserves `later`.
    expect(
      resizedTimeValue({ from: { instant: Date.UTC(2026, 10, 1, 6, 0) } }, d, 1 * 60 + 45, ny),
    ).toEqual({
      from: { instant: Date.UTC(2026, 10, 1, 6, 0) },
      to: { instant: Date.UTC(2026, 10, 1, 6, 45) },
    });

    // Shrinking `01:00 EST–02:30 EST` (`06:00Z..07:30Z`) into the repeated hour (`01:45`)
    // preserves `later` from `from` -> `01:00 EST–01:45 EST` (`06:00Z..06:45Z`).
    expect(
      resizedTimeValue(
        {
          from: { instant: Date.UTC(2026, 10, 1, 6, 0) },
          to: { instant: Date.UTC(2026, 10, 1, 7, 30) },
        },
        d,
        1 * 60 + 45,
        ny,
      ),
    ).toEqual({
      from: { instant: Date.UTC(2026, 10, 1, 6, 0) },
      to: { instant: Date.UTC(2026, 10, 1, 6, 45) },
    });

    // Resizing duration-padded `01:30 EDT–01:30 EST` (`05:30Z..06:30Z`, visual `90..150`)
    // to `135` shrinks to `01:30 EDT–01:15 EST` (`05:30Z..06:15Z`), not `02:15 EST`.
    expect(
      resizedTimeValue(
        {
          from: { instant: Date.UTC(2026, 10, 1, 5, 30) },
          to: { instant: Date.UTC(2026, 10, 1, 6, 30) },
        },
        d,
        135,
        ny,
      ),
    ).toEqual({
      from: { instant: Date.UTC(2026, 10, 1, 5, 30) },
      to: { instant: Date.UTC(2026, 10, 1, 6, 15) },
    });

    // Moving `01:00 EST–01:30 EST` to `01:15` stays in the second (`EST`) occurrence.
    expect(movedTimeValue(secondHour, d, 1 * 60 + 15, ny)).toEqual({
      from: { instant: Date.UTC(2026, 10, 1, 6, 15) },
      to: { instant: Date.UTC(2026, 10, 1, 6, 45) },
    });
  });
});

describe('snapping, slot creation, move, and resize math', () => {
  const tz = 'Asia/Seoul';
  const d = day('2026-11-10');

  it('snaps coordinates and converts pixel offsets cleanly', () => {
    expect(snapMinute(547, 15)).toBe(540);
    expect(snapMinute(548, 15)).toBe(555);
    expect(snapMinute(-20, 15)).toBe(0);
    expect(snapMinute(1500, 15)).toBe(1440);
    expect(minuteFromOffsetY(480, 1440)).toBe(480);
    expect(minuteFromOffsetY(100, 0)).toBe(0);
  });

  it('creates 1-hour blocks on slot click and 15-min snapped blocks on downward or upward drag', () => {
    const clicked = slotRangeFromClick(d, 10 * 60 + 18, tz);
    expect(clicked.startMin).toBe(10 * 60);
    expect(clicked.endMin).toBe(11 * 60);
    expect(clicked.value).toEqual({
      from: { instant: at(tz, 2026, 11, 10, 10, 0) },
      to: { instant: at(tz, 2026, 11, 10, 11, 0) },
    });

    // Near midnight clamps cleanly to 23:30–24:00.
    const late = slotRangeFromClick(d, 23 * 60 + 50, tz);
    expect(late.startMin).toBe(23 * 60 + 30);
    expect(late.endMin).toBe(24 * 60);
    expect(late.value.to?.instant).toBe(instantAtMinute(d, 1440, tz));

    const down = slotRangeFromDrag(d, 9 * 60 + 5, 10 * 60 + 20, tz);
    expect(down.startMin).toBe(9 * 60);
    expect(down.endMin).toBe(10 * 60 + 30);

    const up = slotRangeFromDrag(d, 11 * 60 + 2, 9 * 60 + 48, tz);
    expect(up.startMin).toBe(9 * 60 + 45);
    expect(up.endMin).toBe(11 * 60 + 15);
  });

  it('moves timed blocks preserving duration and converts all-day values to 1-hour blocks', () => {
    const original = {
      from: { instant: at(tz, 2026, 11, 10, 9, 0) },
      to: { instant: at(tz, 2026, 11, 10, 10, 45) },
    };
    const moved = movedTimeValue(original, day('2026-11-12'), 14 * 60 + 15, tz);
    expect(wallTimeOf(moved.from?.instant ?? 0, tz)).toEqual({
      date: day('2026-11-12'),
      hour: 14,
      minute: 15,
    });
    expect((moved.to?.instant ?? 0) - (moved.from?.instant ?? 0)).toBe(105 * 60_000);

    const fromAllDay = movedTimeValue({ from: { date: d } }, day('2026-11-11'), 13 * 60, tz);
    expect(fromAllDay).toEqual({
      from: { instant: at(tz, 2026, 11, 11, 13, 0) },
      to: { instant: at(tz, 2026, 11, 11, 13, 0) + DEFAULT_DURATION_MS },
    });
  });

  it('resizes timed blocks and enforces the 15-minute minimum duration', () => {
    const value = { from: { instant: at(tz, 2026, 11, 10, 10, 0) } };
    const extended = resizedTimeValue(value, d, 12 * 60 + 30, tz);
    expect(extended).toEqual({
      from: { instant: at(tz, 2026, 11, 10, 10, 0) },
      to: { instant: at(tz, 2026, 11, 10, 12, 30) },
    });

    const tooShort = resizedTimeValue(value, d, 9 * 60, tz);
    expect(tooShort).toEqual({
      from: { instant: at(tz, 2026, 11, 10, 10, 0) },
      to: { instant: at(tz, 2026, 11, 10, 10, 15) },
    });

    // Overnight `Nov 10 22:00 – Nov 11 01:00` resized to `00:00` on `Nov 11` ends at midnight.
    const overnight = {
      from: { instant: at(tz, 2026, 11, 10, 22, 0) },
      to: { instant: at(tz, 2026, 11, 11, 1, 0) },
    };
    expect(resizedTimeValue(overnight, day('2026-11-11'), 0, tz)).toEqual({
      from: { instant: at(tz, 2026, 11, 10, 22, 0) },
      to: { instant: at(tz, 2026, 11, 11, 0, 0) },
    });

    // Short overnight `Nov 10 23:55 – Nov 11 01:00` resized to `00:00` still enforces 15-min min.
    expect(
      resizedTimeValue(
        {
          from: { instant: at(tz, 2026, 11, 10, 23, 55) },
          to: { instant: at(tz, 2026, 11, 11, 1, 0) },
        },
        day('2026-11-11'),
        0,
        tz,
      ),
    ).toEqual({
      from: { instant: at(tz, 2026, 11, 10, 23, 55) },
      to: { instant: at(tz, 2026, 11, 11, 0, 10) },
    });
  });

  it('projects overnight first-segment and continuation-segment drags with full duration and offset preservation', () => {
    const overnight = cardWith('night', {
      from: at(tz, 2026, 11, 10, 22, 0),
      to: at(tz, 2026, 11, 11, 6, 0),
    });
    const days = [day('2026-11-10'), day('2026-11-11'), day('2026-11-12')];
    const { spans } = spansOf([overnight], DUE, tz);
    const layout = buildTimeGridLayout([overnight], spans, DUE, days, tz);
    const firstSeg = layout.byDay.get(day('2026-11-10'))?.[0];
    const contSeg = layout.byDay.get(day('2026-11-11'))?.[0];
    if (!firstSeg || !contSeg) throw new Error('missing overnight segments');

    // Label minutes clip cleanly at midnight on each day.
    expect(blockLabelMinutes(firstSeg, tz)).toEqual({ startMin: 22 * 60, endMin: 24 * 60 });
    expect(blockLabelMinutes(contSeg, tz)).toEqual({ startMin: 0, endMin: 6 * 60 });

    // Dragging the first segment (22:00–24:00 clipped) to Nov 11 10:00 previews full 8h (10:00–18:00).
    expect(projectMovedBlock(firstSeg, 22 * 60 + 30, day('2026-11-11'), 10 * 60 + 30, tz)).toEqual({
      targetDate: day('2026-11-11'),
      targetStartMin: 10 * 60,
      unchanged: false,
      previewDate: day('2026-11-11'),
      previewStartMin: 10 * 60,
      previewEndMin: 18 * 60,
    });

    // Dragging the Nov 11 continuation segment from 02:00 to Nov 12 03:00 (+1d, +1h)
    // shifts the underlying start to Nov 11 23:00 and previews 00:00–07:00 on Nov 12.
    expect(projectMovedBlock(contSeg, 2 * 60, day('2026-11-12'), 3 * 60, tz)).toEqual({
      targetDate: day('2026-11-11'),
      targetStartMin: 23 * 60,
      unchanged: false,
      previewDate: day('2026-11-12'),
      previewStartMin: 0,
      previewEndMin: 7 * 60,
    });

    // Dropping the continuation segment back where grabbed is a no-op (`unchanged: true`).
    expect(projectMovedBlock(contSeg, 2 * 60, day('2026-11-11'), 2 * 60, tz)).toMatchObject({
      targetDate: day('2026-11-10'),
      targetStartMin: 22 * 60,
      unchanged: true,
    });
  });

  it('formats hour and minute labels deterministically under h23 and h12', () => {
    expect(formatHourLabel(8, 'en-US', 'h23')).toBe('08:00');
    expect(formatHourLabel(0, 'en-US', 'h23')).toBe('00:00');
    expect(formatMinuteLabel(1440, 'en-US', 'h23')).toBe('24:00');
    expect(formatMinuteLabel(9 * 60 + 30, 'en-US', 'h23')).toBe('09:30');
    expect(formatHourLabel(8, 'en-US', 'h12')).toMatch(/8\s*AM/);
    expect(formatMinuteLabel(14 * 60 + 15, 'en-US', 'h12')).toMatch(/2:15\s*PM/);
  });
});
