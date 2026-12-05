<!--
  What draws and puts in the board views of the workspace's bodies
  (`embeddedBoards(workspace).host`, read by the bodies of cards, pages and
  units; board-view.ts): set while the workspace's pane is shown.

  - `mount` draws EmbeddedView.svelte into a board view's place, with the
    contexts of this pane (a component mounted by hand has none of its own);
  - `choose` opens the window that asks for a board and a view
    (BoardViewPicker.svelte), one at a time: asking again gives up the
    asking before;
  - `viewAt` reads the address of a view of the workspace entered;
  - `seen` asks whether the reader sees a view, as a reference's title is.

  A card pressed in a board view on a page that is not its board's opens
  here, in one card's dialog over the page, from the store of the board's
  views, which is held while the card is open.
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  const pickerChunk = new LazyChunk(() => import('./BoardViewPicker.svelte'));
  const cardDialogChunk = new LazyChunk(() => import('$lib/features/card/CardDialog.svelte'));
</script>

<script lang="ts">
  import { getAllContexts, mount, onDestroy, unmount, untrack } from 'svelte';

  import { noteChunkFailure, reloadForNewVersion, staleBuild } from '$lib/chunk-reload.svelte.ts';
  import LazyDialog from '$lib/components/lazy-dialog/LazyDialog.svelte';
  import type { BoardViewHost } from '$lib/editor/board-view-read.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { boardViewAt } from '$lib/logic/reference-address.ts';
  import type { BoardView } from '$lib/logic/wire.ts';
  import { embeddedBoards, type HeldBoard } from '$lib/state/embedded-board.svelte.ts';
  import { referenceTitles } from '$lib/state/reference-titles.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import { shownContainerId, workspaceIdOf, type Router } from '../router.svelte.ts';
  import type EmbeddedView from './EmbeddedView.svelte';

  interface Props {
    workspace: Workspace;
    router: Router;
    loadEmbeddedView?: (() => Promise<{ default: typeof EmbeddedView }>) | undefined;
  }

  let { workspace, router, loadEmbeddedView }: Props = $props();

  const context = getAllContexts();

  /** The asking now: what is told the view chosen, or none. */
  let asking = $state.raw<((viewId: string | undefined) => void) | undefined>(undefined);
  let askingScope: string | undefined;

  /** The board of the card open over the page, held while it is, and the view it was opened from. */
  let opened = $state.raw<{ held: HeldBoard; view: BoardView } | undefined>(undefined);
  let openedCard = $state<string | undefined>(undefined);
  let openedScope = $state<string | undefined>(undefined);

  const viewOf = (fallback: BoardView): BoardView => opened?.view ?? fallback;

  const activeScope = $derived(
    workspace.entered === 'ready' && workspace.info && shownContainerId(router.route)
      ? `${workspace.info.id}/${shownContainerId(router.route)}`
      : undefined,
  );

  function openCard(boardId: string, view: BoardView, cardId: string): void {
    const scope = activeScope;
    if (!scope) return;
    if (opened?.held.store.boardId === boardId) {
      opened = { ...opened, view };
    } else {
      letCardGo();
      opened = { held: embeddedBoards(workspace).hold(boardId), view };
    }
    openedScope = scope;
    openedCard = cardId;
  }

  /** Closes the card: what was written in its body is sent as it leaves (`closeCard`). */
  function letCardGo(): void {
    const was = opened;
    [opened, openedCard, openedScope] = [undefined, undefined, undefined];
    was?.held.store.closeCard();
    was?.held.release();
  }

  onDestroy(letCardGo);

  // Drops any embedded picker or card dialog if the workspace locks or switches containers.
  $effect(() => {
    const scope = activeScope;
    if (opened && scope !== openedScope) letCardGo();
    if (asking && (!scope || scope !== askingScope)) answer(undefined);
  });

  /** Tells the asking what was chosen, and ends it. */
  function answer(viewId: string | undefined): void {
    const tell = asking;
    asking = undefined;
    askingScope = undefined;
    tell?.(viewId);
  }

  function drawLoadFailure(
    place: HTMLElement,
    isStopped: () => boolean,
    onRetry: () => void,
  ): void {
    const doc = place.ownerDocument;
    const row = doc.createElement('p');
    row.className = 'doc-board-view-unseen flex flex-wrap items-center gap-2';
    row.setAttribute('role', 'alert');
    const said = doc.createElement('span');
    said.textContent = staleBuild.detected ? m.app_new_version() : m.board_view_failed();
    const retry = doc.createElement('button');
    retry.type = 'button';
    retry.className =
      'rounded-md border bg-background px-2 py-1 text-xs font-medium text-foreground hover:bg-muted roomy:min-h-touch';
    retry.textContent = staleBuild.detected ? m.app_reload() : m.app_retry();
    retry.addEventListener('click', () => {
      if (staleBuild.detected) void reloadForNewVersion();
      else onRetry();
    });
    row.append(said, retry);
    place.replaceChildren(row);
    void noteChunkFailure().then((stale) => {
      if (!stale || isStopped()) return;
      said.textContent = m.app_new_version();
      retry.textContent = m.app_reload();
    });
  }

  function hostOf(shown: Workspace): BoardViewHost {
    return {
      mount: (place, viewId) => {
        let stopped = false;
        let drawn: Record<string, unknown> | undefined;
        const load = loadEmbeddedView ?? (() => import('./EmbeddedView.svelte'));
        const attempt = (): void => {
          place.replaceChildren();
          // Two-argument `.then` catches chunk fetch rejections alone so synchronous
          // errors inside `mount(...)` propagate instead of masquerading as chunk failures.
          void load().then(
            ({ default: EmbeddedView }) => {
              if (stopped) return;
              place.replaceChildren();
              drawn = mount(EmbeddedView, {
                target: place,
                props: { workspace: shown, router, viewId, onOpenCard: openCard },
                context,
              });
            },
            () => {
              if (stopped) return;
              drawLoadFailure(place, () => stopped, attempt);
            },
          );
        };
        attempt();
        return () => {
          stopped = true;
          if (drawn) void unmount(drawn);
          else place.replaceChildren();
        };
      },
      choose: () =>
        new Promise<string | undefined>((resolve) => {
          answer(undefined);
          const scope = activeScope;
          if (!scope) {
            resolve(undefined);
            return;
          }
          askingScope = scope;
          asking = resolve;
        }),
      viewAt: (address) =>
        boardViewAt(address, {
          origin: location.origin,
          basePath: router.basePath,
          workspaceId: workspaceIdOf(router.route),
        }),
      seen: async (viewId) => {
        const titles = referenceTitles(shown);
        return (await titles.seen(viewId)) && titles.of(viewId)?.kind === 'view';
      },
    };
  }

  $effect.pre(() => {
    const boards = embeddedBoards(workspace);
    const host = hostOf(workspace);
    boards.host = host;
    return () => {
      if (boards.host === host) boards.host = undefined;
      answer(undefined);
    };
  });
