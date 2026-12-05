/**
 * A completion whose answer was lost (status 0) is read again: one of a card that
 * advances its own due date (`advance_due`) is stored as the card's next occurrence,
 * not done again, and is taken for stored all the same, single or with others, so
 * that its undo step stays and gives the due date before back. A card that makes its
 * next card instead (`spawn_next`) stays done, as the write said. A card another client
 * moved meanwhile is no such occurrence: the write is reported lost, and the other
 * client's due date stays.
 */
import { describe, expect, it, vi } from 'vitest';

import { calendarDate } from '$lib/logic/dates.ts';
import type { Recurrence } from '$lib/logic/recurrence.ts';
import { cardProperty } from '$lib/logic/wire.ts';
import { reckoningOf, storedAsAdvance } from '$lib/state/card-advances.ts';
import { BackendError, type CardPatch } from '$lib/state/backend.ts';
import { setCardsProperty } from '$lib/state/board-bulk.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

import { settle, setup, STATUS, boardOpened } from './support.ts';

const DUE = 'due';
const NOTE = 'note';
const HOWS = ['single', 'bulk'] as const;
const DAY = 86_400_000;
const MONTHLY: Recurrence = { every: 1, unit: 'month', anchor: 'due', mode: 'advance_due' };

/** The small board with a due date it names and `done` as its rule of done, open. */
async function chores() {
  const made = setup();
  const found = [...made.world.containers.values()].find((board) => board.title === 'Small');
  if (!found) throw new Error('the seed has no such board');
  await made.backend.patchContainer(found.id, {
    updatedCardProperties: [
      { id: DUE, name: 'Due', type: 'date', options: [] },
      { id: NOTE, name: 'Note', type: 'text', options: [] },
    ],
    doneWhen: { kind: 'option', propertyId: STATUS, optionIds: ['done'] },
    dueDatePropertyId: DUE,
  });
  await made.workspace.load();
  const board = await boardOpened(made.workspace, found.id);
  const read = (cardId: string) => made.backend.card(found.id, cardId);
  return { ...made, board, read };
}

/**
 * A card to do on 2099-01-31 that repeats as `recurrence` (monthly, advancing itself), on
 * its first occurrence (its rule counts its chain from nothing yet), with no step to undo.
 */
async function closing(board: BoardStore, recurrence: Recurrence = MONTHLY) {
  const card = await board.createCard({
    title: 'Close',
    properties: { [STATUS]: 'todo', [DUE]: { from: '2099-01-31' } },
    recurrence,
  });
  if (!card) throw new Error('the card was not made');
  await settle();
  board.workspace.undo.clear();
  return card;
}

/**
 * Sets `cardId` to `value` as `how` says, its answer lost: the write is stored as sent, or
 * not at all where `instead` goes in its place.
 */
async function writeLosingAnswer(
  board: BoardStore,
  cardId: string,
  how: (typeof HOWS)[number],
  value: string,
  instead?: () => Promise<unknown>,
): Promise<void> {
  const { backend } = board.workspace;
  if (how === 'single') {
    const patch = backend.patchCard.bind(backend);
    vi.spyOn(backend, 'patchCard').mockImplementationOnce(async (...args) => {
      await (instead ? instead() : patch(...args));
      throw new BackendError(0);
    });
    await board.setCardProperty(cardId, STATUS, value);
  } else {
    const batch = backend.batchPatchCards.bind(backend);
    vi.spyOn(backend, 'batchPatchCards').mockImplementationOnce(async (...args) => {
      await (instead ? instead() : batch(...args));
      throw new BackendError(0);
    });
    await setCardsProperty(board, [cardId], STATUS, value);
  }
  await settle();
}

