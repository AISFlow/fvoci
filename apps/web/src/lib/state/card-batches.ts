/**
 * Cards sent to one of the board's batch routes (`batchDeleteCards`,
 * `batchRestoreCards`), 200 at a time. The server refuses a whole batch
 * (404) when one of its cards is not as the route needs it: deleted,
 * restored or moved meanwhile, by somebody else or by an earlier try that
 * stopped halfway. Such a batch is sent again a card at a time, and a card
 * refused alone is passed over. Undoing and redoing a step that made cards
 * (a spreadsheet's rows, a decision letter's items) go through here.
 */
import { CARD_BATCH_LIMIT } from './authority-types.ts';
import { isBackendError } from './backend.ts';

/** The ids in batches the board's batch routes take. */
function batches(ids: readonly string[]): string[][] {
  const out: string[][] = [];
  for (let at = 0; at < ids.length; at += CARD_BATCH_LIMIT)
    out.push(ids.slice(at, at + CARD_BATCH_LIMIT));
  return out;
}

export const notFound = (error: unknown): boolean => isBackendError(error) && error.status === 404;

/** Sends `ids` a batch at a time, a refused batch a card at a time; resolves to whether a card was passed over. */
export async function sendInBatches(
  ids: readonly string[],
  send: (batch: string[]) => Promise<void>,
): Promise<boolean> {
  let passedOver = false;
  for (const batch of batches(ids)) {
    try {
      await send(batch);
    } catch (error) {
      if (!notFound(error)) throw error;
      for (const id of batch) {
        try {
          await send([id]);
        } catch (alone) {
          if (!notFound(alone)) throw alone;
          passedOver = true;
        }
      }
    }
  }
  return passedOver;
}
