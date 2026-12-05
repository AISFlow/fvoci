/**
 * Blue-team regression tests covering session/lock/route isolation of overlays,
 * cross-account state cleanup, OIDC navigation scheme validation, and editor
 * link mark schema invariants.
 */
import type { Editor } from '@tiptap/core';
import { TextSelection } from '@tiptap/pm/state';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '../../../src/app/App.svelte';
import * as backendModule from '../../../src/app/backend.ts';
import BoardViewHost from '../../../src/app/embedded/BoardViewHost.svelte';
import { forgetUnscoped } from '../../../src/app/last-workspace.ts';
import LazyView from '../../../src/app/LazyView.svelte';
import { Router } from '../../../src/app/router.svelte.ts';
import { signInWays } from '../../../src/app/sign-in-organizations.ts';
import TopBarTools from '../../../src/app/TopBarTools.svelte';
import WorkspaceSearch from '../../../src/app/WorkspaceSearch.svelte';
import WorkspaceShellHost from '../../../src/app/WorkspaceShellHost.svelte';
import { askToWriteToday, takeWriteToday } from '../../../src/app/write-today.ts';
import type { Administered } from '../../../src/app/administered.svelte.ts';
import { LazyChunk, staleBuild } from '$lib/chunk-reload.svelte.ts';
import { viewerChunk } from '$lib/components/file-viewer/chunk.svelte.ts';
import { viewing } from '$lib/components/file-viewer/viewing.svelte.ts';
import BodyEditor from '$lib/editor/BodyEditor.svelte';
import { validateDoc } from '$lib/editor/schema.ts';
import CommentComposer from '$lib/features/card/CommentComposer.svelte';
import { draftOf, keepDraft } from '$lib/features/card/comment-drafts.ts';
import NotificationBell from '$lib/features/notifications/NotificationBell.svelte';
import { NotificationInbox } from '$lib/state/notification-inbox.svelte.ts';
import ViewHeader from '$lib/features/view-header/ViewHeader.svelte';
import {
  viewExportActions,
  type ViewExportLoaders,
} from '$lib/features/view-header/view-export.ts';
import { keepsCopiesIn, noteCopyOut } from '$lib/state/copy-out.svelte.ts';
import { BackendError, isOwnSpace, type Account } from '$lib/state/backend.ts';
import { newDiary } from '$lib/state/diary.svelte.ts';
import { embeddedBoards } from '$lib/state/embedded-board.svelte.ts';
import { noteMembership, readerOf } from '$lib/state/memberships.svelte.ts';
import { referenceTitles } from '$lib/state/reference-titles.svelte.ts';
import type { LinkedBlock } from '$lib/state/references.ts';
import { chooseTimeZone, followsDeviceTimeZone } from '$lib/state/time-zone-sync.svelte.ts';
import { TodayHubStore } from '$lib/state/today-hub.svelte.ts';
import { UploadKept } from '$lib/state/transfers.svelte.ts';
import { isOpen } from '$lib/state/workspace-entry.ts';
import { safeOidcAuthorizationUrl } from '$lib/state/oidc.ts';

import { doc, paragraph, text } from '../../support/body-docs.ts';
import { loadTemplates, openFirstBoard, settle, setup, boardOpened } from '../../state/support.ts';

Range.prototype.getClientRects = function getClientRects() {
  return [] as unknown as DOMRectList;
};
Range.prototype.getBoundingClientRect = function getBoundingClientRect() {
  return new DOMRect();
};

beforeEach(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe = vi.fn();
      unobserve = vi.fn();
      disconnect = vi.fn();
    },
  );
  localStorage.clear();
  sessionStorage.clear();
  history.replaceState(null, '', '/');
  viewing.forget();
  forgetUnscoped();
});

afterEach(() => {
  cleanup();
  viewing.forget();
  forgetUnscoped();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('file viewer isolation across lock and route transitions', () => {
  it('does not reopen a file if viewing.forget() runs while viewerChunk.load() is pending', async () => {
    let resolveChunk: (loaded: boolean) => void = () => undefined;
    vi.spyOn(viewerChunk, 'load').mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          resolveChunk = resolve;
        }),
    );

    const opening = viewing.open(
      {
        name: 'secret.pdf',
        size: 16,
        read: () => Promise.resolve(new Blob(['%PDF-1.4'])),
      },
      () => null,
    );
    viewing.forget();
    resolveChunk(true);
    await opening;
    expect(viewing.file).toBeUndefined();
  });

  it('drops an open file in WorkspaceShellHost when the workspace locks or leaves the container', async () => {
    const { workspace, board } = await openFirstBoard(setup(await loadTemplates()));
    const wsId = workspace.info?.id ?? '';
    const viewId = board.orderedViews[0]?.id ?? '';
    const router = new Router('');
    router.go({ workspaceId: wsId, boardId: board.boardId, viewId }, { replace: true });

    const administered = {
      orgId: undefined,
      started: () => undefined,
      left: () => undefined,
    } as unknown as Administered;
    render(WorkspaceShellHost, {
      workspace,
      account: undefined,
      organizations: undefined,
      administered,
      router,
      initialSearch: '',
      openWorkspaces: workspace.workspaces
        .filter(isOpen)
        .map((one) => ({ ...one, href: router.href({ workspaceId: one.id }) })),
      refused: null,
      onClearRefusal: () => undefined,
      justLinked: false,
      linkedAsked: false,
      onOpenLinked: () => undefined,
      settingsOpen: false,
      signedIn: <T>(doing: () => Promise<T>) => doing(),
      onProvider: () => Promise.resolve(),
      onSignOut: () => undefined,
      onLeaveAccount: () => undefined,
    });

    vi.spyOn(viewerChunk, 'load').mockResolvedValue(true);
    await viewing.open(
      {
        name: 'personal-notes.pdf',
        size: 16,
        read: () => Promise.resolve(new Blob(['%PDF-1.4'])),
      },
      () => null,
    );
    expect(viewing.file?.name).toBe('personal-notes.pdf');

    // Navigating away from the board drops the open file immediately.
    flushSync(() => {
      router.go({ todayHub: true });
    });
    expect(viewing.file).toBeUndefined();

    // Opening on the board again and then hitting a password lock also drops the file.
    flushSync(() => {
      router.go({ workspaceId: wsId, boardId: board.boardId, viewId });
    });
    await viewing.open(
      {
        name: 'locked.pdf',
        size: 16,
        read: () => Promise.resolve(new Blob(['%PDF-1.4'])),
      },
      () => null,
    );
    expect(viewing.file?.name).toBe('locked.pdf');

    flushSync(() => {
      workspace.entered = 'password';
    });
    expect(viewing.file).toBeUndefined();

    // Captures active container scope before `await viewerChunk.load()` so switching containers
    // while the viewer chunk is still downloading never adopts the stale file into the new board.
    flushSync(() => {
      workspace.entered = 'ready';
      router.go({ workspaceId: wsId, boardId: board.boardId, viewId });
    });
    const otherBoard = await workspace.createBoard({ title: 'Second Board' });
    if (!otherBoard) throw new Error('failed to create second board');

    let resolveLateChunk: (loaded: boolean) => void = () => undefined;
    vi.spyOn(viewerChunk, 'load').mockImplementationOnce(
      () =>
        new Promise<boolean>((resolve) => {
          resolveLateChunk = resolve;
        }),
    );
    const pendingOpen = viewing.open(
      {
        name: 'board-a-only.pdf',
        size: 16,
        read: () => Promise.resolve(new Blob(['%PDF-1.4'])),
      },
      () => null,
    );
    router.go({ workspaceId: wsId, boardId: otherBoard.id });
    resolveLateChunk(true);
    expect(await pendingOpen).toBe(true);
    expect(viewing.file).toBeUndefined();
  });

  it('blocks viewing.open() when a shared link URL/token changes while viewerChunk.load() is pending', async () => {
    history.replaceState(null, '', '/shared/container-a?r=token-a');
    let resolveSharedChunk: (loaded: boolean) => void = () => undefined;
    vi.spyOn(viewerChunk, 'load').mockImplementationOnce(
      () =>
        new Promise<boolean>((resolve) => {
          resolveSharedChunk = resolve;
        }),
    );
    const pending = viewing.open(
      {
        name: 'shared-a.pdf',
        size: 16,
        read: () => Promise.resolve(new Blob(['%PDF-1.4'])),
      },
      () => null,
    );
    history.replaceState(null, '', '/shared/container-b?r=token-b');
    resolveSharedChunk(true);
    await pending;
    expect(viewing.file).toBeUndefined();
  });
});

