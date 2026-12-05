/**
 * What the sidebar knows of the container on the page (`openContainerOf`):
 * whether the reader may delete it and whether it waits to be joined, as the
 * store of a board, a wiki, a course or a trip on the page says. Of another
 * container it says nothing; a diary the reader has is theirs to delete.
 */
import { describe, expect, it, vi } from 'vitest';

import { openContainerOf } from '$lib/features/shell/open-container.ts';
import type { ActiveContainer } from '$lib/state/workspace.svelte.ts';

import { setup } from '../../state/support.ts';

/** A trip on the page as `TripStore` is one, with what the reader may do. */
function activeTrip(tripId: string, canDelete: boolean, joinable: boolean): ActiveContainer {
  return { kind: 'trip', tripId, trip: undefined, canDelete, joinable, close: vi.fn() };
}

describe('the trip on the page, as the sidebar knows it', () => {
  it('may be deleted, or waits to be joined, as the trip’s store says', () => {
    const { workspace } = setup();
    workspace.activeContainer = activeTrip('t1', true, false);
    expect(openContainerOf(workspace, 't1')).toEqual({ canDelete: true, joinable: false });
    workspace.activeContainer = activeTrip('t1', false, true);
    expect(openContainerOf(workspace, 't1')).toEqual({ canDelete: false, joinable: true });
    // Another container is on the page: of that one the trip says nothing.
    expect(openContainerOf(workspace, 't2')).toEqual({ canDelete: false, joinable: false });
  });

  it('says nothing of a container that is not on the page', () => {
    const { workspace } = setup();
    expect(openContainerOf(workspace, undefined)).toEqual({ canDelete: false, joinable: false });
  });
});
