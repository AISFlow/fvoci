/**
 * The undo of reopening a done card that advances its own due date (`advance_due`) sets it
 * back to done as it was, on the three ways a card is reopened (a change of the card, a value
 * set on several cards, a drop out of the column of done): sent as a set back (`revertCards`),
 * which is no completion, its due date stays, its rule too, and its task items stay checked.
 * A patch of done would complete it anew and advance it.
 */
import { describe, expect, it, vi } from 'vitest';

import type { DocNode } from '$lib/editor/schema.ts';
import { cardProperty, cardRecurrence } from '$lib/logic/wire.ts';
import { setCardsProperty } from '$lib/state/board-bulk.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

import { settle, setup, STATUS, boardOpened } from './support.ts';

const DUE = 'due';
const HOWS = ['single', 'bulk', 'drop'] as const;

/** A body with one task item, checked. */
const checked: DocNode = {
  type: 'doc',
  content: [
    {
      type: 'taskList',
      content: [
        {
          type: 'taskItem',
          attrs: { checked: true },
          content: [{ type: 'paragraph', content: [{ type: 'text', text: 'audit' }] }],
        },
      ],
    },
  ],
};

/** The small board with a due date and `done` as its rule of done, a done card on it that advances itself. */
async function doneAdvancing() {
  const made = setup();
  const found = [...made.world.containers.values()].find((board) => board.title === 'Small');
  if (!found) throw new Error('the seed has no such board');
  await made.backend.patchContainer(found.id, {
    updatedCardProperties: [{ id: DUE, name: 'Due', type: 'date', options: [] }],
    doneWhen: { kind: 'option', propertyId: STATUS, optionIds: ['done'] },
    dueDatePropertyId: DUE,
  });
  const created = await made.backend.createCard(found.id, {
    title: 'Close',
    properties: { [STATUS]: 'done', [DUE]: { from: '2099-01-31' } },
    recurrence: { every: 1, unit: 'month', anchor: 'due', mode: 'advance_due' },
    body: checked,
  });
  await made.workspace.load();
  const board = await boardOpened(made.workspace, found.id);
  await settle();
  const read = () => made.backend.card(found.id, created.id);
  return { ...made, board, cardId: created.id, read };
}

/** Reopens `cardId` on `board` as `how` says. */
async function reopen(board: BoardStore, cardId: string, how: (typeof HOWS)[number]) {
  if (how === 'single') await board.setCardProperty(cardId, STATUS, 'todo');
  else if (how === 'bulk') await setCardsProperty(board, [cardId], STATUS, 'todo');
  else {
    const view = board.orderedViews[0];
    if (!view) throw new Error('the board has no view');
    await board.dropCards({ viewId: view.id, cardIds: [cardId], optionId: 'todo', index: 0 });
  }
  await settle();
}

describe('the undo of reopening a done card that advances itself', () => {
  for (const how of HOWS) {
    it(`sets it back to done as it was (${how})`, async () => {
      const { board, workspace, backend, cardId, read } = await doneAdvancing();
      const rule = cardRecurrence(await read());
      expect(rule?.mode).toBe('advance_due');
      await reopen(board, cardId, how);
      expect(cardProperty(await read(), STATUS)).toBe('todo');

      const reverts = vi.spyOn(backend, 'revertCards');
      await workspace.undoLast();
      await settle();
      expect(reverts, 'sent as a set back').toHaveBeenCalledTimes(1);
      const undone = await read();
      expect(cardProperty(undone, STATUS)).toBe('done');
      expect(cardProperty(undone, DUE), 'not advanced').toEqual({ from: '2099-01-31' });
      expect(cardRecurrence(undone)).toEqual(rule);
      expect(undone.body, 'its task items stay checked').toEqual(checked);
      const shown = board.card(cardId);
      expect(shown && cardProperty(shown, DUE)).toEqual({ from: '2099-01-31' });

      // The redo reopens it again; nothing was completed in between.
      await workspace.redoLast();
      await settle();
      const redone = await read();
      expect(cardProperty(redone, STATUS)).toBe('todo');
      expect(cardProperty(redone, DUE)).toEqual({ from: '2099-01-31' });
    });
  }
});

describe('a set back to done that moves the due date', () => {
  // As the server's `write_back`: one write of both would settle the chain so.
  for (const [due, from] of [
    ['2099-02-10', undefined],
    ['2099-03-31', '2099-01-31'],
  ] as const) {
    it(`starts the chain anew off it, and keeps it on it (${due})`, async () => {
      const { board, backend, cardId, read } = await doneAdvancing();
      await backend.patchCard(board.boardId, cardId, { updatedProperties: { [STATUS]: 'todo' } });
      await backend.patchCard(board.boardId, cardId, { updatedProperties: { [STATUS]: 'done' } });
      const advanced = await read();
      expect(cardProperty(advanced, DUE)).toEqual({ from: '2099-02-28' });
      expect(cardRecurrence(advanced)?.from).toBe('2099-01-31');

      await backend.revertCards(board.boardId, [
        { cardId, updatedProperties: { [STATUS]: 'done', [DUE]: { from: due } } },
      ]);
      const set = await read();
      expect(cardProperty(set, STATUS)).toBe('done');
      expect(cardProperty(set, DUE), 'not advanced').toEqual({ from: due });
      expect(cardRecurrence(set)?.from).toBe(from);
    });
  }
});
