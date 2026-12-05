/**
 * Cards moved on a canvas view through the backend that calls the server
 * (lib/api/block-requests.ts, lib/state/write.ts), against a stand-in for
 * `fetch` that keeps the server's rule: a view write sent with `readAt` is
 * refused (409) when the view changed since. A move that waits behind the
 * reader's own write of where the plane is looked at from does not take the
 * answer to that write for its reading when another editor moved a card
 * meanwhile: it is refused, the view is read again and both moves are kept.
 * With nobody else writing, it goes out once, over that answer.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { CanvasState } from '$lib/features/canvas/canvas-state.svelte.ts';
import type { ServerBackend } from '$lib/api/backend.ts';
import type { BlockPatch, BoardView } from '$lib/logic/wire.ts';
import { isBackendError } from '$lib/state/backend.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { applyViewPatch } from '$lib/state/patches.ts';

import { serverBackend } from './support.ts';

const BOARD = 'b';
const VIEW = 'plane';
const MINE = 'mine';
const THEIRS = 'theirs';

/** A PATCH of the view as the stand-in took it: what it named, its `readAt`, its answer. */
interface Patched {
  fields: string[];
  readAt?: number;
  status: number;
}

/**
 * The server's view, written by the reader's backend and by another editor. Each write
 * moves its time on by 10. While held, a PATCH waits on the wire: it reaches the view
 * when let go, over whatever was written meanwhile.
 */
class StandIn {
  updatedAt = 100;
  fields: Record<string, unknown> = { viewType: 'canvas' };
  readonly patched: Patched[] = [];
  /** What was asked of it, in order: `GET` (one view or the list) or `PATCH`. */
  readonly asked: string[] = [];
  #held: (() => void)[] | undefined;
  #onArrival: (() => void) | undefined;

  block(): Record<string, unknown> {
    return {
      id: VIEW,
      containerId: BOARD,
      parentId: '',
      type: 'view',
      title: 'Plane',
      body: null,
      createdAt: 1,
      updatedAt: this.updatedAt,
      createdBy: 'u',
      modifiedBy: 'u',
      fields: structuredClone(this.fields),
    };
  }

  /** Another editor's write of the view, stored now. */
  theirs(updated: Record<string, unknown>): void {
    this.fields = { ...this.fields, ...structuredClone(updated) };
    this.updatedAt += 10;
  }

  /** PATCHes wait on the wire from now on, until `release`. */
  hold(): void {
    this.#held = [];
  }

  release(): void {
    const held = this.#held ?? [];
    this.#held = undefined;
    for (const go of held) go();
  }

  /** Runs `then` once, as the next PATCH reaches the view and before it is written. */
  onNextArrival(then: () => void): void {
    this.#onArrival = then;
  }

  get waiting(): number {
    return this.#held?.length ?? 0;
  }

  async answer(url: string, init: RequestInit): Promise<Response> {
    const method = init.method ?? 'GET';
    if (method !== 'PATCH') {
      this.asked.push('GET');
      return ok(url.endsWith('/views') ? [this.block()] : this.block());
    }
    this.asked.push('PATCH');
    const held = this.#held;
    if (held) await new Promise<void>((resolve) => held.push(resolve));
    const arrival = this.#onArrival;
    this.#onArrival = undefined;
    arrival?.();
    const body = JSON.parse(typeof init.body === 'string' ? init.body : '{}') as BlockPatch;
    const fields = [...Object.keys(body.updatedFields ?? {}), ...(body.deletedFields ?? [])];
    if (body.readAt !== undefined && body.readAt !== this.updatedAt) {
      this.patched.push({ fields, readAt: body.readAt, status: 409 });
      return new Response(
        JSON.stringify({
          type: '/problems/conflict',
          title: 'Conflict',
          status: 409,
          detail: 'the block has changed since it was read',
        }),
        { status: 409, headers: { 'Content-Type': 'application/problem+json' } },
      );
    }
    this.patched.push({
      fields,
      ...(body.readAt === undefined ? {} : { readAt: body.readAt }),
      status: 200,
    });
    const next: Record<string, unknown> = {
      ...this.fields,
      ...structuredClone(body.updatedFields),
    };
    for (const key of body.deletedFields ?? []) Reflect.deleteProperty(next, key);
    this.fields = next;
    this.updatedAt += 10;
    return ok(this.block());
  }
}

