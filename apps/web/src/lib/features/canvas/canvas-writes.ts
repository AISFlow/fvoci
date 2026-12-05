/**
 * Where the cards of a canvas view lie, written card by card. The view keeps
 * the places of all its cards as one member (`canvasPositions`), so a write
 * sends them all: those of the view as last read, with the cards moved put
 * over them. It is sent with the time of that reading (`readAt`) and refused
 * (409) when the view changed since, as it does when another editor moved
 * another card at the same moment; the view is then read again and the moves
 * put over what it holds now, a few times at most. Undo puts back the places
 * the cards moved had, and only theirs: a card another editor moved
 * meanwhile stays where it was put.
 */
import type { Point } from '$lib/logic/viewport.ts';
import type { BlockPatch, BoardView } from '$lib/logic/wire.ts';
import { performBoardAction } from '$lib/state/board-sync.ts';
import { isBackendError } from '$lib/state/backend.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';

import { mergedPositions, storedPositions } from './canvas.ts';

/** How many times a write is sent when the view keeps changing under it. */
export const CANVAS_WRITE_ATTEMPTS = 3;

/** For each card named, its place, or none (null). */
type Places = Readonly<Record<string, Point | null>>;

/** Puts each card of `moves` at its place in the view, as one change that undo takes back. */
export async function moveCanvasCards(
  board: BoardStore,
  viewId: string,
  moves: Readonly<Record<string, Point>>,
  description: string,
): Promise<void> {
  const view = board.view(viewId);
  if (!view) return;
  const stored = storedPositions(view.fields.canvasPositions);
  const before: Record<string, Point | null> = {};
  for (const cardId of Object.keys(moves)) before[cardId] = stored[cardId] ?? null;
  await performBoardAction(
    board,
    () => writePlaces(board, viewId, moves),
    () => writePlaces(board, viewId, before),
    description,
  );
}

/** Writes `places` over the view as it is read, again over a newer reading when it changed. */
async function writePlaces(board: BoardStore, viewId: string, places: Places): Promise<void> {
  let read: BoardView | undefined = board.view(viewId);
  for (let attempt = 1; read; attempt += 1) {
    const [forward, backward] = placesPatches(read, places, board);
    try {
      await board.writeView(viewId, { ...forward, readAt: read.updatedAt }, backward);
      return;
    } catch (error) {
      const changed = isBackendError(error) && error.status === 409;
      if (!changed || attempt >= CANVAS_WRITE_ATTEMPTS) throw error;
      read = await readAgain(board, viewId);
    }
  }
}

/** The patch that puts `places` over the view `read`, and the one that takes it back. */
function placesPatches(
  read: BoardView,
  places: Places,
  board: BoardStore,
): [BlockPatch, BlockPatch] {
  const was = read.fields.canvasPositions;
  const next = mergedPositions(
    was,
    places,
    board.cards.map((card) => card.id),
  );
  const forward: BlockPatch =
    Object.keys(next).length > 0
      ? { updatedFields: { canvasPositions: next } }
      : { deletedFields: ['canvasPositions'] };
  const backward: BlockPatch =
    was === undefined
      ? { deletedFields: ['canvasPositions'] }
      : { updatedFields: { canvasPositions: was } };
  return [forward, backward];
}

/**
 * The view as the backend holds it now, or as shown where that is newer (a change
 * message came first). Read from the backend, not the board's list, which is not
 * read again once the board is left.
 */
async function readAgain(board: BoardStore, viewId: string): Promise<BoardView | undefined> {
  const views = await board.workspace.backend.views(board.boardId);
  const read = views.find((view) => view.id === viewId);
  const shown = board.view(viewId);
  if (!read) return undefined;
  return shown && shown.updatedAt > read.updatedAt ? shown : read;
}
