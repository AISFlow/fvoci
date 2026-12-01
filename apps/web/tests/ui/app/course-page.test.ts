/**
 * Regression test for `CoursePage.svelte`: when opened on a deleted unit's URL
 * (`[data-testid="not-found"]`) and the unit is restored while live container
 * notifications are missed, a `{ kind: 'resync' }` event re-evaluates
 * `course.units` and replaces the failed `UnitStore` so the unit body renders.
 */
import { cleanup, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import CoursePage from '../../../src/app/CoursePage.svelte';
import { Router } from '../../../src/app/router.svelte.ts';
import type { ChangeListener } from '$lib/state/backend.ts';

import { settle, setup, text } from '../../state/support.ts';

afterEach(cleanup);

describe('CoursePage resync recovery', () => {
  it('clears not-found and renders the restored unit body after a missed live event and resync', async () => {
    const made = setup();
    await made.workspace.load();
    const workspaceId = made.world.workspace.id;

    const course = await made.backend.course.createCourse(workspaceId, {
      title: 'Distributed Systems',
      visibility: 'open',
    });
    await made.backend.course.createUnit(course.id, { kind: 'unit', title: 'Logical Clocks' });
    const deleted = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Consensus',
    });
    await made.backend.course.patchUnit(course.id, deleted.id, {
      body: text('Paxos and Raft'),
      readAt: deleted.updatedAt,
    });
    await made.backend.course.deleteUnit(course.id, deleted.id);

    const realWatch = made.backend.watchContainer.bind(made.backend);
    let courseListener: ChangeListener | undefined;
    let dropLive = false;
    vi.spyOn(made.backend, 'watchContainer').mockImplementation((containerId, listener) => {
      if (containerId === course.id) {
        courseListener = listener;
        return realWatch(containerId, (change) => {
          if (!dropLive) listener(change);
        });
      }
      return realWatch(containerId, listener);
    });

    history.replaceState(null, '', `/w/${workspaceId}/courses/${course.id}/${deleted.id}`);
    const router = new Router('');
    const view = render(CoursePage, { workspace: made.workspace, router });

    await waitFor(() => {
      expect(screen.getByTestId('not-found')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('unit-body')).toBeNull();

    // Restore directly on the backend while live container notifications are missed.
    dropLive = true;
    await made.backend.course.restoreUnit(course.id, deleted.id);
    await settle();
    expect(screen.getByTestId('not-found')).toBeInTheDocument();

    // Reconnect resync refreshes `course.units`, re-running `showUnit(target)`.
    dropLive = false;
    if (!courseListener) throw new Error('expected course container listener');
    courseListener({ kind: 'resync' });

    await waitFor(() => {
      expect(screen.queryByTestId('not-found')).toBeNull();
      expect(screen.getByTestId('unit-body')).toHaveTextContent('Paxos and Raft');
    });

    view.unmount();
  });
});
