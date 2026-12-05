/**
 * Isolated cold-mount tests for `<LazyView quiet>` overlay hosts
 * (`TopBarTools`'s `timeHostChunk` and `WorkspaceShellHost`'s
 * `passwordNoticeChunk`), executed in a dedicated fresh module graph so
 * neither module-level `LazyChunk` has been warmed by an earlier test.
 */
import { cleanup, render, screen } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { Administered } from '../../../src/app/administered.svelte.ts';
import { Router } from '../../../src/app/router.svelte.ts';
import TopBarTools from '../../../src/app/TopBarTools.svelte';
import WorkspaceShellHost from '../../../src/app/WorkspaceShellHost.svelte';
import { m } from '$lib/i18n/paraglide/messages.js';
import { isOwnSpace, type Account } from '$lib/state/backend.ts';

import { loadTemplates, openFirstBoard, setup } from '../../state/support.ts';

beforeEach(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe = vi.fn();
      unobserve = vi.fn();
      disconnect = vi.fn();
    },
  );
});

afterEach(() => {
  cleanup();
});

describe('cold-mount quiet LazyView hosts', () => {
  it('renders no loading status or error alert on cold mount of TopBarTools and WorkspaceShellHost in Own Space', async () => {
    const made = await openFirstBoard(setup(await loadTemplates()));
    const { workspace } = made;
    const own = workspace.workspaces.find(isOwnSpace);
    if (!own) throw new Error('missing own space');
    await workspace.enter(own.id);

    const router = new Router('');
    router.go({ workspaceId: own.id }, { replace: true });

    // 1. Cold mount of `TopBarTools`: `timeHostChunk.value` is still `undefined`.
    expect(workspace.backend.time).toBeDefined();
    const { unmount: unmountTopBar } = render(TopBarTools, {
      workspace,
      router,
      openWorkspaces: [],
      onOpenLinked: () => undefined,
      onSso: () => Promise.resolve(),
    });
    flushSync();
    expect(screen.queryByTestId('time-bar')).toBeNull();
    expect(screen.queryByRole('status')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByText(m.app_loading())).toBeNull();
    unmountTopBar();

    // 2. Cold mount of `WorkspaceShellHost` in Own Space with `account`:
    // `passwordNoticeChunk.value` is still `undefined`.
    const account = {
      changePassword: () => Promise.resolve(),
      linkedIdentities: () =>
        Promise.resolve({ hasPassword: false, identities: [{ orgId: 'o1', orgName: 'Org' }] }),
      legalPolicy: () => Promise.resolve({ termsVersion: '', privacyVersion: '' }),
    } as unknown as Account;
    const administered = {
      orgId: undefined,
      started: () => undefined,
      left: () => undefined,
    } as unknown as Administered;

    render(WorkspaceShellHost, {
      workspace,
      account,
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

    // If `quiet` were omitted on either `timeHostChunk` or `passwordNoticeChunk`,
    // `LazyView` would synchronously render `<p role="status">{m.app_loading()}</p>`.
    expect(screen.queryByText(m.app_loading())).toBeNull();
    const unnamedStatuses = Array.from(document.querySelectorAll('[role="status"]')).filter(
      (el) => !el.hasAttribute('data-testid'),
    );
    expect(unnamedStatuses).toEqual([]);
  });
});
