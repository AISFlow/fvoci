/**
 * The next card that completing a card that repeats makes, as a board shows
 * it: the one who completed it is told its number, and the undo of the
 * change makes the card not done and repeating again and takes the next card
 * away; a redo makes a next card anew. A drop into the column of done, and a
 * value set on several cards at once, are the same.
 */
import { describe, expect, it, vi } from 'vitest';

import { cardProperty, cardRecurredTo, cardRecurrence } from '$lib/logic/wire.ts';
import { isBackendError } from '$lib/state/backend.ts';
import { setCardsProperty } from '$lib/state/board-bulk.ts';
import { nextCardNotices } from '$lib/state/next-cards.svelte.ts';

import { settle, setup, STATUS, boardOpened } from './support.ts';

const DUE = 'due';
const weekly = { every: 1, unit: 'week', anchor: 'due' } as const;

/** The small board with a due date it names and `done` as its rule of done, open, with a card that repeats. */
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
  const card = await board.createCard({
    title: 'Water',
    properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-15' } },
    recurrence: weekly,
  });
  if (!card) throw new Error('the card was not made');
  const waters = async () =>
    (await made.backend.cards(found.id)).filter((each) => each.title === 'Water');
  return { ...made, board, card, waters, notices: nextCardNotices(made.workspace) };
}