describe('search and embedded card dialog isolation on workspace lock', () => {
  it('closes SearchDialog and purges diary hits when Personal Space locks', async () => {
    const { workspace } = await openFirstBoard(setup(await loadTemplates()));
    if (!workspace.info) throw new Error('missing workspace info');
    workspace.info = { ...workspace.info, kind: 'personal' };
    vi.spyOn(workspace.backend.search, 'enabled').mockResolvedValue(true);
    vi.spyOn(workspace.backend.search, 'find').mockResolvedValue([
      {
        kind: 'entry',
        id: '01930000-0000-7000-8000-000000000901',
        containerId: '01930000-0000-7000-8000-000000000902',
        containerKind: 'diary',
        containerTitle: 'Private Diary',
        title: '2026-11-30',
        snippet: [{ text: 'Strictly personal reflection', matched: false }],
      },
    ]);

    const router = new Router('');
    render(WorkspaceSearch, { workspace, router });
    const trigger = await screen.findByTestId('open-search');
    await fireEvent.click(trigger);

    const field = await screen.findByTestId('search-field', {}, { timeout: 5000 });
    await fireEvent.input(field, { target: { value: 'personal' } });
    expect(await screen.findByText(/Strictly personal reflection/)).toBeInTheDocument();

    flushSync(() => {
      workspace.entered = 'password';
      workspace.info = undefined;
    });

    await waitFor(() => {
      expect(screen.queryByTestId('search-dialog')).toBeNull();
    });
    expect(document.body.textContent).not.toContain('Strictly personal reflection');
  });

  it('closes an open embedded card dialog and releases its board when the workspace locks', async () => {
    const { workspace, board } = await openFirstBoard(setup(await loadTemplates()));
    const wsId = workspace.info?.id ?? '';
    const view = board.orderedViews[0];
    const card = board.realCards[0];
    if (!view || !card) throw new Error('missing seed view or card');

    const router = new Router('');
    router.go({ workspaceId: wsId, boardId: board.boardId, viewId: view.id }, { replace: true });

    let triggerOpenCard: ((boardId: string, v: typeof view, cardId: string) => void) | undefined;
    render(BoardViewHost, {
      workspace,
      router,
      loadEmbeddedView: () =>
        Promise.resolve({
          default: ((_anchor: unknown, props: { onOpenCard: typeof triggerOpenCard }) => {
            triggerOpenCard = props.onOpenCard;
            return {};
          }) as never,
        }),
    });

    const place = document.createElement('div');
    const unmountView = embeddedBoards(workspace).host?.mount(place, view.id);
    await settle();
    triggerOpenCard?.(board.boardId, view, card.id);
    expect(await screen.findByTestId('card-dialog', {}, { timeout: 5000 })).toBeInTheDocument();

    flushSync(() => {
      workspace.entered = 'password';
      workspace.info = undefined;
    });

    await waitFor(() => {
      expect(screen.queryByTestId('card-dialog')).toBeNull();
    });
    unmountView?.();
  });

  it('closes an open BoardViewPicker immediately when navigating to another container', async () => {
    const { workspace, board } = await openFirstBoard(setup(await loadTemplates()));
    const wsId = workspace.info?.id ?? '';
    const view = board.orderedViews[0];
    if (!view) throw new Error('missing seed view');
    const secondBoard = await workspace.createBoard({ title: 'Other Container' });
    if (!secondBoard) throw new Error('failed to create second board');

    const router = new Router('');
    router.go({ workspaceId: wsId, boardId: board.boardId, viewId: view.id }, { replace: true });
    render(BoardViewHost, { workspace, router });

    const choosing = embeddedBoards(workspace).host?.choose();
    expect(
      await screen.findByTestId('board-view-picker', {}, { timeout: 5000 }),
    ).toBeInTheDocument();

    flushSync(() => {
      router.go({ workspaceId: wsId, boardId: secondBoard.id });
    });

    expect(await choosing).toBeUndefined();
    await waitFor(() => {
      expect(screen.queryByTestId('board-view-picker')).toBeNull();
    });
  });
});