function ok(answer: unknown): Response {
  return new Response(JSON.stringify(answer), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  });
}

/**
 * The reader's board, as far as a canvas uses it: the view shown at once with each
 * write and as answered after it, written through `backend`; what the reader is told
 * of a refusal goes to `reports`.
 */
function boardOver(backend: ServerBackend, first: BoardView, reports: unknown[]): BoardStore {
  let shown = first;
  const board = {
    boardId: BOARD,
    canEdit: true,
    joinsOnWrite: false,
    board: undefined,
    realCards: [],
    cards: [{ id: MINE }, { id: THEIRS }],
    view: (viewId: string) => (viewId === VIEW ? shown : undefined),
    writeView: async (viewId: string, forward: BlockPatch) => {
      const was = shown;
      const optimistic = applyViewPatch(shown, forward);
      shown = optimistic;
      try {
        const answer = await backend.patchView(BOARD, viewId, forward);
        if (answer.updatedAt >= shown.updatedAt) shown = answer;
      } catch (error) {
        if (shown === optimistic) shown = was;
        throw error;
      }
    },
    writeJoined: <T>(write: () => Promise<T>) => write(),
    workspace: {
      backend,
      undo: { perform: <T>(redo: () => Promise<T>) => redo() },
      report: (_where: string, error: unknown) => {
        reports.push(error);
      },
      evictContainer: () => undefined,
    },
  };
  return board as unknown as BoardStore;
}

/** The canvas of the view, as CanvasView makes it. */
function canvasOf(board: BoardStore): CanvasState {
  return new CanvasState(() => {
    const view = board.view(VIEW);
    if (!view) throw new Error('no view');
    return { board, view, cards: board.cards };
  });
}

/** Lets timers and answers run until `done` holds, or fails after a while. */
async function until(done: () => boolean): Promise<void> {
  for (let turn = 0; turn < 200 && !done(); turn += 1) await vi.advanceTimersByTimeAsync(5);
  if (!done()) throw new Error('it never happened');
}

const MY_PLACE = { x: 100, y: 100 };
const THEIR_PLACE = { x: 200, y: 200 };

describe('a canvas move written through the server backend', () => {
  let server: StandIn;
  let backend: ServerBackend;
  let reports: unknown[];
  let canvas: CanvasState;

  beforeEach(async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    server = new StandIn();
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => server.answer(url, init));
    backend = serverBackend('');
    // The board was opened: its views were read.
    const [first] = await backend.views(BOARD);
    if (!first) throw new Error('no view read');
    reports = [];
    canvas = canvasOf(boardOver(backend, first, reports));
    server.asked.length = 0;
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  /** Pans the plane and lets the write of it go out, to wait on the wire. */
  async function viewportOnTheWire(): Promise<void> {
    server.hold();
    canvas.look({ x: 10, y: 20, zoom: 1 });
    await until(() => server.waiting === 1);
  }

  /** Moves my card and lets the write of it be queued behind the one on the wire. */
  async function myMoveQueued(): Promise<{ written: Promise<void> }> {
    canvas.move(MINE, MY_PLACE);
    const written = canvas.flush();
    // The move is written over the view as it is shown now, and waits for its turn.
    await vi.advanceTimersByTimeAsync(5);
    expect(server.waiting).toBe(1);
    return { written };
  }

  it('waits behind its own viewport write, and keeps the move another editor made meanwhile', async () => {
    await viewportOnTheWire();
    const { written } = await myMoveQueued();
    // The other editor's move reaches the view before my viewport write does.
    server.theirs({ canvasPositions: { [THEIRS]: THEIR_PLACE } });
    server.release();
    await written;

    expect(server.fields.canvasPositions).toEqual({ [MINE]: MY_PLACE, [THEIRS]: THEIR_PLACE });
    expect(server.fields.canvasViewport).toEqual({ x: 10, y: 20, zoom: 1 });
    expect(server.patched).toEqual([
      { fields: ['canvasViewport'], status: 200 },
      // Sent from my reading (100), not from the answer to my viewport write (120).
      { fields: ['canvasPositions'], readAt: 100, status: 409 },
      { fields: ['canvasPositions'], readAt: 120, status: 200 },
    ]);
    expect(server.asked).toEqual(['PATCH', 'PATCH', 'GET', 'PATCH']);
    expect(reports).toEqual([]);
  });

  it('goes out once over the answer to its own viewport write when nobody else wrote', async () => {
    await viewportOnTheWire();
    const { written } = await myMoveQueued();
    server.release();
    await written;

    expect(server.fields.canvasPositions).toEqual({ [MINE]: MY_PLACE });
    expect(server.patched).toEqual([
      { fields: ['canvasViewport'], status: 200 },
      { fields: ['canvasPositions'], readAt: 110, status: 200 },
    ]);
    expect(server.asked).toEqual(['PATCH', 'PATCH']);
    expect(reports).toEqual([]);
  });

  it('keeps the other move when no write of mine is under way (control)', async () => {
    server.theirs({ canvasPositions: { [THEIRS]: THEIR_PLACE } });
    canvas.move(MINE, MY_PLACE);
    await canvas.flush();

    expect(server.fields.canvasPositions).toEqual({ [MINE]: MY_PLACE, [THEIRS]: THEIR_PLACE });
    expect(server.patched).toEqual([
      { fields: ['canvasPositions'], readAt: 100, status: 409 },
      { fields: ['canvasPositions'], readAt: 110, status: 200 },
    ]);
    expect(reports).toEqual([]);
  });
});

