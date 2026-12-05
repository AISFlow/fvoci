/**
 * Cards moved on a canvas view (lib/features/canvas/canvas-state.svelte.ts,
 * canvas-writes.ts), on the backend in memory: two editors who read the view
 * at once and move a card each keep both moves, the second written over the
 * first once it is told the view changed (409); undo takes back the reader's
 * own move and leaves the other's. Where the plane is looked at from is not
 * written for a reader who has not joined the open board, and a refused
 * write of it is kept quiet.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { storedPositions } from '$lib/features/canvas/canvas.ts';
import { CanvasState } from '$lib/features/canvas/canvas-state.svelte.ts';
import type { BoardView } from '$lib/logic/wire.ts';
import { BackendError, isBackendError } from '$lib/state/backend.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';
import type { MemoryBackend } from '$lib/state/memory/backend.ts';

import { openFirstBoard, settle, boardOpened } from './support.ts';

/** The canvas of the view `viewId` of `board`, as CanvasView makes it. */
function canvasOf(board: BoardStore, viewId: string): CanvasState {
  return new CanvasState(() => {
    const view = board.view(viewId);
    if (!view) throw new Error(`no view ${viewId}`);
    return { board, view, cards: board.cards };
  });
}

/** What `backend` answered each view write with, in order: 200, or the status refused. */
function answersOf(backend: MemoryBackend): number[] {
  const answered: number[] = [];
  const send = backend.patchView.bind(backend);
  backend.patchView = async (...args: Parameters<MemoryBackend['patchView']>) => {
    try {
      const view = await send(...args);
      answered.push(200);
      return view;
    } catch (error) {
      answered.push(isBackendError(error) ? error.status : -1);
      throw error;
    }
  };
  return answered;
}

async function storedPlaces(
  backend: MemoryBackend,
  boardId: string,
  viewId: string,
): Promise<unknown> {
  const views: BoardView[] = await backend.views(boardId);
  return views.find((view) => view.id === viewId)?.fields.canvasPositions;
}

describe('cards moved on a canvas by two editors at once', () => {
  it('keeps both moves, and undo takes back only the reader’s own', async () => {
    const mine = await openFirstBoard();
    const boardId = mine.board.boardId;
    // The other member of the board edits it too.
    mine.world.members.set(
      boardId,
      (mine.world.members.get(boardId) ?? []).map((member) =>
        member.userId === mine.other.userId ? { ...member, role: 'editor' } : member,
      ),
    );
    const [first, second] = mine.board.cards.map((card) => card.id);
    if (!first || !second) throw new Error('the board has fewer than two cards');
    const plane = await mine.board.createView({
      title: 'Plane',
      fields: { ...mine.board.views[0]?.fields, viewType: 'canvas' } as BoardView['fields'],
    });
    if (!plane) throw new Error('the canvas view was not made');
    const theirWorkspace = new Workspace({ backend: mine.other, locale: () => 'en' });
    try {
      await theirWorkspace.load();
      const theirBoard = await boardOpened(theirWorkspace, boardId);
      await settle();
      expect(theirBoard.view(plane.id)).toBeDefined();

      // Each write takes a moment: both are sent from the same reading of the view.
      mine.backend.latency = 5;
      mine.other.latency = 5;
      const myAnswers = answersOf(mine.backend);
      const theirAnswers = answersOf(mine.other);
      const myCanvas = canvasOf(mine.board, plane.id);
      const theirCanvas = canvasOf(theirBoard, plane.id);
      myCanvas.move(first, { x: 100, y: 100 });
      theirCanvas.move(second, { x: 200, y: 200 });
      await Promise.all([myCanvas.flush(), theirCanvas.flush()]);
      await settle();

      const both = { [first]: { x: 100, y: 100 }, [second]: { x: 200, y: 200 } };
      expect(await storedPlaces(mine.backend, boardId, plane.id)).toEqual(both);
      // One of the two was told the view had changed, and wrote again over the other's.
      expect([...myAnswers, ...theirAnswers].sort()).toEqual([200, 200, 409]);
      expect(storedPositions(mine.board.view(plane.id)?.fields.canvasPositions)).toEqual(both);
      expect(storedPositions(theirBoard.view(plane.id)?.fields.canvasPositions)).toEqual(both);
      expect(myCanvas.laid.get(first)).toEqual(both[first]);
      expect(theirCanvas.laid.get(first)).toEqual(both[first]);
      expect(theirCanvas.laid.get(second)).toEqual(both[second]);

      // Undo: my card goes back to no place, theirs stays where they put it.
      await mine.workspace.undo.undo();
      await settle();
      expect(await storedPlaces(mine.backend, boardId, plane.id)).toEqual({
        [second]: both[second],
      });
    } finally {
      theirWorkspace.close();
    }
  });
});

describe('where a canvas is looked at from', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('is not written before the reader joins the open board, and a refusal is kept quiet', async () => {
    vi.useFakeTimers();
    const view = { id: 'plane', title: 'Plane', fields: { viewType: 'canvas' } } as BoardView;
    const writeView = vi.fn(() =>
      Promise.reject(new BackendError(403, { detail: 'access denied to make board changes' })),
    );
    const board = {
      canEdit: true,
      joinsOnWrite: true,
      realCards: [],
      cards: [],
      board: undefined,
      view: () => view,
      writeView,
    };
    const canvas = new CanvasState(() => ({
      board: board as unknown as BoardStore,
      view,
      cards: [],
    }));
    canvas.look({ x: 10, y: 20, zoom: 1 });
    await vi.advanceTimersByTimeAsync(2000);
    expect(writeView).not.toHaveBeenCalled();
    expect(canvas.viewport).toEqual({ x: 10, y: 20, zoom: 1 });

    // Joined, it is written; refused, the plane stays where it is and nothing is thrown.
    board.joinsOnWrite = false;
    canvas.look({ x: 30, y: 20, zoom: 2 });
    await vi.advanceTimersByTimeAsync(2000);
    expect(writeView).toHaveBeenCalledTimes(1);
    expect(canvas.viewport).toEqual({ x: 30, y: 20, zoom: 2 });
  });
});
