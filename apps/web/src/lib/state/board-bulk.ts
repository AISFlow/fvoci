/**
 * One value of one property put on many cards of a board at once, as the
 * bar of a selection does it (features/views/BulkBar.svelte): one request
 * (`batchPatchCards`), which the server stores all or none, and one step of
 * the history. A function of the board store, which it is given.
 *
 * The cards show the value at once. When the request is refused nothing was
 * stored, and every card that still shows what it wrote is shown again as it
 * was; a card that something else changed meanwhile keeps that change, and
 * so does one of which a newer version came from the server (its `updatedAt`
 * is not the one it had when the value was shown), whatever it holds. An
 * answer that was lost (status 0) may have been stored all the same: the
 * cards are read again, and when they hold what was written, that reading
 * is the answer; a card that advances its own due date holds a completion
 * as its next occurrence, not done again (`storedAsAdvance`).
 *
 * A card that repeats and is made done makes its next card on the server: the
 * one who did it is told (`NextCardNotices`), and undo makes it repeat again
 * and takes the next card away, as it does for a single card. A card that
 * advances its own due date instead is sent with the `updatedAt` it has once
 * the writes under way on it answered (`readAt`): of two that complete the same
 * occurrence, the second is refused rather than advancing it a second step;
 * undo gives it its due date and body before back. One whose last occurrence
 * is completed repeats no more, and undo gives it its rule back
 * (`card-advances.ts`).
 *
 * Undo gives each card back its own value. The route sets one value on all
 * the cards it names, so undo sends one request for each value the cards had
 * (no value at all is one of them); each is a value set, not a change, and
 * may be sent again. Undo and redo leave out the cards that are gone by then.
 *
 * A batch made over another one under way on the same cards waits for its
 * answer before it is sent; where that one was refused, what the later one
 * gives back is what was stored, not the value refused (`overRefused`). A
 * card that shows the value only because a batch under way put it there is
 * part of the later one all the same: that batch may yet be refused.
 *
 * These writes do not go through the store's writes of single cards: a
 * version of a card that arrives while one is under way is shown, and the
 * answer, newer, then takes its place. A single card's write made over a
 * batch under way is not waited for.
 */
import type { Recurrence } from '../logic/recurrence.ts';
import type { PropertyValue } from '../logic/wire.ts';

import type { CardPropertiesPatch } from './authority-types.ts';
import { isBackendError, type CardSummary } from './backend.ts';
import { withCardProperty } from './board-parts.ts';
import { performBoardAction } from './board-sync.ts';
import type { BoardStore } from './board.svelte.ts';
import {
  completesAdvancing,
  completesAnOccurrence,
  completionReverted,
  noteAdvances,
  readNow,
  reckoningOf,
  storedAsAdvance,
  type Advance,
} from './card-advances.ts';
import { revertCardsForUndo, takingBack } from './card-reverts.ts';
import { sameValue } from './inverse-values.ts';
import { nextCardNotices, noteNextCards, type MadeNext } from './next-cards.svelte.ts';
import { applyCardPatch, cardPatches, isEmptyCardPatch } from './patches.ts';

/** A card's part of a batch: the values to show and send, and those to show again if it fails. */
interface CardWrite {
  cardId: string;
  patch: CardPropertiesPatch;
  restore: CardPropertiesPatch;
}

/** A call of `writeCards` under way: its writes, and the cards it could not store once it answered. */
interface Writing {
  readonly writes: readonly CardWrite[];
  readonly refused: Promise<ReadonlySet<string>>;
}

/** The batches under way on each store's cards, in the order they were made. */
const underWay = new WeakMap<BoardStore, Set<Writing>>();

/** The values a patch sets on a card, by property; a cleared one is undefined. */
function valuesOf(patch: CardPropertiesPatch): Map<string, PropertyValue | undefined> {
  const values = new Map<string, PropertyValue | undefined>(
    Object.entries(patch.updatedProperties ?? {}),
  );
  for (const id of patch.deletedProperties ?? []) values.set(id, undefined);
  return values;
}