describe('a view write queued behind an unconditional one on the server backend', () => {
  let server: StandIn;
  let backend: ServerBackend;

  beforeEach(async () => {
    server = new StandIn();
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => server.answer(url, init));
    backend = serverBackend('');
    await backend.views(BOARD);
    server.asked.length = 0;
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  /** A viewport write and a move sent back to back, the move from the reading at 100. */
  async function backToBack(): Promise<PromiseSettledResult<BoardView>[]> {
    return Promise.allSettled([
      backend.patchView(BOARD, VIEW, {
        updatedFields: { canvasViewport: { x: 1, y: 2, zoom: 1 } },
      }),
      backend.patchView(BOARD, VIEW, {
        updatedFields: { canvasPositions: { [MINE]: MY_PLACE } },
        readAt: 100,
      }),
    ]);
  }

  it('is refused when another write lands between the reading of the view and the PATCH', async () => {
    server.onNextArrival(() => {
      server.theirs({ canvasPositions: { [THEIRS]: THEIR_PLACE } });
    });
    const [viewport, move] = await backToBack();

    expect(viewport?.status).toBe('fulfilled');
    expect(move?.status === 'rejected' && isBackendError(move.reason) && move.reason.status).toBe(
      409,
    );
    expect(server.asked).toEqual(['GET', 'PATCH', 'PATCH']);
    expect(server.patched.at(-1)).toEqual({
      fields: ['canvasPositions'],
      readAt: 100,
      status: 409,
    });
    expect(server.fields.canvasPositions).toEqual({ [THEIRS]: THEIR_PLACE });
  });

  it('is refused when another write landed before the reading of the view (control)', async () => {
    server.theirs({ canvasPositions: { [THEIRS]: THEIR_PLACE } });
    const [viewport, move] = await backToBack();

    expect(viewport?.status).toBe('fulfilled');
    expect(move?.status === 'rejected' && isBackendError(move.reason) && move.reason.status).toBe(
      409,
    );
    expect(server.fields.canvasPositions).toEqual({ [THEIRS]: THEIR_PLACE });
  });

  it('goes out over the answer when only a field it does not send changed meanwhile', async () => {
    server.onNextArrival(() => {
      server.theirs({ hiddenGroups: ['o1'] });
    });
    const [viewport, move] = await backToBack();

    expect(viewport?.status).toBe('fulfilled');
    expect(move?.status).toBe('fulfilled');
    expect(server.patched.at(-1)).toEqual({
      fields: ['canvasPositions'],
      readAt: 120,
      status: 200,
    });
    expect(server.fields).toMatchObject({
      hiddenGroups: ['o1'],
      canvasPositions: { [MINE]: MY_PLACE },
    });
  });
});
