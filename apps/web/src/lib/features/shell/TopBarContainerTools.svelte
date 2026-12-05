<!--
  Container-specific controls on the right side of `TopBar`: board presence,
  sharing/members, trash, and container management menu (`wiki-menu`,
  `course-menu`, `diary-menu`). Hidden below `@columns/pane`, where `TopBar`
  folds them into `bar-menu`.
-->
<script lang="ts">
  import EllipsisIcon from '@lucide/svelte/icons/ellipsis';
  import Share2Icon from '@lucide/svelte/icons/share-2';
  import Trash2Icon from '@lucide/svelte/icons/trash-2';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import ActionMenu from '$lib/components/menu/ActionMenu.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { isOwnSpace } from '$lib/state/backend.ts';
  import type { BoardStore } from '$lib/state/board.svelte.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import type { ContainerBarTools } from './container-bar-tools.svelte.ts';
  import PresenceRoster from './PresenceRoster.svelte';

  interface Props {
    workspace: Workspace;
    store: BoardStore | undefined;
    canShareBoard: boolean;
    canRestoreCards: boolean;
    onOpenMembers: () => void;
    onShareBoard: () => void;
    onOpenCardTrash: () => void;
    tools: ContainerBarTools | undefined;
  }

  let {
    workspace,
    store,
    canShareBoard,
    canRestoreCards,
    onOpenMembers,
    onShareBoard,
    onOpenCardTrash,
    tools,
  }: Props = $props();
</script>

<!-- The own space has its owner alone: nobody to see here, no members to count. -->
{#if store && !store.missing && !isOwnSpace(workspace.info)}
  <PresenceRoster board={store} onMembers={onOpenMembers} />
{/if}

{#if canShareBoard}
  <Button
    variant="outline"
    size="sm"
    data-testid="share-board"
    aria-haspopup="dialog"
    class="shrink-0 @max-columns/pane:hidden roomy:min-h-touch roomy:min-w-touch"
    onclick={onShareBoard}
  >
    <Share2Icon aria-hidden="true" />
    <span class="sr-only @header/pane:not-sr-only">{m.shell_share()}</span>
  </Button>
{/if}

{#if canRestoreCards}
  <IconButton
    label={m.shell_trash_cards()}
    data-testid="open-card-trash"
    aria-haspopup="dialog"
    class="@max-columns/pane:hidden"
    onclick={onOpenCardTrash}
  >
    <Trash2Icon />
  </IconButton>
{/if}

{#if tools?.share}
  {@const share = tools.share}
  <Button
    variant="outline"
    size="sm"
    data-testid={share.testId}
    aria-haspopup="dialog"
    class="shrink-0 @max-columns/pane:hidden roomy:min-h-touch roomy:min-w-touch"
    onclick={share.onOpen}
  >
    <Share2Icon aria-hidden="true" />
    <span class="sr-only @header/pane:not-sr-only">{share.label}</span>
  </Button>
{/if}

{#if tools?.trash}
  {@const trash = tools.trash}
  <IconButton
    label={trash.label}
    data-testid={trash.testId}
    aria-haspopup="dialog"
    class="@max-columns/pane:hidden"
    onclick={trash.onOpen}
  >
    <Trash2Icon />
  </IconButton>
{/if}

{#if tools?.menu && tools.menu.actions.length > 0}
  {@const menu = tools.menu}
  <ActionMenu title={menu.title} align="end" actions={menu.actions}>
    {#snippet trigger(props: Record<string, unknown>)}
      <IconButton
        {...props}
        label={menu.label}
        data-testid={menu.testId}
        class="@max-columns/pane:hidden"
      >
        <EllipsisIcon />
      </IconButton>
    {/snippet}
  </ActionMenu>
{/if}
