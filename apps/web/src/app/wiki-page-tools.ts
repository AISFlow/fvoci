/**
 * What the wiki page (`WikiPage.svelte`) gives the top bar while a wiki is
 * shown, and the deletion of a wiki from it: kept apart so the page holds the
 * page alone. The tools are offered once the wiki is read and there for the
 * reader; its menu saves and prints it for every reader, and its settings and
 * deletion are for whoever manages it (`wikiBarTools`).
 */
import { m } from '$lib/i18n/paraglide/messages.js';
import {
  registerContainerBarTools,
  wikiBarTools,
} from '$lib/features/shell/container-bar-tools.svelte.ts';
import { whileHere } from '$lib/state/here.ts';
import type { WikiStore } from '$lib/state/wiki.svelte.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import type { Router } from './router.svelte.ts';

/** What the wiki page opens from the bar's tools. */
export interface WikiPageOpenings {
  share: () => void;
  trash: () => void;
  settings: () => void;
  deleteWiki: () => void;
}

/** Offers `store`'s tools in the top bar; the returned call takes them back. */
export function offerWikiTools(
  workspace: Workspace,
  store: WikiStore,
  open: WikiPageOpenings,
): () => void {
  return registerContainerBarTools(workspace, store.wikiId, () =>
    store.status === 'ready' && !store.missing
      ? wikiBarTools({
          title: store.wiki?.title || m.wiki_untitled(),
          canEdit: store.canEdit,
          canManage: store.canManage,
          workspace,
          containerId: store.wikiId,
          joinable: store.joinable,
          onShare: open.share,
          onTrash: open.trash,
          onEdit: open.settings,
          onDelete: open.deleteWiki,
        })
      : undefined,
  );
}

/** Deletes the wiki; the page goes on to the first board or wiki of the sidebar. */
export async function deleteWiki(
  workspace: Workspace,
  router: Router,
  store: WikiStore,
): Promise<void> {
  const done = await whileHere(workspace, async () => {
    await workspace.deleteContainer(store.wikiId);
    return true;
  });
  if (!done || workspace.containers.some((left) => left.id === store.wikiId)) return;
  // The reader went elsewhere meanwhile: they stay there.
  if (router.route.kind !== 'wiki' || router.route.wikiId !== store.wikiId) return;
  const next = workspace.sidebar.flatMap((entry) => entry.containers)[0];
  if (next) router.openContainer(next);
}