/** The patch that sets `values`: a value undefined is cleared. */
function patchOf(values: ReadonlyMap<string, PropertyValue | undefined>): CardPropertiesPatch {
  const patch: CardPropertiesPatch = {};
  for (const [id, value] of values) {
    if (value === undefined) (patch.deletedProperties ??= []).push(id);
    else (patch.updatedProperties ??= {})[id] = value;
  }
  return patch;
}

/**
 * `write` was made over `earlier`, on the same card, and `earlier` was
 * refused: where `write` would give back what `earlier` showed, it gives
 * back what `earlier` would have, which is what was stored.
 */
function overRefused(write: CardWrite, earlier: CardWrite): void {
  const shown = valuesOf(earlier.patch);
  const stored = valuesOf(earlier.restore);
  const restore = valuesOf(write.restore);
  let changed = false;
  for (const [id, value] of restore) {
    if (!shown.has(id) || !sameValue(shown.get(id), value)) continue;
    restore.set(id, stored.get(id));
    changed = true;
  }
  if (changed) write.restore = patchOf(restore);
}

/** Puts the changed cards on screen in one assignment. */
function show(store: BoardStore, changed: ReadonlyMap<string, CardSummary>): void {
  if (changed.size === 0) return;
  store.cards = store.cards.map((card) => changed.get(card.id) ?? card);
}

/**
 * Whether the server sent `card` anew since the writes were shown (`before`,
 * the card then): it then shows what was stored.
 */
function sentAnew(card: CardSummary, before: ReadonlyMap<string, CardSummary>): boolean {
  return card.updatedAt !== before.get(card.id)?.updatedAt;
}

/**
 * The cards that still show what `writes` put on them, shown again as before;
 * not one that the server sent anew since ({@link sentAnew}).
 */
function takeBack(
  store: BoardStore,
  writes: readonly CardWrite[],
  before: ReadonlyMap<string, CardSummary>,
): void {
  const changed = new Map<string, CardSummary>();
  for (const write of writes) {
    const shown = store.card(write.cardId);
    if (!shown || sentAnew(shown, before)) continue;
    const own: CardPropertiesPatch = {};
    const restore = valuesOf(write.restore);
    for (const [id, value] of valuesOf(write.patch)) {
      if (!sameValue(shown.fields.properties[id], value)) continue;
      const was = restore.get(id);
      if (was === undefined) (own.deletedProperties ??= []).push(id);
      else (own.updatedProperties ??= {})[id] = was;
    }
    if (!isEmptyCardPatch(own)) changed.set(shown.id, applyCardPatch(shown, own));
  }
  show(store, changed);
}

/**
 * Whether every card read holds what was written on it: the values, or, for a completion
 * of a card that advances its own due date, the occurrence after the one it was shown as
 * (`before`): the server sets such a card not done again ({@link storedAsAdvance}).
 */
function holds(
  store: BoardStore,
  read: readonly CardSummary[],
  writes: readonly CardWrite[],
  before: ReadonlyMap<string, CardSummary>,
): boolean {
  return writes.every((write) => {
    const card = read.find((one) => one.id === write.cardId);
    if (!card) return false;
    const values = [...valuesOf(write.patch)];
    if (values.every(([id, value]) => sameValue(card.fields.properties[id], value))) return true;
    const reckoning = reckoningOf(store.workspace.settings);
    return storedAsAdvance(store.board, before.get(card.id), card, write.patch, reckoning);
  });
}

/**
 * Sends one batch, with the `readAt` of its cards named in `read`: the answer, or what the
 * board holds when the answer was lost and it holds the write on the cards as they were
 * shown before it (`before`).
 */
async function send(
  store: BoardStore,
  writes: readonly CardWrite[],
  quiet: boolean,
  read: Readonly<Record<string, number>>,
  before: ReadonlyMap<string, CardSummary>,
): Promise<CardSummary[]> {
  const { backend } = store.workspace;
  const ids = writes.map((write) => write.cardId);
  const readAt = Object.fromEntries(Object.entries(read).filter(([id]) => ids.includes(id)));
  const patch = {
    ...(writes[0]?.patch ?? {}),
    ...(Object.keys(readAt).length > 0 ? { readAt } : {}),
  };
  try {
    return await backend.batchPatchCards(store.boardId, ids, patch, quiet ? { quiet } : undefined);
  } catch (error) {
    if (!isBackendError(error) || error.status !== 0) throw error;
    const stored = await backend.cards(store.boardId).catch(() => undefined);
    if (!stored || !holds(store, stored, writes, before)) throw error;
    return stored.filter((card) => ids.includes(card.id));
  }
}

