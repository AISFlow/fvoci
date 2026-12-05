/**
 * UI component and undo-group integration tests for Gantt dependency violation
 * warnings, Auto-shift cascading with single-step undo/redo, permission guards,
 * partial-failure rollback, and Milestone (`◆`) diamond rendering across locales
 * and time zones.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import ArrowControls from '$lib/features/views/gantt/ArrowControls.svelte';
import Arrows from '$lib/features/views/gantt/Arrows.svelte';
import { BarDrag } from '$lib/features/views/gantt/bar-drag.svelte.ts';
import BarRow from '$lib/features/views/gantt/BarRow.svelte';
import type { ArrowLine, CardLine } from '$lib/features/views/gantt/chart.svelte.ts';
import { planAutoShiftWrites } from '$lib/features/views/gantt/date-change.svelte.ts';
import Toolbar from '$lib/features/views/gantt/Toolbar.svelte';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import type { CalendarDate } from '$lib/logic/dates.ts';
import { axisOf, MILESTONE_HALF_DIAGONAL } from '$lib/logic/gantt.ts';
import { UndoManager } from '$lib/logic/undo.ts';
import {
  cardProperty,
  createCard,
  relationLink,
  setCardProperty,
  type Card,
  type PropertyTemplate,
  type PropertyValue,
} from '$lib/logic/wire.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

import { mountDateChange, ReactiveGate } from './date-change-host.svelte.ts';

const cleanups: (() => void)[] = [];

afterEach(async () => {
  while (cleanups.length > 0) cleanups.pop()?.();
  cleanup();
  await setLocale('en', { reload: false });
});

const DUE: PropertyTemplate = { id: 'due', name: 'Due', type: 'date', options: [] };
const DUE_ALT: PropertyTemplate = { id: 'due2', name: 'Due 2', type: 'date', options: [] };
const CREATED: PropertyTemplate = { id: 'made', name: 'Made', type: 'createdTime', options: [] };
const AFTER: PropertyTemplate = { id: 'after', name: 'After', type: 'relation', options: [] };

function makeArrowLine(overrides: Partial<ArrowLine> = {}): ArrowLine {
  return {
    key: 'a\u0000b',
    from: 'a',
    to: 'b',
    kind: 'fs',
    lagDays: 0,
    late: false,
    loop: false,
    path: 'M2 0.5L4 1.5',
    head: 'M4 1.5L3.6 1.36L3.6 1.64Z',
    hitPath: 'M2.5 0.5L3.5 1.5',
    labelX: 3,
    labelY: 1,
    badge: '',
    label: 'Alpha to Beta, Finish to start. Out of order.',
    fromTitle: 'Alpha',
    toTitle: 'Beta',
    ...overrides,
  };
}

function makeCardLine(overrides: Partial<CardLine> = {}): CardLine {
  return {
    kind: 'card',
    id: 'm1',
    bar: { x: 4.5, width: 0.75, fromBefore: false, toAfter: false },
    title: 'Launch Milestone',
    number: 12,
    name: 'number 12, Launch Milestone, November 12',
    late: false,
    loop: false,
    milestone: true,
    level: 0,
    hasChildren: false,
    collapsed: false,
    showIndent: false,
    ...overrides,
  };
}

describe('Gantt violated dependency visual warnings', () => {
  it('marks violated arrows and badges with destructive color, dashed styling, warning icon, and hoverable read-only tooltips', () => {
    const arrows: ArrowLine[] = [
      makeArrowLine({ key: 'a\u0000b', from: 'a', to: 'b', kind: 'fs', lagDays: 0, late: true }),
      makeArrowLine({
        key: 'b\u0000c',
        from: 'b',
        to: 'c',
        kind: 'ss',
        lagDays: 2,
        badge: 'SS +2d',
        late: true,
        loop: true,
        label: 'Beta to Gamma, Start to start, +2 days lag. Out of order. On a loop.',
      }),
    ];

    const { container, unmount } = render(Arrows, {
      props: { arrows, width: 20, rows: 4 },
    });
    const drawn = container.querySelectorAll('[data-arrow][data-violated]');
    expect(drawn).toHaveLength(2);
    expect(drawn[0]?.getAttribute('class')).toContain('text-destructive');
    expect(drawn[0]?.querySelector('path')?.getAttribute('stroke-dasharray')).toBe('6 4');
    expect(drawn[1]?.querySelector('path')?.getAttribute('stroke-dasharray')).toBe('6 4.5 0.1 4.5');
    unmount();

    // Editable triggers: even plain FS 0 shows warning badge + icon; late && loop shows BOTH icons
    const editableView = render(ArrowControls, {
      props: { arrows, width: 20, rows: 4, editable: true, scroller: undefined },
    });
    const triggers = editableView.container.querySelectorAll('[data-arrow-trigger][data-violated]');
    expect(triggers).toHaveLength(2);
    expect(triggers[0]?.className).toContain('text-destructive');
    expect(triggers[0]?.className).toContain('border-dashed');
    expect(triggers[0]?.querySelector('[data-arrow-icon="late"]')).not.toBeNull();
    expect(triggers[0]?.querySelector('[data-arrow-icon="loop"]')).toBeNull();
    expect(triggers[1]?.querySelector('[data-arrow-icon="late"]')).not.toBeNull();
    expect(triggers[1]?.querySelector('[data-arrow-icon="loop"]')).not.toBeNull();
    expect((triggers[0]?.textContent ?? '').trim()).toBe('FS');
    expect((triggers[1]?.textContent ?? '').trim()).toBe('SS +2d');
    expect(triggers[1]?.getAttribute('aria-label')).toContain('Out of order.');
    editableView.unmount();

    // Read-only badges: hoverable (`pointer-events-auto`) with title tooltip and both late+loop icons
    const readOnlyView = render(ArrowControls, {
      props: { arrows, width: 20, rows: 4, editable: false, scroller: undefined },
    });
    const badges = readOnlyView.container.querySelectorAll('[data-arrow-badge][data-violated]');
    expect(badges).toHaveLength(2);
    expect(badges[0]?.className).toContain('pointer-events-auto');
    expect(badges[0]?.className).not.toContain('pointer-events-none');
    expect(badges[0]?.getAttribute('title')).toBe(arrows[0]?.label);
    expect(badges[0]?.querySelector('[data-arrow-icon="late"]')).not.toBeNull();
    expect(badges[1]?.querySelector('[data-arrow-icon="late"]')).not.toBeNull();
    expect(badges[1]?.querySelector('[data-arrow-icon="loop"]')).not.toBeNull();
    expect(badges[1]?.getAttribute('aria-label')).toBe(arrows[1]?.label);
  });
});

describe('Gantt Toolbar Auto-shift toggle', () => {
  it('renders only when writable AND related, in English and Korean', async () => {
    const onAutoShift = vi.fn();
    const baseProps = {
      ontoday: vi.fn(),
      related: true,
      late: 0,
      onlate: vi.fn(),
      loops: 0,
      onloop: vi.fn(),
      zoom: 'week' as const,
      onzoom: vi.fn(),
      undated: 2,
      undatedOpen: false,
      onundated: vi.fn(),
      undatedCard: undefined,
    };

    const readOnly = render(Toolbar, { props: { ...baseProps, writable: false, onAutoShift } });
    expect(readOnly.queryByTestId('gantt-autoshift')).toBeNull();
    readOnly.unmount();

    const unrelated = render(Toolbar, {
      props: { ...baseProps, writable: true, related: false, onAutoShift },
    });
    expect(unrelated.queryByTestId('gantt-autoshift')).toBeNull();
    unrelated.unmount();

    const editable = render(Toolbar, {
      props: { ...baseProps, writable: true, related: true, autoShift: false, onAutoShift },
    });
    const button = screen.getByTestId('gantt-autoshift');
    expect(button).toHaveAttribute('aria-pressed', 'false');
    expect(button).toHaveTextContent('Auto-shift');
    await fireEvent.click(button);
    expect(onAutoShift).toHaveBeenCalledExactlyOnceWith(true);
    editable.unmount();

    await setLocale('ko', { reload: false });
    render(Toolbar, {
      props: { ...baseProps, writable: true, related: true, autoShift: true, onAutoShift },
    });
    const koButton = screen.getByTestId('gantt-autoshift');
    expect(koButton).toHaveAttribute('aria-pressed', 'true');
    expect(koButton).toHaveTextContent('연쇄 이동');
  });
});

describe('Gantt Auto-shift cascade, permission guards, rollback, and UndoManager', () => {
  interface UndoBoardOptions {
    timeZone?: string;
    canEdit?: boolean;
    gate?: ReactiveGate;
    shouldFail?: (cardId: string, value: PropertyValue | undefined) => boolean;
    beforeWrite?: (cardId: string, value: PropertyValue | undefined) => Promise<void> | undefined;
  }

  function buildUndoBoard(cards: Card[], options: UndoBoardOptions = {}) {
    const timeZone = options.timeZone ?? 'Asia/Seoul';
    const undo = new UndoManager();
    const writes: { cardId: string; propertyId: string; value: PropertyValue | undefined }[] = [];
    const store = {
      cards,
      get canEdit(): boolean {
        return options.gate ? options.gate.canEdit : (options.canEdit ?? true);
      },
      get realCards() {
        return store.cards;
      },
      workspace: {
        regional: { timeZone, weekStart: 7 as const },
        locale: 'en',
        undo,
      },
      card(id: string | undefined) {
        return store.cards.find((c) => c.id === id);
      },
      inOneStep<T>(gesture: (groupId: string) => Promise<T>): Promise<T> {
        return undo.group(gesture);
      },
      async setCardProperty(
        cardId: string,
        propertyId: string,
        value: PropertyValue | undefined,
        groupId?: string,
      ): Promise<void> {
        writes.push({ cardId, propertyId, value });
        const current = store.card(cardId);
        if (!current) return;
        const previous = cardProperty(current, propertyId);
        try {
          await undo.perform(
            async () => {
              await options.beforeWrite?.(cardId, value);
              if (options.shouldFail?.(cardId, value)) throw new Error(`refused ${cardId}`);
              store.cards = store.cards.map((c) =>
                c.id === cardId
                  ? {
                      ...c,
                      fields: {
                        ...c.fields,
                        properties:
                          value === undefined
                            ? Object.fromEntries(
                                Object.entries(c.fields.properties).filter(
                                  ([k]) => k !== propertyId,
                                ),
                              )
                            : { ...c.fields.properties, [propertyId]: value },
                      },
                    }
                  : c,
              );
            },
            async () => {
              store.cards = store.cards.map((c) =>
                c.id === cardId
                  ? {
                      ...c,
                      fields: {
                        ...c.fields,
                        properties:
                          previous === undefined
                            ? Object.fromEntries(
                                Object.entries(c.fields.properties).filter(
                                  ([k]) => k !== propertyId,
                                ),
                              )
                            : { ...c.fields.properties, [propertyId]: previous },
                      },
                    }
                  : c,
              );
            },
            'changeProperty',
            groupId,
          );
        } catch {
          // Matches `performBoardAction`: backend refusals are reported and swallowed after rollback.
        }
      },
    };
    return {
      board: store as unknown as BoardStore,
      undo,
      store,
      writes,
      dueOf: (id: string): PropertyValue | undefined => {
        const found = store.card(id);
        return found ? cardProperty(found, DUE.id) : undefined;
      },
    };
  }

  function datedCard(
    id: string,
    due: PropertyValue,
    links: ReturnType<typeof relationLink>[] = [],
  ): Card {
    const c = createCard();
    c.id = id;
    setCardProperty(c, DUE.id, due);
    if (links.length > 0) setCardProperty(c, AFTER.id, links);
    return c;
  }

  function createDateChange(
    board: BoardStore,
    template: () => PropertyTemplate | undefined = () => DUE,
    dependency: () => PropertyTemplate | undefined = () => AFTER,
  ) {
    const axis = axisOf({
      zoom: 'week',
      weekStart: 7,
      today: '2026-11-10' as CalendarDate,
      spans: [],
    });
    const mounted = mountDateChange({
      board: () => board,
      template,
      dependency,
      scroller: () => undefined,
      axis: () => axis,
      rem: () => 16,
      daysRoom: () => 800,
      showDay: () => undefined,
      closeUndated: () => undefined,
      undatedButton: () => null,
    });
    cleanups.push(mounted.destroy);
    return mounted.dateChange;
  }

  it('cascades topological date shifts across FS/SS/FF/SF with single-step undo and redo', async () => {
    for (const tz of ['Asia/Seoul', 'UTC', 'America/Los_Angeles']) {
      const a = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
      const b = datedCard('b', { from: '2026-11-13', to: '2026-11-16' }, [
        relationLink('a', 'fs', 1),
      ]);
      const c = datedCard('c', { from: '2026-11-15' }, [relationLink('b', 'ss', 2)]);
      const d = datedCard('d', { from: '2026-11-14', to: '2026-11-16' }, [
        relationLink('c', 'ff', 0),
      ]);
      const e = datedCard('e', { from: '2026-11-17', to: '2026-11-18' }, [
        relationLink('d', 'sf', 4),
      ]);

      const { board, undo, store } = buildUndoBoard([a, b, c, d, e], { timeZone: tz });
      const dueOf = (id: string): PropertyValue | undefined => {
        const found = store.card(id);
        return found ? cardProperty(found, DUE.id) : undefined;
      };
      const dateChange = createDateChange(board);

      // Default off: only `a` moves
      dateChange.drop('a', 'move', {
        first: '2026-11-11' as CalendarDate,
        last: '2026-11-13' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(dateChange.writing).toBe(0);
      });
      expect(dueOf('a')).toEqual({ from: '2026-11-11', to: '2026-11-13' });
      expect(dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-16' });
      await undo.undo();

      // Enable Auto-shift and delay `a` to Nov 15..17 (+5 days):
      // b (FS +1) -> Nov 18..21 (duration 3 days preserved)
      // c (SS +2) -> Nov 20 (milestone preserved)
      // d (FF 0)  -> Nov 18..20 (duration 2 days preserved)
      // e (SF +4) -> must end >= Nov 18 + 4 = Nov 22 -> Nov 21..22 (duration 1 day preserved)
      dateChange.setAutoShift(true);
      dateChange.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(dateChange.writing).toBe(0);
      });

      expect(dueOf('a'), tz).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(dueOf('b'), tz).toEqual({ from: '2026-11-18', to: '2026-11-21' });
      expect(dueOf('c'), tz).toEqual({ from: '2026-11-20' });
      expect(dueOf('d'), tz).toEqual({ from: '2026-11-18', to: '2026-11-20' });
      expect(dueOf('e'), tz).toEqual({ from: '2026-11-21', to: '2026-11-22' });
      expect(dateChange.status).toBe('Auto-shifted 4 dependent cards.');

      // Single undo restores all 5 cards at once
      await undo.undo();
      expect(dueOf('a'), tz).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(dueOf('b'), tz).toEqual({ from: '2026-11-13', to: '2026-11-16' });
      expect(dueOf('c'), tz).toEqual({ from: '2026-11-15' });
      expect(dueOf('d'), tz).toEqual({ from: '2026-11-14', to: '2026-11-16' });
      expect(dueOf('e'), tz).toEqual({ from: '2026-11-17', to: '2026-11-18' });

      // Single redo re-applies all 5 cards at once
      await undo.redo();
      expect(dueOf('a'), tz).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(dueOf('b'), tz).toEqual({ from: '2026-11-18', to: '2026-11-21' });
      expect(dueOf('c'), tz).toEqual({ from: '2026-11-20' });
      expect(dueOf('d'), tz).toEqual({ from: '2026-11-18', to: '2026-11-20' });
      expect(dueOf('e'), tz).toEqual({ from: '2026-11-21', to: '2026-11-22' });
    }
  });

  it('uses singular wording when 1 card shifts and honors pickerBoard DayPicker auto-shift + redo', async () => {
    const a = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
    const b = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
      relationLink('a', 'fs', 0),
    ]);
    const { board, undo, dueOf } = buildUndoBoard([a, b], { timeZone: 'Asia/Seoul' });
    const dateChange = createDateChange(board);
    dateChange.setAutoShift(true);

    // DayPicker writes through `pickerBoard.setCardProperty`
    await dateChange.pickerBoard.setCardProperty('a', DUE.id, {
      from: '2026-11-14',
      to: '2026-11-16',
    });
    expect(dueOf('a')).toEqual({
      from: '2026-11-14',
      to: '2026-11-16',
    });
    expect(dueOf('b')).toEqual({
      from: '2026-11-16',
      to: '2026-11-17',
    });
    expect(dateChange.status).toBe('Auto-shifted 1 dependent card.');

    await undo.undo();
    expect(dueOf('a')).toEqual({
      from: '2026-11-10',
      to: '2026-11-12',
    });
    expect(dueOf('b')).toEqual({
      from: '2026-11-13',
      to: '2026-11-14',
    });

    await undo.redo();
    expect(dueOf('a')).toEqual({
      from: '2026-11-14',
      to: '2026-11-16',
    });
    expect(dueOf('b')).toEqual({
      from: '2026-11-16',
      to: '2026-11-17',
    });

    await setLocale('ko', { reload: false });
    await dateChange.pickerBoard.setCardProperty('a', DUE.id, {
      from: '2026-11-18',
      to: '2026-11-20',
    });
    expect(dateChange.status).toBe('연쇄 이동으로 후행 카드 1개의 일정을 함께 미뤘습니다.');
  });

  it('preserves successor timestamp wall-clock time across spring-forward and fall-back DST transitions', async () => {
    // US Eastern (America/New_York): DST springs forward 2026-03-08, falls back 2026-11-01
    const springA = datedCard('a', { from: '2026-03-06' });
    // 2026-03-07 09:30 EST (UTC-5) = 14:30Z
    const springB = datedCard('b', { from: Date.UTC(2026, 2, 7, 14, 30) }, [
      relationLink('a', 'fs', 1),
    ]);
    const spring = buildUndoBoard([springA, springB], { timeZone: 'America/New_York' });
    const springDc = createDateChange(spring.board);
    springDc.setAutoShift(true);
    springDc.drop('a', 'move', {
      first: '2026-03-08' as CalendarDate,
      last: '2026-03-08' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(springDc.writing).toBe(0);
    });
    // 2026-03-09 09:30 EDT (UTC-4) = 13:30Z
    expect(spring.dueOf('b')).toEqual({
      from: Date.UTC(2026, 2, 9, 13, 30),
    });

    const fallA = datedCard('a', { from: '2026-10-30' });
    // 2026-10-31 09:30 EDT (UTC-4) = 13:30Z
    const fallB = datedCard('b', { from: Date.UTC(2026, 9, 31, 13, 30) }, [
      relationLink('a', 'fs', 1),
    ]);
    const fall = buildUndoBoard([fallA, fallB], { timeZone: 'America/New_York' });
    const fallDc = createDateChange(fall.board);
    fallDc.setAutoShift(true);
    fallDc.drop('a', 'move', {
      first: '2026-11-01' as CalendarDate,
      last: '2026-11-01' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(fallDc.writing).toBe(0);
    });
    // 2026-11-02 09:30 EST (UTC-5) = 14:30Z
    expect(fall.dueOf('b')).toEqual({
      from: Date.UTC(2026, 10, 2, 14, 30),
    });
  });

  it('refuses writes when !board.canEdit or template is createdTime, and reconciles open DayPicker', async () => {
    const a = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
    const b = datedCard('b', { from: '2026-11-12' }, [relationLink('a', 'fs', 0)]);

    // `planAutoShiftWrites` rejects non-writable `createdTime`
    expect(
      planAutoShiftWrites([a, b], CREATED, AFTER.id, a, { from: '2026-11-15' }, 'UTC'),
    ).toEqual({ writes: [], cycleDetected: false });

    // `canEdit: false` blocks drop, pickerBoard (autoShift false AND true), and change()
    const readOnly = buildUndoBoard([a, b], { canEdit: false });
    const roDc = createDateChange(readOnly.board);
    roDc.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await roDc.pickerBoard.setCardProperty('a', DUE.id, { from: '2026-11-15' });
    roDc.setAutoShift(true);
    await roDc.pickerBoard.setCardProperty('a', DUE.id, { from: '2026-11-15' });
    await roDc.change('a');
    expect(readOnly.writes).toEqual([]);
    expect(roDc.open).toBe(false);
    expect(roDc.cardId).toBeUndefined();

    // `createdTime` blocks drop, pickerBoard (autoShift false AND true), and change()
    const createdOnly = buildUndoBoard([a, b], { canEdit: true });
    const ctDc = createDateChange(createdOnly.board, () => CREATED);
    ctDc.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await ctDc.pickerBoard.setCardProperty('a', CREATED.id, { from: '2026-11-15' });
    ctDc.setAutoShift(true);
    await ctDc.pickerBoard.setCardProperty('a', CREATED.id, { from: '2026-11-15' });
    await ctDc.change('a');
    expect(createdOnly.writes).toEqual([]);
    expect(ctDc.open).toBe(false);

    // Reconciliation `$effect`: flipping `canEdit` or switching `template` to `createdTime` closes open DayPicker
    const gate = new ReactiveGate(true, DUE);
    const live = buildUndoBoard([a, b], { gate });
    const liveDc = createDateChange(live.board, () => gate.template);
    await liveDc.change('a');
    expect(liveDc.open).toBe(true);
    expect(liveDc.cardId).toBe('a');
    gate.setCanEdit(false);
    expect(liveDc.open).toBe(false);
    expect(liveDc.cardId).toBeUndefined();

    gate.setCanEdit(true);
    await liveDc.change('a');
    expect(liveDc.open).toBe(true);
    gate.setTemplate(CREATED);
    expect(liveDc.open).toBe(false);
    expect(liveDc.cardId).toBeUndefined();

    // Mismatched pinned `expectedTemplateId` is ignored on `drop`
    gate.setTemplate(DUE_ALT);
    liveDc.drop(
      'a',
      'move',
      { first: '2026-11-15' as CalendarDate, last: '2026-11-17' as CalendarDate },
      DUE.id,
    );
    expect(live.writes).toEqual([]);
  });

  it('pins templateId at BarDrag start and cancels drop if templateId or enabled changes mid-drag', () => {
    const axis = axisOf({
      zoom: 'week',
      weekStart: 7,
      today: '2026-11-10' as CalendarDate,
      spans: [{ first: '2026-11-10' as CalendarDate, last: '2026-11-12' as CalendarDate }],
    });
    const scroller = document.createElement('div');
    scroller.setPointerCapture = () => undefined;
    scroller.hasPointerCapture = () => false;
    scroller.releasePointerCapture = () => undefined;
    const row = document.createElement('div');
    row.dataset.row = 'a';
    const barEl = document.createElement('button');
    barEl.dataset.bar = 'a';
    row.appendChild(barEl);
    scroller.appendChild(row);
    document.body.appendChild(scroller);
    cleanups.push(() => {
      scroller.remove();
    });
    vi.spyOn(scroller, 'getBoundingClientRect').mockReturnValue({
      left: 0,
      top: 0,
      right: 800,
      bottom: 400,
      width: 800,
      height: 400,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });
    vi.spyOn(barEl, 'getBoundingClientRect').mockReturnValue({
      left: 100,
      top: 10,
      right: 136,
      bottom: 34,
      width: 36,
      height: 24,
      x: 100,
      y: 10,
      toJSON: () => ({}),
    });

    let activeTemplate = DUE.id;
    let enabled = true;
    const ondrop = vi.fn();
    const drag = new BarDrag({
      axis: () => axis,
      days: () => ({ first: '2026-11-10' as CalendarDate, last: '2026-11-12' as CalendarDate }),
      enabled: () => enabled,
      templateId: () => activeTemplate,
      scroller: () => scroller,
      titles: () => 0,
      room: () => 800,
      rem: () => 16,
      ondrop,
    });
    const detach = drag.attach(scroller);
    cleanups.push(detach);

    const pointer = (type: string, clientX: number, target: EventTarget) => {
      const event = new MouseEvent(type, { bubbles: true, button: 0, clientX, clientY: 20 });
      Object.defineProperty(event, 'pointerId', { value: 1 });
      Object.defineProperty(event, 'pointerType', { value: 'mouse' });
      Object.defineProperty(event, 'isPrimary', { value: true });
      target.dispatchEvent(event);
    };

    // Switch dateProperty mid-drag: drop must NOT fire
    pointer('pointerdown', 110, barEl);
    pointer('pointermove', 134, window);
    expect(drag.preview).toBeDefined();
    activeTemplate = DUE_ALT.id;
    pointer('pointerup', 158, window);
    expect(ondrop).not.toHaveBeenCalled();
    expect(drag.preview).toBeUndefined();

    // Flip enabled -> false mid-drag: drop must NOT fire
    pointer('pointerdown', 110, barEl);
    pointer('pointermove', 134, window);
    expect(drag.preview).toBeDefined();
    enabled = false;
    pointer('pointerup', 158, window);
    expect(ondrop).not.toHaveBeenCalled();
    expect(drag.preview).toBeUndefined();

    // Stable drag passes the pinned templateId to ondrop
    enabled = true;
    pointer('pointerdown', 110, barEl);
    pointer('pointermove', 146, window);
    pointer('pointerup', 146, window);
    expect(ondrop).toHaveBeenCalledOnce();
    expect(ondrop.mock.calls[0]?.[3]).toBe(DUE_ALT.id);
  });

  it('does not propagate unencodable year-9999 timestamp moves to downstream successors', () => {
    // In America/Los_Angeles (UTC-8), 9999-12-30 20:00 PST is 9999-12-31T04:00:00Z.
    // Shifting by +1 day to 9999-12-31 20:00 PST overflows year 9999 in UTC and cannot be encoded.
    const a = datedCard('a', { from: '9999-12-29' });
    const b = datedCard('b', { from: Date.UTC(9999, 11, 31, 4, 0) }, [relationLink('a', 'fs', 1)]);
    const c = datedCard('c', { from: '9999-12-30' }, [relationLink('b', 'fs', 0)]);

    const plan = planAutoShiftWrites(
      [a, b, c],
      DUE,
      AFTER.id,
      a,
      { from: '9999-12-30' },
      'America/Los_Angeles',
    );
    expect(plan).toEqual({ writes: [], cycleDetected: false });
  });

  it('prevents partial-failure drift when root or a successor write fails, with clean Undo/Redo', async () => {
    // Case 1: root fails -> successors are never even written, undo stack stays empty
    const a1 = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
    const b1 = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
      relationLink('a', 'fs', 0),
    ]);
    const rootFail = buildUndoBoard([a1, b1], {
      shouldFail: (id) => id === 'a',
    });
    const dc1 = createDateChange(rootFail.board);
    dc1.setAutoShift(true);
    dc1.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(dc1.writing).toBe(0);
    });
    expect(rootFail.writes.map((w) => w.cardId)).toEqual(['a']);
    expect(rootFail.dueOf('a')).toEqual({
      from: '2026-11-10',
      to: '2026-11-12',
    });
    expect(rootFail.dueOf('b')).toEqual({
      from: '2026-11-13',
      to: '2026-11-14',
    });
    expect(dc1.status).toBe('');
    expect(rootFail.undo.canUndo).toBe(false);

    // Case 2: root and `b` succeed, `c` fails -> `a` and `b` roll back cleanly; undo/redo stay consistent
    const a2 = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
    const b2 = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
      relationLink('a', 'fs', 0),
    ]);
    const c2 = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
      relationLink('b', 'fs', 0),
    ]);
    const partial = buildUndoBoard([a2, b2, c2], {
      shouldFail: (id, value) => id === 'c' && value !== undefined,
    });
    const dc2 = createDateChange(partial.board);
    dc2.setAutoShift(true);
    dc2.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(dc2.writing).toBe(0);
    });
    expect(partial.dueOf('a')).toEqual({
      from: '2026-11-10',
      to: '2026-11-12',
    });
    expect(partial.dueOf('b')).toEqual({
      from: '2026-11-13',
      to: '2026-11-14',
    });
    expect(partial.dueOf('c')).toEqual({
      from: '2026-11-14',
      to: '2026-11-15',
    });
    expect(dc2.status).toBe('');
    expect(partial.undo.canUndo).toBe(false);
    expect(partial.undo.canRedo).toBe(false);

    // Undo and Redo must NEVER resurrect a half-shifted state
    await partial.undo.undo();
    expect(partial.dueOf('a')).toEqual({
      from: '2026-11-10',
      to: '2026-11-12',
    });
    expect(partial.dueOf('b')).toEqual({
      from: '2026-11-13',
      to: '2026-11-14',
    });
    await partial.undo.redo();
    expect(partial.dueOf('a')).toEqual({
      from: '2026-11-10',
      to: '2026-11-12',
    });
    expect(partial.dueOf('b')).toEqual({
      from: '2026-11-13',
      to: '2026-11-14',
    });
  });

  it('invalidates stale rollback on concurrent drag or remote WebSocket update and leaves no aborted UndoManager step', async () => {
    function deferredGate() {
      let resolve!: () => void;
      const promise = new Promise<void>((res) => {
        resolve = res;
      });
      return { promise, resolve };
    }

    // 1. Prior user edit + remote WebSocket update arriving on `b` before `c` fails:
    //    `a` rolls back, remote WS value on `b` stays intact, and prior undo entry stays on top.
    const priorCard = datedCard('p', { from: '2026-11-01' });
    const a1 = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
    const b1 = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
      relationLink('a', 'fs', 0),
    ]);
    const c1 = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
      relationLink('b', 'fs', 0),
    ]);
    const c1Gate = deferredGate();
    const c1Started = deferredGate();
    const wsBoard = buildUndoBoard([priorCard, a1, b1, c1], {
      beforeWrite: (id) => {
        if (id === 'c') {
          c1Started.resolve();
          return c1Gate.promise;
        }
        return undefined;
      },
      shouldFail: (id, value) => id === 'c' && value !== undefined,
    });
    const wsDc = createDateChange(wsBoard.board);

    // Record a real user edit before the aborted auto-shift gesture.
    wsDc.drop('p', 'move', {
      first: '2026-11-03' as CalendarDate,
      last: '2026-11-03' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(wsDc.writing).toBe(0);
    });
    expect(wsBoard.dueOf('p')).toEqual({ from: '2026-11-03' });
    expect(wsBoard.undo.canUndo).toBe(true);

    wsDc.setAutoShift(true);
    wsDc.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await c1Started.promise;

    // Simulate a remote WebSocket update arriving for `b` while `c` is still in flight.
    wsBoard.store.cards = wsBoard.store.cards.map((card) =>
      card.id === 'b'
        ? {
            ...card,
            updatedAt: card.updatedAt + 50,
            fields: {
              ...card.fields,
              properties: { ...card.fields.properties, [DUE.id]: { from: '2026-11-28' } },
            },
          }
        : card,
    );
    c1Gate.resolve();
    await vi.waitFor(() => {
      expect(wsDc.writing).toBe(0);
    });

    // `a` rolled back to Nov 10..12, `b` preserved remote WS Nov 28, and a single undo reverts `p`!
    expect(wsBoard.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
    expect(wsBoard.dueOf('b')).toEqual({ from: '2026-11-28' });
    expect(wsBoard.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
    await wsBoard.undo.undo();
    expect(wsBoard.dueOf('p')).toEqual({ from: '2026-11-01' });
    expect(wsBoard.dueOf('b')).toEqual({ from: '2026-11-28' });
    expect(wsBoard.undo.canUndo).toBe(false);

    // 2. Concurrent second drag arriving before Drag 1's failing `c` settles:
    //    Drag 1's rollback must NOT overwrite Drag 2's state or status.
    const a2 = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
    const b2 = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
      relationLink('a', 'fs', 0),
    ]);
    const c2 = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
      relationLink('b', 'fs', 0),
    ]);
    const drag1CGate = deferredGate();
    const drag1CStarted = deferredGate();
    let cCalls = 0;
    const raceBoard = buildUndoBoard([a2, b2, c2], {
      beforeWrite: (id) => {
        if (id === 'c') {
          cCalls += 1;
          if (cCalls === 1) {
            drag1CStarted.resolve();
            return drag1CGate.promise;
          }
        }
        return undefined;
      },
      shouldFail: (id, value) =>
        id === 'c' && typeof value === 'object' && 'from' in value && value.from === '2026-11-18',
    });
    const raceDc = createDateChange(raceBoard.board);
    raceDc.setAutoShift(true);

    // Drag 1: move `a` to Nov 15..17 (`c` will stall and fail)
    raceDc.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await drag1CStarted.promise;

    // Drag 2: user immediately drags `a` further to Nov 22..24 (succeeds!)
    raceDc.drop('a', 'move', {
      first: '2026-11-22' as CalendarDate,
      last: '2026-11-24' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(raceBoard.dueOf('c')).toEqual({ from: '2026-11-25', to: '2026-11-26' });
    });

    // Now Drag 1's `c` fails late: must NOT roll back `a`, `b`, `c` or clear Drag 2's status!
    drag1CGate.resolve();
    await vi.waitFor(() => {
      expect(raceDc.writing).toBe(0);
    });
    expect(raceBoard.dueOf('a')).toEqual({ from: '2026-11-22', to: '2026-11-24' });
    expect(raceBoard.dueOf('b')).toEqual({ from: '2026-11-24', to: '2026-11-25' });
    expect(raceBoard.dueOf('c')).toEqual({ from: '2026-11-25', to: '2026-11-26' });
    expect(raceDc.status).toBe('Auto-shifted 2 dependent cards.');

    // (b) 2x `undo.undo()` walks back through Drag 2 AND Drag 1's preserved steps to initial Nov 10..15!
    await raceBoard.undo.undo();
    expect(raceBoard.dueOf('a')).toEqual({ from: '2026-11-15', to: '2026-11-17' });
    expect(raceBoard.dueOf('b')).toEqual({ from: '2026-11-17', to: '2026-11-18' });
    expect(raceBoard.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
    expect(raceBoard.undo.canUndo).toBe(true);
    await raceBoard.undo.undo();
    expect(raceBoard.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
    expect(raceBoard.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
    expect(raceBoard.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
    expect(raceBoard.undo.canUndo).toBe(false);
  });

  it('handles unrelated drags, root-superseded overlaps, partial revert failures, and concurrent WS prior/noop updates', async () => {
    function deferredGate() {
      let resolve!: () => void;
      const promise = new Promise<void>((res) => {
        resolve = res;
      });
      return { promise, resolve };
    }

    // (a) Unrelated card `x` drag during failing `a -> b -> c` cascade still rolls back `a` & `b` and preserves `x`'s undo.
    {
      const x = datedCard('x', { from: '2026-11-01' });
      const a = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
      const b = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
        relationLink('a', 'fs', 0),
      ]);
      const c = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
        relationLink('b', 'fs', 0),
      ]);
      const cGate = deferredGate();
      const cStarted = deferredGate();
      const boardA = buildUndoBoard([x, a, b, c], {
        beforeWrite: (id) => {
          if (id === 'c') {
            cStarted.resolve();
            return cGate.promise;
          }
          return undefined;
        },
        shouldFail: (id) => id === 'c',
      });
      const dc = createDateChange(boardA.board);
      dc.setAutoShift(true);

      dc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await cStarted.promise;

      // Drag unrelated card `x` while `c` is still in flight (increments `#changeGen`, leaves `#cardGen` of `a`,`b`,`c` untouched)
      dc.drop('x', 'move', {
        first: '2026-11-05' as CalendarDate,
        last: '2026-11-05' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(boardA.dueOf('x')).toEqual({ from: '2026-11-05' });
      });

      cGate.resolve();
      await vi.waitFor(() => {
        expect(dc.writing).toBe(0);
      });
      expect(boardA.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(boardA.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(boardA.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(boardA.dueOf('x')).toEqual({ from: '2026-11-05' });
      expect(boardA.undo.canUndo).toBe(true);
      await boardA.undo.undo();
      expect(boardA.dueOf('x')).toEqual({ from: '2026-11-01' });
      expect(boardA.undo.canUndo).toBe(false);
    }

    // (b2) Overlapping Drag 2 superseding Drag 1 while `rootCard` (`a`) is in flight preserves Drag 1's root step for 2x undo.
    {
      const a = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
      const b = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
        relationLink('a', 'fs', 0),
      ]);
      const c = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
        relationLink('b', 'fs', 0),
      ]);
      const a1Gate = deferredGate();
      const a1Started = deferredGate();
      let aCalls = 0;
      const boardB = buildUndoBoard([a, b, c], {
        beforeWrite: (id) => {
          if (id === 'a') {
            aCalls += 1;
            if (aCalls === 1) {
              a1Started.resolve();
              return a1Gate.promise;
            }
          }
          return undefined;
        },
      });
      const dc = createDateChange(boardB.board);
      dc.setAutoShift(true);

      dc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await a1Started.promise;
      // Release `a` of Drag 1 right after Drag 2 starts and supersedes `a`!
      a1Gate.resolve();
      dc.drop('a', 'move', {
        first: '2026-11-22' as CalendarDate,
        last: '2026-11-24' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(dc.writing).toBe(0);
      });
      expect(boardB.dueOf('a')).toEqual({ from: '2026-11-22', to: '2026-11-24' });
      await boardB.undo.undo();
      await boardB.undo.undo();
      expect(boardB.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(boardB.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(boardB.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
    }

    // (c) Compensating revert write failure on `a` while `b`'s revert succeeds strips `b`'s step and keeps `a`'s step undoable.
    {
      const a = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
      const b = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
        relationLink('a', 'fs', 0),
      ]);
      const c = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
        relationLink('b', 'fs', 0),
      ]);
      const boardC = buildUndoBoard([a, b, c], {
        shouldFail: (id, value) =>
          id === 'c' ||
          (id === 'a' &&
            typeof value === 'object' &&
            'from' in value &&
            value.from === '2026-11-10'),
      });
      const dc = createDateChange(boardC.board);
      dc.setAutoShift(true);

      dc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(dc.writing).toBe(0);
      });
      // `b` reverted to Nov 13..14, `a`'s revert failed so `a` is still Nov 15..17 AND stays undoable!
      expect(boardC.dueOf('a')).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(boardC.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(boardC.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(boardC.undo.canUndo).toBe(true);

      await boardC.undo.undo();
      expect(boardC.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(boardC.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(boardC.undo.canUndo).toBe(false);
    }

    // (d) Concurrent remote WS no-op (already at target) is skipped from rollback, and concurrent remote WS update to a different date while root is in flight becomes `b`'s rollback `prior`.
    {
      const aNoop = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
      const bNoop = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
        relationLink('a', 'fs', 0),
      ]);
      const cNoop = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
        relationLink('b', 'fs', 0),
      ]);
      const noopBoard = buildUndoBoard([aNoop, bNoop, cNoop], {
        beforeWrite: (id) => {
          if (id === 'a') {
            // While root `a` is in flight, remote WS moves `b` directly to target Nov 17..18!
            noopBoard.store.cards = noopBoard.store.cards.map((card) =>
              card.id === 'b'
                ? {
                    ...card,
                    updatedAt: card.updatedAt + 10,
                    fields: {
                      ...card.fields,
                      properties: {
                        ...card.fields.properties,
                        [DUE.id]: { from: '2026-11-17', to: '2026-11-18' },
                      },
                    },
                  }
                : card,
            );
          }
          return undefined;
        },
        shouldFail: (id) => id === 'c',
      });
      const noopDc = createDateChange(noopBoard.board);
      noopDc.setAutoShift(true);
      noopDc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(noopDc.writing).toBe(0);
      });
      expect(noopBoard.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      // `b` was already at target via remote WS -> skipped as no-op and NOT reverted!
      expect(noopBoard.dueOf('b')).toEqual({ from: '2026-11-17', to: '2026-11-18' });
      expect(noopBoard.undo.canUndo).toBe(false);

      // Second sub-case of (d): remote WS moves `b` to a DIFFERENT date (Nov 14..15) while `a` is in flight -> becomes `b`'s fresh rollback `prior`!
      const aPrior = datedCard('a', { from: '2026-11-10', to: '2026-11-12' });
      const bPrior = datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [
        relationLink('a', 'fs', 0),
      ]);
      const cPrior = datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [
        relationLink('b', 'fs', 0),
      ]);
      const priorBoard = buildUndoBoard([aPrior, bPrior, cPrior], {
        beforeWrite: (id) => {
          if (id === 'a') {
            priorBoard.store.cards = priorBoard.store.cards.map((card) =>
              card.id === 'b'
                ? {
                    ...card,
                    updatedAt: card.updatedAt + 10,
                    fields: {
                      ...card.fields,
                      properties: {
                        ...card.fields.properties,
                        [DUE.id]: { from: '2026-11-14', to: '2026-11-15' },
                      },
                    },
                  }
                : card,
            );
          }
          return undefined;
        },
        shouldFail: (id) => id === 'c',
      });
      const priorDc = createDateChange(priorBoard.board);
      priorDc.setAutoShift(true);
      priorDc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(priorDc.writing).toBe(0);
      });
      expect(priorBoard.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      // `b` rolls back to the fresh WS date (Nov 14..15), NOT the stale pre-root Nov 13..14!
      expect(priorBoard.dueOf('b')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(priorBoard.undo.canUndo).toBe(false);
    }
  });

  it('never lets a drag whose root write is in flight overwrite successors a later drag took over', async () => {
    function deferredGate() {
      let resolve!: () => void;
      const promise = new Promise<void>((res) => {
        resolve = res;
      });
      return { promise, resolve };
    }
    // `a` 10..12 -> `b` 13..14 -> `c` 14..15 (FS). Drag 1 plans `a` 15..17, `b` 17..18, `c` 18..19.
    function chain(): Card[] {
      return [
        datedCard('a', { from: '2026-11-10', to: '2026-11-12' }),
        datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [relationLink('a', 'fs', 0)]),
        datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [relationLink('b', 'fs', 0)]),
      ];
    }
    function fromIs(value: PropertyValue | undefined, from: string): boolean {
      return typeof value === 'object' && 'from' in value && value.from === from;
    }
    /** Drag 1 moves `a` and stalls its root write; Drag 2 moves `b` to 20..21 before `a` lands. */
    async function overlap(shouldFail?: UndoBoardOptions['shouldFail']) {
      const aGate = deferredGate();
      const aStarted = deferredGate();
      let aCalls = 0;
      const built = buildUndoBoard(chain(), {
        beforeWrite: (id) => {
          if (id === 'a' && ++aCalls === 1) {
            aStarted.resolve();
            return aGate.promise;
          }
          return undefined;
        },
        shouldFail,
      });
      const dc = createDateChange(built.board);
      dc.setAutoShift(true);
      dc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await aStarted.promise;
      dc.drop('b', 'move', {
        first: '2026-11-20' as CalendarDate,
        last: '2026-11-21' as CalendarDate,
      });
      await vi.waitFor(() => {
        expect(dc.writing).toBe(1);
      });
      const afterDrag2 = { b: built.dueOf('b'), c: built.dueOf('c'), status: dc.status };
      aGate.resolve();
      await vi.waitFor(() => {
        expect(dc.writing).toBe(0);
      });
      // Drag 1's plan: `b` 17..18 and `c` 18..19; no other write lands on those days.
      const drag1Successors = built.writes.filter(
        (write) =>
          (write.cardId === 'b' && fromIs(write.value, '2026-11-17')) ||
          (write.cardId === 'c' && fromIs(write.value, '2026-11-18')),
      );
      return { ...built, dc, afterDrag2, drag1Successors };
    }

    // ADV-3: Drag 2 committed `b` 20..21 and `c` 21..22; Drag 1's stale plan never writes them.
    {
      const run = await overlap();
      expect(run.afterDrag2).toEqual({
        b: { from: '2026-11-20', to: '2026-11-21' },
        c: { from: '2026-11-21', to: '2026-11-22' },
        status: 'Auto-shifted 1 dependent card.',
      });
      expect(run.drag1Successors).toEqual([]);
      expect(run.dueOf('a')).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(run.dueOf('b')).toEqual({ from: '2026-11-20', to: '2026-11-21' });
      expect(run.dueOf('c')).toEqual({ from: '2026-11-21', to: '2026-11-22' });
      expect(run.dc.status).toBe('Auto-shifted 1 dependent card.');
      await run.undo.undo();
      expect(run.dueOf('a')).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(run.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(run.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      await run.undo.undo();
      expect(run.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(run.undo.canUndo).toBe(false);
    }

    // ADV-2: Drag 1's `c` 18..19 would be refused, but Drag 1 no longer sends it at all, so
    // nothing rolls back: `b`/`c` keep Drag 2's dates and `a` keeps Drag 1's, each undoable.
    {
      const run = await overlap((id, value) => id === 'c' && fromIs(value, '2026-11-18'));
      expect(run.drag1Successors).toEqual([]);
      expect(run.dueOf('a')).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(run.dueOf('b')).toEqual({ from: '2026-11-20', to: '2026-11-21' });
      expect(run.dueOf('c')).toEqual({ from: '2026-11-21', to: '2026-11-22' });
      await run.undo.undo();
      await run.undo.undo();
      expect(run.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(run.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(run.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(run.undo.canUndo).toBe(false);
    }

    // Drag 2 itself fails (`c` 21..22 refused) and rolls `b` back: `b`/`c` still belong to the
    // later gesture, so Drag 1 leaves them where its rollback put them (the late arrow shows the
    // violation) and one Undo takes `a` back.
    {
      const run = await overlap((id, value) => id === 'c' && fromIs(value, '2026-11-21'));
      expect(run.afterDrag2).toEqual({
        b: { from: '2026-11-13', to: '2026-11-14' },
        c: { from: '2026-11-14', to: '2026-11-15' },
        status: '',
      });
      expect(run.drag1Successors).toEqual([]);
      expect(run.dueOf('a')).toEqual({ from: '2026-11-15', to: '2026-11-17' });
      expect(run.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(run.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(run.dc.status).toBe('');
      await run.undo.undo();
      expect(run.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(run.undo.canUndo).toBe(false);
    }
  });

  it('decides rollback by date value and recovers successors when a remote edit moves the root', async () => {
    function deferredGate() {
      let resolve!: () => void;
      const promise = new Promise<void>((res) => {
        resolve = res;
      });
      return { promise, resolve };
    }
    function chain(): Card[] {
      return [
        datedCard('a', { from: '2026-11-10', to: '2026-11-12' }),
        datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [relationLink('a', 'fs', 0)]),
        datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [relationLink('b', 'fs', 0)]),
      ];
    }
    function remoteEdit(cards: Card[], cardId: string, change: (card: Card) => Card): Card[] {
      return cards.map((card) =>
        card.id === cardId ? { ...change(card), updatedAt: card.updatedAt + 50 } : card,
      );
    }

    // CDX-A: a remote title rename on committed `b` while `c` is pending; `c` is refused.
    // `b`'s date still is the cascade's, so it rolls back, and the remote title stays.
    {
      const cGate = deferredGate();
      const cStarted = deferredGate();
      const built = buildUndoBoard(chain(), {
        beforeWrite: (id) => {
          if (id !== 'c') return undefined;
          cStarted.resolve();
          return cGate.promise;
        },
        shouldFail: (id) => id === 'c',
      });
      const dc = createDateChange(built.board);
      dc.setAutoShift(true);
      dc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await cStarted.promise;
      // Let `b`'s write settle (its rollback snapshot taken) before the remote rename lands.
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(built.dueOf('b')).toEqual({ from: '2026-11-17', to: '2026-11-18' });
      built.store.cards = remoteEdit(built.store.cards, 'b', (card) => ({
        ...card,
        title: 'B renamed remotely',
      }));
      cGate.resolve();
      await vi.waitFor(() => {
        expect(dc.writing).toBe(0);
      });
      expect(built.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
      expect(built.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(built.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(built.store.card('b')?.title).toBe('B renamed remotely');
      expect(dc.status).toBe('');
      expect(built.undo.canUndo).toBe(false);
    }

    // CDX-B: a remote move of root `a` to 05..07 while `b` is pending; every successor write
    // succeeds. The remote root date stays, and the successors it no longer justifies go back.
    {
      const bGate = deferredGate();
      const bStarted = deferredGate();
      const built = buildUndoBoard(chain(), {
        beforeWrite: (id) => {
          if (id !== 'b') return undefined;
          bStarted.resolve();
          return bGate.promise;
        },
      });
      const dc = createDateChange(built.board);
      dc.setAutoShift(true);
      dc.drop('a', 'move', {
        first: '2026-11-15' as CalendarDate,
        last: '2026-11-17' as CalendarDate,
      });
      await bStarted.promise;
      built.store.cards = remoteEdit(built.store.cards, 'a', (card) => ({
        ...card,
        fields: {
          ...card.fields,
          properties: {
            ...card.fields.properties,
            [DUE.id]: { from: '2026-11-05', to: '2026-11-07' },
          },
        },
      }));
      bGate.resolve();
      await vi.waitFor(() => {
        expect(dc.writing).toBe(0);
      });
      expect(built.dueOf('a')).toEqual({ from: '2026-11-05', to: '2026-11-07' });
      expect(built.dueOf('b')).toEqual({ from: '2026-11-13', to: '2026-11-14' });
      expect(built.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
      expect(dc.status).toBe('');
      expect(built.undo.canUndo).toBe(false);
    }
  });

  it('rolls back untouched writes and drops overwritten step when a remote edit moves a committed successor', async () => {
    let releaseC!: () => void;
    const cGate = new Promise<void>((res) => {
      releaseC = res;
    });
    let markCStarted!: () => void;
    const cStarted = new Promise<void>((res) => {
      markCStarted = res;
    });
    const cards: Card[] = [
      datedCard('a', { from: '2026-11-10', to: '2026-11-12' }),
      datedCard('b', { from: '2026-11-13', to: '2026-11-14' }, [relationLink('a', 'fs', 0)]),
      datedCard('c', { from: '2026-11-14', to: '2026-11-15' }, [relationLink('b', 'fs', 0)]),
    ];
    const built = buildUndoBoard(cards, {
      beforeWrite: (id) => {
        if (id !== 'c') return undefined;
        markCStarted();
        return cGate;
      },
    });
    const dc = createDateChange(built.board);
    dc.setAutoShift(true);
    dc.drop('a', 'move', {
      first: '2026-11-15' as CalendarDate,
      last: '2026-11-17' as CalendarDate,
    });
    await cStarted;
    // Let `b`'s write commit (`17..18`) while `c` is still pending, then apply a remote WS move on `b`.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(built.dueOf('b')).toEqual({ from: '2026-11-17', to: '2026-11-18' });
    built.store.cards = built.store.cards.map((card) =>
      card.id === 'b'
        ? {
            ...card,
            updatedAt: card.updatedAt + 50,
            fields: {
              ...card.fields,
              properties: {
                ...card.fields.properties,
                [DUE.id]: { from: '2026-11-22', to: '2026-11-23' },
              },
            },
          }
        : card,
    );
    releaseC();
    await vi.waitFor(() => {
      expect(dc.writing).toBe(0);
    });
    expect(built.dueOf('a')).toEqual({ from: '2026-11-10', to: '2026-11-12' });
    expect(built.dueOf('b')).toEqual({ from: '2026-11-22', to: '2026-11-23' });
    expect(built.dueOf('c')).toEqual({ from: '2026-11-14', to: '2026-11-15' });
    expect(dc.status).toBe('');
    expect(built.undo.canUndo).toBe(false);
  });

  it('stops safely at cycles in planAutoShiftWrites without infinite loops', () => {
    const a = datedCard('a', { from: '2026-11-10' }, [relationLink('b', 'fs', 0)]);
    const b = datedCard('b', { from: '2026-11-11' }, [relationLink('a', 'fs', 0)]);
    const plan = planAutoShiftWrites(
      [a, b],
      DUE,
      AFTER.id,
      a,
      { from: '2026-11-15' },
      'Asia/Seoul',
    );
    expect(plan).toEqual({ writes: [], cycleDetected: true });
  });
});

describe('Gantt Milestone diamond (`◆`) rendering in BarRow', () => {
  it('renders diamond hit area, grips outside diamond tips, finite max-width guard, and dragged late/loop color', async () => {
    const onopen = vi.fn();
    const onkeys = vi.fn();
    const line = makeCardLine();

    const { container, rerender } = render(BarRow, {
      props: {
        line,
        current: true,
        href: '/card/m1',
        viaTitle: false,
        pointed: false,
        onopen,
        onopentitle: vi.fn(),
        onkeys,
        onfocused: vi.fn(),
        draggable: true,
      },
    });

    const barBtn = container.querySelector<HTMLButtonElement>('[data-bar="m1"]');
    if (!barBtn) throw new Error('missing milestone button');
    expect(barBtn).toHaveAttribute('data-milestone', '');
    expect(barBtn).toHaveAttribute('aria-roledescription', 'Milestone');
    expect(barBtn.className).toContain('z-2');
    expect(barBtn.querySelector('[data-milestone-hit]')).not.toBeNull();
    expect(container.querySelector('[data-milestone-diamond]')).not.toBeNull();

    // Grips sit outside the rotated diamond tips (`center ± MILESTONE_HALF_DIAGONAL`) with lower z-index
    const center = line.bar.x + line.bar.width / 2;
    const startGrip = container.querySelector<HTMLElement>('[data-grip="start"]');
    const endGrip = container.querySelector<HTMLElement>('[data-grip="end"]');
    expect(startGrip?.className).toContain('z-1');
    expect(endGrip?.className).toContain('z-1');
    expect(startGrip?.style.left).toBe(`${center - MILESTONE_HALF_DIAGONAL}rem`);
    expect(endGrip?.style.left).toBe(`${center + MILESTONE_HALF_DIAGONAL}rem`);

    // Default `axisWidth = Infinity` must NOT emit invalid `max-width: Infinityrem`
    const label = container.querySelector<HTMLElement>('[data-milestone-label]');
    expect(label).not.toBeNull();
    expect((label?.textContent ?? '').trim()).toBe('Launch Milestone');
    expect(label?.getAttribute('style') ?? '').not.toContain('Infinity');

    // Keyboard navigation and click open work identically to regular bars
    await fireEvent.keyDown(barBtn, { key: 'ArrowDown' });
    expect(onkeys).toHaveBeenCalledTimes(1);
    await fireEvent.click(barBtn);
    expect(onopen).toHaveBeenCalledExactlyOnceWith('m1');

    // Dragging a late milestone keeps destructive colors instead of flipping to primary
    await rerender({
      line: makeCardLine({ late: true }),
      axisWidth: 30,
      current: true,
      href: '/card/m1',
      viaTitle: false,
      pointed: false,
      onopen,
      onopentitle: vi.fn(),
      onkeys,
      onfocused: vi.fn(),
      draggable: true,
      dragged: {
        first: '2026-11-14',
        milestone: true,
        box: { x: 6, width: 0.75, fromBefore: false, toAfter: false },
        days: 'November 14',
        label: () => ({ x: 6.4, part: 0.5 }),
      },
    });
    const draggedDiamond = container.querySelector('[data-milestone-diamond]');
    expect(draggedDiamond?.className).toContain('bg-destructive');
    expect(draggedDiamond?.className).not.toContain('bg-primary');

    // When dragged out to a multi-day range (`milestone: false`), morphs into a regular bar
    await rerender({
      line,
      axisWidth: 30,
      current: true,
      href: '/card/m1',
      viaTitle: false,
      pointed: false,
      onopen,
      onopentitle: vi.fn(),
      onkeys,
      onfocused: vi.fn(),
      draggable: true,
      dragged: {
        first: '2026-11-12',
        milestone: false,
        box: { x: 4.5, width: 3.75, fromBefore: false, toAfter: false },
        days: 'November 12 – November 16',
        label: () => ({ x: 6, part: 0.5 }),
      },
    });
    expect(barBtn).not.toHaveAttribute('data-milestone');
    expect(container.querySelector('[data-milestone-diamond]')).toBeNull();
  });
});
