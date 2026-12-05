/**
 * The sidebar as a phone's drawer names, at its head, the space the reader is
 * in: the top bar there keeps its room for the title and names no shared
 * space. Beside the board it names none, as the top bar does.
 */
import { cleanup, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { routePath } from '../../../src/app/router.svelte.ts';
import Sidebar from '$lib/features/shell/Sidebar.svelte';
import type { ContainerPlace } from '$lib/logic/urls.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import { loadTemplates, setup } from '../../state/support.ts';

afterEach(cleanup);

function show(workspace: Workspace, beside: boolean): void {
  render(Sidebar, {
    props: {
      workspace,
      containerId: undefined,
      containerHref: (container: ContainerPlace) =>
        routePath({ workspaceId: container.workspaceId, boardId: container.id }, ''),
      beside,
      onOpenContainer: vi.fn(),
      onOpenSettings: vi.fn(),
      onAddBoard: vi.fn(),
      onClose: vi.fn(),
    },
  });
}

describe('the space at the head of the drawer', () => {
  it('names a shared space by its organization, in full for its tooltip', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    show(workspace, false);
    const space = screen.getByTestId('sidebar-space');
    expect(space.textContent.trim()).not.toBe('');
    expect(space).not.toHaveTextContent('My space');
    expect(space.querySelector('[title]')).toHaveAttribute('title', space.textContent.trim());
  });

  it('names the own space as "My space"', async () => {
    const { workspace, backend } = setup(await loadTemplates());
    const own = (await backend.workspaces()).find((one) => one.kind === 'personal');
    if (!own) throw new Error('no own space');
    await workspace.load(own.id);
    show(workspace, false);
    expect(screen.getByTestId('sidebar-space')).toHaveTextContent('My space');
  });

  it('is not there beside the board, where the top bar names the space', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    show(workspace, true);
    expect(screen.queryByTestId('sidebar-space')).toBeNull();
  });
});