/** The writes grouped by the patch they send: one request each. */
function batchesOf(writes: readonly CardWrite[]): CardWrite[][] {
  const batches: CardWrite[][] = [];
  for (const write of writes) {
    const batch = batches.find((one) => sameValue(one[0]?.patch, write.patch));
    if (batch) batch.push(write);
    else batches.push([write]);
  }
  return batches;
}

/** Waits for the batches under way on the cards of `writes`, and gives back what they did not store. */
async function after(earlier: readonly Writing[], writes: readonly CardWrite[]): Promise<void> {
  for (const one of earlier) {
    const refused = await one.refused;
    for (const write of writes) {
      if (!refused.has(write.cardId)) continue;
      for (const before of one.writes)
        if (before.cardId === write.cardId) overRefused(write, before);
    }
  }
}

/**
 * Sends the batches of `writes`: what is answered is shown, what is refused
 * taken back. Says which cards were refused and still show what the refused
 * batch wrote: one the server sent anew meanwhile ({@link sentAnew}) is not
 * named, so that a batch after it takes back to what the server sent.
 */
async function sendAll(
  store: BoardStore,
  writes: readonly CardWrite[],
  quiet: boolean,
  before: ReadonlyMap<string, CardSummary>,
  read: Readonly<Record<string, number>>,
): Promise<{ refused: Set<string>; error?: Error }> {
  const batches = batchesOf(writes);
  const answers = await Promise.allSettled(
    batches.map((batch) => send(store, batch, quiet, read, before)),
  );
  const refused = new Set<string>();
  let error: Error | undefined;
  answers.forEach((answer, at) => {
    if (answer.status === 'fulfilled') {
      store.receiveCards(answer.value);
      return;
    }
    const batch = batches[at] ?? [];
    takeBack(store, batch, before);
    for (const write of batch) {
      const shown = store.card(write.cardId);
      if (!shown || !sentAnew(shown, before)) refused.add(write.cardId);
    }
    // What a backend throws is a `BackendError`, or the error of a failed reading.
    error ??= answer.reason as Error;
  });
  return { refused, error };
}

/**
 * Shows the writes at once and sends them, a batch for each patch, once the
 * batches under way on the same cards have answered; a batch refused is
 * taken back on its cards, and its error is thrown once all have answered.
 */
async function writeCards(
  store: BoardStore,
  writes: readonly CardWrite[],
  quiet: boolean,
): Promise<void> {
  const present = writes.filter((write) => store.card(write.cardId) !== undefined);
  const shown = new Map<string, CardSummary>();
  /** The cards as they were before the writes were shown. */
  const before = new Map<string, CardSummary>();
  /** The cards the writes complete that advance their own due date: sent as read. */
  const completing: string[] = [];
  for (const write of present) {
    const card = store.card(write.cardId);
    if (!card) continue;
    const after = applyCardPatch(card, write.patch);
    shown.set(card.id, after);
    before.set(card.id, card);
    if (completesAdvancing(store.board, card, after)) completing.push(card.id);
  }
  show(store, shown);

  const cards = new Set(present.map((write) => write.cardId));
  const all = underWay.get(store) ?? new Set<Writing>();
  underWay.set(store, all);
  const earlier = [...all].filter((one) => one.writes.some((write) => cards.has(write.cardId)));
  let answered: (refused: ReadonlySet<string>) => void = () => undefined;
  const mine: Writing = {
    writes: present,
    refused: new Promise((resolve) => {
      answered = resolve;
    }),
  };
  all.add(mine);
  let refused: ReadonlySet<string> = new Set();
  try {
    await after(earlier, present);
    const read = await readNow(store, completing);
    const sent = await sendAll(store, present, quiet, before, read);
    refused = sent.refused;
    if (sent.error) throw sent.error;
  } finally {
    answered(refused);
    all.delete(mine);
  }
}