describe('a completion whose answer was lost', () => {
  for (const how of HOWS) {
    it(`is stored when it advanced the card in place, and its undo stays (${how})`, async () => {
      const { board, workspace, read } = await chores();
      const card = await closing(board);
      const report = vi.spyOn(workspace, 'report');

      await writeLosingAnswer(board, card.id, how, 'done');
      expect(report, 'no save failure is reported').not.toHaveBeenCalled();
      const advanced = await read(card.id);
      expect(cardProperty(advanced, STATUS)).toBe('todo');
      expect(cardProperty(advanced, DUE)).toEqual({ from: '2099-02-28' });
      const shown = board.card(card.id);
      expect(shown && cardProperty(shown, DUE), 'the screen shows what was stored').toEqual({
        from: '2099-02-28',
      });
      expect(workspace.undo.canUndo, 'the step stays').toBe(true);

      await workspace.undoLast();
      await settle();
      const undone = await read(card.id);
      expect(cardProperty(undone, STATUS)).toBe('todo');
      expect(cardProperty(undone, DUE), 'the undo gives the due date back').toEqual({
        from: '2099-01-31',
      });
    });

    it(`is stored when it made the next card, as the write said (${how})`, async () => {
      const { board, workspace, read } = await chores();
      const weekly: Recurrence = { every: 1, unit: 'week', anchor: 'due', mode: 'spawn_next' };
      const card = await closing(board, weekly);
      const report = vi.spyOn(workspace, 'report');

      await writeLosingAnswer(board, card.id, how, 'done');
      expect(report).not.toHaveBeenCalled();
      expect(cardProperty(await read(card.id), STATUS)).toBe('done');
      expect(workspace.undo.canUndo).toBe(true);
    });

    it(`is refused when the lost write completed nothing, though another completion advanced the card (${how})`, async () => {
      const { board, workspace, read, other } = await chores();
      const card = await closing(board);
      const report = vi.spyOn(workspace, 'report');
      // Someone else completes the card meanwhile; this write is lost, not stored.
      await writeLosingAnswer(board, card.id, how, 'doing', () =>
        other.patchCard(board.boardId, card.id, { updatedProperties: { [STATUS]: 'done' } }),
      );
      expect(report).toHaveBeenCalledWith('save', expect.any(BackendError));
      expect(cardProperty(await read(card.id), DUE), 'the other completion').toEqual({
        from: '2099-02-28',
      });
      expect(workspace.undo.canUndo).toBe(false);
    });

    // Earlier, later, and onto the date the completion would give: the last keeps no chain,
    // where the completion would have handed on the one from 2099-01-31.
    for (const moved of ['2099-01-20', '2099-02-15', '2099-02-28']) {
      it(`is refused when another client moved the due date to ${moved} meanwhile (${how})`, async () => {
        const { board, workspace, read, other } = await chores();
        const card = await closing(board);
        const report = vi.spyOn(workspace, 'report');
        await writeLosingAnswer(board, card.id, how, 'done', () =>
          other.patchCard(board.boardId, card.id, {
            updatedProperties: { [DUE]: { from: moved } },
          }),
        );
        expect(report, 'the save failure is reported').toHaveBeenCalledWith(
          'save',
          expect.any(BackendError),
        );
        const stored = await read(card.id);
        expect(cardProperty(stored, STATUS), 'nothing completed it').toBe('todo');
        expect(cardProperty(stored, DUE), "the other client's due date stays").toEqual({
          from: moved,
        });
        expect(workspace.undo.canUndo, 'no step undoes what was not stored').toBe(false);
      });
    }
  }

  it('is refused when the card read is the one shown: the write was not stored', async () => {
    const { board, workspace, read } = await chores();
    const card = await closing(board);
    const report = vi.spyOn(workspace, 'report');
    await writeLosingAnswer(board, card.id, 'single', 'done', () => Promise.resolve());
    expect(report).toHaveBeenCalledWith('save', expect.any(BackendError));
    expect(cardProperty(await read(card.id), DUE)).toEqual({ from: '2099-01-31' });
    expect(workspace.undo.canUndo).toBe(false);
  });
});

/**
 * `storedAsAdvance` on a card as shown (`before`) and as read after a completion another
 * client stored for real (`read`): each guard alone turns the answer.
 */
