import type { Workspace } from '$lib/state/workspace.svelte.ts';

import type { Route } from './router.svelte.ts';

export type EarlyChunkPlan = 'none' | 'org' | 'operator-admin' | 'shell' | 'shell-and-board';

export interface EarlyChunkInput {
  status: Workspace['status'] | undefined;
  hasMe: boolean;
  isAdmin?: boolean;
  hasAccount: boolean;
  hasInvitation: boolean;
  routeKind: Route['kind'];
}

/**
 * Decides which signed-in chunk(s) `App.svelte` may start fetching ahead of
 * `WorkspaceShellHost` / `OrgHost` / `OperatorAdminHost` mount.
 *
 * Pre-auth and ended-session screens (`signedOut`, `leaving`, `/invite/…`, or
 * before `me()` confirms sign-in on an account-backed server) always return
 * `'none'`, even when `workspace.me` still holds the previous user after a
 * mid-session 401. Non-administrators visiting `/admin` also return `'none'`
 * so zero bytes of operator console code are ever fetched.
 */
export function earlyChunksForRoute(input: EarlyChunkInput): EarlyChunkPlan {
  const { status, hasMe, isAdmin = false, hasAccount, hasInvitation, routeKind } = input;
  if (!status || hasInvitation || status === 'signedOut' || status === 'leaving') {
    return 'none';
  }
  const signedInOrMemory = hasMe || (!hasAccount && status === 'loading');
  if (!signedInOrMemory) return 'none';
  if (routeKind === 'operatorAdmin') return isAdmin ? 'operator-admin' : 'none';
  if (routeKind === 'org') return 'org';
  return routeKind === 'board' ? 'shell-and-board' : 'shell';
}