describe('the next card of a card that repeats, on a board', () => {
  it('is told to the one who completed it, and goes with the undo', async () => {
    const { board, card, waters, notices } = await chores();
    await board.setCardProperty(card.id, STATUS, 'done');
    await settle();
    const nextId = cardRecurredTo(board.card(card.id) ?? card);
    expect(nextId).toBeDefined();
    const next = board.card(nextId);
    expect(next?.number).toBeDefined();
    expect(notices.notice).toMatchObject({ number: next?.number, count: 1 });
    expect(await waters()).toHaveLength(2);

    await notices.undo();
    await settle();
    expect(notices.notice).toBeUndefined();
    const undone = board.card(card.id);
    expect(undone && cardProperty(undone, STATUS)).toBe('todo');
    expect(undone && cardRecurrence(undone)).toEqual(weekly);
    expect(undone && cardRecurredTo(undone)).toBeUndefined();
    expect(board.card(nextId)).toBeUndefined();
    expect(await waters()).toHaveLength(1);
  });

  it('is made anew by the redo, and taken back by the undo after it', async () => {
    const { board, card, waters, workspace } = await chores();
    await board.setCardProperty(card.id, STATUS, 'done');
    const first = cardRecurredTo(board.card(card.id) ?? card);
    await workspace.undoLast();
    await workspace.redoLast();
    const again = cardRecurredTo(board.card(card.id) ?? card);
    expect(again).toBeDefined();
    expect(again).not.toBe(first);
    expect(await waters()).toHaveLength(2);
    await workspace.undoLast();
    expect(await waters()).toHaveLength(1);
    expect(cardRecurrence(board.card(card.id) ?? card)).toEqual(weekly);
  });

  it('comes of a drop into the column of done, and goes with its undo', async () => {
    const { board, card, waters, notices, workspace } = await chores();
    const view = board.orderedViews[0];
    if (!view) throw new Error('no view');
    await board.dropCards({ viewId: view.id, cardIds: [card.id], optionId: 'done', index: 0 });
    await settle();
    expect(notices.notice?.count).toBe(1);
    expect(await waters()).toHaveLength(2);
    await workspace.undoLast();
    expect(await waters()).toHaveLength(1);
    const undone = board.card(card.id);
    expect(undone && cardProperty(undone, STATUS)).toBe('todo');
    expect(undone && cardRecurrence(undone)).toEqual(weekly);
  });

  it('comes of a value set on several cards at once, and goes with its undo', async () => {
    const { board, card, waters, notices, workspace } = await chores();
    const other = await board.createCard({
      title: 'Water',
      properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-16' } },
      recurrence: weekly,
    });
    if (!other) throw new Error('the card was not made');
    await setCardsProperty(board, [card.id, other.id], STATUS, 'done');
    await settle();
    expect(notices.notice?.count).toBe(2);
    expect(await waters()).toHaveLength(4);
    await workspace.undoLast();
    expect(await waters()).toHaveLength(2);
    for (const id of [card.id, other.id]) {
      const undone = board.card(id);
      expect(undone && cardProperty(undone, STATUS)).toBe('todo');
      expect(undone && cardRecurrence(undone)).toEqual(weekly);
      expect(undone && cardRecurredTo(undone)).toBeUndefined();
    }
  });

  it('goes with the values of the card in one write, and stays once done', async () => {
    const { backend, board, card, waters, workspace } = await chores();
    await board.setCardProperty(card.id, STATUS, 'done');
    const calls: string[] = [];
    const reverting = backend.revertCards.bind(backend);
    const patching = backend.patchCard.bind(backend);
    backend.revertCards = async (...args) => {
      calls.push(`revert ${args[1].map((item) => item.takeBackNext?.nextId ?? '-').join(' ')}`);
      return reverting(...args);
    };
    backend.patchCard = async (...args) => {
      calls.push('patch');
      return patching(...args);
    };
    const firstNext = cardRecurredTo(board.card(card.id) ?? card) ?? '';
    await workspace.undoLast();
    expect(calls).toEqual([`revert ${firstNext}`]);
    const repeating = board.card(card.id);
    expect(repeating && cardProperty(repeating, STATUS)).toBe('todo');
    expect(repeating && cardRecurrence(repeating)?.unit).toBe('week');
    expect(board.card(firstNext)).toBeUndefined();

    // Done by another before the undo: the chain goes on from it.
    await workspace.redoLast();
    const nextId = cardRecurredTo(board.card(card.id) ?? card) ?? '';
    await backend.patchCard(board.boardId, nextId, { updatedProperties: { [STATUS]: 'done' } });
    calls.length = 0;
    await workspace.undoLast();
    expect(calls).toEqual([`revert ${nextId}`]);
    // The server kept it: it stays on the board.
    expect(board.card(nextId)).toBeDefined();
    const undone = board.card(card.id);
    expect(undone && cardProperty(undone, STATUS)).toBe('todo');
    expect(undone && cardRecurrence(undone)).toBeUndefined();
    expect(await waters()).toHaveLength(3);
    // Back from the trash, the first next card does not repeat: no second chain.
    const [back] = await backend.batchRestoreCards(board.boardId, [firstNext]);
    expect(back && cardRecurrence(back)).toBeUndefined();
  });

  it('leaves the history alone once a later change came', async () => {
    const { board, card, waters, notices } = await chores();
    await board.setCardProperty(card.id, STATUS, 'done');
    await settle();
    await board.changeCard(card.id, (each) => ({ ...each, title: 'Water the fern' }));
    await notices.undo();
    expect(notices.notice).toBeUndefined();
    expect(board.card(card.id)?.title).toBe('Water the fern');
    // The next card, still called as the card was, stays.
    expect(await waters()).toHaveLength(1);
  });

  it('leaves the history alone once a later change came, in the same millisecond', async () => {
    // A clock that stands still: the two changes share a checkpoint, and only their
    // steps tell them apart (`UndoManager.currentStep`), as the notice must.
    vi.useFakeTimers({ toFake: ['Date'] });
    try {
      const { board, card, waters, notices, workspace } = await chores();
      await board.setCardProperty(card.id, STATUS, 'done');
      await settle();
      const firstStep = workspace.undo.currentStep;
      const firstCheckpoint = workspace.undo.currentCheckpoint;
      expect(notices.notice?.step).toBe(firstStep);

      await board.changeCard(card.id, (each) => ({ ...each, title: 'Water the fern' }));
      expect(workspace.undo.currentCheckpoint).toBe(firstCheckpoint);
      expect(workspace.undo.currentStep).not.toBe(firstStep);

      await notices.undo();
      expect(notices.notice).toBeUndefined();
      expect(board.card(card.id)?.title).toBe('Water the fern');
      expect(await waters()).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });
});

const monthly = { every: 1, unit: 'month', anchor: 'due', mode: 'advance_due' } as const;

/** The small board as `chores` makes it, with a card due the 31st of January that advances itself monthly. */
async function closing() {
  const made = await chores();
  const card = await made.board.createCard({
    title: 'Close',
    properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-31' } },
    recurrence: monthly,
  });
  if (!card) throw new Error('the card was not made');
  const due = () => {
    const shown = made.board.card(card.id);
    return shown && cardProperty(shown, DUE);
  };
  return { ...made, closing: card, due };
}

describe('a card that advances its own due date, on a board', () => {
  it('is completed as it was read, given its due date back by the undo, and by the redo the date it was advanced to', async () => {
    const { backend, board, closing: card, due, workspace } = await closing();
    const sent: (number | undefined)[] = [];
    const patching = backend.patchCard.bind(backend);
    backend.patchCard = async (...args) => {
      sent.push(args[2].readAt);
      return patching(...args);
    };
    await board.setCardProperty(card.id, STATUS, 'done');
    expect(due()).toEqual({ from: '2099-02-28' });
    const read = board.card(card.id)?.updatedAt;
    await board.setCardProperty(card.id, STATUS, 'done');
    expect(due()).toEqual({ from: '2099-03-31' });
    expect(sent).toEqual([card.updatedAt, read]);

    await workspace.undoLast();
    const undone = board.card(card.id);
    expect(due()).toEqual({ from: '2099-02-28' });
    expect(undone && cardProperty(undone, STATUS)).toBe('todo');
    expect(undone && cardRecurrence(undone)).toEqual({ ...monthly, from: '2099-01-31' });

    await workspace.redoLast();
    expect(due()).toEqual({ from: '2099-03-31' });
    const redone = board.card(card.id);
    expect(redone && cardProperty(redone, STATUS)).toBe('todo');
    expect(redone && cardRecurrence(redone)).toEqual({ ...monthly, from: '2099-01-31' });
    // As the redo left it, sent as it was read then.
    expect(sent.at(-1)).toBe(undone?.updatedAt);
  });

  it('is refused for a second completion of an occurrence read before the first', async () => {
    const { backend, board, closing: card } = await closing();
    await backend.patchCard(board.boardId, card.id, {
      updatedProperties: { [STATUS]: 'done' },
      readAt: card.updatedAt,
    });
    const refused = await backend
      .patchCard(board.boardId, card.id, {
        updatedProperties: { [STATUS]: 'done' },
        readAt: card.updatedAt,
      })
      .catch((error: unknown) => error);
    expect(isBackendError(refused) && refused.status).toBe(409);
    const read = await backend.card(board.boardId, card.id);
    expect(cardProperty(read, DUE)).toEqual({ from: '2099-02-28' });
  });

  it('is dropped into the column of done as it was read, and given its due date back by the undo', async () => {
    const { backend, board, closing: card, due, workspace } = await closing();
    const sent: (Readonly<Record<string, number>> | undefined)[] = [];
    const moving = backend.moveViewCards.bind(backend);
    backend.moveViewCards = async (...args) => {
      sent.push(args[2].readAt);
      return moving(...args);
    };
    const view = board.orderedViews[0];
    if (!view) throw new Error('no view');
    await board.dropCards({ viewId: view.id, cardIds: [card.id], optionId: 'done', index: 0 });
    expect(due()).toEqual({ from: '2099-02-28' });
    expect(sent).toEqual([{ [card.id]: card.updatedAt }]);
    await workspace.undoLast();
    expect(due()).toEqual({ from: '2099-01-31' });
    const undone = board.card(card.id);
    await workspace.redoLast();
    expect(due()).toEqual({ from: '2099-02-28' });
    expect(sent.at(-1)).toEqual({ [card.id]: undone?.updatedAt });
  });

  it('is completed with several cards as it was read, and given its due date back by the undo', async () => {
    const { backend, board, closing: card, due, workspace } = await closing();
    const sent: (Readonly<Record<string, number>> | undefined)[] = [];
    const patching = backend.batchPatchCards.bind(backend);
    backend.batchPatchCards = async (...args) => {
      sent.push(args[2].readAt);
      return patching(...args);
    };
    await board.setCardProperty(card.id, STATUS, 'done');
    const read = board.card(card.id)?.updatedAt;
    await setCardsProperty(board, [card.id], STATUS, 'done');
    expect(due()).toEqual({ from: '2099-03-31' });
    expect(sent).toEqual([{ [card.id]: read }]);
    await workspace.undoLast();
    expect(due()).toEqual({ from: '2099-02-28' });
    const undone = board.card(card.id);
    expect(undone && cardRecurrence(undone)).toEqual({ ...monthly, from: '2099-01-31' });
    await workspace.redoLast();
    expect(due()).toEqual({ from: '2099-03-31' });
    expect(sent.at(-1)).toEqual({ [card.id]: undone?.updatedAt });
  });

  it('is completed once by two values set on several cards one after the other, the first under way', async () => {
    const { board, closing: card, due } = await closing();
    const first = setCardsProperty(board, [card.id], STATUS, 'done');
    const second = setCardsProperty(board, [card.id], STATUS, 'done');
    await Promise.all([first, second]);
    expect(due()).toEqual({ from: '2099-02-28' });
  });

  it('is refused a second completion of an occurrence read before the first, in a batch or a move', async () => {
    const { backend, board, closing: card } = await closing();
    const view = board.orderedViews[0];
    if (!view) throw new Error('no view');
    const readAt = { [card.id]: card.updatedAt };
    const done = { updatedProperties: { [STATUS]: 'done' }, readAt };
    await backend.batchPatchCards(board.boardId, [card.id], done);
    const refused = (sending: Promise<unknown>) =>
      sending.then(
        () => 200,
        (error: unknown) => (isBackendError(error) ? error.status : error),
      );
    expect(await refused(backend.batchPatchCards(board.boardId, [card.id], done))).toBe(409);
    const move = { cardIds: [card.id], groupPropertyId: STATUS, groupValue: 'done', readAt };
    expect(await refused(backend.moveViewCards(board.boardId, view.id, move))).toBe(409);
    const elsewhere = { ...done, readAt: { other: card.updatedAt } };
    expect(await refused(backend.batchPatchCards(board.boardId, [card.id], elsewhere))).toBe(400);
    const read = await backend.card(board.boardId, card.id);
    expect(cardProperty(read, DUE)).toEqual({ from: '2099-02-28' });
  });
});
