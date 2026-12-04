/**
 * UI and state tests for `TimeGrid.svelte`, `DayPicker.svelte` (all-day <->
 * timed switching with start/end wall-clock times), and undoable time writes
 * (`moveCardTime`, `resizeCardTime`, `writeDateValue`).
 */
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import DayPicker from '$lib/features/views/calendar/DayPicker.svelte';
import TimeGrid from '$lib/features/views/calendar/TimeGrid.svelte';
import Toolbar from '$lib/features/views/calendar/Toolbar.svelte';
import { Placed } from '$lib/features/views/calendar/placed.ts';
import { TimeGridDrag } from '$lib/features/views/calendar/time-grid-drag.svelte.ts';
import {
  HOUR_HEIGHT_PX,
  INITIAL_SCROLL_HOUR,
  buildTimeGridLayout,
} from '$lib/features/views/calendar/time-grid-layout.ts';
import {
  moveCardTime,
  moveCardToAllDay,
  resizeCardTime,
  writeDateValue,
} from '$lib/features/views/calendar/write.ts';
import type { CalendarDate, DateValue } from '$lib/logic/dates.ts';
import type { Regional } from '$lib/logic/regional.ts';
import { cardProperty, type PropertyTemplate } from '$lib/logic/wire.ts';

import { openFirstBoard, setup, SMALL } from '../../state/support.ts';
import { at } from '../../support/zones.ts';

import { mountCardMaker } from './maker-host.svelte.ts';

const DUE: PropertyTemplate = { id: 'due', name: 'Due', type: 'date', options: [] };
const day = (text: string): CalendarDate => text as CalendarDate;
const SEOUL: Regional = { timeZone: 'Asia/Seoul', weekStart: 7, hourCycle: 'h23' };

afterEach(() => {
  cleanup();
});

async function makeDatedBoard() {
  const template = structuredClone(SMALL);
  template.board.cardProperties.push(DUE);
  const [alpha, beta] = template.cards;
  if (!alpha || !beta) throw new Error('missing seed cards');
  alpha.fields.properties.due = { from: '2026-11-10' };
  beta.fields.properties.due = {
    from: at('Asia/Seoul', 2026, 11, 10, 9, 0),
    to: at('Asia/Seoul', 2026, 11, 10, 10, 30),
  };
  return openFirstBoard(setup([template]));
}