describe('cross-account state isolation and OIDC redirect validation', () => {
  it('clears comment drafts, copy-out flags, and write-today asks in forgetUnscoped and scopes drafts by user', async () => {
    keepDraft('user-a:card-1', 'User A secret draft');
    noteCopyOut('org-1', false, 'refused');
    askToWriteToday('diary-1', 1000);

    forgetUnscoped();

    expect(draftOf('user-a:card-1')).toBe('');
    expect(keepsCopiesIn('org-1')).toBe(false);
    expect(takeWriteToday('diary-1', 1001)).toBe(false);

    const { workspace } = await openFirstBoard(setup());
    const firstUserId = workspace.me?.id ?? 'user-1';
    const viewA = render(CommentComposer, {
      board: { workspace },
      card: { addComment: () => Promise.resolve(true) },
      draftKey: 'shared-card-id',
    });
    const fieldA = viewA.getByTestId('comment-field') as HTMLTextAreaElement;
    await fireEvent.input(fieldA, { target: { value: 'Draft from first user' } });
    expect(draftOf(`${firstUserId}:shared-card-id`)).toBe('Draft from first user');
    viewA.unmount();

    if (workspace.me)
      workspace.me = { ...workspace.me, id: '01930000-0000-7000-8000-000000000777' };
    const viewB = render(CommentComposer, {
      board: { workspace },
      card: { addComment: () => Promise.resolve(true) },
      draftKey: 'shared-card-id',
    });
    const fieldB = viewB.getByTestId('comment-field') as HTMLTextAreaElement;
    expect(fieldB.value).toBe('');
  });

  it('allows http(s) and same-origin OIDC redirect URLs while rejecting dangerous schemes', async () => {
    expect(safeOidcAuthorizationUrl('https://idp.example.com/authorize?state=1')).toBe(
      'https://idp.example.com/authorize?state=1',
    );
    expect(safeOidcAuthorizationUrl('http://127.0.0.1:8080/authorize')).toBe(
      'http://127.0.0.1:8080/authorize',
    );
    expect(safeOidcAuthorizationUrl('/api/v1/auth/oidc/mock')).toBe('/api/v1/auth/oidc/mock');

    expect(() => safeOidcAuthorizationUrl('javascript:alert(1)')).toThrow();
    expect(() => safeOidcAuthorizationUrl('  JaVaScRiPt:alert(1)  ')).toThrow();
    expect(() => safeOidcAuthorizationUrl('data:text/html,<script>alert(1)</script>')).toThrow();
    expect(() => safeOidcAuthorizationUrl('//evil.example.com/phish')).toThrow();
    expect(() => safeOidcAuthorizationUrl('/\\evil.example.com')).toThrow();

    const assign = vi.fn();
    vi.stubGlobal('location', { assign });
    try {
      const account = {
        startOidcCarryOver: () => Promise.resolve('javascript:alert(1)'),
      } as unknown as Account;
      const ways = signInWays(account, () => Promise.resolve(), '/');
      await expect(ways.onCarryOver('org-1')).rejects.toThrow(/OIDC/);
      expect(assign).not.toHaveBeenCalled();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('editor link mark parity with schema.ts', () => {
  function editorIn(container: HTMLElement): Editor {
    const root = container.querySelector<HTMLElement & { editor?: Editor }>('.ProseMirror');
    if (!root?.editor) throw new Error('no editor in the component');
    return root.editor;
  }

  it('refuses disallowed schemes on linkOnPaste and overlong auto-prefixed bare domains', () => {
    const { container } = render(BodyEditor, { doc: doc(paragraph(text('Download archive'))) });
    const editor = editorIn(container);

    // Select "Download" and paste an ftp:// URL: pasteHandler must not apply a schema-invalid link mark.
    editor.view.dispatch(
      editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 1, 9)),
    );
    const pasteEvent = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(pasteEvent, 'clipboardData', {
      value: {
        getData: (type: string) => (type === 'text/plain' ? 'ftp://files.example.com/a.zip' : ''),
        files: [],
        types: ['text/plain'],
      },
    });
    editor.view.dom.dispatchEvent(pasteEvent);
    expect(validateDoc(editor.getJSON())).toEqual([]);

    // Typing a 2045-character bare domain whose `https://` prefix exceeds 2048 characters must not autolink.
    const overlongHost = `${'a'.repeat(2041)}.com `;
    editor.commands.setContent(doc(paragraph(text('x'))));
    editor.commands.insertContent(overlongHost);
    expect(validateDoc(editor.getJSON())).toEqual([]);
  });
});

describe('workspace session access-loss wiring, reference-title epochs, and TodayHub diary refusal (M1, S1-S4)', () => {
  it('preserves running uploads and embedded boards on routine evictWorkspace, and tears them down on lock (M1, S4)', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace, board } = made;
    const wsId = workspace.info?.id ?? '';
    if (!workspace.info) throw new Error('missing workspace info');
    workspace.info = { ...workspace.info, kind: 'personal' };
    workspace.workspaces = workspace.workspaces.map((one) =>
      one.id === wsId ? { ...one, kind: 'personal' } : one,
    );

    const card = board.realCards[0];
    if (!card) throw new Error('missing seed card');

    let uploadSignal: AbortSignal | undefined;
    let rejectUpload: (error: unknown) => void = () => undefined;
    const uploading = workspace.transfers.upload({
      file: new File(['payload'], 'routine-admin.pdf'),
      send: ({ signal }) => {
        uploadSignal = signal;
        return new Promise<string>((_resolve, reject) => {
          rejectUpload = reject;
        });
      },
    });

    const held = embeddedBoards(workspace).hold(board.boardId);
    for (let i = 0; i < 20 && held.store.status !== 'ready'; i += 1) await settle();
    const titles = referenceTitles(workspace);
    expect(await titles.seen(card.id)).toBe(true);
    expect(titles.of(card.id)?.title).toBe(card.title);

    // M1: Routine admin cache invalidation must NOT abort uploads or drop live embedded boards.
    workspace.evictWorkspace(wsId);
    expect(workspace.entered).toBe('ready');
    expect(uploadSignal?.aborted).toBe(false);
    expect(workspace.transfers.list.map((one) => one.name)).toEqual(['routine-admin.pdf']);
    expect(held.store.isClosed()).toBe(false);
    expect(titles.of(card.id)?.title).toBe(card.title);

    // S4: Password lock (`ends()`) aborts the workspace's uploads, closes embedded boards, and purges titles.
    const ended = workspace.ends(new BackendError(401, { reason: 'password_sign_in_required' }));
    expect(ended).toBe(true);
    expect(workspace.entered).toBe('password');
    expect(uploadSignal?.aborted).toBe(true);
    expect(workspace.transfers.list).toEqual([]);
    expect(held.store.isClosed()).toBe(true);
    expect(embeddedBoards(workspace).boardIds).toEqual([]);

    const resolveSpy = vi.spyOn(workspace.backend.references, 'resolve');
    expect(titles.of(card.id)).toBeUndefined();
    await settle();
    expect(resolveSpy).toHaveBeenCalled();

    rejectUpload(new BackendError(0, { detail: 'aborted' }));
    await uploading.done;
  });

  it('discards in-flight ReferenceTitles reads that settle after evictWorkspace or close (S2)', async () => {
    const { workspace, board } = await openFirstBoard(setup(await loadTemplates()));
    const wsId = workspace.info?.id ?? '';
    const card = board.realCards[0];
    if (!card) throw new Error('missing seed card');

    const titles = referenceTitles(workspace);
    let resolveInFlight: (blocks: LinkedBlock[]) => void = () => undefined;
    const resolveSpy = vi.spyOn(workspace.backend.references, 'resolve').mockImplementationOnce(
      () =>
        new Promise<LinkedBlock[]>((resolve) => {
          resolveInFlight = resolve;
        }),
    );

    expect(titles.of(card.id)).toBeUndefined();
    await Promise.resolve();
    expect(resolveSpy).toHaveBeenCalledTimes(1);

    // Evict workspace before the in-flight resolve settles.
    titles.evictWorkspace(wsId);
    resolveInFlight([
      {
        id: card.id,
        kind: 'card',
        title: 'Stale Purged Secret',
        icon: '',
        containerId: board.boardId,
        containerKind: 'board',
      },
    ]);
    await settle();

    // Asking again must NOT return the stale purged title; it must issue a fresh resolve.
    resolveSpy.mockResolvedValueOnce([]);
    expect(titles.of(card.id)).toBeUndefined();
    await settle();
    expect(resolveSpy).toHaveBeenCalledTimes(2);

    // Same guarantee across `titles.close()`.
    const secondCard = board.realCards[1] ?? card;
    let resolveBeforeClose: (blocks: LinkedBlock[]) => void = () => undefined;
    resolveSpy.mockImplementationOnce(
      () =>
        new Promise<LinkedBlock[]>((resolve) => {
          resolveBeforeClose = resolve;
        }),
    );
    expect(titles.of(secondCard.id)).toBeUndefined();
    await Promise.resolve();
    expect(resolveSpy).toHaveBeenCalledTimes(3);

    titles.close();
    resolveBeforeClose([
      {
        id: secondCard.id,
        kind: 'card',
        title: 'Stale Closed Secret',
        icon: '',
        containerId: board.boardId,
        containerKind: 'board',
      },
    ]);
    await settle();

    resolveSpy.mockResolvedValueOnce([]);
    expect(titles.of(secondCard.id)).toBeUndefined();
    await settle();
    expect(resolveSpy).toHaveBeenCalledTimes(4);
  });

  it('prunes ReferenceTitles, EmbeddedBoards, and Transfers on pruneWorkspaces and pruneContainers, and cleans up on close (S3, S4)', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace, board } = made;
    const wsId = workspace.info?.id ?? '';
    const card = board.realCards[0];
    if (!card || !workspace.me) throw new Error('missing seed card or user');

    const held = embeddedBoards(workspace).hold(board.boardId);
    for (let i = 0; i < 20 && held.store.status !== 'ready'; i += 1) await settle();
    const titles = referenceTitles(workspace);
    expect(await titles.seen(card.id)).toBe(true);
    expect(titles.of(card.id)?.title).toBe(card.title);

    // Container disappearance during workspace re-entry (`pruneContainers` wiring) prunes EmbeddedBoards and ReferenceTitles.
    vi.spyOn(workspace.backend, 'boards').mockResolvedValueOnce([]);
    await workspace.enter(wsId, true);
    expect(held.store.isClosed()).toBe(true);
    expect(titles.of(card.id)).toBeNull();

    // Re-seed embedded board, title, upload, membership, and manual time-zone choice, then pruneWorkspaces.
    const heldAgain = embeddedBoards(workspace).hold(board.boardId);
    for (let i = 0; i < 20 && heldAgain.store.status !== 'ready'; i += 1) await settle();
    titles.evictWorkspace(wsId);
    expect(await titles.seen(card.id)).toBe(true);
    expect(titles.of(card.id)?.title).toBe(card.title);

    let prunedSignal: AbortSignal | undefined;
    let rejectPruned: (error: unknown) => void = () => undefined;
    const prunedUpload = workspace.transfers.upload({
      file: new File(['abc'], 'pruned.txt'),
      send: ({ signal }) => {
        prunedSignal = signal;
        return new Promise<string>((_resolve, reject) => {
          rejectPruned = reject;
        });
      },
    });

    workspace.workspaces = workspace.workspaces.map((one) =>
      one.id === wsId ? { ...one, ssoRequired: true, orgId: 'org-locked' } : one,
    );
    workspace.pruneWorkspaces();

    expect(prunedSignal?.aborted).toBe(true);
    expect(workspace.transfers.list).toEqual([]);
    expect(heldAgain.store.isClosed()).toBe(true);
    const resolveAfterPrune = vi
      .spyOn(workspace.backend.references, 'resolve')
      .mockResolvedValueOnce([]);
    expect(titles.of(card.id)).toBeUndefined();
    await settle();
    expect(resolveAfterPrune).toHaveBeenCalledTimes(1);
    rejectPruned(new BackendError(0, { detail: 'aborted' }));
    await prunedUpload.done;

    // `workspace.close()` clears transfers, ReferenceTitles, memberships, and time-zone-sync state.
    noteMembership(workspace, board.boardId, [
      { containerId: board.boardId, userId: workspace.me.id, role: 'editor', synthetic: false },
    ]);
    expect(readerOf(workspace).memberOf.has(board.boardId)).toBe(true);
    await chooseTimeZone(workspace, 'Europe/Oslo');
    expect(followsDeviceTimeZone(workspace)).toBe(false);

    let closedSignal: AbortSignal | undefined;
    let rejectClosed: (error: unknown) => void = () => undefined;
    const closedUpload = workspace.transfers.upload({
      file: new File(['xyz'], 'closing.txt'),
      send: ({ signal }) => {
        closedSignal = signal;
        return new Promise<string>((_resolve, reject) => {
          rejectClosed = reject;
        });
      },
    });

    workspace.close();
    expect(closedSignal?.aborted).toBe(true);
    expect(workspace.transfers.list).toEqual([]);
    expect(readerOf(workspace).memberOf.size).toBe(0);
    workspace.settings = { ...workspace.settings, timeZone: 'auto' };
    expect(followsDeviceTimeZone(workspace)).toBe(true);
    rejectClosed(new BackendError(0, { detail: 'aborted' }));
    await closedUpload.done;
  });

  it('clears cached TodayHubStore diaries on 401/403 access refusal while keeping them on transient 500 (S1)', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace } = made;
    const own = workspace.workspaces.find(isOwnSpace);
    if (!own || !workspace.backend.diary)
      throw new Error('missing personal space or diary backend');

    await workspace.enter(own.id);
    const createdDiary = await newDiary(workspace, 'Morning Pages');
    if (!createdDiary) throw new Error('failed to create diary');
    // Switch to shared workspace so TodayHubStore reads diaries via `diary.diaries(own.id)`.
    const shared = workspace.workspaces.find((ws) => !isOwnSpace(ws));
    if (shared) await workspace.enter(shared.id);

    const hub = new TodayHubStore(workspace);
    await hub.load();
    expect(hub.diaries.map((d) => d.title)).toEqual(['Morning Pages']);

    // Transient 500 preserves previously loaded diaries.
    vi.spyOn(workspace.backend.diary, 'diaries').mockRejectedValueOnce(new BackendError(500));
    await hub.load();
    expect(hub.diaries.map((d) => d.title)).toEqual(['Morning Pages']);

    // 401 `password_sign_in_required` clears diaries immediately and marks Personal Space locked.
    vi.spyOn(workspace.backend.diary, 'diaries').mockRejectedValueOnce(
      new BackendError(401, { reason: 'password_sign_in_required' }),
    );
    await hub.load();
    expect(hub.diaries).toEqual([]);
    expect(workspace.workspaces.find((ws) => ws.id === own.id)?.passwordRequired).toBe(true);
    hub.close();
  });

  it('runs forgetUnscoped() and viewing.forget() when App transitions to signedOut on 401 (S4)', async () => {
    const made = setup();
    vi.spyOn(made.backend, 'me').mockRejectedValue(
      new BackendError(401, { reason: 'unauthenticated' }),
    );
    vi.spyOn(backendModule, 'startBackend').mockResolvedValue({
      backend: made.backend,
      account: {
        loginOptions: () =>
          Promise.resolve({
            registrationOpen: true,
            mailEnabled: false,
            emailVerification: false,
            organizationRequired: false,
          }),
        legalLinks: () => Promise.resolve({}),
      } as unknown as Account,
      hangul: () => Promise.resolve(true),
    });

    vi.spyOn(viewerChunk, 'load').mockResolvedValue(true);
    await viewing.open(
      {
        name: 'session-file.pdf',
        size: 16,
        read: () => Promise.resolve(new Blob(['%PDF-1.4'])),
      },
      () => null,
    );
    keepDraft('user-1:card-9', 'Confidential draft');
    noteCopyOut('org-9', false, 'refused');
    askToWriteToday('diary-9', Date.now());

    render(App, { router: new Router('') });

    await waitFor(() => {
      expect(draftOf('user-1:card-9')).toBe('');
      expect(viewing.file).toBeUndefined();
    });
    expect(keepsCopiesIn('org-9')).toBe(false);
    expect(takeWriteToday('diary-9', Date.now())).toBe(false);
  });
});

