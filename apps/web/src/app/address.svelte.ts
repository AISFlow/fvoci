/**
 * The address and the workspace shown, kept together: the root address goes
 * to the workspace the reader starts in (`Workspace.firstChoice`), another
 * workspace in the address (a link, back or forward) is entered, and the one
 * entered is the one to come back to on this browser. Called while the app's
 * component is made: the effects are that component's.
 */
import { isOpen } from '$lib/state/workspace-entry.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import { rememberWorkspace } from './last-workspace.ts';
import { workspaceIdOf, type Router } from './router.svelte.ts';

function isNonSpaceRoute(kind: Router['route']['kind']): boolean {
  return kind === 'meTime' || kind === 'todayHub';
}

export function restorableWorkspace(
  router: Pick<Router, 'route' | 'historyWorkspaceId' | 'historyWorkspaceUserId'>,
  workspace: Pick<Workspace, 'workspaces' | 'me'>,
): string | undefined {
  if (!isNonSpaceRoute(router.route.kind)) return undefined;
  const remembered = router.historyWorkspaceId;
  if (!remembered) return undefined;
  const stateUser = router.historyWorkspaceUserId;
  if (!stateUser || stateUser !== workspace.me?.id) return undefined;
  const listed = workspace.workspaces.find((one) => one.id === remembered);
  return listed && isOpen(listed) ? remembered : undefined;
}

function followNonSpaceRoutes(routerOf: () => Router, shown: () => Workspace | undefined): void {
  // Non-workspace routes (`/today`, `/me/time`): restore the open workspace recorded in history state.
  let restoreRetriedFor: Workspace['workspaces'] | undefined;
  let restoreTarget: string | undefined;
  $effect(() => {
    const [router, workspace] = [routerOf(), shown()];
    const route = router.route;
    if (workspace?.status !== 'ready') return;
    if (!isNonSpaceRoute(route.kind)) {
      restoreTarget = undefined;
      restoreRetriedFor = undefined;
      return;
    }
    const target = restorableWorkspace(router, workspace);
    if (target !== restoreTarget) {
      restoreTarget = target;
      restoreRetriedFor = undefined;
    }
    if (target) {
      if (workspace.asked !== target) {
        // Retry already spent for this server list revision; stay on the fallback workspace.
        if (restoreRetriedFor === workspace.workspaces) return;
        void workspace.enter(target);
        return;
      }
      if (workspace.entered === 'ready') {
        restoreRetriedFor = undefined;
        return;
      }
      if (workspace.entered === 'missing') {
        if (restoreRetriedFor !== workspace.workspaces) {
          restoreRetriedFor = workspace.workspaces;
          void workspace.enter(target, true);
          return;
        }
        const fallback = workspace.workspaces.find((one) => one.id !== target && isOpen(one))?.id;
        if (fallback) void workspace.enter(fallback);
      }
      return;
    }
    const chosen = workspace.firstChoice();
    if (
      chosen &&
      (!workspace.asked || (workspace.entered === 'missing' && chosen !== workspace.asked))
    ) {
      void workspace.enter(chosen);
    }
  });

  // Stamp the active open workspace onto `/today` and `/me/time` entries (replaceState only, never pushes).
  $effect(() => {
    const [router, workspace] = [routerOf(), shown()];
    if (!isNonSpaceRoute(router.route.kind)) return;
    if (workspace?.status !== 'ready' || workspace.entered !== 'ready' || !workspace.info) return;
    const infoId = workspace.info.id;
    const listed = workspace.workspaces.find((one) => one.id === infoId);
    if (!listed || !isOpen(listed)) return;
    if (restorableWorkspace(router, workspace)) return;
    if (
      !router.historyWorkspaceId ||
      router.historyWorkspaceUserId === undefined ||
      router.historyWorkspaceUserId !== workspace.me?.id
    ) {
      router.rememberHistoryWorkspace(infoId, workspace.me?.id);
    }
  });
}

export function followAddress(routerOf: () => Router, shown: () => Workspace | undefined): void {
  // Keep the router aware of the signed-in user so non-workspace entries carry account ownership.
  $effect(() => {
    const [router, workspace] = [routerOf(), shown()];
    router.setActiveUser(workspace?.status === 'ready' ? workspace.me?.id : undefined);
  });

  followNonSpaceRoutes(routerOf, shown);

  // The root address: to the workspace the reader starts in, in its place.
  $effect(() => {
    const [router, workspace] = [routerOf(), shown()];
    if (workspace?.status !== 'ready' || router.route.kind !== 'home') return;
    const chosen = workspace.firstChoice();
    if (chosen) router.go({ workspaceId: chosen }, { replace: true });
  });

  // Another workspace in the address (or returning via Back after /org changes): entered.
  let checkedWorkspaces: Workspace['workspaces'] | undefined;
  $effect(() => {
    const workspace = shown();
    const asked = workspaceIdOf(routerOf().route);
    if (workspace?.status !== 'ready' || !asked) return;
    const workspacesChanged = workspace.workspaces !== checkedWorkspaces;
    checkedWorkspaces = workspace.workspaces;
    const listed = workspace.workspaces.find((one) => one.id === asked);
    const stale =
      workspacesChanged &&
      (listed
        ? (isOpen(listed) && workspace.entered === 'missing') ||
          (!isOpen(listed) && workspace.entered === 'ready')
        : workspace.entered === 'ready');
    if (asked !== workspace.asked || stale) {
      void workspace.enter(asked, stale);
    }
  });

  // The workspace entered is the one to come back to on this browser.
  $effect(() => {
    const workspace = shown();
    if (workspace?.entered === 'ready' && workspace.me && workspace.info) {
      rememberWorkspace(workspace.me.id, workspace.info.id);
    }
  });
}