describe('TimeGrid component', () => {
  it('renders 24 hours, initializes scroll to 08:00, pins all-day cards, packs overlapping timed cards, and draws the live now line', async () => {
    const { board } = await makeDatedBoard();
    const extra = await board.createCard({
      title: 'Overlap',
      properties: {
        due: {
          from: at('Asia/Seoul', 2026, 11, 10, 9, 30),
          to: at('Asia/Seoul', 2026, 11, 10, 11, 0),
        },
      },
    });
    if (!extra) throw new Error('card not created');

    const days = [day('2026-11-10'), day('2026-11-11'), day('2026-11-12')];
    const placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    const layout = buildTimeGridLayout(board.realCards, placed.spans, DUE, days, SEOUL.timeZone);
    const onCreateTime = vi.fn<(date: CalendarDate, value: DateValue) => void>();

    render(TimeGrid, {
      days,
      scale: 'week-time',
      narrow: true,
      placed,
      layout,
      today: day('2026-11-10'),
      selected: day('2026-11-10'),
      nowMs: at('Asia/Seoul', 2026, 11, 10, 14, 25),
      finger: false,
      editable: true,
      board,
      cardHref: (id) => `#${id}`,
      onOpenCard: vi.fn(),
      onselect: vi.fn(),
      onmoveDay: vi.fn(),
      onscale: vi.fn(),
      onCreateTime,
    });

    const scroll = screen.getByTestId('timegrid-scroll');
    expect(scroll.scrollTop).toBe(INITIAL_SCROLL_HOUR * HOUR_HEIGHT_PX);
    expect(screen.getByTestId('time-grid')).toHaveAttribute('data-days', '3');
    expect(screen.getByTestId('timegrid-density')).toBeVisible();

    // All-day strip pins Alpha (`Point::Date`).
    const allDay = screen.getByTestId('timegrid-allday');
    expect(within(allDay).getByText('Alpha')).toBeVisible();

    // Overlapping Beta (09:00–10:30) and Overlap (09:30–11:00) split into 2 columns.
    const col = document.querySelector<HTMLElement>('[data-time-column="2026-11-10"]');
    if (!col) throw new Error('missing time column');
    const blocks = [...col.querySelectorAll<HTMLElement>('[data-time-block]')];
    expect(blocks).toHaveLength(2);
    expect(blocks.map((el) => el.dataset.cols)).toEqual(['2', '2']);
    expect(new Set(blocks.map((el) => el.dataset.col))).toEqual(new Set(['0', '1']));

    // Current-time red indicator matches 14:25 in Asia/Seoul (865 min).
    const nowBar = screen.getByTestId('timegrid-now');
    expect(nowBar).toHaveAttribute('data-minute', String(14 * 60 + 25));

    // Clicking an empty slot creates a 1-hour timed card snapped to 30-minute boundary.
    vi.spyOn(col, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      top: 0,
      left: 0,
      right: 200,
      bottom: 1440,
      width: 200,
      height: 1440,
      toJSON: () => ({}),
    });
    await fireEvent.click(col, { clientY: 11 * 60 + 20 });
    expect(onCreateTime).toHaveBeenCalledWith(day('2026-11-10'), {
      from: { instant: at('Asia/Seoul', 2026, 11, 10, 11, 0) },
      to: { instant: at('Asia/Seoul', 2026, 11, 10, 12, 0) },
    });
  });

  it('hides resize handles and ignores empty slot clicks when read-only', async () => {
    const { board } = await makeDatedBoard();
    const days = [day('2026-11-10')];
    const placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    const layout = buildTimeGridLayout(board.realCards, placed.spans, DUE, days, SEOUL.timeZone);
    const onCreateTime = vi.fn();

    render(TimeGrid, {
      days,
      scale: 'day-time',
      narrow: false,
      placed,
      layout,
      today: day('2026-11-10'),
      selected: day('2026-11-10'),
      nowMs: at('Asia/Seoul', 2026, 11, 10, 10, 0),
      finger: false,
      editable: false,
      board,
      cardHref: (id) => `#${id}`,
      onOpenCard: vi.fn(),
      onselect: vi.fn(),
      onmoveDay: vi.fn(),
      onscale: vi.fn(),
      onCreateTime,
    });

    expect(document.querySelectorAll('[data-time-resize]')).toHaveLength(0);
    expect(document.querySelectorAll('[data-new-card]')).toHaveLength(0);
    const blockEl = document.querySelector<HTMLElement>('[data-time-block]');
    expect(blockEl?.className).not.toContain('[-webkit-touch-callout:none]');
    const link = document.querySelector<HTMLElement>('[data-time-block] a');
    expect(link?.getAttribute('aria-keyshortcuts')).toBeNull();
    const col = document.querySelector<HTMLElement>('[data-time-column="2026-11-10"]');
    if (!col) throw new Error('missing column');
    await fireEvent.click(col, { clientY: 600 });
    expect(onCreateTime).not.toHaveBeenCalled();
  });

  it('adds touch-callout hygiene on editable blocks, clamps preview height at midnight, and formats 00:00 resize preview cleanly', async () => {
    const { board } = await makeDatedBoard();
    const beta = board.realCards.find((c) => c.title === 'Beta');
    if (!beta) throw new Error('Beta missing');
    const days = [day('2026-11-10')];
    const placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    const layout = buildTimeGridLayout(board.realCards, placed.spans, DUE, days, SEOUL.timeZone);

    const view = render(TimeGrid, {
      days,
      scale: 'day-time',
      narrow: false,
      placed,
      layout,
      today: day('2026-11-10'),
      selected: day('2026-11-10'),
      nowMs: at('Asia/Seoul', 2026, 11, 10, 10, 0),
      finger: false,
      editable: true,
      board,
      cardHref: (id) => `#${id}`,
      onOpenCard: vi.fn(),
      onselect: vi.fn(),
      onmoveDay: vi.fn(),
      onscale: vi.fn(),
      preview: {
        kind: 'move',
        id: beta.id,
        date: day('2026-11-10'),
        startMin: 23 * 60 + 55,
        endMin: 24 * 60,
      },
    });

    const blockEl = document.querySelector<HTMLElement>(`[data-time-block="${beta.id}"]`);
    expect(blockEl?.className).toContain('select-none');
    expect(blockEl?.className).toContain('[-webkit-touch-callout:none]');

    // Preview starting at 23:55 clamps height to 5px so it never overflows 24:00 (1440px).
    const nearMidnight = screen.getByTestId('timegrid-preview');
    expect(nearMidnight.style.top).toBe('1435px');
    expect(nearMidnight.style.height).toBe('5px');

    // Resizing an overnight continuation segment to 00:00 renders `00:00` cleanly.
    await view.rerender({
      days,
      scale: 'day-time',
      narrow: false,
      placed,
      layout,
      today: day('2026-11-10'),
      selected: day('2026-11-10'),
      nowMs: at('Asia/Seoul', 2026, 11, 10, 10, 0),
      finger: false,
      editable: true,
      board,
      cardHref: (id) => `#${id}`,
      onOpenCard: vi.fn(),
      onselect: vi.fn(),
      onmoveDay: vi.fn(),
      onscale: vi.fn(),
      preview: {
        kind: 'resize',
        id: beta.id,
        date: day('2026-11-10'),
        startMin: 0,
        endMin: 0,
      },
    });
    const atZero = screen.getByTestId('timegrid-preview');
    expect(atZero.style.top).toBe('0px');
    expect(atZero.style.height).toBe('15px');
    expect(atZero.textContent).toContain('00:00');
    expect(atZero.textContent).not.toContain('00:00 – 00:00');
  });

  it('formats DST fall-back repeated-hour labels from actual endpoint instants while preserving 60px visual height', async () => {
    const { board } = await makeDatedBoard();
    const repeated = await board.createCard({
      title: 'Fall-back',
      properties: {
        due: {
          from: Date.UTC(2026, 10, 1, 5, 30), // 01:30 EDT
          to: Date.UTC(2026, 10, 1, 6, 30), // 01:30 EST
        },
      },
    });
    if (!repeated) throw new Error('card not created');

    const nyRegional: Regional = { timeZone: 'America/New_York', weekStart: 7, hourCycle: 'h23' };
    const days = [day('2026-11-01')];
    const placed = new Placed(board.realCards, DUE, nyRegional, 'en-US', days);
    const layout = buildTimeGridLayout(
      board.realCards,
      placed.spans,
      DUE,
      days,
      nyRegional.timeZone,
    );

    render(TimeGrid, {
      days,
      scale: 'day-time',
      narrow: false,
      placed,
      layout,
      today: day('2026-11-01'),
      selected: day('2026-11-01'),
      nowMs: Date.UTC(2026, 10, 1, 14, 0),
      finger: false,
      editable: true,
      board,
      cardHref: (id) => `#${id}`,
      onOpenCard: vi.fn(),
      onselect: vi.fn(),
      onmoveDay: vi.fn(),
      onscale: vi.fn(),
    });

    const blockEl = document.querySelector<HTMLElement>(`[data-time-block="${repeated.id}"]`);
    if (!blockEl) throw new Error('missing repeated block');
    expect(blockEl.dataset.endMin).toBe('150');
    expect(blockEl.style.height).toBe('60px');
    expect(blockEl.textContent).toContain('01:30 – 01:30');
    expect(blockEl.textContent).not.toContain('02:30');
    const link = blockEl.querySelector('a');
    expect(link?.getAttribute('aria-label')).toContain('01:30 – 01:30');
    expect(link?.getAttribute('aria-label')).not.toContain('02:30');
  });

  it('renders back-to-back 15-minute blocks with non-overlapping 15px geometry, compact resize handles, and Shift+F10 menu reachability', async () => {
    const { board } = await makeDatedBoard();
    const first = await board.createCard({
      title: 'Quick 1',
      properties: {
        due: {
          from: at('Asia/Seoul', 2026, 11, 11, 9, 0),
          to: at('Asia/Seoul', 2026, 11, 11, 9, 15),
        },
      },
    });
    const second = await board.createCard({
      title: 'Quick 2',
      properties: {
        due: {
          from: at('Asia/Seoul', 2026, 11, 11, 9, 15),
          to: at('Asia/Seoul', 2026, 11, 11, 9, 30),
        },
      },
    });
    if (!first || !second) throw new Error('cards not created');

    const days = [day('2026-11-11')];
    const placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    const layout = buildTimeGridLayout(board.realCards, placed.spans, DUE, days, SEOUL.timeZone);
    const onChangeDate = vi.fn();

    render(TimeGrid, {
      days,
      scale: 'day-time',
      narrow: false,
      placed,
      layout,
      today: day('2026-11-11'),
      selected: day('2026-11-11'),
      nowMs: at('Asia/Seoul', 2026, 11, 11, 8, 0),
      finger: false,
      editable: true,
      board,
      cardHref: (id) => `#${id}`,
      onOpenCard: vi.fn(),
      onselect: vi.fn(),
      onmoveDay: vi.fn(),
      onscale: vi.fn(),
      onChangeDate,
    });

    const el1 = document.querySelector<HTMLElement>(`[data-time-block="${first.id}"]`);
    const el2 = document.querySelector<HTMLElement>(`[data-time-block="${second.id}"]`);
    if (!el1 || !el2) throw new Error('missing 15-min blocks');
    expect(el1.style.top).toBe('540px');
    expect(el1.style.height).toBe('15px');
    expect(el2.style.top).toBe('555px');
    expect(el2.style.height).toBe('15px');
    const handle1 = el1.querySelector<HTMLElement>('[data-time-resize]');
    expect(handle1?.className).toContain('h-1.5');
    expect(handle1?.className).not.toContain('roomy:h-3.5');

    // Keyboard user opens CardMenu via Shift+F10 on the block link.
    const link = el1.querySelector<HTMLElement>('a');
    if (!link) throw new Error('missing link');
    expect(link.getAttribute('aria-keyshortcuts')).toBe('Shift+F10');
    link.focus();
    await fireEvent.keyDown(link, { key: 'F10', shiftKey: true });
    await tick();
    await vi.waitFor(() => {
      expect(screen.getByRole('menuitem', { name: 'Change date' })).toBeVisible();
      expect(screen.getByRole('menuitem', { name: 'Duplicate' })).toBeVisible();
      expect(screen.getByRole('menuitem', { name: 'Delete' })).toBeVisible();
    });
  });
});

