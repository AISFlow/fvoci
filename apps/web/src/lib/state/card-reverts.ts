/**
 * Cards set back in the undo of a change of several of them, in one request
 * a batch of {@link CARD_BATCH_LIMIT} (`Backend.revertCards`): values, places
 * and the next cards completions made, all or none for each batch. A change
 * of more cards than a batch is set back a batch after another.
 */
import { CARD_BATCH_LIMIT, type CardRevertInput } from './backend.ts';
import type { BoardStore } from './board.svelte.ts';
import { nextCardNotices, type MadeNext } from './next-cards.svelte.ts';

/**
 * Sets the cards of `items` back, and takes the next cards it took back off the
 * board; says so where the task items of some stay unchecked (`restoreTasks`
 * refused: their body was written since the completion).
 */
export async function revertCardsForUndo(
  store: BoardStore,
  items: readonly CardRevertInput[],
): Promise<void> {
  const { backend } = store.workspace;
  let tasksKept = 0;
  for (let at = 0; at < items.length; at += CARD_BATCH_LIMIT) {
    const batch = items.slice(at, at + CARD_BATCH_LIMIT);
    for (const item of batch) {
      if (item.takeBackNext) store.deleting(item.takeBackNext.nextId);
    }
    const reverted = await backend.revertCards(store.boardId, batch, { quiet: true });
    store.receiveCards(reverted.cards);
    const gone = new Set(reverted.deletedNextIds);
    if (gone.size > 0) store.cards = store.cards.filter((card) => !gone.has(card.id));
    tasksKept += reverted.tasksNotRestored.length;
  }
  if (tasksKept > 0) nextCardNotices(store.workspace).sayTasksKept(tasksKept);
}

/** What the undo of a completion that made `made` sends to take its next card back. */
export function takingBack(made: MadeNext | undefined): Pick<CardRevertInput, 'takeBackNext'> {
  return made ? { takeBackNext: { nextId: made.nextId, recurrence: made.recurrence } } : {};
}