/** The cards of the store on which a batch under way writes `propertyId`. */
function writingProperty(store: BoardStore, propertyId: string): Set<string> {
  const cards = new Set<string>();
  for (const one of underWay.get(store) ?? []) {
    for (const write of one.writes)
      if (valuesOf(write.patch).has(propertyId)) cards.add(write.cardId);
  }
  return cards;
}

/**
 * Sets `propertyId` to `value` on the cards of `cardIds` (an empty value
 * clears it), as one step of the history. The cards that have that value
 * already, templates and cards that are not there are left out; when none
 * is left, nothing is done. A card that shows the value as a batch under way
 * writes it is not left out, since that one may be refused. The server takes
 * at most `CARD_BATCH_LIMIT` cards in one request: more are refused, and
 * nothing changes.
 */
export async function setCardsProperty(
  store: BoardStore,
  cardIds: readonly string[],
  propertyId: string,
  value: PropertyValue | undefined,
): Promise<void> {
  const forward: CardWrite[] = [];
  const pending = writingProperty(store, propertyId);
  /** Whether the change reopens a card that advances its own due date: see the undo. */
  let reopening = false;
  for (const cardId of new Set(cardIds)) {
    const card = store.card(cardId);
    if (!card || card.fields.isTemplate) continue;
    const after = withCardProperty(card, propertyId, value);
    const [patch, restore] = cardPatches(after, card);
    reopening ||= completesAdvancing(store.board, after, card);
    if (!isEmptyCardPatch(patch)) forward.push({ cardId, patch, restore });
    else if (pending.has(cardId) && !completesAnOccurrence(store.board, card, propertyId, value)) {
      // The value it shows is that batch's: sent again, it gives back that value until
      // that batch is refused, and then what was stored (`overRefused`). Not a value
      // that completes a card that advances its own due date: that batch completes its
      // occurrence, and sent again once it stored, the value would complete the next.
      const shown = patchOf(new Map([[propertyId, card.fields.properties[propertyId]]]));
      forward.push({ cardId, patch: shown, restore: shown });
    }
  }
  if (forward.length === 0) return;
  // Read when undone: a batch refused under this one may have corrected what it gives back.
  const backward = (): CardWrite[] =>
    forward.map(({ cardId, patch, restore }) => ({ cardId, patch: restore, restore: patch }));
  let said = false;
  /** The next cards the last redo made, by the card it completed. */
  const made = new Map<string, MadeNext>();
  /** What the last redo advanced of the cards it advanced in place, by card. */
  const advanced = new Map<string, Advance>();
  /** The rules the last redo took away, completing last occurrences, by card. */
  const ended = new Map<string, Recurrence>();
  const performing = performBoardAction(
    store,
    async () => {
      const before = new Map(forward.map(({ cardId }) => [cardId, store.card(cardId)]));
      await writeCards(store, forward, said);
      said = true;
      noteNextCards(store, before, made);
      const now = (cardId: string) => store.card(cardId);
      noteAdvances(store.board, before, now, [propertyId], advanced, ended);
    },
    async () => {
      if (made.size === 0 && advanced.size === 0 && ended.size === 0 && !reopening) {
        await writeCards(store, backward(), true);
        return;
      }
      // The values go back with what the completions did, a batch at a time: the next
      // cards go, the due dates and bodies come back, and so do the rules taken away. A
      // card reopened goes back to done as it was: set back, not completed anew.
      await revertCardsForUndo(
        store,
        backward().map(({ cardId, patch }) => ({
          ...completionReverted(cardId, patch, advanced.get(cardId), ended.get(cardId)),
          ...takingBack(made.get(cardId)),
        })),
      );
    },
    'changeProperty',
  );
  const step = store.workspace.undo.currentStep;
  await performing;
  if (made.size > 0) {
    nextCardNotices(store.workspace).say([...made.values()], step);
  }
}

/** Clears `propertyId` on the cards of `cardIds`, as one step of the history. */
export function clearCardsProperty(
  store: BoardStore,
  cardIds: readonly string[],
  propertyId: string,
): Promise<void> {
  return setCardsProperty(store, cardIds, propertyId, undefined);
}
