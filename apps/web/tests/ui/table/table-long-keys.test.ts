/**
 * The keys that move up and down a table drawn in part (past WINDOW_FROM
 * rows): they move by every row it has, drawn or not, and a row they lead
 * to that is not drawn is drawn where it is and then focused.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import type { SeedTemplate } from '$lib/state/memory/seed.ts';

import { openFirstBoard, setup, settle } from '../../state/support.ts';

import TableHarness from './TableHarness.svelte';

const COUNT = 240;
const DIGITS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
const title = (at: number): string => `Card ${String(at).padStart(3, '0')}`;

/** A board with a table of `COUNT` cards, in the order of their titles. */
function template(): SeedTemplate {
  return {
    key: 'long-table',
    onboarding: false,
    board: {
      id: 'b',
      title: 'Long',
      description: '',
      icon: '',
      showDescription: false,
      cardProperties: [{ id: 'note', name: 'Note', type: 'text', options: [] }],
    },
    views: [
      {
        id: 'v',
        title: 'All',
        fields: {
          viewType: 'table',
          shownProperties: ['note'],
          visibleGroups: [],
          hiddenGroups: [],
          collapsedGroups: [],
          sort: [],
          columnWidths: {},
          columnCalculations: {},
          filter: { operation: 'and', filters: [] },
        },
      },
    ],
    cards: Array.from({ length: COUNT }, (_, at) => ({
      id: `c${String(at)}`,
      title: title(at),
      fields: {
        icon: '',
        isTemplate: false,
        order: `V${DIGITS[1 + Math.floor(at / 61)] ?? ''}${DIGITS[1 + (at % 61)] ?? ''}`,
        properties: {},
      },
      body: null,
    })),
    files: [],
  };
}

const grid = (): HTMLElement => screen.getByRole('grid');

/** The title of the row of the cell with the focus, or the `data-row` of a row of no card. */
function focusedRow(): string | undefined {
  const row = document.activeElement?.closest<HTMLElement>('[data-nav-row]');
  return row?.querySelector('[data-slot="row-title"]')?.textContent ?? row?.dataset.row;
}

function cellIn(rowTitle: string): HTMLElement {
  const row = [...grid().querySelectorAll<HTMLElement>('[data-nav-row]')].find(
    (each) => each.querySelector('[data-slot="row-title"]')?.textContent === rowTitle,
  );
  const cell = row?.querySelector<HTMLElement>('[data-cell][data-col="note"]');
  if (!cell) throw new Error(`no row "${rowTitle}" drawn`);
  return cell;
}

/** Presses `key` on the element with the focus, and waits for the row it leads to. */
async function press(key: string, init: KeyboardEventInit = {}): Promise<void> {
  const target = document.activeElement;
  if (!(target instanceof HTMLElement)) throw new Error('nothing has the focus');
  await fireEvent.keyDown(target, { key, ...init });
  await settle();
  await tick();
}

async function mountScrolledToTheMiddle(): Promise<void> {
  const { board } = await openFirstBoard(setup([template()]));
  render(TableHarness, { props: { board, viewId: board.orderedViews[0]?.id ?? '' } });
  await tick();
  const box = grid();
  let top = 0;
  Object.defineProperty(box, 'scrollTop', {
    get: () => top,
    set: (value: number) => {
      top = value;
    },
  });
  box.scrollTop = 120 * 37;
  await fireEvent.scroll(box);
  await tick();
}

beforeAll(() => {
  vi.stubGlobal('CSS', { escape: (value: string) => value });
  Element.prototype.scrollIntoView = () => undefined;
});

afterEach(() => {
  cleanup();
});

describe('the keys in a long table', () => {
  it('lead from the heading down to the first card, which is not drawn yet', async () => {
    await mountScrolledToTheMiddle();
    expect(grid().getAttribute('aria-rowcount')).toBe(String(COUNT + 3));
    expect(() => cellIn(title(0))).toThrow();
    cellIn(title(120)).focus();

    await press('Home', { ctrlKey: true });
    expect(focusedRow()).toBe('header');
    await press('ArrowDown');
    expect(focusedRow()).toBe(title(0));
    await press('ArrowDown');
    expect(focusedRow()).toBe(title(1));
    await press('ArrowUp');
    await press('ArrowUp');
    expect(focusedRow()).toBe('header');
  });

  it('lead from the totals up to the last card, past the row that adds one', async () => {
    await mountScrolledToTheMiddle();
    grid().scrollTop = 0;
    await fireEvent.scroll(grid());
    await tick();
    expect(() => cellIn(title(COUNT - 1))).toThrow();
    cellIn(title(10)).focus();

    await press('End', { ctrlKey: true });
    expect(focusedRow()).toBe('calculations');
    await press('ArrowUp');
    expect(focusedRow()).toMatch(/^add:/);
    await press('ArrowUp');
    expect(focusedRow()).toBe(title(COUNT - 1));
    await press('ArrowUp');
    expect(focusedRow()).toBe(title(COUNT - 2));
  });

  it('move by the rows drawn, one by one, through a run that was not drawn', async () => {
    await mountScrolledToTheMiddle();
    cellIn(title(120)).focus();
    // Further down than the rows drawn near it: each row comes as it is reached.
    for (let step = 0; step < 60; step += 1) await press('ArrowDown');
    expect(focusedRow()).toBe(title(180));
  });
});
