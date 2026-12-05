/**
 * The undo of a completion of a card that repeats gives back everything the
 * completion took, on the three ways a card is completed (a change of the
 * card, a drop into the column of done, a value set on several cards): the
 * rule a completion of the last occurrence took away (the next would be past
 * `until`), in both modes, with the first date of its chain, and the redo ends
 * the series again; the due date a completion that advanced the card in place
 * moved (none where the card had none); and the task items it unchecked, while
 * nothing was written in the body since, else the one who undid it is told
 * they stay unchecked. `revertCards` sends what it gives back to the server.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { DocNode } from '$lib/editor/schema.ts';
import type { CalendarDate } from '$lib/logic/dates.ts';
import type { Recurrence } from '$lib/logic/recurrence.ts';
import { cardProperty, cardRecurrence } from '$lib/logic/wire.ts';
import { setCardsProperty } from '$lib/state/board-bulk.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { nextCardNotices } from '$lib/state/next-cards.svelte.ts';

import { serverBackend, settle, setup, STATUS, boardOpened } from './support.ts';

const DUE = 'due';
const HOWS = ['single', 'drop', 'bulk'] as const;
type How = (typeof HOWS)[number];

/** A body with one task item, checked or not. */
const tasks = (checked: boolean): DocNode => ({
  type: 'doc',
  content: [
    {
      type: 'taskList',
      content: [
        {
          type: 'taskItem',
          attrs: { checked },
          content: [{ type: 'paragraph', content: [{ type: 'text', text: 'audit' }] }],
        },
      ],
    },
  ],
});

/** Whether the first task item of a body is checked. */
const checkedOf = (body: DocNode | null | undefined): unknown =>
  body?.content?.[0]?.content?.[0]?.attrs?.checked;

/** The small board with a due date it names and `done` as its rule of done, open. */
async function chores() {
  const made = setup();
  const found = [...made.world.containers.values()].find((board) => board.title === 'Small');
  if (!found) throw new Error('the seed has no such board');
  await made.backend.patchContainer(found.id, {
    updatedCardProperties: [{ id: DUE, name: 'Due', type: 'date', options: [] }],
    doneWhen: { kind: 'option', propertyId: STATUS, optionIds: ['done'] },
    dueDatePropertyId: DUE,
  });
  await made.workspace.load();
  const board = await boardOpened(made.workspace, found.id);
  const read = (cardId: string) => made.backend.card(found.id, cardId);
  return { ...made, board, boardId: found.id, read };
}

/** Completes `cardId` on `board` as `how` says. */
async function complete(board: BoardStore, cardId: string, how: How): Promise<void> {
  if (how === 'single') await board.setCardProperty(cardId, STATUS, 'done');
  else if (how === 'bulk') await setCardsProperty(board, [cardId], STATUS, 'done');
  else {
    const view = board.orderedViews[0];
    if (!view) throw new Error('the board has no view');
    await board.dropCards({ viewId: view.id, cardIds: [cardId], optionId: 'done', index: 0 });
  }
  await settle();
}

