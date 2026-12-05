/**
 * Core accessibility invariants across shell, Kanban, wiki, card detail,
 * NotFound, and Invite screens:
 * - Skip-to-main-content link (`AppShell.svelte`) before sidebar controls,
 *   focusing `<main id="main-content" tabindex="-1">`.
 * - KanbanCard screen-reader accessible name (`aria-labelledby`) including
 *   `"Selected"` (`{uid}-selected`) and live viewer presence (`{uid}-presence`),
 *   plus persistent `role="status"` selection count in `Kanban.svelte`.
 * - Heading hierarchy (`h1` / `h2`): single `h1` on Wiki (`TopBar` + `PageView`),
 *   `h2` column headings in `KanbanColumn` and `HiddenColumns`, single `h2` in
 *   `CardDialog` (`CardTitle`), `h1` on `NotFound`, and `h1` on `InvitePage`'s
 *   invitation summary rather than its muted subtitle.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { createRawSnippet, tick } from 'svelte';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import NotFound from '../../src/app/NotFound.svelte';
import type { Router } from '../../src/app/router.svelte.ts';
import InvitePage from '$lib/features/account/InvitePage.svelte';
import CardDialog from '$lib/features/card/CardDialog.svelte';
import AppShell from '$lib/features/shell/AppShell.svelte';
import TopBar from '$lib/features/shell/TopBar.svelte';
import Gallery from '$lib/features/views/gallery/Gallery.svelte';
import Kanban from '$lib/features/views/kanban/Kanban.svelte';
import Table from '$lib/features/views/table/Table.svelte';
import PageView from '$lib/features/wiki/PageView.svelte';
import type { ContainerPlace } from '$lib/logic/urls.ts';
import { boardPresence } from '$lib/state/board-presence.svelte.ts';
import type { PageStore } from '$lib/state/page.svelte.ts';
import { WikiStore } from '$lib/state/wiki.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';

import { openFirstBoard, settle, setup, SMALL, boardOpened } from '../state/support.ts';

vi.mock('$lib/editor/diagram.ts', () => ({
  drawDiagram: () => Promise.resolve({ ok: false, reason: 'failed' }),
}));

beforeAll(() => {
  vi.stubGlobal('CSS', { escape: (value: string) => value });
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe = vi.fn();
      unobserve = vi.fn();
      disconnect = vi.fn();
    },
  );
  Element.prototype.scrollIntoView = () => undefined;
});

afterEach(() => {
  cleanup();
});

const emptyBodySnippet = createRawSnippet<[PageStore]>(() => ({
  render: () => '<div></div>',
}));

const shellChildSnippet = createRawSnippet(() => ({
  render: () => '<div data-testid="pane-body">Board content</div>',
}));

describe('skip-to-main-content link in AppShell', () => {
  it('renders before sidebar controls and moves focus to <main id="main-content" tabindex="-1">', async () => {
    const { workspace, board } = await openFirstBoard();
    const { container } = render(AppShell, {
      props: {
        workspace,
        containerId: board.boardId,
        containerHref: (place: ContainerPlace) => `/b/${place.id}`,
        sharedHref: (id: string, token: string) => `/shared/${id}/${token}`,
        onOpenContainer: vi.fn(),
        children: shellChildSnippet,
      },
    });

    const skip = screen.getByTestId('skip-to-main');
    expect(skip).toHaveAttribute('href', '#main-content');
    expect(skip).toHaveTextContent('Skip to main content');

    const main = container.querySelector<HTMLElement>('main#main-content');
    expect(main).not.toBeNull();
    expect(main).toHaveAttribute('tabindex', '-1');

    // Skip link precedes any sidebar strip or navigation landmark in DOM order.
    const firstLandmark = container.querySelector('aside, nav, header');
    expect(firstLandmark).not.toBeNull();
    if (!firstLandmark) throw new Error('missing landmark');
    expect(
      skip.compareDocumentPosition(firstLandmark) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    await fireEvent.click(skip);
    expect(document.activeElement).toBe(main);
  });
});

describe('Kanban card accessible name, persistent selection status, and column h2 hierarchy', () => {
  it('includes Selected and active viewer presence in KanbanCard accessible name, keeps selection status mounted, and uses h2 column headings', async () => {
    const withHidden = structuredClone(SMALL);
    const firstView = withHidden.views[0];
    if (!firstView) throw new Error('missing view');
    firstView.fields.visibleGroups = ['todo', 'doing'];
    firstView.fields.hiddenGroups = ['done'];

    const made = setup([withHidden]);
    const { world, other, board } = await openFirstBoard(made);
    const stopPresence = boardPresence(board).start();
    try {
      const view = board.orderedViews[0];
      if (!view) throw new Error('missing board view');

      render(Kanban, {
        props: {
          board,
          view,
          cards: board.cards,
          cardHref: (cardId: string) => `/b/${board.boardId}/c/${cardId}`,
          onOpenCard: vi.fn(),
        },
      });

      // Persistent selection status region is already mounted empty before selection starts.
      const statusNode = screen.getByTestId('selection-status');
      expect(statusNode).toHaveAttribute('role', 'status');
      expect(statusNode).toHaveTextContent(/^$/);

      // Column headings and Hidden columns heading use h2 (no h3 level jump), outside role="button".
      const h2Nodes = screen.getAllByRole('heading', { level: 2 });
      const h2Names = h2Nodes.map((el) => el.textContent.trim());
      expect(h2Names).toEqual(expect.arrayContaining(['To do', 'Doing', 'Hidden columns']));
      for (const h2 of h2Nodes) {
        expect(h2.closest('[role="button"]')).toBeNull();
      }
      expect(document.querySelectorAll('[data-column-heading][role="button"]')).toHaveLength(3);
      expect(screen.queryAllByRole('heading', { level: 3 })).toHaveLength(0);

      // Unselected Alpha link starts with card number + title, without "Selected".
      const alphaCard = board.cards.find((c) => c.title === 'Alpha');
      if (!alphaCard) throw new Error('missing Alpha card');
      const alphaLink = screen.getByRole('link', { name: /Alpha/ });
      expect(alphaLink).not.toHaveAccessibleName(/Selected/);

      // Ctrl-click selects Alpha: accessible name immediately gains "Selected", and the SAME status node updates.
      await fireEvent.click(alphaLink, { ctrlKey: true });
      await tick();
      expect(alphaLink).toHaveAccessibleName(/Alpha[\s\S]*Selected/);
      expect(screen.getByTestId('selection-status')).toBe(statusNode);
      expect(statusNode).toHaveTextContent('1 selected');

      // Selecting Beta updates the same status node to "2 selected".
      const betaLink = screen.getByRole('link', { name: /Beta/ });
      await fireEvent.click(betaLink, { ctrlKey: true });
      await tick();
      expect(screen.getByTestId('selection-status')).toBe(statusNode);
      expect(statusNode).toHaveTextContent('2 selected');

      // Another board member opens Alpha: presence joins aria-labelledby as well.
      other.presence.setPresence({
        workspaceId: world.workspace.id,
        containerId: board.boardId,
        cardId: alphaCard.id,
      });
      await settle();
      await waitFor(() => {
        expect(alphaLink.getAttribute('aria-labelledby')?.split(' ')).toHaveLength(3);
      });
      const otherName = [...world.users.values()].find(
        (u) => u.id !== board.workspace.me?.id,
      )?.displayName;
      expect(otherName).toBeTruthy();
      if (!otherName) throw new Error('missing other member display name');
      expect(alphaLink).toHaveAccessibleName(new RegExp(otherName));
    } finally {
      stopPresence();
    }
  });

  it('keeps persistent selection-status role="status" nodes mounted across Gallery and Table views', async () => {
    const { board } = await openFirstBoard();
    const view = board.orderedViews[0];
    if (!view) throw new Error('missing board view');

    const gallery = render(Gallery, {
      props: {
        board,
        view,
        cards: board.cards,
        cardHref: (id) => `/c/${id}`,
        onOpenCard: vi.fn(),
      },
    });
    const galleryStatus = screen.getByTestId('selection-status');
    expect(galleryStatus).toHaveAttribute('role', 'status');
    expect(galleryStatus).toHaveTextContent(/^$/);
    await fireEvent.click(screen.getByRole('link', { name: /Alpha/ }), { ctrlKey: true });
    await tick();
    expect(screen.getByTestId('selection-status')).toBe(galleryStatus);
    expect(galleryStatus).toHaveTextContent('1 selected');
    gallery.unmount();

    render(Table, {
      props: {
        board,
        view,
        cards: board.cards,
        cardHref: (id) => `/c/${id}`,
        onOpenCard: vi.fn(),
      },
    });
    const tableStatus = screen.getByTestId('selection-status');
    expect(tableStatus).toHaveAttribute('role', 'status');
    expect(tableStatus).toHaveTextContent(/^$/);
    const firstRowBox = screen.getAllByRole('checkbox')[1];
    if (!firstRowBox) throw new Error('missing first row selection checkbox');
    await fireEvent.click(firstRowBox);
    await tick();
    expect(screen.getByTestId('selection-status')).toBe(tableStatus);
    expect(tableStatus).toHaveTextContent('1 selected');
  });
});

describe('heading hierarchy across Wiki, CardDialog, NotFound, and InvitePage', () => {
  it('keeps a single h1 between TopBar and PageView in both editable and read-only wiki modes', async () => {
    const { workspace, backend, world, other } = setup();
    await workspace.load();
    const created = await backend.wiki.createWiki(world.workspace.id, {
      title: 'Handbook',
      visibility: 'open',
    });
    await workspace.load();
    const wikiStore = new WikiStore(workspace, created.id);
    await wikiStore.load();
    const stopActive = workspace.activateContainer(wikiStore);

    // Empty wiki (no open page): TopBar renders the wiki title as the sole h1.
    const topBarOnly = render(TopBar, {
      props: {
        workspace,
        containerId: created.id,
        sharedHref: (id, token) => `/shared/${id}/${token}`,
        menuButton: false,
        onOpenSidebar: vi.fn(),
      },
    });
    expect(screen.getAllByRole('heading', { level: 1 }).map((h) => h.textContent.trim())).toEqual([
      'Handbook',
    ]);
    topBarOnly.unmount();

    // Open a wiki page: TopBar demotes "Handbook" to a non-heading span, PageView owns the sole h1.
    const pageMeta = await backend.wiki.createPage(created.id, { title: 'Architecture' });
    await settle();
    const pageStore = wikiStore.showPage(pageMeta.id);
    await waitFor(() => {
      expect(wikiStore.page(pageMeta.id)?.title).toBe('Architecture');
    });
    const wikiPage = wikiStore.page(pageMeta.id);
    if (!pageStore || !wikiPage) throw new Error('missing wiki page');

    render(TopBar, {
      props: {
        workspace,
        containerId: created.id,
        sharedHref: (id, token) => `/shared/${id}/${token}`,
        menuButton: false,
        onOpenSidebar: vi.fn(),
      },
    });
    render(PageView, {
      props: {
        wiki: wikiStore,
        store: pageStore,
        page: wikiPage,
        body: emptyBodySnippet,
      },
    });
    const editableH1s = screen.getAllByRole('heading', { level: 1 });
    expect(editableH1s).toHaveLength(1);
    expect(editableH1s[0]).toHaveTextContent('Architecture');
    stopActive();
    wikiStore.close();
    cleanup();

    // Read-only viewer on the same wiki page also sees exactly one h1.
    const otherId = [...world.users.keys()].find((id) => id !== workspace.me?.id);
    if (!otherId) throw new Error('missing second user');
    await backend.patchContainer(created.id, { visibility: 'private' });
    await backend.addMember(created.id, otherId, 'viewer');
    const viewerWorkspace = new Workspace({
      backend: other,
      locale: () => 'en',
    });
    const viewerWiki = new WikiStore(viewerWorkspace, created.id);
    try {
      await viewerWorkspace.load();
      await viewerWiki.load();
      expect(viewerWiki.canEdit).toBe(false);
      const stopViewerActive = viewerWorkspace.activateContainer(viewerWiki);
      const viewerPageStore = viewerWiki.showPage(pageMeta.id);
      const viewerPage = viewerWiki.page(pageMeta.id);
      if (!viewerPageStore || !viewerPage) throw new Error('missing viewer wiki page');

      render(TopBar, {
        props: {
          workspace: viewerWorkspace,
          containerId: created.id,
          sharedHref: (id, token) => `/shared/${id}/${token}`,
          menuButton: false,
          onOpenSidebar: vi.fn(),
        },
      });
      render(PageView, {
        props: {
          wiki: viewerWiki,
          store: viewerPageStore,
          page: viewerPage,
          body: emptyBodySnippet,
        },
      });
      const viewerH1s = screen.getAllByRole('heading', { level: 1 });
      expect(viewerH1s).toHaveLength(1);
      expect(viewerH1s[0]).toHaveTextContent('Architecture');
      stopViewerActive();
    } finally {
      viewerWiki.close();
      viewerWorkspace.close();
    }
  });

  it('exposes a single h2 Dialog.Title in CardDialog for both editable and read-only cards', async () => {
    const { world, backend, other, board } = await openFirstBoard();
    const view = board.orderedViews[0];
    const alphaCard = board.cards.find((c) => c.title === 'Alpha');
    if (!alphaCard) throw new Error('missing Alpha card');

    // Editable card: CardTitle renders a <textarea>, and CardDialog supplies one sr-only h2 Dialog.Title.
    const editableDialog = render(CardDialog, {
      props: {
        board,
        view,
        cardId: alphaCard.id,
        cardHref: (id) => `/c/${id}`,
        onClose: vi.fn(),
      },
    });
    await waitFor(() => {
      expect(screen.getByTestId('card-title').tagName).toBe('TEXTAREA');
    });
    expect(screen.getAllByRole('heading', { level: 2 })).toHaveLength(1);
    editableDialog.unmount();

    // Read-only card: CardTitle's visible heading IS the Dialog.Title (no duplicate sr-only h2).
    const otherId = [...world.users.keys()].find((id) => id !== board.workspace.me?.id);
    if (!otherId) throw new Error('missing second user');
    await backend.setMemberRole(board.boardId, otherId, 'viewer');
    const viewerWorkspace = new Workspace({
      backend: other,
      locale: () => 'en',
    });
    try {
      await viewerWorkspace.load();
      const viewerBoard = await boardOpened(viewerWorkspace, board.boardId);
      expect(viewerBoard.canEdit).toBe(false);
      render(CardDialog, {
        props: {
          board: viewerBoard,
          view: viewerBoard.orderedViews[0],
          cardId: alphaCard.id,
          cardHref: (id) => `/c/${id}`,
          onClose: vi.fn(),
        },
      });
      await waitFor(() => {
        expect(screen.getByTestId('card-title').tagName).toBe('H2');
      });
      const headings = screen.getAllByRole('heading', { level: 2 });
      expect(headings).toHaveLength(1);
      expect(headings[0]).toBe(screen.getByTestId('card-title'));
      expect(headings[0]).toHaveTextContent('Alpha');
    } finally {
      viewerWorkspace.close();
    }
  });

  it('gives NotFound a clear h1 alongside its alert, and makes InvitePage summary the sole h1', async () => {
    const router = { href: () => '/', go: vi.fn() } as unknown as Router;
    const notFound = render(NotFound, { props: { router } });
    expect(screen.getByRole('heading', { level: 1, name: 'Page not found' })).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('There is nothing at this address.');
    notFound.unmount();

    render(InvitePage, {
      props: {
        token: 'tok',
        signedInAs: undefined,
        preview: () =>
          Promise.resolve({
            inviterName: 'Ada',
            workspaceName: 'Acme',
            containerTitle: 'Design System',
            containerKind: 'board',
            ssoRequired: false,
          }),
        accept: () => Promise.resolve('waiting'),
        onSignIn: () => Promise.resolve(),
        onJoined: vi.fn(),
        onSessionEnded: vi.fn(),
        onSso: () => Promise.resolve(),
        homeHref: '/',
      },
    });
    const h1 = await screen.findByRole('heading', { level: 1 });
    expect(h1).toHaveTextContent(/Ada invited you to.*Design System/);
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1);
    const subtitle = h1.nextElementSibling;
    expect(subtitle?.tagName).toBe('P');
    expect((subtitle?.textContent ?? '').trim()).not.toBe('');
  });
});
