/**
 * The first board a page opens waits for its store's class (`Workspace.openBoard` imports
 * it): what the reader does meanwhile wins. Each case is a workspace of its own over one
 * module registry, so that the class is still on its way for all of them.
 */
import { describe, expect, it, vi } from 'vitest';

import type { ActiveTrip } from '$lib/state/workspace-types.ts';

import { SMALL } from './support.ts';

describe('a board asked for before its store is here', () => {
  it('opens only if nothing was asked of the boards meanwhile', async () => {
    vi.resetModules();
    let fetched = false;
    let arrive = (): void => undefined;
    const arrived = new Promise<void>((resolve) => (arrive = resolve));
    vi.doMock('$lib/state/board.svelte.ts', async (original) => {
      fetched = true;
      await arrived;
      return original();
    });
    const { seedWorld } = await import('$lib/state/memory/seed.ts');
    const { MemoryBackend } = await import('$lib/state/memory/backend.ts');
    const { Workspace } = await import('$lib/state/workspace.svelte.ts');
    const loaded = async () => {
      const { world, readerId } = seedWorld([SMALL]);
      const workspace = new Workspace({
        backend: new MemoryBackend(world, readerId),
        locale: () => 'en',
      });
      await workspace.load();
      return workspace;
    };
    const [still, shown, closed, entered, left, overtaken] = await Promise.all([
      loaded(),
      loaded(),
      loaded(),
      loaded(),
      loaded(),
      loaded(),
    ]);
    const trip: ActiveTrip = {
      kind: 'trip',
      tripId: 't',
      trip: undefined,
      canDelete: false,
      joinable: false,
      close: () => undefined,
    };
    const asked = [still, shown, closed, entered, left, overtaken].map((workspace) =>
      workspace.openBoard('b'),
    );
    const again = overtaken.openBoard('b');
    await vi.waitFor(() => {
      expect(fetched).toBe(true);
    });
    shown.activateContainer(trip);
    closed.closeBoard();
    const entering = entered.enter(entered.info?.id ?? '', true);
    left.close();
    arrive();

    const [opened, ...dropped] = await Promise.all(asked);
    expect(opened?.boardId).toBe('b');
    expect(still.board).toBe(opened);
    expect(dropped).toEqual([undefined, undefined, undefined, undefined, undefined]);
    for (const workspace of [shown, closed, entered, left]) expect(workspace.board).toBeUndefined();
    expect(shown.activeContainer).toBe(trip);
    const overtaking = await again;
    expect(overtaking?.boardId).toBe('b');
    expect(overtaken.board).toBe(overtaking);
    // Asked again, with nothing in between, it opens.
    await entering;
    expect((await shown.openBoard('b'))?.boardId).toBe('b');
    expect(shown.activeContainer).toBe(shown.board);
    for (const workspace of [still, shown, closed, entered, overtaken]) workspace.close();
    vi.doUnmock('$lib/state/board.svelte.ts');
    vi.resetModules();
  });
});
