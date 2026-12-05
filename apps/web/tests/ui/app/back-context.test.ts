/**
 * Back/forward (`popstate`) context preservation across non-workspace routes
 * (`/today`, `/me/time`), board view search, diary past-year expansion, wiki
 * body-versions cleanup, course tabs/units, and card dialog focus.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { flushSync, tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { restorableWorkspace } from '../../../src/app/address.svelte.ts';
import BoardPage from '../../../src/app/BoardPage.svelte';
import CoursePage from '../../../src/app/CoursePage.svelte';
import DiaryPage from '../../../src/app/DiaryPage.svelte';
import { Router, workspaceIdOf } from '../../../src/app/router.svelte.ts';
import WikiPage from '../../../src/app/WikiPage.svelte';
import CardDialog from '$lib/features/card/CardDialog.svelte';
import { BackendError, type WorkspaceInfo } from '$lib/state/backend.ts';

import { openFirstBoard, setup, text } from '../../state/support.ts';
import { mountFollowAddress } from './follow-address-host.svelte.ts';

async function stepHistory(direction: 'back' | 'forward'): Promise<void> {
  await new Promise<void>((resolve) => {
    window.addEventListener(
      'popstate',
      () => {
        resolve();
      },
      { once: true },
    );
    if (direction === 'back') history.back();
    else history.forward();
  });
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  cleanup();
});

describe('non-workspace routes (/today, /me/time) workspace context restoration', () => {
  it('restores workspace A on Back to /today and /me/time after visiting workspace B', async () => {
    const made = setup();
    await made.workspace.load();
    const workspaces = await made.backend.workspaces();
    const wsA = workspaces.find((one) => one.kind !== 'personal');
    const wsB = workspaces.find((one) => one.kind === 'personal');
    if (!wsA || !wsB) throw new Error('expected two workspaces in seed');

    history.replaceState(null, '', `/w/${wsA.id}`);
    const router = new Router('');
    const stopRouter = router.listen();
    const stopFollow = mountFollowAddress(router, made.workspace);
    try {
      flushSync();
      expect(made.workspace.info?.id).toBe(wsA.id);

      // Move to /today from wsA: stamps wsA without adding extra entries.
      const beforeToday = history.length;
      router.go({ todayHub: true });
      flushSync();
      expect(history.length).toBe(beforeToday + 1);
      expect(location.pathname).toBe('/today');
      expect((history.state as Record<string, unknown> | null)?.fvociWorkspaceId).toBe(wsA.id);

      // Cross-workspace jump into wsB.
      router.go({ workspaceId: wsB.id });
      flushSync();
      await waitFor(() => {
        expect(made.workspace.info?.id).toBe(wsB.id);
      });

      // Back to /today restores wsA.
      await stepHistory('back');
      flushSync();
      await waitFor(() => {
        expect(location.pathname).toBe('/today');
        expect(made.workspace.info?.id).toBe(wsA.id);
      });

      // Same contract for /me/time.
      router.go({ meTime: true });
      flushSync();
      expect((history.state as Record<string, unknown> | null)?.fvociWorkspaceId).toBe(wsA.id);
      router.go({ workspaceId: wsB.id });
      flushSync();
      await waitFor(() => {
        expect(made.workspace.info?.id).toBe(wsB.id);
      });

      await stepHistory('back');
      flushSync();
      await waitFor(() => {
        expect(location.pathname).toBe('/me/time');
        expect(made.workspace.info?.id).toBe(wsA.id);
      });
    } finally {
      stopFollow();
      stopRouter();
    }
  });

  it('stamps an open workspace via replaceState on direct /today visit without growing history', async () => {
    const made = setup();
    await made.workspace.load();
    const activeId = made.workspace.info?.id;
    if (!activeId) throw new Error('expected active workspace');

    history.replaceState(null, '', '/today');
    const before = history.length;
    const router = new Router('');
    const stopFollow = mountFollowAddress(router, made.workspace);
    try {
      flushSync();
      expect(history.length).toBe(before);
      expect((history.state as Record<string, unknown> | null)?.fvociWorkspaceId).toBe(activeId);
    } finally {
      stopFollow();
    }
  });

  it('refuses to restore locked, foreign-account, or signed-out workspace context on /today', async () => {
    const made = setup();
    await made.workspace.load();
    const workspaces = await made.backend.workspaces();
    const wsA = workspaces.find((one) => one.kind !== 'personal');
    const wsB = workspaces.find((one) => one.kind === 'personal');
    if (!wsA || !wsB) throw new Error('expected two workspaces in seed');

    await made.workspace.enter(wsB.id);
    const enterSpy = vi.spyOn(made.workspace, 'enter');

    // 1. Locked workspace (`ssoRequired: true`) must never be restored.
    made.workspace.workspaces = made.workspace.workspaces.map((one): WorkspaceInfo =>
      one.id === wsA.id ? { ...one, ssoRequired: true } : one,
    );
    history.replaceState(
      { fvociWorkspaceId: wsA.id, fvociWorkspaceUserId: made.workspace.me?.id },
      '',
      '/today',
    );
    const router = new Router('');
    const stopRouter = router.listen();
    const stopFollow = mountFollowAddress(router, made.workspace);
    try {
      flushSync();
      expect(enterSpy).not.toHaveBeenCalledWith(wsA.id, expect.anything());
      expect(made.workspace.info?.id).toBe(wsB.id);

      // 2. Unlock wsA, but stamp a different user's ID in history.state: must never restore.
      made.workspace.workspaces = made.workspace.workspaces.map((one): WorkspaceInfo =>
        one.id === wsA.id ? { ...one, ssoRequired: false } : one,
      );
      history.pushState(
        { fvociWorkspaceId: wsA.id, fvociWorkspaceUserId: 'another-account' },
        '',
        '/today',
      );
      window.dispatchEvent(new PopStateEvent('popstate'));
      flushSync();
      expect(enterSpy).not.toHaveBeenCalledWith(wsA.id, expect.anything());
      expect(made.workspace.info?.id).toBe(wsB.id);

      // 3. Unowned stamp (missing fvociWorkspaceUserId) is treated as foreign and re-stamped with active workspace.
      history.pushState({ fvociWorkspaceId: wsA.id }, '', '/today');
      window.dispatchEvent(new PopStateEvent('popstate'));
      flushSync();
      expect(enterSpy).not.toHaveBeenCalledWith(wsA.id, expect.anything());
      expect(made.workspace.info?.id).toBe(wsB.id);
      expect((history.state as Record<string, unknown> | null)?.fvociWorkspaceId).toBe(wsB.id);
      expect((history.state as Record<string, unknown> | null)?.fvociWorkspaceUserId).toBe(
        made.workspace.me?.id,
      );

      // 4. Signed out: must never restore.
      made.workspace.status = 'signedOut';
      history.pushState(
        { fvociWorkspaceId: wsA.id, fvociWorkspaceUserId: made.workspace.me?.id },
        '',
        '/today',
      );
      window.dispatchEvent(new PopStateEvent('popstate'));
      flushSync();
      expect(enterSpy).not.toHaveBeenCalledWith(wsA.id, expect.anything());
    } finally {
      stopFollow();
      stopRouter();
    }
  });

  it('bounds retries to once per server list revision on missing workspace and falls back to another open workspace (P1 / MF-1)', async () => {
    const made = setup();
    await made.workspace.load();
    const workspaces = await made.backend.workspaces();
    const wsA = workspaces.find((one) => one.kind !== 'personal');
    const wsB = workspaces.find((one) => one.kind === 'personal');
    if (!wsA || !wsB) throw new Error('expected two workspaces in seed');

    // Make firstChoice() return wsA (the failing target) to prove fallback picks wsB, not firstChoice().
    vi.spyOn(made.workspace, 'firstChoice').mockReturnValue(wsA.id);

    // Server refuses reads for wsA (404) while stale workspace.workspaces still lists wsA as open.
    const origUsers = made.backend.users.bind(made.backend);
    vi.spyOn(made.backend, 'users').mockImplementation(async (workspaceId) => {
      if (workspaceId === wsA.id) {
        throw new BackendError(404, {
          status: 404,
          title: 'Not Found',
          detail: 'workspace missing',
          reason: 'not_found',
        });
      }
      return origUsers(workspaceId);
    });

    await made.workspace.enter(wsB.id);
    const enterSpy = vi.spyOn(made.workspace, 'enter');

    history.replaceState(
      { fvociWorkspaceId: wsA.id, fvociWorkspaceUserId: made.workspace.me?.id },
      '',
      '/today',
    );
    const router = new Router('');
    const stopRouter = router.listen();
    const stopFollow = mountFollowAddress(router, made.workspace);
    try {
      flushSync();
      await waitFor(() => {
        expect(made.workspace.info?.id).toBe(wsB.id);
        expect(made.workspace.entered).toBe('ready');
      });
      // Give microtasks a turn to prove the effect does NOT loop back into wsA.
      await new Promise((resolve) => setTimeout(resolve, 30));

      const wsACalls = enterSpy.mock.calls.filter(([id]) => id === wsA.id);
      expect(wsACalls.length).toBeLessThanOrEqual(2);
      expect(made.workspace.info?.id).toBe(wsB.id);
    } finally {
      stopFollow();
      stopRouter();
    }
  });

  it('enters only the stamped workspace on /today reload without entering firstChoice() first (P5 / SF-3)', async () => {
    const first = setup();
    await first.workspace.load();
    const workspaces = await first.backend.workspaces();
    const wsA = workspaces.find((one) => one.kind !== 'personal');
    const wsB = workspaces.find((one) => one.kind === 'personal');
    const meId = first.workspace.me?.id;
    if (!wsA || !wsB || !meId) throw new Error('expected two workspaces and user');

    // Simulate a fresh page reload on /today stamped with wsB while firstChoice() would pick wsA.
    const reloaded = setup();
    vi.spyOn(reloaded.workspace, 'firstChoice').mockReturnValue(wsA.id);
    const enteredSpaces: string[] = [];
    const origUsers = reloaded.backend.users.bind(reloaded.backend);
    vi.spyOn(reloaded.backend, 'users').mockImplementation(async (workspaceId) => {
      enteredSpaces.push(workspaceId);
      return origUsers(workspaceId);
    });

    history.replaceState({ fvociWorkspaceId: wsB.id, fvociWorkspaceUserId: meId }, '', '/today');
    const router = new Router('');
    const stopFollow = mountFollowAddress(router, reloaded.workspace);
    try {
      await reloaded.workspace.load(workspaceIdOf(router.route), undefined, () =>
        restorableWorkspace(router, reloaded.workspace),
      );
      flushSync();
      expect(reloaded.workspace.info?.id).toBe(wsB.id);
      expect(enteredSpaces).toEqual([wsB.id]);
    } finally {
      stopFollow();
    }
  });

  it('restores workspace A on Back between two /today entries with different workspace contexts', async () => {
    const made = setup();
    await made.workspace.load();
    const workspaces = await made.backend.workspaces();
    const wsA = workspaces.find((one) => one.kind !== 'personal');
    const wsB = workspaces.find((one) => one.kind === 'personal');
    if (!wsA || !wsB) throw new Error('expected two workspaces in seed');

    history.replaceState(
      { fvociWorkspaceId: wsA.id, fvociWorkspaceUserId: made.workspace.me?.id },
      '',
      '/today',
    );
    history.pushState(
      { fvociWorkspaceId: wsB.id, fvociWorkspaceUserId: made.workspace.me?.id },
      '',
      '/today',
    );
    const router = new Router('');
    const stopRouter = router.listen();
    const stopFollow = mountFollowAddress(router, made.workspace);
    try {
      flushSync();
      await waitFor(() => {
        expect(made.workspace.info?.id).toBe(wsB.id);
      });

      await stepHistory('back');
      flushSync();
      await waitFor(() => {
        expect(location.pathname).toBe('/today');
        expect(made.workspace.info?.id).toBe(wsA.id);
      });
    } finally {
      stopFollow();
      stopRouter();
    }
  });
});

describe('BoardPage view search history preservation', () => {
  it('restores board search on Back from another container and clears it on view switch', async () => {
    const { workspace, world } = await openFirstBoard();
    const wsId = world.workspace.id;
    const board = workspace.board;
    if (!board) throw new Error('expected open board');
    const view1 = board.orderedViews[0];
    if (!view1) throw new Error('expected first view');
    const view2 = await board.createView({
      title: 'Second view',
      fields: view1.fields,
    });
    if (!view2) throw new Error('expected second view');

    history.replaceState(null, '', `/w/${wsId}/boards/${board.boardId}/${view1.id}`);
    const router = new Router('');
    const stopRouter = router.listen();
    const rendered = render(BoardPage, { workspace, router });
    try {
      await screen.findByTestId('board-page');
      const searchToggle = screen.getByTestId('view-header').querySelector('[data-tool="search"]');
      if (!(searchToggle instanceof HTMLElement)) throw new Error('missing search toggle');
      await fireEvent.click(searchToggle);
      const input = screen.getByTestId('view-search').querySelector('input');
      if (!(input instanceof HTMLInputElement)) throw new Error('missing search input');
      await fireEvent.input(input, { target: { value: 'Alpha' } });
      expect(input.value).toBe('Alpha');
      expect(router.boardSearch).toBe('Alpha');
      expect(router.boardSearchUser).toBe(workspace.me?.id);

      // Navigate away to another route (flushes coalesced search onto board entry), unmount, then Back.
      router.go({ todayHub: true });
      await waitFor(() => {
        expect(location.pathname).toBe('/today');
      });
      rendered.unmount();

      await stepHistory('back');
      expect(router.route).toEqual({
        kind: 'board',
        workspaceId: wsId,
        boardId: board.boardId,
        viewId: view1.id,
      });
      expect(router.boardSearch).toBe('Alpha');
      expect((history.state as Record<string, unknown> | null)?.fvociBoardSearch).toBe('Alpha');
      expect((history.state as Record<string, unknown> | null)?.fvociBoardSearchUser).toBe(
        workspace.me?.id,
      );

      const remounted = render(BoardPage, { workspace, router });
      try {
        await screen.findByTestId('board-page');
        const restored = screen.getByTestId('view-search').querySelector('input');
        expect(restored).toHaveValue('Alpha');

        // Switching to another view clears the search query.
        router.openView(view2.id);
        await waitFor(() => {
          expect(router.boardSearch).toBe('');
          expect(location.pathname).toBe(`/w/${wsId}/boards/${board.boardId}/${view2.id}`);
        });
        expect(screen.getByTestId('view-search').querySelector('input')).toHaveValue('');

        // Going Back to view 1 restores its search query again.
        await stepHistory('back');
        await waitFor(() => {
          expect(screen.getByTestId('view-search').querySelector('input')).toHaveValue('Alpha');
        });
      } finally {
        remounted.unmount();
      }
    } finally {
      stopRouter();
    }
  });

  it('does not leak Account A board search to Account B or honor unowned search stamps (P4 / SF-2)', async () => {
    const { workspace, world } = await openFirstBoard();
    const wsId = world.workspace.id;
    const board = workspace.board;
    if (!board) throw new Error('expected open board');
    const view1 = board.orderedViews[0];
    if (!view1) throw new Error('expected first view');

    // Simulate Account A's board entry still sitting in tab history when Account B signs in.
    history.replaceState(
      { fvociBoardSearch: 'Account-A-Secret', fvociBoardSearchUser: 'foreign-account-id' },
      '',
      `/w/${wsId}/boards/${board.boardId}/${view1.id}`,
    );
    const router = new Router('');
    const stopRouter = router.listen();
    const rendered = render(BoardPage, { workspace, router });
    try {
      await screen.findByTestId('board-page');
      // Search bar stays hidden and empty for Account B even though history.state carries Account A's query.
      const searchBox = screen.getByTestId('view-search');
      expect(searchBox).toHaveClass('hidden');
      expect(searchBox.querySelector('input')).toHaveValue('');

      // Unowned board search stamp (missing fvociBoardSearchUser) is also rejected on authenticated boards.
      history.pushState(
        { fvociBoardSearch: 'Legacy-Unowned' },
        '',
        `/w/${wsId}/boards/${board.boardId}/${view1.id}`,
      );
      window.dispatchEvent(new PopStateEvent('popstate'));
      await tick();
      expect(screen.getByTestId('view-search')).toHaveClass('hidden');
      expect(screen.getByTestId('view-search').querySelector('input')).toHaveValue('');
    } finally {
      rendered.unmount();
      stopRouter();
    }
  });
});

describe('DiaryPage past-year expansion preservation across Back', () => {
  it('restores inline past year on Back without polluting URL ?year=, keeps reload on today, and resets reach across days', async () => {
    // 2026-06-15T12:00:00Z is 2026-06-15 in UTC, Asia/Seoul, and America/New_York.
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date('2026-06-15T12:00:00Z'));

    const made = setup();
    await made.workspace.load();
    const ownWs = (await made.backend.workspaces()).find((one) => one.kind === 'personal');
    if (!ownWs) throw new Error('missing personal workspace');
    const diary = await made.backend.diary.createDiary(ownWs.id, { title: 'Journal' });
    await made.workspace.enter(ownWs.id);

    history.replaceState(null, '', `/w/${ownWs.id}/diaries/${diary.id}/06-15`);
    const router = new Router('');
    const stopRouter = router.listen();
    const rendered = render(DiaryPage, { workspace: made.workspace, router });
    try {
      await screen.findByTestId('diary-page');
      const earlierButton = await screen.findByTestId('diary-earlier');
      const beforeOpenPast = history.length;
      await fireEvent.click(earlierButton);

      const pastCell = document.querySelector<HTMLElement>(
        '[data-testid="diary-year"][data-date="2025-06-15"]',
      );
      if (!pastCell) throw new Error('expected 2025-06-15 cell');
      const blankBtn = pastCell.querySelector<HTMLElement>('[data-testid="entry-blank"]');
      if (!blankBtn) throw new Error('expected blank button for 2025-06-15');
      await fireEvent.click(blankBtn);

      await waitFor(() => {
        expect(pastCell).toHaveAttribute('data-open', '');
      });
      // Inline open keeps URL clean (no ?year=2025) and records state via replaceState only.
      expect(history.length).toBe(beforeOpenPast);
      expect(location.search).toBe('');
      expect((history.state as Record<string, unknown> | null)?.fvociDiaryOpenYear).toBe('2025');
      expect((history.state as Record<string, unknown> | null)?.fvociDiaryReach).toBe(2025);

      // Navigating to another day resets local reach (2025 does NOT leak onto 06-16).
      router.openDay('06-16');
      await waitFor(() => {
        expect(location.pathname).toBe(`/w/${ownWs.id}/diaries/${diary.id}/06-16`);
      });
      expect(
        document.querySelector('[data-testid="diary-year"][data-date="2025-06-16"]'),
      ).toBeNull();
      // Clicking this year's cell (>= made) must not persist fvociDiaryReach or fvociDiaryOpenYear.
      expect((history.state as Record<string, unknown> | null)?.fvociDiaryReach).toBeUndefined();
      expect((history.state as Record<string, unknown> | null)?.fvociDiaryOpenYear).toBeUndefined();

      // Going Back to 06-15 restores 2025-06-15 open from history.state.
      await stepHistory('back');
      await waitFor(() => {
        const backPast = document.querySelector<HTMLElement>(
          '[data-testid="diary-year"][data-date="2025-06-15"]',
        );
        expect(backPast).not.toBeNull();
        expect(backPast).toHaveAttribute('data-open', '');
      });

      // Leave the diary completely (unmounting DiaryPage) and return via Back.
      router.go({ todayHub: true });
      await waitFor(() => {
        expect(location.pathname).toBe('/today');
      });
      rendered.unmount();

      await stepHistory('back');
      expect(location.pathname).toBe(`/w/${ownWs.id}/diaries/${diary.id}/06-15`);
      expect(location.search).toBe('');

      const remounted = render(DiaryPage, { workspace: made.workspace, router });
      try {
        await screen.findByTestId('diary-page');
        await waitFor(() => {
          const restoredPast = document.querySelector<HTMLElement>(
            '[data-testid="diary-year"][data-date="2025-06-15"]',
          );
          expect(restoredPast).not.toBeNull();
          expect(restoredPast).toHaveAttribute('data-open', '');
        });
      } finally {
        remounted.unmount();
      }

      // Simulating a browser reload (new Router over the same stamped history.state) opens today on top.
      const reloadedRouter = new Router('');
      const reloadedView = render(DiaryPage, { workspace: made.workspace, router: reloadedRouter });
      try {
        await screen.findByTestId('diary-page');
        await waitFor(() => {
          const todayCell = document.querySelector<HTMLElement>(
            '[data-testid="diary-year"][data-date="2026-06-15"]',
          );
          expect(todayCell).not.toBeNull();
          expect(todayCell).toHaveAttribute('data-open', '');
        });
        const pastAfterReload = document.querySelector<HTMLElement>(
          '[data-testid="diary-year"][data-date="2025-06-15"]',
        );
        expect(pastAfterReload).not.toHaveAttribute('data-open');
      } finally {
        reloadedView.unmount();
      }
    } finally {
      stopRouter();
    }
  });
});

describe('WikiPage and CoursePage Back/Forward context integrity', () => {
  it('clears BodyVersions state when navigating to another wiki page so Back does not resurrect it', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const wiki = await made.backend.wiki.createWiki(wsId, {
      title: 'Handbook',
      visibility: 'open',
    });
    const page1 = await made.backend.wiki.createPage(wiki.id, { title: 'Page One' });
    const page2 = await made.backend.wiki.createPage(wiki.id, { title: 'Page Two' });

    history.replaceState(null, '', `/w/${wsId}/wikis/${wiki.id}/${page1.id}`);
    const router = new Router('');
    const stopRouter = router.listen();
    const view = render(WikiPage, { workspace: made.workspace, router });
    try {
      await waitFor(() => {
        expect(screen.getByTestId('page-menu')).toBeInTheDocument();
      });
      await fireEvent.click(screen.getByTestId('page-menu'));
      const versionsAction = await screen.findByRole('menuitem', { name: /version/iu });
      await fireEvent.click(versionsAction);
      expect(await screen.findByTestId('body-versions')).toBeInTheDocument();

      // Navigating to page 2 while versions was open closes it and clears its state.
      router.openPage(page2.id);
      await waitFor(() => {
        expect(screen.queryByTestId('body-versions')).toBeNull();
        expect(location.pathname).toBe(`/w/${wsId}/wikis/${wiki.id}/${page2.id}`);
      });

      // Returning via Back to page 1 must NOT spontaneously reopen BodyVersions.
      await stepHistory('back');
      await tick();
      await waitFor(() => {
        expect(router.route).toEqual({
          kind: 'wiki',
          workspaceId: wsId,
          wikiId: wiki.id,
          pageId: page1.id,
        });
      });
      expect(screen.queryByTestId('body-versions')).toBeNull();
    } finally {
      view.unmount();
      stopRouter();
    }
  });

  it('preserves course unit and tab (units -> meetings -> exams) across Back/Forward', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const course = await made.backend.course.createCourse(wsId, {
      title: 'Algorithms',
      visibility: 'open',
    });
    const u1 = await made.backend.course.createUnit(course.id, { kind: 'unit', title: 'Sorting' });
    const u2 = await made.backend.course.createUnit(course.id, { kind: 'unit', title: 'Graphs' });
    await made.backend.course.patchUnit(course.id, u2.id, {
      body: text('BFS and DFS'),
      readAt: u2.updatedAt,
    });

    history.replaceState(null, '', `/w/${wsId}/courses/${course.id}/${u1.id}`);
    const router = new Router('');
    const stopRouter = router.listen();
    const view = render(CoursePage, { workspace: made.workspace, router });
    try {
      await screen.findByTestId('course-screen');
      router.openUnit(u2.id);
      await waitFor(() => {
        expect(screen.getByTestId('unit-body')).toHaveTextContent('BFS and DFS');
      });

      router.openCourseTab('meetings');
      await waitFor(() => {
        expect(screen.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');
      });
      router.openCourseTab('exams');
      await waitFor(() => {
        expect(screen.getByTestId('course-tab-exams')).toHaveAttribute('aria-selected', 'true');
      });

      await stepHistory('back');
      await waitFor(() => {
        expect(screen.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');
      });

      await stepHistory('back');
      await waitFor(() => {
        expect(screen.getByTestId('unit-body')).toHaveTextContent('BFS and DFS');
      });
      expect(router.route).toMatchObject({ kind: 'course', unitId: u2.id });

      await stepHistory('forward');
      await waitFor(() => {
        expect(screen.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');
      });
    } finally {
      view.unmount();
      stopRouter();
    }
  });

  it('resets and hides Course BodyVersions when switching from Units tab to Meetings tab and back (M13a/M13b)', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const course = await made.backend.course.createCourse(wsId, {
      title: 'Distributed Systems',
      visibility: 'open',
    });
    const u1 = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Consensus',
    });

    history.replaceState(null, '', `/w/${wsId}/courses/${course.id}/${u1.id}`);
    const router = new Router('');
    const stopRouter = router.listen();
    const view = render(CoursePage, { workspace: made.workspace, router });
    try {
      await waitFor(() => {
        expect(screen.getByTestId('unit-menu')).toBeInTheDocument();
      });
      await fireEvent.click(screen.getByTestId('unit-menu'));
      const versionsAction = await screen.findByRole('menuitem', { name: /version/iu });
      await fireEvent.click(versionsAction);
      expect(await screen.findByTestId('body-versions')).toBeInTheDocument();

      // Switching from Units to Meetings hides and resets BodyVersions.
      router.openCourseTab('meetings');
      await waitFor(() => {
        expect(screen.getByTestId('course-tab-meetings')).toHaveAttribute('aria-selected', 'true');
        expect(screen.queryByTestId('body-versions')).toBeNull();
      });

      // Returning to Units tab (via Back) must NOT resurrect BodyVersions.
      await stepHistory('back');
      await tick();
      await waitFor(() => {
        expect(router.route).toEqual({
          kind: 'course',
          workspaceId: wsId,
          courseId: course.id,
          unitId: u1.id,
        });
        expect(screen.getByTestId('unit-menu')).toBeInTheDocument();
      });
      expect(screen.queryByTestId('body-versions')).toBeNull();
    } finally {
      view.unmount();
      stopRouter();
    }
  });
});

describe('CardDialog focus restoration when closing from a subcard', () => {
  it('falls back focus to the root board card when the subcard is not rendered on the board and recovers focus on in-dialog card switch (M21)', async () => {
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe(): void {
          return undefined;
        }
        unobserve(): void {
          return undefined;
        }
        disconnect(): void {
          return undefined;
        }
      },
    );
    const { board } = await openFirstBoard();
    const boardView = board.orderedViews[0];
    const [parentCard, childCard] = board.cards;
    if (!parentCard || !childCard) throw new Error('expected at least 2 cards');

    // Only the root parent card is rendered in the board DOM (subcard is hidden/nested).
    const parentEl = document.createElement('button');
    parentEl.setAttribute('data-card', parentCard.id);
    parentEl.tabIndex = 0;
    document.body.append(parentEl);

    let activeCardId: string | undefined = parentCard.id;
    const view = render(CardDialog, {
      board,
      view: boardView,
      cardId: activeCardId,
      cardHref: (id: string) => `/card/${id}`,
      onClose: () => {
        activeCardId = undefined;
      },
    });
    try {
      const dialog = await screen.findByTestId('card-dialog');
      // Focus an inner control inside `{#key card}` that will be unmounted on card switch (M21).
      const innerControl = await screen.findByTestId('card-close');
      innerControl.focus();
      expect(document.activeElement).toBe(innerControl);

      // Navigate inside the open dialog to the subcard: focus recovers to the dialog instead of body.
      await view.rerender({ cardId: childCard.id });
      await tick();
      await waitFor(() => {
        expect(document.activeElement).toBe(dialog);
      });

      await view.rerender({ cardId: undefined });
      await waitFor(() => {
        expect(document.activeElement).toBe(parentEl);
      });
    } finally {
      view.unmount();
      parentEl.remove();
    }
  });
});