describe('the undo of the completion that ends a series', () => {
  for (const mode of ['advance_due', 'spawn_next'] as const) {
    for (const how of HOWS) {
      it(`gives the rule back and the redo ends it again (${mode}, ${how})`, async () => {
        const { board, workspace, read } = await chores();
        const last: Recurrence = {
          every: 1,
          unit: 'month',
          anchor: 'due',
          until: '2099-02-15' as CalendarDate,
          mode,
        };
        const card = await board.createCard({
          title: 'Close',
          properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-31' } },
          recurrence: last,
        });
        if (!card) throw new Error('the card was not made');
        const rule = cardRecurrence(await read(card.id));
        expect(rule).toMatchObject({ until: '2099-02-15' });
        await complete(board, card.id, how);
        const done = await read(card.id);
        expect(cardProperty(done, STATUS)).toBe('done');
        expect(cardRecurrence(done), 'the last occurrence ends the series').toBeUndefined();

        await workspace.undoLast();
        await settle();
        const undone = await read(card.id);
        expect(cardProperty(undone, STATUS)).toBe('todo');
        expect(cardProperty(undone, DUE)).toEqual({ from: '2099-01-31' });
        expect(cardRecurrence(undone), 'the undo gives the rule back').toEqual(rule);
        const shown = board.card(card.id);
        expect(shown && cardRecurrence(shown)).toEqual(rule);

        await workspace.redoLast();
        await settle();
        const redone = await read(card.id);
        expect(cardProperty(redone, STATUS)).toBe('done');
        expect(cardRecurrence(redone), 'the redo ends the series again').toBeUndefined();
      });
    }
  }

  for (const how of HOWS) {
    it(`gives back the first date of the chain of a card advanced before (${how})`, async () => {
      const { board, workspace, read } = await chores();
      const card = await board.createCard({
        title: 'Close',
        properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-31' } },
        recurrence: {
          every: 1,
          unit: 'month',
          anchor: 'due',
          until: '2099-03-15' as CalendarDate,
          mode: 'advance_due',
        },
      });
      if (!card) throw new Error('the card was not made');
      // The first occurrence advances the card to the end of February; its chain is from
      // the 31st of January. The next completion is of the last occurrence.
      await complete(board, card.id, 'single');
      const advanced = await read(card.id);
      expect(cardProperty(advanced, DUE)).toEqual({ from: '2099-02-28' });
      const rule = cardRecurrence(advanced);
      expect(rule?.from).toBe('2099-01-31');

      await complete(board, card.id, how);
      expect(cardRecurrence(await read(card.id))).toBeUndefined();
      await workspace.undoLast();
      await settle();
      const undone = await read(card.id);
      expect(cardProperty(undone, DUE)).toEqual({ from: '2099-02-28' });
      expect(cardRecurrence(undone), 'the rule as it was, its chain with it').toEqual(rule);
      // Completed again, it ends the series again, from the same chain.
      await workspace.redoLast();
      await settle();
      expect(cardRecurrence(await read(card.id))).toBeUndefined();
    });
  }
});