describe('a lost completion held as stored', () => {
  const DONE: CardPatch = { updatedProperties: { [STATUS]: 'done' } };

  /**
   * A card due on 2099-01-31, shown once `first` (if any) was stored on it, and read again
   * once `patch` was stored too.
   */
  async function readAfter(
    patch: CardPatch = DONE,
    recurrence: Recurrence = MONTHLY,
    first?: CardPatch,
  ) {
    const made = await chores();
    const card = await closing(made.board, recurrence);
    if (first) await made.backend.patchCard(made.board.boardId, card.id, first);
    await settle();
    const before = made.board.card(card.id);
    await made.backend.patchCard(made.board.boardId, card.id, patch);
    const read = await made.read(card.id);
    const reckoning = reckoningOf(made.workspace.settings);
    const held = (sent: CardPatch, as = read, at = reckoning) =>
      storedAsAdvance(made.board.board, before, as, sent, at);
    return { before, read, reckoning, held };
  }

  it('holds the next occurrence, on the chain the completion hands on', async () => {
    const { read, held } = await readAfter();
    expect(cardProperty(read, DUE)).toEqual({ from: '2099-02-28' });
    expect(read.fields.recurrence?.from).toBe('2099-01-31');
    expect(held(DONE)).toBe(true);
  });

  it('holds no card the server did not send anew (`updatedAt`)', async () => {
    const { before, read, held } = await readAfter();
    expect(held(DONE, { ...read, updatedAt: before?.updatedAt ?? 0 })).toBe(false);
  });

  it('holds no write that did not make the card done', async () => {
    const { held } = await readAfter();
    expect(held({ updatedProperties: { [STATUS]: 'doing' } })).toBe(false);
  });

  it('holds no card read done', async () => {
    const { read, held } = await readAfter();
    const done = { ...read.fields.properties, [STATUS]: 'done' };
    expect(held(DONE, { ...read, fields: { ...read.fields, properties: done } })).toBe(false);
  });

  it('holds no card due on another date than the next', async () => {
    const { read, held } = await readAfter();
    const moved = { ...read.fields.properties, [DUE]: { from: '2099-02-27' } };
    expect(held(DONE, { ...read, fields: { ...read.fields, properties: moved } })).toBe(false);
  });

  it('holds no card on another chain than the one the completion hands on', async () => {
    const { read, held } = await readAfter();
    const anew = { ...MONTHLY };
    expect(held(DONE, { ...read, fields: { ...read.fields, recurrence: anew } })).toBe(false);
    const other = { ...MONTHLY, from: calendarDate(2099, 1, 30) };
    expect(held(DONE, { ...read, fields: { ...read.fields, recurrence: other } })).toBe(false);
  });

  it('holds a write of done and another value only where that value holds too', async () => {
    const { held } = await readAfter();
    // Another client completed the card; this write, never stored, also named a note.
    expect(held({ updatedProperties: { [STATUS]: 'done', [NOTE]: 'mine' } })).toBe(false);
    const both: CardPatch = { updatedProperties: { [STATUS]: 'done', [NOTE]: 'mine' } };
    const stored = await readAfter(both);
    expect(stored.held(both)).toBe(true);
  });

  it('holds a write of done and a due date, counted from that date', async () => {
    const sent: CardPatch = {
      updatedProperties: { [STATUS]: 'done', [DUE]: { from: '2099-03-15' } },
    };
    const { read, held } = await readAfter(sent);
    expect(cardProperty(read, DUE)).toEqual({ from: '2099-04-15' });
    expect(read.fields.recurrence?.from, 'a chain anew from the date sent').toBe('2099-03-15');
    expect(held(sent)).toBe(true);
    expect(held(DONE), 'not counted from the date shown').toBe(false);
  });

  it('holds a write of done and a due date on its chain or off it, as the server settles it', async () => {
    const date = (from: string): CardPatch => ({
      updatedProperties: { [STATUS]: 'done', [DUE]: { from } },
    });
    // Advanced once first: due on 2099-02-28, on the chain from 2099-01-31.
    const off = await readAfter(date('2099-03-10'), MONTHLY, DONE);
    expect(cardProperty(off.read, DUE)).toEqual({ from: '2099-04-10' });
    expect(off.read.fields.recurrence?.from, 'off its chain: anew').toBe('2099-03-10');
    expect(off.held(date('2099-03-10'))).toBe(true);
    const on = await readAfter(date('2099-03-31'), MONTHLY, DONE);
    expect(cardProperty(on.read, DUE)).toEqual({ from: '2099-04-30' });
    expect(on.read.fields.recurrence?.from, 'on its chain: kept').toBe('2099-01-31');
    expect(on.held(date('2099-03-31'))).toBe(true);
  });

  it('counts a rule from the day it is done on that day, the day before or the day after', async () => {
    // On tomorrow's weekday: done today, it is due tomorrow; done tomorrow, a week later.
    const days = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'] as const;
    const tomorrow = days[new Date(Date.now() + DAY).getUTCDay()] ?? 'mon';
    const rule: Recurrence = { ...MONTHLY, unit: 'week', anchor: 'done', byWeekday: [tomorrow] };
    const { read, reckoning, held } = await readAfter(DONE, rule);
    expect(held(DONE)).toBe(true);
    expect(held(DONE, read, { ...reckoning, now: reckoning.now + DAY })).toBe(true);
    expect(held(DONE, read, { ...reckoning, now: reckoning.now - DAY })).toBe(true);
    expect(held(DONE, read, { ...reckoning, now: reckoning.now + 2 * DAY })).toBe(false);
  });
});