</script>

<LazyDialog
  chunk={pickerChunk}
  bind:open={
    () => asking !== undefined,
    (open: boolean) => {
      if (!open) answer(undefined);
    }
  }
>
  {#snippet children(BoardViewPicker)}
    <BoardViewPicker
      bind:open={
        () => asking !== undefined,
        (open: boolean) => {
          if (!open) answer(undefined);
        }
      }
      {workspace}
      onPick={(viewId: string) => {
        answer(viewId);
      }}
    />
  {/snippet}
</LazyDialog>

{#if opened}
  {#key opened.held}
    {@const heldStore = untrack(() => opened?.held.store)}
    {@const initialView = untrack(() => opened?.view)}
    {#if heldStore && initialView}
      {@const view = viewOf(initialView)}
      {@const viewId = view.id}
      <LazyDialog
        chunk={cardDialogChunk}
        bind:open={
          () => openedCard !== undefined,
          (open: boolean) => {
            if (!open) letCardGo();
          }
        }
      >
        {#snippet children(CardDialog)}
          <CardDialog
            board={heldStore}
            {view}
            cardId={openedCard}
            cardHref={(cardId: string) =>
              router.href({
                workspaceId: workspaceIdOf(router.route),
                boardId: heldStore.boardId,
                viewId,
                cardId,
              })}
            onOpenCard={(cardId: string) => {
              openedCard = cardId;
            }}
            onClose={letCardGo}
          />
        {/snippet}
      </LazyDialog>
    {/if}
  {/key}
{/if}