describe('DayPicker all-day <-> timed switching', () => {
  it('converts an all-day card to a timed range and back in single undoable writes', async () => {
    const { board, workspace } = await makeDatedBoard();
    const alpha = board.realCards.find((c) => c.title === 'Alpha');
    if (!alpha) throw new Error('Alpha missing');
    const days = [day('2026-11-10')];
    const placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    const onmoved = vi.fn();

    render(DayPicker, {
      cardId: alpha.id,
      open: true,
      board,
      placed,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved,
      onclosed: vi.fn(),
    });
    await tick();

    // Switch Alpha from All-day to Timed.
    await fireEvent.click(screen.getByTestId('day-picker-mode-timed'));
    await tick();

    const startGroup = screen.getByRole('group', { name: 'Start time' });
    const endGroup = screen.getByRole('group', { name: 'End time' });
    await fireEvent.change(within(startGroup).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '13' },
    });
    await fireEvent.change(within(endGroup).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '15' },
    });
    await fireEvent.change(within(endGroup).getByRole('combobox', { name: 'Minute' }), {
      target: { value: '30' },
    });
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();

    const updated = board.card(alpha.id);
    expect(updated && cardProperty(updated, 'due')).toEqual({
      from: at('Asia/Seoul', 2026, 11, 10, 13, 0),
      to: at('Asia/Seoul', 2026, 11, 10, 15, 30),
    });
    await vi.waitFor(() => {
      expect(onmoved).toHaveBeenCalledWith(day('2026-11-10'));
    });

    // One undo restores Alpha back to all-day `2026-11-10`.
    await workspace.undoLast();
    const restored = board.card(alpha.id);
    expect(restored && cardProperty(restored, 'due')).toEqual({ from: '2026-11-10' });
  });

  it('anchors End time to startDay when editing 23:30–24:00 to 14:00–15:00 or 23:30–23:45 and on 23:xx default-duration cards', async () => {
    const { board } = await makeDatedBoard();
    const midnightCard = await board.createCard({
      title: 'Late slot',
      properties: {
        due: {
          from: at('Asia/Seoul', 2026, 11, 10, 23, 30),
          to: at('Asia/Seoul', 2026, 11, 11, 0, 0),
        },
      },
    });
    const noEndCard = await board.createCard({
      title: 'Late default',
      properties: { due: { from: at('Asia/Seoul', 2026, 11, 10, 23, 15) } },
    });
    if (!midnightCard || !noEndCard) throw new Error('cards not created');
    const days = [day('2026-11-10'), day('2026-11-11')];

    // Case 1: 23:30–24:00 -> 14:00–15:00 on Nov 10 (not Nov 11 15:00).
    let placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    render(DayPicker, {
      cardId: midnightCard.id,
      open: true,
      board,
      placed,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();

    const startGroup = screen.getByRole('group', { name: 'Start time' });
    const endGroup = screen.getByRole('group', { name: 'End time' });
    await fireEvent.change(within(startGroup).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '14' },
    });
    await fireEvent.change(within(startGroup).getByRole('combobox', { name: 'Minute' }), {
      target: { value: '0' },
    });
    await fireEvent.change(within(endGroup).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '15' },
    });
    await fireEvent.change(within(endGroup).getByRole('combobox', { name: 'Minute' }), {
      target: { value: '0' },
    });
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();
    const after1 = board.card(midnightCard.id);
    expect(after1 && cardProperty(after1, 'due')).toEqual({
      from: at('Asia/Seoul', 2026, 11, 10, 14, 0),
      to: at('Asia/Seoul', 2026, 11, 10, 15, 0),
    });
    cleanup();

    // Case 2: 23:30–24:00 -> 23:30–23:45 on Nov 10.
    await board.setCardProperty(midnightCard.id, 'due', {
      from: at('Asia/Seoul', 2026, 11, 10, 23, 30),
      to: at('Asia/Seoul', 2026, 11, 11, 0, 0),
    });
    placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    render(DayPicker, {
      cardId: midnightCard.id,
      open: true,
      board,
      placed,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();
    const end2 = screen.getByRole('group', { name: 'End time' });
    await fireEvent.change(within(end2).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '23' },
    });
    await fireEvent.change(within(end2).getByRole('combobox', { name: 'Minute' }), {
      target: { value: '45' },
    });
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();
    const after2 = board.card(midnightCard.id);
    expect(after2 && cardProperty(after2, 'due')).toEqual({
      from: at('Asia/Seoul', 2026, 11, 10, 23, 30),
      to: at('Asia/Seoul', 2026, 11, 10, 23, 45),
    });
    cleanup();

    // Case 3: 23:15 (no `to`) -> 23:15–23:45 on Nov 10.
    placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    render(DayPicker, {
      cardId: noEndCard.id,
      open: true,
      board,
      placed,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();
    const end3 = screen.getByRole('group', { name: 'End time' });
    await fireEvent.change(within(end3).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '23' },
    });
    await fireEvent.change(within(end3).getByRole('combobox', { name: 'Minute' }), {
      target: { value: '45' },
    });
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();
    const after3 = board.card(noEndCard.id);
    expect(after3 && cardProperty(after3, 'due')).toEqual({
      from: at('Asia/Seoul', 2026, 11, 10, 23, 15),
      to: at('Asia/Seoul', 2026, 11, 10, 23, 45),
    });
  });

  it('preserves multi-day all-day end date when converting to Timed and keeps draft intact across unrelated board updates', async () => {
    const { board } = await makeDatedBoard();
    const multi = await board.createCard({
      title: 'Conference',
      properties: { due: { from: '2026-11-10', to: '2026-11-12' } },
    });
    if (!multi) throw new Error('card not created');
    const days = [day('2026-11-10'), day('2026-11-11'), day('2026-11-12')];
    const placed1 = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);

    const view = render(DayPicker, {
      cardId: multi.id,
      open: true,
      board,
      placed: placed1,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();

    await fireEvent.click(screen.getByTestId('day-picker-mode-timed'));
    await tick();
    const endGroup = screen.getByRole('group', { name: 'End time' });
    await fireEvent.change(within(endGroup).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '17' },
    });

    // Simulate an unrelated WebSocket/board update rebuilding `Placed` while the draft is open.
    const alpha = board.realCards.find((c) => c.title === 'Alpha');
    if (!alpha) throw new Error('Alpha missing');
    await board.setCardProperty(alpha.id, 'due', { from: '2026-11-15' });
    const placed2 = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    await view.rerender({
      cardId: multi.id,
      open: true,
      board,
      placed: placed2,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();

    // Draft remained timed with 17:00 end and Apply visible; applying preserves Nov 12 end date.
    expect(screen.getByTestId('day-picker-mode-timed')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('day-picker-apply')).toBeVisible();
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();

    const updatedMulti = board.card(multi.id);
    expect(updatedMulti && cardProperty(updatedMulti, 'due')).toEqual({
      from: at('Asia/Seoul', 2026, 11, 10, 9, 0),
      to: at('Asia/Seoul', 2026, 11, 12, 17, 0),
    });
  });

  it('refuses DayPicker draft commits when board becomes read-only', async () => {
    const { board } = await makeDatedBoard();
    const alpha = board.realCards.find((c) => c.title === 'Alpha');
    if (!alpha) throw new Error('Alpha missing');
    const days = [day('2026-11-10')];
    const placed = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);

    render(DayPicker, {
      cardId: alpha.id,
      open: true,
      board,
      placed,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();
    await fireEvent.click(screen.getByTestId('day-picker-mode-timed'));
    await tick();

    // Revoke edit permission mid-session (TOCTOU).
    board.members = board.members.map((member) => ({ ...member, role: 'viewer' }));
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();
    const currentAlpha = board.card(alpha.id);
    expect(currentAlpha && cardProperty(currentAlpha, 'due')).toEqual({ from: '2026-11-10' });
  });

  it('resets unapplied DayPicker draft when switching view.fields.dateProperty instead of writing stale dates into the new property', async () => {
    const startProp: PropertyTemplate = { id: 'start', name: 'Start', type: 'date', options: [] };
    const { board } = await makeDatedBoard();
    if (!board.board) throw new Error('missing board');
    board.board.cardProperties = [...board.board.cardProperties, startProp];
    const alpha = board.realCards.find((c) => c.title === 'Alpha');
    if (!alpha) throw new Error('Alpha missing');
    await board.setCardProperty(alpha.id, 'start', { from: '2026-11-20' });
    const days = [day('2026-11-10'), day('2026-11-20')];

    const placedDue = new Placed(board.realCards, DUE, SEOUL, 'en-US', days);
    const view = render(DayPicker, {
      cardId: alpha.id,
      open: true,
      board,
      placed: placedDue,
      template: DUE,
      selected: day('2026-11-10'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();

    // Edit draft on `due` (`2026-11-10` -> Timed 14:00–15:00) without applying.
    await fireEvent.click(screen.getByTestId('day-picker-mode-timed'));
    await tick();
    const startGroup = screen.getByRole('group', { name: 'Start time' });
    await fireEvent.change(within(startGroup).getByRole('combobox', { name: 'Hour' }), {
      target: { value: '14' },
    });
    expect(screen.getByTestId('day-picker-apply')).toBeVisible();

    // Switch the calendar's active date property (`view.fields.dateProperty`) to `start`.
    const placedStart = new Placed(board.realCards, startProp, SEOUL, 'en-US', days);
    await view.rerender({
      cardId: alpha.id,
      open: true,
      board,
      placed: placedStart,
      template: startProp,
      selected: day('2026-11-20'),
      today: day('2026-11-10'),
      sheet: true,
      onmoved: vi.fn(),
      onclosed: vi.fn(),
    });
    await tick();

    // Draft resets cleanly to `start` (All-day `2026-11-20`, Apply hidden, no stale write).
    expect(screen.getByTestId('day-picker-mode-allday')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.queryByTestId('day-picker-apply')).toBeNull();
    let current = board.card(alpha.id);
    expect(current && cardProperty(current, 'due')).toEqual({ from: '2026-11-10' });
    expect(current && cardProperty(current, 'start')).toEqual({ from: '2026-11-20' });

    // Editing and applying on `start` uses `2026-11-20` (not stale `due` 2026-11-10 14:00)
    // and leaves `due` untouched.
    await fireEvent.click(screen.getByTestId('day-picker-mode-timed'));
    await tick();
    await fireEvent.click(screen.getByTestId('day-picker-apply'));
    await tick();
    current = board.card(alpha.id);
    expect(current && cardProperty(current, 'due')).toEqual({ from: '2026-11-10' });
    expect(current && cardProperty(current, 'start')).toEqual({
      from: at('Asia/Seoul', 2026, 11, 20, 9, 0),
      to: at('Asia/Seoul', 2026, 11, 20, 10, 0),
    });
  });
});

describe('Toolbar narrow semantics, CardMaker guards, and TimeGridDrag TOCTOU/Escape', () => {
  it('omits aria-pressed on the narrow dynamic-label time-grid action button', () => {
    render(Toolbar, {
      title: 'November 2026',
      scale: 'week-time',
      narrow: true,
      onscale: vi.fn(),
      onstep: vi.fn(),
      ontoday: vi.fn(),
      undated: 0,
      undatedOpen: false,
      onundated: vi.fn(),
    });
    const toggle = screen.getByTestId('calendar-timegrid-toggle');
    expect(toggle.getAttribute('aria-pressed')).toBeNull();
  });

  it('blocks CardMaker.on when read-only or when timed value fails wire round-trip', async () => {
    const { board } = await makeDatedBoard();
    const view = board.views[0];
    if (!view) throw new Error('missing view');
    const initialCount = board.realCards.length;
    const onOpenCard = vi.fn();

    const { maker, destroy } = mountCardMaker(
      () => ({ board, view, templates: board.board?.cardProperties ?? [], template: DUE }),
      { select: vi.fn(), focusDay: vi.fn(), onOpenCard },
    );

    try {
      // Pre-1970 instant fails `parseDateValue(formatted)` wire round-trip -> no card created.
      await maker.on(day('1969-12-31'), {
        from: { instant: -3_600_000 },
        to: { instant: -1_800_000 },
      });
      expect(board.realCards).toHaveLength(initialCount);
      expect(onOpenCard).not.toHaveBeenCalled();

      // Read-only viewer -> no card created.
      board.members = board.members.map((member) => ({ ...member, role: 'viewer' }));
      await maker.on(day('2026-11-10'), {
        from: { instant: at('Asia/Seoul', 2026, 11, 10, 9, 0) },
        to: { instant: at('Asia/Seoul', 2026, 11, 10, 10, 0) },
      });
      expect(board.realCards).toHaveLength(initialCount);
    } finally {
      destroy();
    }
  });

  it('re-checks enabled & pinned templateId on TimeGridDrag drop, converts Timed -> All-day, and cancels cleanly on Escape', () => {
    const root = document.createElement('div');
    const captured = new Set<number>();
    root.setPointerCapture = (id: number) => captured.add(id);
    root.releasePointerCapture = (id: number) => captured.delete(id);
    root.hasPointerCapture = (id: number) => captured.has(id);

    const allDayStrip = document.createElement('div');
    allDayStrip.dataset.testid = 'timegrid-allday';
    const allDayCell = document.createElement('div');
    allDayCell.dataset.day = '2026-11-12';
    allDayStrip.append(allDayCell);

    const col = document.createElement('div');
    col.dataset.timeColumn = '2026-11-10';
    const blockEl = document.createElement('div');
    blockEl.dataset.timeBlock = 'c1';
    col.append(blockEl);
    root.append(allDayStrip, col);
    document.body.append(root);

    vi.spyOn(col, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      top: 0,
      left: 0,
      right: 200,
      bottom: 1440,
      width: 200,
      height: 1440,
      toJSON: () => ({}),
    });
    const origElementsFromPoint = Object.getOwnPropertyDescriptor(document, 'elementsFromPoint');
    let pointerHits: Element[] = [blockEl, col, root];
    Object.defineProperty(document, 'elementsFromPoint', {
      configurable: true,
      writable: true,
      value: () => pointerHits,
    });

    const sendPointer = (
      target: EventTarget,
      type: string,
      pointerId: number,
      clientY: number,
    ): void => {
      const event = new MouseEvent(type, {
        bubbles: true,
        cancelable: true,
        button: 0,
        clientX: 50,
        clientY,
      });
      Object.defineProperties(event, {
        pointerId: { value: pointerId },
        pointerType: { value: 'mouse' },
        isPrimary: { value: true },
      });
      target.dispatchEvent(event);
    };

    let editable = true;
    let activeTemplateId: string | undefined = 'due';
    const onMoveTime = vi.fn();
    const onConvertToAllDay = vi.fn();
    const block = {
      id: 'c1',
      date: day('2026-11-10'),
      startMin: 540,
      endMin: 600,
      startInstant: at('Asia/Seoul', 2026, 11, 10, 9, 0),
      endInstant: at('Asia/Seoul', 2026, 11, 10, 10, 0),
      hasExplicitEnd: true,
      continuesBefore: false,
      continuesAfter: false,
      column: 0,
      colSpan: 1,
      columnCount: 1,
    };

    const drag = new TimeGridDrag({
      enabled: () => editable,
      templateId: () => activeTemplateId,
      timeZone: () => 'Asia/Seoul',
      block: () => block,
      days: () => ({ first: day('2026-11-10'), last: day('2026-11-10') }),
      onMoveTime,
      onResizeTime: vi.fn(),
      onConvertToAllDay,
      onCreateRange: vi.fn(),
      onDropAllDay: vi.fn(),
    });
    const detach = drag.attach(root);

    try {
      // 1. Escape cancels active move drag without calling `onMoveTime`.
      sendPointer(blockEl, 'pointerdown', 1, 550);
      sendPointer(window, 'pointermove', 1, 670);
      expect(drag.preview?.kind).toBe('move');
      expect(drag.active).toBe(true);
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      expect(drag.preview).toBeUndefined();
      expect(drag.active).toBe(false);
      sendPointer(window, 'pointerup', 1, 670);
      expect(onMoveTime).not.toHaveBeenCalled();

      // 2. Permission revoked mid-drag -> drop writes nothing.
      sendPointer(blockEl, 'pointerdown', 2, 550);
      sendPointer(window, 'pointermove', 2, 670);
      editable = false;
      sendPointer(window, 'pointerup', 2, 670);
      expect(onMoveTime).not.toHaveBeenCalled();

      // 3. Date property template changed mid-drag -> drop writes nothing.
      editable = true;
      sendPointer(blockEl, 'pointerdown', 3, 550);
      sendPointer(window, 'pointermove', 3, 670);
      activeTemplateId = 'other-date-prop';
      sendPointer(window, 'pointerup', 3, 670);
      expect(onMoveTime).not.toHaveBeenCalled();

      // 4. Dragging a timed block onto an all-day cell converts it to all-day.
      activeTemplateId = 'due';
      sendPointer(blockEl, 'pointerdown', 4, 550);
      pointerHits = [allDayCell, allDayStrip, root];
      sendPointer(window, 'pointermove', 4, 40);
      expect(drag.preview).toBeUndefined();
      expect(drag.allDayPreview).toEqual({
        id: 'c1',
        grip: 'move',
        days: { first: day('2026-11-12'), last: day('2026-11-12') },
      });
      sendPointer(window, 'pointerup', 4, 40);
      expect(onConvertToAllDay).toHaveBeenCalledWith('c1', day('2026-11-12'), 'due');
    } finally {
      detach();
      root.remove();
      if (origElementsFromPoint) {
        Object.defineProperty(document, 'elementsFromPoint', origElementsFromPoint);
      } else {
        delete (document as Partial<Document>).elementsFromPoint;
      }
    }
  });

  it('allows resizing an overnight continuation segment up to 00:00 while keeping non-continuation segments clamped to 15 min', () => {
    const root = document.createElement('div');
    const captured = new Set<number>();
    root.setPointerCapture = (id: number) => captured.add(id);
    root.releasePointerCapture = (id: number) => captured.delete(id);
    root.hasPointerCapture = (id: number) => captured.has(id);

    const col = document.createElement('div');
    col.dataset.timeColumn = '2026-11-11';
    const handle = document.createElement('div');
    handle.dataset.timeResize = 'night';
    col.append(handle);
    root.append(col);
    document.body.append(root);

    vi.spyOn(col, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      top: 0,
      left: 0,
      right: 200,
      bottom: 1440,
      width: 200,
      height: 1440,
      toJSON: () => ({}),
    });

    const sendPointer = (
      target: EventTarget,
      type: string,
      pointerId: number,
      clientY: number,
    ): void => {
      const event = new MouseEvent(type, {
        bubbles: true,
        cancelable: true,
        button: 0,
        clientX: 50,
        clientY,
      });
      Object.defineProperties(event, {
        pointerId: { value: pointerId },
        pointerType: { value: 'mouse' },
        isPrimary: { value: true },
      });
      target.dispatchEvent(event);
    };

    const onResizeTime = vi.fn();
    let currentBlock = {
      id: 'night',
      date: day('2026-11-11'),
      startMin: 0,
      endMin: 60,
      startInstant: at('Asia/Seoul', 2026, 11, 10, 22, 0),
      endInstant: at('Asia/Seoul', 2026, 11, 11, 1, 0),
      hasExplicitEnd: true,
      continuesBefore: true,
      continuesAfter: false,
      column: 0,
      colSpan: 1,
      columnCount: 1,
    };

    const drag = new TimeGridDrag({
      enabled: () => true,
      templateId: () => 'due',
      timeZone: () => 'Asia/Seoul',
      block: () => currentBlock,
      days: () => ({ first: day('2026-11-10'), last: day('2026-11-11') }),
      onMoveTime: vi.fn(),
      onResizeTime,
      onConvertToAllDay: vi.fn(),
      onCreateRange: vi.fn(),
      onDropAllDay: vi.fn(),
    });
    const detach = drag.attach(root);

    try {
      // Overnight continuation segment (`Nov 10 22:00 – Nov 11 01:00`) resizes up to `00:00`.
      sendPointer(handle, 'pointerdown', 1, 60);
      sendPointer(window, 'pointermove', 1, 0);
      expect(drag.preview).toEqual({
        kind: 'resize',
        id: 'night',
        date: day('2026-11-11'),
        startMin: 0,
        endMin: 0,
      });
      sendPointer(window, 'pointerup', 1, 0);
      expect(onResizeTime).toHaveBeenCalledWith('night', day('2026-11-11'), 0, 'due');

      // Same-day block starting at `00:00` (`continuesBefore: false`) still clamps to `00:15`.
      onResizeTime.mockClear();
      currentBlock = {
        ...currentBlock,
        startInstant: at('Asia/Seoul', 2026, 11, 11, 0, 0),
        continuesBefore: false,
      };
      sendPointer(handle, 'pointerdown', 2, 60);
      sendPointer(window, 'pointermove', 2, 0);
      expect(drag.preview).toEqual({
        kind: 'resize',
        id: 'night',
        date: day('2026-11-11'),
        startMin: 0,
        endMin: 15,
      });
      sendPointer(window, 'pointerup', 2, 0);
      expect(onResizeTime).toHaveBeenCalledWith('night', day('2026-11-11'), 15, 'due');
    } finally {
      detach();
      root.remove();
    }
  });
});

describe('undoable time-grid writes (write.ts)', () => {
  it('moves and resizes timed cards and reverts each in one undo step', async () => {
    const { board, workspace } = await makeDatedBoard();
    const beta = board.realCards.find((c) => c.title === 'Beta');
    if (!beta) throw new Error('Beta missing');
    const dueOf = () => {
      const current = board.card(beta.id);
      if (!current) throw new Error('Beta missing');
      return cardProperty(current, 'due');
    };

    expect(
      await moveCardTime(board, beta, DUE, day('2026-11-12'), 14 * 60 + 15, 'Asia/Seoul'),
    ).toBe(true);
    expect(dueOf()).toEqual({
      from: at('Asia/Seoul', 2026, 11, 12, 14, 15),
      to: at('Asia/Seoul', 2026, 11, 12, 15, 45),
    });

    const movedBeta = board.card(beta.id);
    if (!movedBeta) throw new Error('Beta missing');
    expect(
      await resizeCardTime(board, movedBeta, DUE, day('2026-11-12'), 17 * 60, 'Asia/Seoul'),
    ).toBe(true);
    expect(dueOf()).toEqual({
      from: at('Asia/Seoul', 2026, 11, 12, 14, 15),
      to: at('Asia/Seoul', 2026, 11, 12, 17, 0),
    });

    await workspace.undoLast();
    expect(dueOf()).toEqual({
      from: at('Asia/Seoul', 2026, 11, 12, 14, 15),
      to: at('Asia/Seoul', 2026, 11, 12, 15, 45),
    });

    const resizedBeta = board.card(beta.id);
    if (!resizedBeta) throw new Error('Beta missing');
    expect(await moveCardToAllDay(board, resizedBeta, DUE, day('2026-11-13'), 'Asia/Seoul')).toBe(
      true,
    );
    expect(dueOf()).toEqual({ from: '2026-11-13' });

    await workspace.undoLast();
    expect(dueOf()).toEqual({
      from: at('Asia/Seoul', 2026, 11, 12, 14, 15),
      to: at('Asia/Seoul', 2026, 11, 12, 15, 45),
    });

    const againBeta = board.card(beta.id);
    if (!againBeta) throw new Error('Beta missing');
    expect(await writeDateValue(board, againBeta, DUE, { from: { date: day('2026-11-12') } })).toBe(
      true,
    );
    expect(dueOf()).toEqual({ from: '2026-11-12' });
  });
});
