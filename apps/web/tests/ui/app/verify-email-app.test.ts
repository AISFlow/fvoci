/**
 * The app of the confirmation link (`VerifyEmailApp.svelte`): it confirms the
 * token once and goes where the account was let in, asking the server for
 * nothing else. The server makes the welcome board of an organization the
 * confirmation started as it confirms (`confirm_signup`): a request for one
 * here would copy a second "👋 fvoci 시작하기" board into the new workspace.
 */
import { cleanup, render, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import VerifyEmailApp from '../../../src/app/VerifyEmailApp.svelte';
import type { Router } from '../../../src/app/router.svelte.ts';

vi.mock('../../../src/app/backend.ts', async () => {
  const [{ ServerEmailVerification }, { Http }] = await Promise.all([
    import('$lib/api/email-verification.ts'),
    import('$lib/api/http.ts'),
  ]);
  return {
    startEmailVerification: () => Promise.resolve(new ServerEmailVerification(new Http(''))),
  };
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** What the server answers the confirmation with, and what the page asked it. */
function server(confirmed: Record<string, unknown>): string[] {
  const sent: string[] = [];
  vi.stubGlobal('fetch', (url: string, init?: RequestInit) => {
    sent.push(`${init?.method ?? 'GET'} ${url}`);
    return Promise.resolve(
      new Response(JSON.stringify(confirmed), { headers: { 'Content-Type': 'application/json' } }),
    );
  });
  return sent;
}

function opened(): { replace: ReturnType<typeof vi.fn> } {
  const replace = vi.fn();
  vi.stubGlobal('location', { hash: '', pathname: '/verify-email', search: '', replace });
  const router = {
    fragment: { token: 'the token' },
    onFragment: () => () => undefined,
    href: (route: { workspaceId?: string; boardId?: string }) =>
      route.boardId ? `/w/${route.workspaceId}/boards/${route.boardId}` : `/w/${route.workspaceId}`,
  } as unknown as Router;
  render(VerifyEmailApp, { router });
  return { replace };
}

describe('the confirmation link', () => {
  it('confirms a founding registration once and opens its workspace, asking for no welcome board', async () => {
    const sent = server({ workspaceId: 'ws-1', organizationStarted: true });
    const { replace } = opened();
    await waitFor(() => {
      expect(replace).toHaveBeenCalledExactlyOnceWith('/w/ws-1');
    });
    // The confirmation alone: the server made the welcome board as it confirmed.
    expect(sent).toEqual(['POST /api/v1/email-verification/complete']);
  });

  it('opens the board a guest was let onto, and asks for nothing more', async () => {
    const sent = server({
      workspaceId: 'ws-2',
      containerId: 'board-9',
      containerKind: 'board',
      organizationStarted: false,
    });
    const { replace } = opened();
    await waitFor(() => {
      expect(replace).toHaveBeenCalledExactlyOnceWith('/w/ws-2/boards/board-9');
    });
    expect(sent).toEqual(['POST /api/v1/email-verification/complete']);
  });
});