describe('PR #162 R2 probes P1-P9 and N4 lock/entry/prune mutation coverage', () => {
  it('P1 & n3: preserves template board and course titles across resync/pruneContainers and deduplicates prune evictions', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace, backend, world, board } = made;
    const wsId = workspace.info?.id ?? '';

    const templateBoard = await workspace.createTemplateFromBoard(board.boardId);
    if (!templateBoard) throw new Error('failed to create template board');
    const templateCards = await backend.cards(templateBoard.id);
    const templateCard = templateCards[0];
    if (!templateCard) throw new Error('missing template card');

    const sourceCourse = await backend.course.createCourse(wsId, {
      title: 'Source Course',
      visibility: 'private',
    });
    await backend.course.createUnit(sourceCourse.id, {
      kind: 'unit',
      title: 'Template Lesson',
    });
    const templateCourse = await workspace.createTemplateFromBoard(sourceCourse.id);
    if (!templateCourse) throw new Error('failed to create template course');
    const templateUnits = await backend.course.units(templateCourse.id);
    const templateUnit = templateUnits[0];
    if (!templateUnit) throw new Error('missing template unit');

    const titles = referenceTitles(workspace);
    expect(await titles.seen(templateCard.id)).toBe(true);
    expect(await titles.seen(templateUnit.id)).toBe(true);
    expect(titles.of(templateCard.id)?.title).toBe(templateCard.title);
    expect(titles.of(templateUnit.id)?.title).toBe('Template Lesson');
    await settle();

    // `resync` refreshes the sidebar (`containers` excludes templates) and calls `pruneContainers`.
    world.tellUsers([backend.userId], { kind: 'resync' });
    for (let i = 0; i < 6; i += 1) {
      await settle();
      expect(titles.of(templateCard.id)?.title).toBe(templateCard.title);
      expect(titles.of(templateUnit.id)?.title).toBe('Template Lesson');
    }

    // n3: Multiple cached entries on one removed container trigger `evictContainer` once, not per entry.
    const cards = board.realCards.slice(0, 2);
    for (const c of cards) expect(await titles.seen(c.id)).toBe(true);
    const evictContainerSpy = vi.spyOn(titles, 'evictContainer');
    titles.pruneContainers(wsId, new Set());
    expect(evictContainerSpy).toHaveBeenCalledTimes(workspace.containers.length);
  });

  it('P2: 403/404 in refreshWorkspaceSidebar tears down uploads, embedded boards, and titles after switching workspaces (N2)', async () => {
    for (const status of [403, 404] as const) {
      const made = await openFirstBoard(setup(await loadTemplates()));
      const { workspace, backend, world, board } = made;
      const wsAInfo = workspace.info;
      const cardA = board.realCards[0];
      if (!wsAInfo || !cardA) throw new Error('missing seed workspace or card');

      const wsB = workspace.workspaces.find((w) => w.id !== wsAInfo.id && isOpen(w));
      if (!wsB) throw new Error('missing second open workspace');

      let signalA: AbortSignal | undefined;
      let rejectUploadA: (err: unknown) => void = () => undefined;
      const uploadA = workspace.transfers.upload({
        file: new File(['secret'], `refused-${status}.pdf`),
        send: ({ signal }) => {
          signalA = signal;
          return new Promise<string>((_res, rej) => {
            rejectUploadA = rej;
          });
        },
      });
      const heldA = embeddedBoards(workspace).hold(board.boardId);
      for (let i = 0; i < 15 && heldA.store.status !== 'ready'; i += 1) await settle();
      const titles = referenceTitles(workspace);
      expect(await titles.seen(cardA.id)).toBe(true);

      let rejectBoardsA: (err: unknown) => void = () => undefined;
      vi.spyOn(workspace.backend, 'boards').mockImplementationOnce(
        () =>
          new Promise((_res, rej) => {
            rejectBoardsA = rej;
          }),
      );
      world.tellUsers([backend.userId], { kind: 'resync' });
      await Promise.resolve();

      // Switch to wsB before wsA's sidebar refresh fails.
      await workspace.enter(wsB.id);
      let signalB: AbortSignal | undefined;
      let rejectUploadB: (err: unknown) => void = () => undefined;
      const uploadB = workspace.transfers.upload({
        file: new File(['keep'], 'active-ws-b.pdf'),
        send: ({ signal }) => {
          signalB = signal;
          return new Promise<string>((_res, rej) => {
            rejectUploadB = rej;
          });
        },
      });

      rejectBoardsA(new BackendError(status));
      await settle();

      expect(signalA?.aborted).toBe(true);
      rejectUploadA(new UploadKept(new Error('attached before 403')));
      await uploadA.done;
      expect(workspace.transfers.list.map((t) => t.name)).toEqual(['active-ws-b.pdf']);
      expect(heldA.store.isClosed()).toBe(true);
      expect(signalB?.aborted).toBe(false);
      expect(workspace.entered).toBe('ready');

      // Verify wsA's title was actually purged from `#known` (`${wsA.id}/${cardA.id}`).
      const savedInfo = workspace.info;
      const resolveSpy = vi
        .spyOn(workspace.backend.references, 'resolve')
        .mockResolvedValueOnce([]);
      workspace.info = wsAInfo;
      expect(titles.of(cardA.id)).toBeUndefined();
      workspace.info = savedInfo;
      await settle();
      expect(resolveSpy).toHaveBeenCalled();

      rejectUploadB(new BackendError(0, { detail: 'cleanup' }));
      await uploadB.done;
    }
  });

  it('P3, P4, P5 & m31/m34/m36: blocks stale in-flight ReferenceTitles responses across pruneContainers, pruneWorkspaces, evictContainer, evictWorkspace, and fresh close()', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace, board } = made;
    const wsA = workspace.info;
    if (!wsA) throw new Error('missing workspace');

    const droppedBoard = await workspace.createBoard({ title: 'Dropped Board' });
    if (!droppedBoard) throw new Error('failed to create dropped board');
    const titles = referenceTitles(workspace);

    // P3: In-flight `of`, `to`, and `search` for a dropped container that has no `#known` entries yet.
    const staleLinked: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c301',
      kind: 'card',
      title: 'Stale Pruned Container',
      icon: '',
      containerId: droppedBoard.id,
      containerKind: 'board',
    };
    const staleToLinked: LinkedBlock = {
      ...staleLinked,
      id: '01930000-0000-7000-8000-00000000c302',
    };
    const staleSearchLinked: LinkedBlock = {
      ...staleLinked,
      id: '01930000-0000-7000-8000-00000000c303',
    };

    let answerResolveP3: (blocks: LinkedBlock[]) => void = () => undefined;
    let answerToP3: (blocks: LinkedBlock[]) => void = () => undefined;
    let answerSearchP3: (blocks: LinkedBlock[]) => void = () => undefined;
    vi.spyOn(workspace.backend.references, 'resolve').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerResolveP3 = resolve;
        }),
    );
    vi.spyOn(workspace.backend.references, 'to').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerToP3 = resolve;
        }),
    );
    vi.spyOn(workspace.backend.references, 'search').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerSearchP3 = resolve;
        }),
    );

    expect(titles.of(staleLinked.id)).toBeUndefined();
    const toP3 = titles.to('01930000-0000-7000-8000-00000000beef');
    const searchP3 = titles.search('pruned');
    await new Promise((resolve) => setTimeout(resolve, 170));

    titles.pruneContainers(wsA.id, new Set([board.boardId]));
    answerResolveP3([staleLinked]);
    answerToP3([staleToLinked]);
    answerSearchP3([staleSearchLinked]);
    await Promise.all([toP3, searchP3]);
    await settle();

    expect(titles.of(staleLinked.id)).toBeNull();
    expect(titles.of(staleToLinked.id)).toBeNull();
    expect(titles.of(staleSearchLinked.id)).toBeNull();

    // m36: Direct `evictContainer` blocks in-flight `to()` on that container.
    const evictedToBlock: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c304',
      kind: 'card',
      title: 'Stale Evicted Container',
      icon: '',
      containerId: board.boardId,
      containerKind: 'board',
    };
    let answerToM36: (blocks: LinkedBlock[]) => void = () => undefined;
    vi.spyOn(workspace.backend.references, 'to').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerToM36 = resolve;
        }),
    );
    const pendingM36 = titles.to('01930000-0000-7000-8000-00000000bee2');
    titles.evictContainer(board.boardId);
    answerToM36([evictedToBlock]);
    await pendingM36;
    expect(titles.of(evictedToBlock.id)).toBeNull();

    // P5 & m31: Debounced `search()` across `evictWorkspace` asks after eviction and holds fresh answer (P5),
    // while an already in-flight `to()` started before `evictWorkspace` is discarded by `#set` (m31).
    let answerToM31: (blocks: LinkedBlock[]) => void = () => undefined;
    vi.spyOn(workspace.backend.references, 'to').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerToM31 = resolve;
        }),
    );
    const staleM31: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c305',
      kind: 'card',
      title: 'Stale Before Evict',
      icon: '',
      containerId: board.boardId,
      containerKind: 'board',
    };
    const freshP5: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c306',
      kind: 'card',
      title: 'Fresh Post-Evict',
      icon: '',
      containerId: board.boardId,
      containerKind: 'board',
    };
    vi.spyOn(workspace.backend.references, 'search').mockResolvedValueOnce([freshP5]);
    const inFlightM31 = titles.to('01930000-0000-7000-8000-00000000bee3');
    const debouncedP5 = titles.search('fresh');
    titles.evictWorkspace(wsA.id);
    answerToM31([staleM31]);
    await inFlightM31;
    await debouncedP5;

    expect(titles.of(freshP5.id)?.title).toBe('Fresh Post-Evict');
    vi.spyOn(workspace.backend.references, 'resolve').mockResolvedValueOnce([]);
    expect(titles.of(staleM31.id)).toBeUndefined();
    await settle();

    // P4: `to()` and `search()` in flight for a workspace with NO keys in `#known`, left and pruned.
    titles.evictWorkspace(wsA.id);
    let answerToP4: (blocks: LinkedBlock[]) => void = () => undefined;
    let answerSearchP4: (blocks: LinkedBlock[]) => void = () => undefined;
    vi.spyOn(workspace.backend.references, 'to').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerToP4 = resolve;
        }),
    );
    vi.spyOn(workspace.backend.references, 'search').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerSearchP4 = resolve;
        }),
    );
    const inFlightToP4 = titles.to('01930000-0000-7000-8000-00000000bee4');
    const inFlightSearchP4 = titles.search('locked');
    await new Promise((resolve) => setTimeout(resolve, 170));

    const wsB = workspace.workspaces.find((w) => w.id !== wsA.id && isOpen(w));
    if (wsB) {
      await workspace.enter(wsB.id);
      const wsBReadSpy = vi
        .spyOn(workspace.backend.references, 'resolve')
        .mockResolvedValueOnce([]);
      titles.of('01930000-0000-7000-8000-00000000b0b0');
      await settle();
      wsBReadSpy.mockRestore();
    }
    workspace.workspaces = workspace.workspaces.map((w) =>
      w.id === wsA.id ? { ...w, passwordRequired: true } : w,
    );
    workspace.pruneWorkspaces();

    const staleP4A: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c401',
      kind: 'card',
      title: 'Stale Locked Workspace A',
      icon: '',
      containerId: board.boardId,
      containerKind: 'board',
    };
    const staleP4B: LinkedBlock = { ...staleP4A, id: '01930000-0000-7000-8000-00000000c402' };
    answerToP4([staleP4A]);
    answerSearchP4([staleP4B]);
    await Promise.all([inFlightToP4, inFlightSearchP4]);

    workspace.info = wsA;
    const checkP4Spy = vi.spyOn(workspace.backend.references, 'resolve').mockResolvedValue([]);
    expect(titles.of(staleP4A.id)).toBeUndefined();
    expect(titles.of(staleP4B.id)).toBeUndefined();
    await settle();
    expect(checkP4Spy).toHaveBeenCalled();

    // m34: `close()` on a brand-new Workspace (where `workspaceEpoch` was never bumped) invalidates in-flight `to()` and `of()`.
    const freshSetup = await openFirstBoard(setup(await loadTemplates()));
    const freshTitles = referenceTitles(freshSetup.workspace);
    let answerFreshClose: (blocks: LinkedBlock[]) => void = () => undefined;
    vi.spyOn(freshSetup.workspace.backend.references, 'to').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerFreshClose = resolve;
        }),
    );
    const staleCloseBlock: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c409',
      kind: 'card',
      title: 'Stale Across Fresh Close',
      icon: '',
      containerId: freshSetup.board.boardId,
      containerKind: 'board',
    };
    const pendingClose = freshTitles.to('01930000-0000-7000-8000-00000000bee9');
    freshTitles.close();
    answerFreshClose([staleCloseBlock]);
    await pendingClose;
    vi.spyOn(freshSetup.workspace.backend.references, 'resolve').mockResolvedValueOnce([]);
    expect(freshTitles.of(staleCloseBlock.id)).toBeUndefined();
    await settle();
  });

  it('P6 (n1): purges dismissed uploads still in #running on pruneWorkspaces so UploadKept cannot resurrect them', async () => {
    const { workspace } = await openFirstBoard(setup(await loadTemplates()));
    const wsId = workspace.info?.id ?? '';

    let rejectSend: (error: unknown) => void = () => undefined;
    const { id, done } = workspace.transfers.upload({
      file: new File(['confidential'], 'dismissed-personal.pdf'),
      send: () =>
        new Promise<string>((_resolve, reject) => {
          rejectSend = reject;
        }),
    });

    // Dismissing removes from `transfers.list`, leaving the aborted upload in `#running` until `send` settles.
    workspace.transfers.dismiss(id);
    expect(workspace.transfers.list).toEqual([]);

    workspace.workspaces = workspace.workspaces.map((one) =>
      one.id === wsId ? { ...one, passwordRequired: true } : one,
    );
    workspace.pruneWorkspaces();

    rejectSend(new UploadKept(new Error('already attached')));
    await done;
    expect(workspace.transfers.list).toEqual([]);
    expect(workspace.transfers.said).toEqual([]);
  });

  it('P7, P8, P9 & m41 (n2a/b/c): TodayHubStore ignores late 401 after close, keeps cache on 404/429, refuses on 403, and hides diaries immediately on external lock', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace } = made;
    const own = workspace.workspaces.find(isOwnSpace);
    const shared = workspace.workspaces.find((ws) => !isOwnSpace(ws));
    if (!own || !shared || !workspace.backend.diary) {
      throw new Error('missing personal/shared workspace or diary backend');
    }

    await workspace.enter(own.id);
    const diary = await newDiary(workspace, 'Secret Journal');
    if (!diary) throw new Error('failed to create diary');
    await workspace.enter(shared.id);

    // P7: Late 401 after `hub.close()` must NOT call `workspace.ends()` or sign out.
    const closedHub = new TodayHubStore(workspace);
    let rejectLateDiaries: (err: unknown) => void = () => undefined;
    vi.spyOn(workspace.backend.diary, 'diaries').mockImplementationOnce(
      () =>
        new Promise((_res, rej) => {
          rejectLateDiaries = rej;
        }),
    );
    const pendingLoad = closedHub.load();
    closedHub.close();
    rejectLateDiaries(new BackendError(401, { reason: 'unauthenticated' }));
    await pendingLoad;
    expect(workspace.status).toBe('ready');
    expect(workspace.workspaces.find((ws) => ws.id === own.id)?.passwordRequired).not.toBe(true);

    // P8: 404 (deleted volume's runs) and 429 preserve cached diaries; 403 clears them.
    const hub = new TodayHubStore(workspace);
    await hub.load();
    expect(hub.diaries.map((d) => d.title)).toEqual(['Secret Journal']);

    vi.spyOn(workspace.backend.diary, 'runs').mockRejectedValueOnce(new BackendError(404));
    await hub.load();
    expect(hub.diaries.map((d) => d.title)).toEqual(['Secret Journal']);

    vi.spyOn(workspace.backend.diary, 'diaries').mockRejectedValueOnce(new BackendError(429));
    await hub.load();
    expect(hub.diaries.map((d) => d.title)).toEqual(['Secret Journal']);

    vi.spyOn(workspace.backend.diary, 'diaries').mockRejectedValueOnce(new BackendError(403));
    await hub.load();
    expect(hub.diaries).toEqual([]);

    // Re-load, then P9: another request discovers Personal Space password lock -> `hub.diaries` is `[]` immediately without `hub.load()`.
    await hub.load();
    expect(hub.diaries.map((d) => d.title)).toEqual(['Secret Journal']);
    workspace.ends(new BackendError(401, { reason: 'password_sign_in_required' }));
    expect(hub.diaries).toEqual([]);

    // m41: Loading while Personal Space is locked keeps diaries empty and resets `#diariesRead`.
    await hub.load();
    expect(hub.diaries).toEqual([]);
    hub.close();
  });

  it('N4: pins dropPersonal from shared screen, dropOrg from another workspace, routine evictOrg, evictContainer, live load() clear, and missing/sso/password entry & revalidation', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace } = made;
    const own = workspace.workspaces.find(isOwnSpace);
    const shared = workspace.workspaces.find((ws) => !isOwnSpace(ws));
    if (!own || !shared) throw new Error('missing own or shared workspace');

    // 1. Seed Personal Space (`own`) with a board, upload, held embedded board, and reference title,
    //    then switch to `shared` and trigger a personal password lock (ONLY `dropPersonal` acts!).
    await workspace.enter(own.id);
    const ownBoardMeta =
      workspace.containers.find((c) => c.kind === 'board') ??
      (await workspace.createBoard({ title: 'Personal Board' }));
    if (!ownBoardMeta) throw new Error('missing personal board');
    const ownBoard = await boardOpened(workspace, ownBoardMeta.id);
    const ownCard =
      ownBoard.realCards[0] ??
      (await workspace.backend.createCard(ownBoard.boardId, { title: 'Own Card' }));
    const titles = referenceTitles(workspace);
    expect(await titles.seen(ownCard.id)).toBe(true);
    const heldOwn = embeddedBoards(workspace).hold(ownBoard.boardId);
    let ownSignal: AbortSignal | undefined;
    let rejectOwnUpload: (err: unknown) => void = () => undefined;
    const ownUpload = workspace.transfers.upload({
      file: new File(['own'], 'own-secret.pdf'),
      send: ({ signal }) => {
        ownSignal = signal;
        return new Promise<string>((_res, rej) => {
          rejectOwnUpload = rej;
        });
      },
    });

    await workspace.enter(shared.id);
    expect(workspace.info?.id).toBe(shared.id);
    workspace.ends(new BackendError(401, { reason: 'password_sign_in_required' }));

    expect(ownSignal?.aborted).toBe(true);
    expect(heldOwn.store.isClosed()).toBe(true);
    const savedSharedInfo = workspace.info;
    const ownResolveSpy = vi
      .spyOn(workspace.backend.references, 'resolve')
      .mockResolvedValueOnce([]);
    workspace.info = own;
    expect(titles.of(ownCard.id)).toBeUndefined();
    await settle();
    workspace.info = savedSharedInfo;
    ownResolveSpy.mockRestore();
    rejectOwnUpload(new BackendError(0, { detail: 'aborted' }));
    await ownUpload.done;

    // 2. Tag `shared` with `orgId: 'org-alpha'`; verify routine `evictOrg` preserves live state (m21b),
    //    then switch away and trigger `sso_required` for `'org-alpha'` (ONLY `dropOrg` acts!).
    workspace.workspaces = workspace.workspaces.map((ws) => {
      if (ws.id === shared.id) return { ...ws, orgId: 'org-alpha' };
      if (ws.id === own.id) return { ...ws, passwordRequired: false };
      return ws;
    });
    if (workspace.info?.id === shared.id) {
      workspace.info = { ...workspace.info, orgId: 'org-alpha' };
    }
    const sharedBoardMeta =
      workspace.containers.find((c) => c.kind === 'board') ??
      (await workspace.createBoard({ title: 'Org Board' }));
    if (!sharedBoardMeta) throw new Error('missing org board');
    const sharedBoard = await boardOpened(workspace, sharedBoardMeta.id);
    const sharedCard =
      sharedBoard.realCards[0] ??
      (await workspace.backend.createCard(sharedBoard.boardId, { title: 'Org Card' }));
    expect(await titles.seen(sharedCard.id)).toBe(true);
    const heldOrg = embeddedBoards(workspace).hold(sharedBoard.boardId);
    let orgSignal: AbortSignal | undefined;
    let rejectOrgUpload: (err: unknown) => void = () => undefined;
    const orgUpload = workspace.transfers.upload({
      file: new File(['org'], 'org-doc.pdf'),
      send: ({ signal }) => {
        orgSignal = signal;
        return new Promise<string>((_res, rej) => {
          rejectOrgUpload = rej;
        });
      },
    });

    workspace.evictOrg('org-alpha');
    expect(orgSignal?.aborted).toBe(false);
    expect(heldOrg.store.isClosed()).toBe(false);
    expect(titles.of(sharedCard.id)?.title).toBe(sharedCard.title);

    // m11: `workspace.evictContainer` closes held embedded board and marks title `null`.
    const extraBoard = await workspace.createBoard({ title: 'Temp Container' });
    if (!extraBoard) throw new Error('missing extra board');
    const extraCard = await workspace.backend.createCard(extraBoard.id, { title: 'Temp Card' });
    expect(await titles.seen(extraCard.id)).toBe(true);
    const heldExtra = embeddedBoards(workspace).hold(extraBoard.id);
    workspace.evictContainer(extraBoard.id);
    expect(heldExtra.store.isClosed()).toBe(true);
    expect(titles.of(extraCard.id)).toBeNull();

    // Switch to `own` and trigger SSO lock for `'org-alpha'` (`dropOrg`).
    await workspace.enter(own.id);
    workspace.ends(new BackendError(401, { reason: 'sso_required', orgId: 'org-alpha' }));
    expect(orgSignal?.aborted).toBe(true);
    expect(heldOrg.store.isClosed()).toBe(true);
    const orgResolveSpy = vi
      .spyOn(workspace.backend.references, 'resolve')
      .mockResolvedValueOnce([]);
    workspace.info = { ...shared, orgId: 'org-alpha' };
    expect(titles.of(sharedCard.id)).toBeUndefined();
    await settle();
    workspace.info = own;
    orgResolveSpy.mockRestore();
    titles.evictWorkspace(shared.id);
    rejectOrgUpload(new BackendError(0, { detail: 'aborted' }));
    await orgUpload.done;

    // 3. `dropMissingWorkspace` when entering an ID absent from `workspace.workspaces` (m20/m20v),
    //    and `evictForEntered` on `missing` / `password` / `sso` during fresh & cached `enter()`.
    workspace.workspaces = workspace.workspaces.map((ws) =>
      ws.id === shared.id ? { ...ws, ssoRequired: false, orgId: 'org-alpha' } : ws,
    );
    await workspace.enter(shared.id);
    expect(await titles.seen(sharedCard.id)).toBe(true);
    const heldBeforeMissing = embeddedBoards(workspace).hold(sharedBoard.boardId);
    // Cached snapshot is remembered on leaving `shared`; re-entering `shared` runs `enterCachedWorkspace`,
    // where a 403/401 refusal exercises `evictForEntered`.
    await workspace.enter(own.id);
    vi.spyOn(workspace.backend, 'boards').mockRejectedValueOnce(
      new BackendError(401, { reason: 'sso_required', orgId: 'org-alpha' }),
    );
    await workspace.enter(shared.id);
    expect(workspace.entered).toBe('sso');
    expect(heldBeforeMissing.store.isClosed()).toBe(true);

    // Entering an ID removed from `workspace.workspaces` while coming from another workspace
    // so `leave(..., true)` does not tear down `own`, isolating `caches.dropMissingWorkspace` (m20/m20v).
    await workspace.enter(own.id);
    const heldOwn2 = embeddedBoards(workspace).hold(ownBoard.boardId);
    workspace.workspaces = workspace.workspaces.map((ws) =>
      ws.id === shared.id ? { ...ws, ssoRequired: false } : ws,
    );
    await workspace.enter(shared.id);
    expect(heldOwn2.store.isClosed()).toBe(false);
    workspace.workspaces = workspace.workspaces.filter((ws) => ws.id !== own.id);
    await workspace.enter(own.id);
    expect(workspace.entered).toBe('missing');
    expect(heldOwn2.store.isClosed()).toBe(true);

    // 4. Calling `workspace.load()` again on a live `Workspace` clears embedded boards & closes ReferenceTitles (m04/m05/m22).
    await workspace.load();
    const afterLoadBoard = workspace.containers.find((c) => c.kind === 'board');
    if (!afterLoadBoard) throw new Error('missing board after reload');
    const heldLive = embeddedBoards(workspace).hold(afterLoadBoard.id);
    const liveBoard = await boardOpened(workspace, afterLoadBoard.id);
    const liveCard = liveBoard.realCards[0];
    if (liveCard) expect(await titles.seen(liveCard.id)).toBe(true);

    await workspace.load();
    expect(heldLive.store.isClosed()).toBe(true);
    if (liveCard) {
      const checkReloadSpy = vi
        .spyOn(workspace.backend.references, 'resolve')
        .mockResolvedValueOnce([]);
      expect(titles.of(liveCard.id)).toBeUndefined();
      await settle();
      expect(checkReloadSpy).toHaveBeenCalledTimes(1);
    }
  });

  it('PR #164 R1: pins #stampedWorkspaces while loading, close() #latest reset, and A -> locked -> A viewer scope turn', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace, board } = made;
    const wsA = workspace.info;
    if (!wsA) throw new Error('missing workspace A');

    // 1. SF5: Start `to()` while `workspace.entered !== 'ready'` so `#allowedContainers` is empty
    // and only `#stampedWorkspaces` tracks `wsA`; switch to `wsB`, read in `wsB`, and prune `wsA`.
    const titles = referenceTitles(workspace);
    titles.evictWorkspace(wsA.id);
    workspace.entered = 'loading';
    let answerLoadingTo: (blocks: LinkedBlock[]) => void = () => undefined;
    vi.spyOn(workspace.backend.references, 'to').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answerLoadingTo = resolve;
        }),
    );
    const loadingTo = titles.to('01930000-0000-7000-8000-00000000c501');

    const wsB = workspace.workspaces.find((w) => w.id !== wsA.id && isOpen(w));
    if (wsB) {
      await workspace.enter(wsB.id);
      const wsBReadSpy = vi
        .spyOn(workspace.backend.references, 'resolve')
        .mockResolvedValueOnce([]);
      titles.of('01930000-0000-7000-8000-00000000b1b1');
      await settle();
      wsBReadSpy.mockRestore();
    }
    workspace.workspaces = workspace.workspaces.map((w) =>
      w.id === wsA.id ? { ...w, passwordRequired: true } : w,
    );
    workspace.pruneWorkspaces();

    const staleLoadingHit: LinkedBlock = {
      id: '01930000-0000-7000-8000-00000000c502',
      kind: 'card',
      title: 'Stale While Loading',
      icon: '',
      containerId: board.boardId,
      containerKind: 'board',
    };
    answerLoadingTo([staleLoadingHit]);
    await loadingTo;

    workspace.info = wsA;
    workspace.entered = 'ready';
    const checkStampedSpy = vi
      .spyOn(workspace.backend.references, 'resolve')
      .mockResolvedValueOnce([]);
    expect(titles.of(staleLoadingHit.id)).toBeUndefined();
    await settle();
    expect(checkStampedSpy).toHaveBeenCalledTimes(1);

    // 2. SF5: Chaining `search()` across `close()` returns `[]` instead of pre-close `#latest`.
    const priorHit: LinkedBlock = {
      ...staleLoadingHit,
      id: '01930000-0000-7000-8000-00000000c503',
    };
    vi.spyOn(workspace.backend.references, 'search').mockResolvedValueOnce([priorHit]);
    expect(await titles.search('prior')).toEqual([priorHit]);

    const superseded = titles.search('superseded');
    titles.close();
    expect(await superseded).toEqual([]);

    // 3. Nit 6: `viewing.open()` returns `true` when scope is locked (`''`), and `A -> '' -> A`
    // while `viewerChunk.load()` is pending cancels the pre-lock open via `#turn`.
    let resolveRoundTrip: (ok: boolean) => void = () => undefined;
    const roundTripSpy = vi.spyOn(viewerChunk, 'load').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveRoundTrip = resolve;
        }),
    );
    const dummyFile2 = {
      name: 'roundtrip.pdf',
      size: 32,
      read: () => Promise.resolve(new Blob(['pdf'])),
    };
    const router = new Router('');
    router.go({ workspaceId: wsA.id, boardId: board.boardId }, { replace: true });
    const administered = {
      orgId: undefined,
      started: () => undefined,
      left: () => undefined,
    } as unknown as Administered;
    render(WorkspaceShellHost, {
      workspace,
      account: undefined,
      organizations: undefined,
      administered,
      router,
      initialSearch: '',
      openWorkspaces: [],
      refused: null,
      onClearRefusal: () => undefined,
      justLinked: false,
      linkedAsked: false,
      onOpenLinked: () => undefined,
      settingsOpen: false,
      signedIn: <T>(doing: () => Promise<T>) => doing(),
      onProvider: () => Promise.resolve(),
      onSignOut: () => undefined,
      onLeaveAccount: () => undefined,
    });
    flushSync();

    // When locked (`entered = 'password'`), `viewing.open` refuses quietly (`true`, no fetch).
    workspace.entered = 'password';
    flushSync();
    expect(await viewing.open(dummyFile2, () => null)).toBe(true);
    expect(roundTripSpy).not.toHaveBeenCalled();
    expect(viewing.file).toBeUndefined();

    // Unlock (`entered = 'ready'`), start `viewing.open`, then lock & unlock (`A -> '' -> A`)
    // while `viewerChunk.load()` is in flight: `#turn` cancels the pre-lock open.
    workspace.entered = 'ready';
    flushSync();
    const inFlightOpen = viewing.open(dummyFile2, () => null);
    workspace.entered = 'password';
    flushSync();
    workspace.entered = 'ready';
    flushSync();

    resolveRoundTrip(true);
    expect(await inFlightOpen).toBe(true);
    expect(viewing.file).toBeUndefined();
    roundTripSpy.mockRestore();
  });

  it('PR #164 R1: quiet LazyView renders no TopBar placeholder, viewExportActions snapshots args & reports failures, and lazy popovers open immediately', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace, board } = made;
    const router = new Router('');
    router.go({ workspaceId: workspace.info?.id, boardId: board.boardId }, { replace: true });

    // 1. MF1: `TopBarTools` with `workspace.backend.time` renders no `role="status"` or `role="alert"` while `timeHostChunk` is pending,
    // and `<LazyView quiet>` suppresses both loading and failed boxes.
    const { unmount: unmountTopBar } = render(TopBarTools, {
      props: {
        workspace,
        router,
        openWorkspaces: [],
        onOpenLinked: () => undefined,
        onSso: () => Promise.resolve(),
      },
    });
    expect(screen.queryByRole('status')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
    unmountTopBar();

    const failedQuietChunk = new LazyChunk<unknown>(() => Promise.reject(new Error('offline')));
    const { unmount: unmountQuiet } = render(LazyView, {
      props: {
        chunk: failedQuietChunk,
        quiet: true,
        children: (() => undefined) as never,
      },
    });
    expect(screen.queryByRole('status')).toBeNull();
    await settle();
    expect(screen.queryByRole('alert')).toBeNull();
    unmountQuiet();

    // 2. Codex P2 #2 + SF2: `viewExportActions` snapshots `board`, `view`, and `cards()` before `import()` resolves,
    // and reports chunk load failures via `noteChunkFailure` + `workspace.report('load', error)`.
    const viewA = board.orderedViews[0];
    if (!viewA) throw new Error('missing view');
    const datedTemplate = board.board?.cardProperties.find((p) => p.type === 'date');
    if (datedTemplate) {
      await board.setViewFields(viewA.id, { dateProperty: datedTemplate.id });
    }
    const updatedViewA = board.view(viewA.id) ?? viewA;
    const initialCards = board.realCards.slice(0, 1);
    let currentCards = initialCards;

    type CsvMod = Awaited<ReturnType<NonNullable<ViewExportLoaders['csv']>>>;
    type IcsMod = Awaited<ReturnType<NonNullable<ViewExportLoaders['ics']>>>;
    let resolveCsv: ((mod: CsvMod) => void) | undefined;
    let resolveIcs: ((mod: IcsMod) => void) | undefined;
    const csvSaved: { viewId: string; cardIds: string[] }[] = [];
    const icsSavedUrls: string[] = [];
    let currentHrefPrefix = `/w/${workspace.info?.id ?? 'ws1'}/boards/${board.boardId}`;
    const actions = viewExportActions(
      board,
      updatedViewA,
      () => currentCards,
      (id) => `${currentHrefPrefix}?card=${id}`,
      false,
      {
        csv: () =>
          new Promise((resolve) => {
            resolveCsv = resolve;
          }),
        ics: () =>
          new Promise((resolve) => {
            resolveIcs = resolve;
          }),
      },
    );

    const csvAction = actions.find((a) => a.id === 'export-csv');
    const icsAction = actions.find((a) => a.id === 'export-ics');
    expect(icsAction).toBeDefined();
    csvAction?.run?.();
    icsAction?.run?.();
    // Mutate `currentCards` and `currentHrefPrefix` while both export chunks are still in flight:
    currentCards = [];
    currentHrefPrefix = '/w/other-ws/boards/other-board';
    resolveCsv?.({
      saveViewCsv: (_b, v, cards) => {
        csvSaved.push({ viewId: v.id, cardIds: cards.map((c) => c.id) });
        return Promise.resolve();
      },
    });
    resolveIcs?.({
      saveViewIcs: (_b, _v, cards, hrefOf) => {
        for (const c of cards) icsSavedUrls.push(hrefOf(c.id));
      },
    });
    await settle();
    expect(csvSaved).toEqual([{ viewId: updatedViewA.id, cardIds: initialCards.map((c) => c.id) }]);
    expect(icsSavedUrls).toEqual(
      initialCards.map(
        (c) => `/w/${workspace.info?.id ?? 'ws1'}/boards/${board.boardId}?card=${c.id}`,
      ),
    );

    const staleSpy = vi.spyOn(staleBuild, 'check').mockResolvedValue(false);
    const reportSpy = vi.spyOn(workspace, 'report');
    const failingActions = viewExportActions(
      board,
      updatedViewA,
      () => initialCards,
      (id) => `/cards/${id}`,
      false,
      {
        csv: () => Promise.reject(new Error('csv chunk drop')),
        ics: () => Promise.reject(new Error('ics chunk drop')),
      },
    );
    failingActions[0]?.run?.();
    await settle();
    expect(staleSpy).toHaveBeenCalled();
    expect(reportSpy).toHaveBeenCalledWith('load', expect.any(Error));
    staleSpy.mockRestore();
    reportSpy.mockRestore();

    // 3. SF3: `NotificationBell` and `ViewHeader` open their popover shells immediately on first click.
    if (!workspace.backend.notifications) throw new Error('missing notifications backend');
    const inbox = new NotificationInbox(
      workspace.backend.notifications,
      workspace.backend,
      () => undefined,
    );
    const { unmount: unmountBell } = render(NotificationBell, {
      inbox,
      locale: 'en',
      hrefOf: () => '/',
      onGo: () => undefined,
      sourceOf: () => '',
    });
    await fireEvent.click(screen.getByTestId('open-notifications'));
    expect(screen.getByTestId('notifications')).toBeInTheDocument();
    await fireEvent.keyDown(document, { key: 'Escape' });
    unmountBell();
    inbox.close();

    const { unmount: unmountHeader } = render(ViewHeader, {
      board,
      view: updatedViewA,
      search: '',
      viewHref: (id) => `/views/${id}`,
      onOpenView: () => undefined,
      onAddCard: () => undefined,
    });
    const filterBtn = document.querySelector<HTMLElement>('[data-tool="filter"]');
    if (!filterBtn) throw new Error('missing filter button');
    await fireEvent.click(filterBtn);
    expect(document.querySelector('[data-presentation="popover"]')).not.toBeNull();
    unmountHeader();
  });
});
