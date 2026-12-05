/**
 * A trip in the shell as a board, wiki or course is: its mark in the sidebar,
 * its words when it has no title, its kind in the trash, its place among the
 * recently opened, and among the hidden ones. (The search of the workspace
 * finding the open ones the reader has not joined: `search-places.test.ts`.)
 * And the sidebar as a phone's drawer: the knowledge graph beside Today, the
 * tools of the workspace at the foot of the list that scrolls, so that the
 * list keeps its room; beside the board, all at the foot as before.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { recentOfRoute } from '../../../src/app/recent-places.ts';
import { routePath } from '../../../src/app/router.svelte.ts';
import ContainerIcon from '$lib/features/shell/ContainerIcon.svelte';
import Sidebar from '$lib/features/shell/Sidebar.svelte';
import SidebarDialogs from '$lib/features/shell/SidebarDialogs.svelte';
import TopBar from '$lib/features/shell/TopBar.svelte';
import type { ContainerPlace } from '$lib/logic/urls.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';
import { createTrip, TripStore } from '$lib/state/trip.svelte.ts';

import { loadTemplates, setup } from '../../state/support.ts';

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const hrefOf = (container: ContainerPlace): string =>
  routePath({ workspaceId: container.workspaceId, boardId: container.id }, '');

function show(workspace: Workspace, beside: boolean, containerId?: string): void {
  render(Sidebar, {
    props: {
      workspace,
      containerId,
      containerHref: hrefOf,
      beside,
      todayHub: { active: false, onOpen: vi.fn() },
      graph: { active: false, onOpen: vi.fn() },
      timeHref: '/me/time',
      orgHref: '/org/o1',
      onOpenOperatorAdmin: vi.fn(),
      onSwitchWorkspace: vi.fn(),
      onOpenContainer: vi.fn(),
      onOpenSettings: vi.fn(),
      onAddBoard: vi.fn(),
      onClose: vi.fn(),
    },
  });
}

describe('the mark of a trip', () => {
  it('is a plane, in a frame without an icon and at the corner of one', () => {
    render(ContainerIcon, {
      props: { icon: undefined, title: 'Coast', locale: 'en', kind: 'trip' },
    });
    const framed = document.querySelector('[data-board-icon="trip"]');
    expect(framed).toHaveAttribute('data-kind', 'trip');
    expect(framed?.querySelector('svg')).not.toBeNull();
    cleanup();
    render(ContainerIcon, { props: { icon: '🏝', title: 'Coast', locale: 'en', kind: 'trip' } });
    const marked = document.querySelector('[data-board-icon="icon"]');
    expect(marked).toHaveAttribute('data-kind', 'trip');
    expect(marked?.querySelector('svg')).not.toBeNull();
  });
});

describe('a trip among the recently opened', () => {
  it('is kept by its identifier, as a board, wiki or course is', () => {
    expect(recentOfRoute({ kind: 'trip', workspaceId: 'w1', tripId: 't1' })).toEqual({
      id: 't1',
      kind: 'container',
    });
  });
});

describe('a trip in the trash', () => {
  it('says it is a trip, and the words for one without a title', async () => {
    const { workspace, backend, world } = setup(await loadTemplates());
    const shared = world.workspace.id;
    const named = await createTrip(backend, shared, { title: 'Coast', visibility: 'open' });
    const untitled = await createTrip(backend, shared, { title: '', visibility: 'open' });
    await backend.deleteContainer(named.id);
    await backend.deleteContainer(untitled.id);
    await workspace.load();
    show(workspace, true);
    await fireEvent.click(screen.getByTestId('open-trash'));
    await waitFor(() => {
      expect(document.querySelectorAll('[data-trash-item][data-kind="trip"]')).toHaveLength(2);
    });
    const items = [...document.querySelectorAll('[data-trash-item][data-kind="trip"]')];
    expect(items.map((item) => item.getAttribute('data-trash-item')).sort()).toEqual([
      '(Untitled trip)',
      'Coast',
    ]);
    for (const item of items) {
      expect(item.querySelector('[data-testid="trash-kind"]')).toHaveTextContent('trip');
    }
    // What the trash holds is said with trips among the rest.
    expect(
      screen.getByText(/^Boards, wikis, diaries, courses, and trips you administered\./),
    ).toBeInTheDocument();
  });
});

describe('a trip on the page', () => {
  it('leaves the page its one h1: once read, the bar names the trip without a heading', async () => {
    const { workspace, backend, world } = setup(await loadTemplates());
    const trip = await createTrip(backend, world.workspace.id, {
      title: 'Coast',
      visibility: 'private',
    });
    await workspace.load();
    const store = new TripStore(backend, world.workspace.id, trip.id);
    store.open();
    await waitFor(() => {
      expect(store.status).toBe('ready');
    });
    const deactivate = workspace.activateContainer(store);
    render(TopBar, {
      props: {
        workspace,
        containerId: trip.id,
        sharedHref: (id: string, token: string) => `/shared/${id}/${token}`,
        menuButton: false,
        onOpenSidebar: vi.fn(),
      },
    });
    // The trip's screen has the title as its h1 (`TripScreen`).
    expect(screen.queryAllByRole('heading', { level: 1 })).toEqual([]);
    expect(screen.getByTestId('board-title-text')).toHaveTextContent('Coast');
    store.close();
    deactivate();
  });
});

describe('deleting a trip', () => {
  it('asks about the trip and what goes with it, not about a board and its cards', async () => {
    const { workspace, backend, world } = setup(await loadTemplates());
    const trip = await createTrip(backend, world.workspace.id, {
      title: 'Coast',
      visibility: 'private',
    });
    await workspace.load();
    render(SidebarDialogs, {
      props: {
        workspace,
        access: undefined,
        peopleOpen: false,
        trash: undefined,
        trashOpen: false,
        naming: { mode: 'create' },
        namingOpen: false,
        onSubmitName: vi.fn(),
        asked: { kind: 'container', container: trip },
        askOpen: true,
        onConfirmDelete: vi.fn(),
        copyingContainer: undefined,
        copyOpen: false,
        onCopiedToWorkspace: vi.fn(),
      },
    });
    const asked = await screen.findByRole('alertdialog');
    expect(asked).toHaveTextContent('Confirm delete trip');
    expect(asked).toHaveTextContent(
      `Are you sure you want to delete the trip “Coast”? It moves to the trash with every stop, booking and expense of it, and can be restored for ${workspace.trashRetentionDays} days.`,
    );
    expect(asked).not.toHaveTextContent(/board|cards/);
  });
});

describe('the hidden ones of the sidebar', () => {
  it('names what it keeps hidden as every kind it may hold', async () => {
    const { workspace, backend, world } = setup(await loadTemplates());
    const hidden = await createTrip(backend, world.workspace.id, {
      title: 'Quiet trip',
      visibility: 'private',
    });
    await workspace.load();
    await workspace.hideContainer(hidden.id);
    show(workspace, true);
    expect(
      screen.getByRole('button', { name: 'Hidden boards, wikis, courses, and trips (1)' }),
    ).toBeInTheDocument();
  });
});

describe('the sidebar as a drawer', () => {
  const TOOLS = ['open-trash', 'open-my-time', 'open-organization', 'open-operator-admin'];
  const PINNED = ['add-board', 'workspace-switcher', 'open-settings'];

  async function loaded(): Promise<Workspace> {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    return workspace;
  }

  it('puts Today and the graph side by side, and the tools at the foot of the list', async () => {
    show(await loaded(), false);
    const today = screen.getByTestId('open-today-hub');
    const graph = screen.getByTestId('open-graph');
    const row = today.parentElement;
    expect(row).toBe(graph.parentElement);
    expect(row).toHaveClass('grid', 'grid-cols-2');

    const list = screen.getByTestId('sidebar-list');
    const tools = screen.getByTestId('sidebar-drawer-tools');
    expect(list).toContainElement(tools);
    for (const testId of TOOLS) expect(tools).toContainElement(screen.getByTestId(testId));
    // After the button that makes a category, the last of the list's own.
    const made = screen.getByTestId('new-category');
    expect(made.compareDocumentPosition(tools) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    for (const testId of PINNED) expect(list).not.toContainElement(screen.getByTestId(testId));
  });

  it('beside the board keeps every tool at its foot, under the list, and Today over the graph', async () => {
    show(await loaded(), true);
    expect(screen.getByTestId('open-today-hub').parentElement).not.toBe(
      screen.getByTestId('open-graph').parentElement,
    );
    expect(screen.queryByTestId('sidebar-drawer-tools')).toBeNull();
    const list = screen.getByTestId('sidebar-list');
    for (const testId of [...TOOLS, ...PINNED]) {
      expect(list).not.toContainElement(screen.getByTestId(testId));
    }
  });
});
