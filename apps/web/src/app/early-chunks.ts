import type { Workspace } from '$lib/state/index.ts';

import type { Route } from './router.svelte.ts';

export type EarlyChunkPlan = 'none' | 'org' | 'shell' | 'shell-and-board';

export interface EarlyChunkInput {
  status: Workspace['status'] | undefined;
  hasMe: boolean;
  hasAccount: boolean;
  hasInvitation: boolean;
  routeKind: Route['kind'];
}

/**
 * Decides which signed-in chunk(s) `App.svelte` may start fetching ahead of
 * `WorkspaceShellHost` / `OrgHost` mount.
 *
 * Pre-auth and ended-session screens (`signedOut`, `leaving`, `/invite/…`, or
 * before `me()` confirms sign-in on an account-backed server) always return
 * `'none'`, even when `workspace.me` still holds the previous user after a
 * mid-session 401.
 */
export function earlyChunksForRoute(input: EarlyChunkInput): EarlyChunkPlan {
  const { status, hasMe, hasAccount, hasInvitation, routeKind } = input;
  if (!status || hasInvitation || status === 'signedOut' || status === 'leaving') {
    return 'none';
  }
  const signedInOrMemory = hasMe || (!hasAccount && status === 'loading');
  if (!signedInOrMemory) return 'none';
  if (routeKind === 'org') return 'org';
  return routeKind === 'board' ? 'shell-and-board' : 'shell';
}
