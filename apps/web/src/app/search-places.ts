/**
 * The places the search of the workspace offers above what it found
 * (`SearchPlace`), for what is typed: the reader's stars whose title holds
 * it; before anything is typed, what they opened last here; the boards,
 * wikis, courses, trips and diaries of this workspace whose title holds it
 * (`searchJumps`), hidden ones and open ones not yet joined too, each said
 * once (not again where it is starred or was opened last, and what was opened
 * last not again where it is starred); and the boards the
 * backend found besides (`moreJumps`), each of another workspace named by its
 * workspace. Together they are all that the search of the sidebar found.
 */
import { nameOfWorkspace } from '$lib/components/workspace-name.ts';
import type { SearchPlace } from '$lib/features/search/search-rows.ts';
import { favoriteTitle, namedAs, shownTitle } from '$lib/features/shell/shown-title.ts';
import { m } from '$lib/i18n/paraglide/messages.js';
import { favoriteJumps, moreJumps, searchJumps } from '$lib/logic/search-jumps.ts';
import type { Container } from '$lib/logic/wire.ts';
import type { WorkspaceInfo } from '$lib/state/backend.ts';
import type { Favorite } from '$lib/state/favorite-types.ts';
import type { SidebarCategory } from '$lib/state/order.ts';

/** What of the workspace the places are found in. */
export interface PlaceWorkspace {
  readonly info: { readonly id: string } | undefined;
  readonly containers: readonly Container[];
  readonly sidebar: readonly SidebarCategory[];
  readonly hiddenContainers: readonly Container[];
  readonly workspaces: readonly WorkspaceInfo[];
}

export interface PlaceSources {
  query: string;
  favorites: readonly Favorite[];
  /** What was opened last here, shown before anything is typed. */
  recents: readonly Favorite[];
  /** The boards the backend's search of every workspace found for `query`. */
  found: readonly Container[];
}

/** Where each place leads, and what going there does. */
export interface PlaceWays {
  favoriteHref: (favorite: Favorite) => string;
  goToFavorite: (favorite: Favorite) => void;
  containerHref: (container: Container) => string;
  jump: (container: Container) => void;
  warm: (container: { kind: Container['kind'] }) => void;
}

export function searchPlaces(
  workspace: PlaceWorkspace,
  from: PlaceSources,
  ways: PlaceWays,
): SearchPlace[] {
  const starred = favoriteJumps(from.favorites, from.query, favoriteTitle);
  const said = new Set(starred.map(placeKey));
  // What was opened last and is starred too is said once, among the stars.
  const recents =
    from.query.trim() === '' ? from.recents.filter((one) => !said.has(placeKey(one))) : [];
  const offered = new Set(
    [...starred, ...recents].filter((one) => one.kind === 'container').map((one) => one.targetId),
  );
  const ordered = [
    ...workspace.sidebar.flatMap((entry) => entry.containers),
    ...workspace.containers,
  ];
  const jumps = searchJumps(
    ordered.filter((container) => !offered.has(container.id)),
    from.query,
    shownTitle,
  );
  for (const container of jumps) offered.add(container.id);
  const more = moreJumps(from.found, offered, {
    id: workspace.info?.id,
    containers: workspace.containers,
  }).filter((container) => !container.isTemplate && container.deletedAt === undefined);
  const favorite =
    (section: 'favorites' | 'recent') =>
    (one: Favorite): SearchPlace => ({
      id: one.targetId,
      section,
      title: favoriteTitle(one),
      mark: { kind: one.kind, icon: one.icon, containerKind: one.containerKind },
      href: ways.favoriteHref(one),
      go: () => {
        ways.goToFavorite(one);
      },
      warm: () => {
        ways.warm({ kind: one.containerKind });
      },
    });
  const container =
    (section: 'jumps' | 'more') =>
    (one: Container): SearchPlace => {
      const title = shownTitle(one);
      const note = noteOf(workspace, one);
      return {
        id: one.id,
        section,
        title,
        label: [namedAs(one.kind, title) ?? title, note].filter(Boolean).join(', '),
        mark: { kind: 'container', icon: one.icon ?? '', containerKind: one.kind },
        note,
        href: ways.containerHref(one),
        go: () => {
          ways.jump(one);
        },
        warm: () => {
          ways.warm(one);
        },
      };
    };
  return [
    ...starred.map(favorite('favorites')),
    ...recents.map(favorite('recent')),
    ...jumps.map(container('jumps')),
    ...more.map(container('more')),
  ];
}

/** A star or a place opened last, as the same thing in either. */
function placeKey(one: Favorite): string {
  return `${one.kind}:${one.targetId}`;
}

/** Said after a title: the workspace of a board of another, or that one of this is hidden. */
function noteOf(workspace: PlaceWorkspace, container: Container): string | undefined {
  if (container.workspaceId !== workspace.info?.id) {
    const where = workspace.workspaces.find((one) => one.id === container.workspaceId);
    return nameOfWorkspace(where, () => m.shell_workspace_unnamed());
  }
  if (workspace.hiddenContainers.some((one) => one.id === container.id)) return m.search_hidden();
  return undefined;
}
