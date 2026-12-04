/**
 * Regression tests for intent-based lazy chunk prefetching:
 * 1. TopBar tools (`open-search`, `open-notifications`, `open-shortcuts`) warm
 *    their lazy chunks once on `pointerenter`/`focusin` without opening the
 *    dialog/popover, and NEVER fire when unauthenticated/locked (`entered !== 'ready'`).
 * 2. Editable supported code-block `[Format]` button (`button.doc-code-tidy`)
 *    warms `code-tidy.ts` once on `pointerenter`/`focusin` without spawning the
 *    WASM worker, and NEVER fires when read-only or hidden (unsupported language).
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { Router } from '../../../src/app/router.svelte.ts';
import TopBarTools from '../../../src/app/TopBarTools.svelte';
import WorkspaceSearch from '../../../src/app/WorkspaceSearch.svelte';
import { LazyChunk } from '$lib/chunk-reload.svelte.ts';
import BodyEditor from '$lib/editor/BodyEditor.svelte';
import { setTidyPreloadForTests } from '$lib/editor/code-block-view.ts';
import { useHighlighter } from '$lib/editor/code-highlighter.ts';
import { useTidyFormatter } from '$lib/editor/code-tidy.ts';
import NotificationBell from '$lib/features/notifications/NotificationBell.svelte';
import type NotificationBellPanel from '$lib/features/notifications/NotificationBellPanel.svelte';
import { NotificationInbox } from '$lib/state/notification-inbox.svelte.ts';
import type { Notifications } from '$lib/state/notification-types.ts';

import { setup } from '../../state/support.ts';
import { code, doc } from '../../support/body-docs.ts';

beforeEach(() => {
  useHighlighter({
    ready: () => Promise.resolve(false),
    highlight: () => Promise.resolve(null),
    stop: () => undefined,
  });
});

afterEach(() => {
  useHighlighter(undefined);
  useTidyFormatter(undefined);
  setTidyPreloadForTests(undefined);
  cleanup();
  vi.restoreAllMocks();
});

function idleInbox(): NotificationInbox {
  const notifications: Notifications = {
    list: vi.fn(() => Promise.resolve([])),
    unread: vi.fn(() => Promise.resolve(0)),
    read: vi.fn(() => Promise.resolve()),
    readAll: vi.fn(() => Promise.resolve()),
    markUnread: vi.fn(() => Promise.resolve()),
    archive: vi.fn(() => Promise.resolve()),
    unarchive: vi.fn(() => Promise.resolve()),
    archiveRead: vi.fn(() => Promise.resolve()),
  };
  return new NotificationInbox(
    notifications,
    { watchSelf: () => () => undefined, usersById: () => Promise.resolve([]) },
    () => undefined,
  );
}

describe('top-bar trigger intent prefetch', () => {
  it('warms Search, Notifications, and Shortcuts chunks once on pointerenter/focusin without opening any overlay', async () => {
    const made = setup();
    await made.workspace.load();
    const router = new Router('');

    // 1. Search button (`WorkspaceSearch`)
    const searchLoad = vi.fn(() => new Promise<{ default: unknown }>(() => undefined));
    const searchChunk = new LazyChunk(searchLoad);
    render(WorkspaceSearch, {
      props: { workspace: made.workspace, router, dialogChunk: searchChunk },
    });
    const searchBtn = await screen.findByTestId('open-search');
    expect(searchLoad).not.toHaveBeenCalled();
    await fireEvent.pointerEnter(searchBtn);
    await fireEvent.focusIn(searchBtn);
    await fireEvent.pointerEnter(searchBtn);
    expect(searchLoad).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('search-dialog')).toBeNull();
    cleanup();

    // 2. Notification bell (`NotificationBell`)
    const bellLoad = vi.fn(
      () => new Promise<{ default: typeof NotificationBellPanel }>(() => undefined),
    );
    const bellChunk = new LazyChunk<typeof NotificationBellPanel>(bellLoad);
    render(NotificationBell, {
      props: {
        inbox: idleInbox(),
        locale: 'en-US',
        hrefOf: () => '/somewhere',
        onGo: vi.fn(),
        sourceOf: () => 'Board',
        chunk: bellChunk,
      },
    });
    const bellBtn = screen.getByTestId('open-notifications');
    expect(bellLoad).not.toHaveBeenCalled();
    await fireEvent.pointerEnter(bellBtn);
    await fireEvent.focusIn(bellBtn);
    await fireEvent.pointerEnter(bellBtn);
    expect(bellLoad).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('notifications')).toBeNull();
    cleanup();

    // 3. Shortcuts trigger (`TopBarTools`)
    const shortcutsLoad = vi.fn(() => new Promise<{ default: unknown }>(() => undefined));
    const shortcutsChunk = new LazyChunk(shortcutsLoad);
    const onOpenShortcuts = vi.fn();
    render(TopBarTools, {
      props: {
        workspace: made.workspace,
        router,
        openWorkspaces: [],
        onOpenLinked: () => undefined,
        onSso: () => Promise.resolve(),
        onOpenShortcuts,
        shortcutsChunk,
      },
    });
    const shortcutsBtn = await screen.findByTestId('open-shortcuts');
    expect(shortcutsLoad).not.toHaveBeenCalled();
    await fireEvent.pointerEnter(shortcutsBtn);
    await fireEvent.focusIn(shortcutsBtn);
    await fireEvent.pointerEnter(shortcutsBtn);
    expect(shortcutsLoad).toHaveBeenCalledTimes(1);
    expect(onOpenShortcuts).not.toHaveBeenCalled();
    expect(screen.queryByTestId('shortcuts-dialog')).toBeNull();
  });

  it('never prefetches when workspace is unauthenticated/locked or canPrefetch is false', async () => {
    const made = setup();
    // Do NOT load workspace -> `workspace.entered === 'idle'` and `workspace.info === undefined`.
    const router = new Router('');

    const searchLoad = vi.fn(() => new Promise<{ default: unknown }>(() => undefined));
    const searchChunk = new LazyChunk(searchLoad);
    render(WorkspaceSearch, {
      props: { workspace: made.workspace, router, dialogChunk: searchChunk },
    });
    const searchBtn = await screen.findByTestId('open-search');
    await fireEvent.pointerEnter(searchBtn);
    await fireEvent.focusIn(searchBtn);
    expect(searchLoad).not.toHaveBeenCalled();
    cleanup();

    const bellLoad = vi.fn(
      () => new Promise<{ default: typeof NotificationBellPanel }>(() => undefined),
    );
    const bellChunk = new LazyChunk<typeof NotificationBellPanel>(bellLoad);
    render(NotificationBell, {
      props: {
        inbox: idleInbox(),
        locale: 'en-US',
        hrefOf: () => '/somewhere',
        onGo: vi.fn(),
        sourceOf: () => 'Board',
        chunk: bellChunk,
        canPrefetch: false,
      },
    });
    const bellBtn = screen.getByTestId('open-notifications');
    await fireEvent.pointerEnter(bellBtn);
    await fireEvent.focusIn(bellBtn);
    expect(bellLoad).not.toHaveBeenCalled();
    cleanup();

    const shortcutsLoad = vi.fn(() => new Promise<{ default: unknown }>(() => undefined));
    const shortcutsChunk = new LazyChunk(shortcutsLoad);
    render(TopBarTools, {
      props: {
        workspace: made.workspace,
        router,
        openWorkspaces: [],
        onOpenLinked: () => undefined,
        onSso: () => Promise.resolve(),
        onOpenShortcuts: vi.fn(),
        shortcutsChunk,
      },
    });
    expect(screen.queryByTestId('open-shortcuts')).toBeNull();
    expect(shortcutsLoad).not.toHaveBeenCalled();
  });
});

describe('code block [Format] button intent prefetch', () => {
  it('preloads code-tidy.ts once when editable and supported, and never when read-only or unsupported', async () => {
    const preload = vi.fn(() => Promise.resolve({}));
    setTidyPreloadForTests(preload);
    const formatSpy = vi.fn();
    useTidyFormatter({
      ready: () => Promise.resolve(true),
      format: formatSpy,
      stop: () => undefined,
    });

    // 1. Read-only editor: button hidden, hover/focus must NOT preload.
    const readonlyView = render(BodyEditor, {
      doc: doc(code('json', '{"a":1}')),
      editable: false,
    });
    const readonlyBtn =
      readonlyView.container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!readonlyBtn) throw new Error('missing format button');
    expect(readonlyBtn.hidden).toBe(true);
    await fireEvent.pointerEnter(readonlyBtn);
    await fireEvent.focusIn(readonlyBtn);
    expect(preload).not.toHaveBeenCalled();
    readonlyView.unmount();

    // 2. Editable editor with unsupported language (python, hidden) + supported language (json, visible).
    const editableView = render(BodyEditor, {
      doc: doc(code('python', 'x=1'), code('json', '{"a":1}')),
      editable: true,
    });
    const buttons = [
      ...editableView.container.querySelectorAll<HTMLButtonElement>('button.doc-code-tidy'),
    ];
    const [pyBtn, jsonBtn] = buttons;
    if (!pyBtn || !jsonBtn) throw new Error('missing format buttons');

    expect(pyBtn.hidden).toBe(true);
    await fireEvent.pointerEnter(pyBtn);
    await fireEvent.focusIn(pyBtn);
    expect(preload).not.toHaveBeenCalled();

    expect(jsonBtn.hidden).toBe(false);
    await fireEvent.pointerEnter(jsonBtn);
    await fireEvent.focusIn(jsonBtn);
    await fireEvent.pointerEnter(jsonBtn);
    expect(preload).toHaveBeenCalledTimes(1);
    // Worker/formatter itself was NOT started by hover/focus.
    expect(formatSpy).not.toHaveBeenCalled();
  });

  it('does not spam repeated preload imports after an offline hover failure', async () => {
    const preload = vi.fn(() => Promise.reject(new Error('offline')));
    setTidyPreloadForTests(preload);

    const view = render(BodyEditor, {
      doc: doc(code('json', '{"a":1}')),
      editable: true,
    });
    const jsonBtn = view.container.querySelector<HTMLButtonElement>('button.doc-code-tidy');
    if (!jsonBtn) throw new Error('missing format button');

    await fireEvent.pointerEnter(jsonBtn);
    await Promise.resolve();
    await fireEvent.pointerEnter(jsonBtn);
    await fireEvent.focusIn(jsonBtn);
    expect(preload).toHaveBeenCalledTimes(1);
  });
});
