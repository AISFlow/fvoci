/**
 * Gantt date changes are told apart by card and date property: a gesture on one date
 * property of a card, while an Auto-shift cascade on another of its date properties is
 * in flight, neither cancels that cascade nor takes over its undo step.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { GanttDateChange } from '$lib/features/views/gantt/date-change.svelte.ts';
import type { CalendarDate } from '$lib/logic/dates.ts';
import { axisOf } from '$lib/logic/gantt.ts';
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

import { mountDateChange } from './date-change-host.svelte.ts';

const DUE: PropertyTemplate = { id: 'due', name: 'Due', type: 'date', options: [] };
const DUE_ALT: PropertyTemplate = { id: 'due2', name: 'Due 2', type: 'date', options: [] };
const AFTER: PropertyTemplate = { id: 'after', name: 'After', type: 'relation', options: [] };

const cleanups: (() => void)[] = [];

afterEach(() => {
  while (cleanups.length > 0) cleanups.pop()?.();
});

function withValue(card: Card, propertyId: string, value: PropertyValue | undefined): Card {
  const kept = Object.entries(card.fields.properties).filter(([id]) => id !== propertyId);
  const properties = Object.fromEntries(
    value === undefined ? kept : [...kept, [propertyId, value]],
  );
  return { ...card, fields: { ...card.fields, properties } };
}

/** A board whose writes of `due` to card `a` wait until `release` is called. */
function gatedBoard(cards: Card[]) {
  const undo = new UndoManager();
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const store = {
    cards,
    canEdit: true,
    get realCards(): Card[] {
      return store.cards;
    },
    workspace: { regional: { timeZone: 'Asia/Seoul', weekStart: 7 as const }, locale: 'en', undo },
    card: (id: string | undefined) => store.cards.find((c) => c.id === id),
    inOneStep: <T>(gesture: (groupId: string) => Promise<T>): Promise<T> => undo.group(gesture),
    async setCardProperty(
      cardId: string,
      propertyId: string,
      value: PropertyValue | undefined,
      groupId?: string,
    ): Promise<void> {
      const current = store.card(cardId);
      if (!current) return;
      const previous = cardProperty(current, propertyId);
      const write = (next: PropertyValue | undefined): void => {
        store.cards = store.cards.map((c) =>
          c.id === cardId ? withValue(c, propertyId, next) : c,
        );
      };
      await undo.perform(
        async () => {
          if (cardId === 'a' && propertyId === DUE.id) await gate;
          write(value);
        },
        () => {
          write(previous);
          return Promise.resolve();
        },
        'changeProperty',
        groupId,
      );
    },
  };
  const valueOf = (id: string, propertyId: string): PropertyValue | undefined => {
    const card = store.card(id);
    return card ? cardProperty(card, propertyId) : undefined;
  };
  return { board: store as unknown as BoardStore, undo, release, valueOf };
}

function datedCard(id: string, values: Record<string, PropertyValue>, after?: string): Card {
  const card = createCard();
  card.id = id;
  for (const [propertyId, value] of Object.entries(values))
    setCardProperty(card, propertyId, value);
  if (after) setCardProperty(card, AFTER.id, [relationLink(after, 'fs', 0)]);
  return card;
}

function createDateChange(board: BoardStore, template: () => PropertyTemplate): GanttDateChange {
  const axis = axisOf({
    zoom: 'week',
    weekStart: 7,
    today: '2026-11-10' as CalendarDate,
    spans: [],
  });
  const mounted = mountDateChange({
    board: () => board,
    template,
    dependency: () => AFTER,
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

describe('Gantt date changes keyed by card and date property', () => {
  it('keeps a cascade on one date property when the same card moves on another meanwhile', async () => {
    const a = datedCard('a', {
      [DUE.id]: { from: '2026-11-10', to: '2026-11-12' },
      [DUE_ALT.id]: { from: '2026-11-20' },
    });
    const b = datedCard('b', { [DUE.id]: { from: '2026-11-13', to: '2026-11-14' } }, 'a');
    const { board, undo, release, valueOf } = gatedBoard([a, b]);
    let template = DUE;
    const dateChange = createDateChange(board, () => template);
    dateChange.setAutoShift(true);

    // The root write of `due` waits; the view shows `due2` and the same card moves on it.
    dateChange.drop('a', 'move', {
      first: '2026-11-14' as CalendarDate,
      last: '2026-11-16' as CalendarDate,
    });
    template = DUE_ALT;
    dateChange.drop('a', 'move', {
      first: '2026-11-22' as CalendarDate,
      last: '2026-11-22' as CalendarDate,
    });
    await vi.waitFor(() => {
      expect(valueOf('a', DUE_ALT.id)).toEqual({ from: '2026-11-22' });
    });
    release();
    await vi.waitFor(() => {
      expect(dateChange.writing).toBe(0);
    });

    expect(valueOf('a', DUE.id)).toEqual({ from: '2026-11-14', to: '2026-11-16' });
    expect(valueOf('b', DUE.id), 'the successor of the first gesture shifts').toEqual({
      from: '2026-11-16',
      to: '2026-11-17',
    });

    // Undo takes back all three: the move on `due2`, made in the middle of the cascade,
    // comes between its root and its successor, and nothing of either is dropped.
    for (let step = 0; step < 3; step += 1) await undo.undo();
    expect(valueOf('a', DUE.id)).toEqual({ from: '2026-11-10', to: '2026-11-12' });
    expect(valueOf('b', DUE.id)).toEqual({ from: '2026-11-13', to: '2026-11-14' });
    expect(valueOf('a', DUE_ALT.id)).toEqual({ from: '2026-11-20' });
    expect(undo.canUndo).toBe(false);
  });
});