describe('the undo of a completion that advanced a card in place', () => {
  const monthly: Recurrence = { every: 1, unit: 'month', anchor: 'due', mode: 'advance_due' };

  /** A card that advances itself, due on the last day of January, with a task item checked. */
  async function checklist() {
    const made = await chores();
    const created = await made.backend.createCard(made.boardId, {
      title: 'Close',
      properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-31' } },
      recurrence: monthly,
      body: tasks(true),
    });
    await made.board.load();
    await settle();
    return { ...made, cardId: created.id };
  }

  for (const how of HOWS) {
    it(`checks its task items again while nothing was written since (${how})`, async () => {
      const { board, workspace, read, cardId } = await checklist();
      expect(board.card(cardId)?.tasksDone).toBe(1);
      await complete(board, cardId, how);
      const done = await read(cardId);
      expect(cardProperty(done, DUE)).toEqual({ from: '2099-02-28' });
      expect(checkedOf(done.body), 'the completion unchecks it').toBe(false);

      await workspace.undoLast();
      await settle();
      const undone = await read(cardId);
      expect(cardProperty(undone, STATUS)).toBe('todo');
      expect(cardProperty(undone, DUE)).toEqual({ from: '2099-01-31' });
      expect(checkedOf(undone.body), 'the undo checks it again').toBe(true);
      expect(board.card(cardId)?.tasksDone).toBe(1);
      expect(nextCardNotices(workspace).notice).toBeUndefined();

      await workspace.redoLast();
      await settle();
      const redone = await read(cardId);
      expect(cardProperty(redone, DUE)).toEqual({ from: '2099-02-28' });
      expect(checkedOf(redone.body)).toBe(false);
    });

    it(`keeps what was written since and says the tasks stay (${how})`, async () => {
      const { board, workspace, backend, boardId, read, cardId } = await checklist();
      await complete(board, cardId, how);
      const done = await read(cardId);
      const typed: DocNode = {
        ...tasks(false),
        content: [
          ...(tasks(false).content ?? []),
          { type: 'paragraph', content: [{ type: 'text', text: 'note' }] },
        ],
      };
      await backend.writeCardBody(boardId, cardId, { body: typed, readAt: done.updatedAt });

      await workspace.undoLast();
      await settle();
      const undone = await read(cardId);
      expect(cardProperty(undone, STATUS)).toBe('todo');
      expect(cardProperty(undone, DUE), 'the due date comes back all the same').toEqual({
        from: '2099-01-31',
      });
      expect(undone.body, 'what was typed since stays').toEqual(typed);
      expect(nextCardNotices(workspace).notice).toMatchObject({ kind: 'tasksKept', count: 1 });
    });
  }

  it('does not ask for the body back where the completion unchecked nothing', async () => {
    const { board, workspace, backend, boardId, read } = await chores();
    // Completed once with its task checked, then a second time with nothing checked: the
    // versions before and after the first are still the newest two.
    const created = await backend.createCard(boardId, {
      title: 'Close',
      properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-31' } },
      recurrence: monthly,
      body: tasks(true),
    });
    await board.load();
    await settle();
    await complete(board, created.id, 'single');
    const sent: unknown[] = [];
    const reverting = backend.revertCards.bind(backend);
    backend.revertCards = async (...args) => {
      sent.push(...args[1]);
      return reverting(...args);
    };
    await complete(board, created.id, 'single');
    expect(cardProperty(await read(created.id), DUE)).toEqual({ from: '2099-03-31' });
    await workspace.undoLast();
    await settle();
    const undone = await read(created.id);
    expect(cardProperty(undone, DUE)).toEqual({ from: '2099-02-28' });
    expect(checkedOf(undone.body), 'the first occurrence keeps its tasks unchecked').toBe(false);
    expect(sent).toEqual([expect.not.objectContaining({ restoreTasks: true })]);
  });

  for (const how of HOWS) {
    it(`takes back the due date it gave a card that had none (${how})`, async () => {
      const { board, workspace, world, read } = await chores();
      world.useClock(() => Date.UTC(2099, 0, 5, 12));
      const card = await board.createCard({
        title: 'Sweep',
        properties: { [STATUS]: 'todo' },
        recurrence: { every: 1, unit: 'week', anchor: 'due', mode: 'advance_due' },
      });
      if (!card) throw new Error('the card was not made');
      await complete(board, card.id, how);
      const completed = await read(card.id);
      expect(cardProperty(completed, DUE)).toEqual({ from: '2099-01-12' });

      await workspace.undoLast();
      await settle();
      const undone = await read(card.id);
      expect(cardProperty(undone, STATUS)).toBe('todo');
      expect(cardProperty(undone, DUE), 'no due date, as before').toBeUndefined();

      await workspace.redoLast();
      await settle();
      expect(cardProperty(await read(card.id), DUE), 'one step, as the completion').toEqual({
        from: '2099-01-12',
      });
    });
  }
});

describe('the set back sent to the server', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('carries the rule given back and the asking for the task items', async () => {
    const sent: unknown[] = [];
    vi.stubGlobal('fetch', async (_url: string, init: RequestInit) => {
      sent.push(typeof init.body === 'string' ? JSON.parse(init.body) : undefined);
      const answer = { cards: [], deletedNextIds: [], tasksNotRestored: ['c2'] };
      return new Response(JSON.stringify(answer), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      });
    });
    const rule: Recurrence = {
      every: 1,
      unit: 'week',
      anchor: 'due',
      from: '2099-01-05' as CalendarDate,
    };
    const reverted = await serverBackend('').revertCards('b', [
      { cardId: 'c1', updatedProperties: { s: 'todo' }, recurrence: rule },
      { cardId: 'c2', deletedProperties: ['due'], restoreTasks: true },
    ]);
    expect(sent).toEqual([
      {
        cards: [
          { cardId: 'c1', updatedProperties: { s: 'todo' }, recurrence: rule },
          { cardId: 'c2', deletedProperties: ['due'], restoreTasks: true },
        ],
      },
    ]);
    expect(reverted.tasksNotRestored).toEqual(['c2']);
  });
});
