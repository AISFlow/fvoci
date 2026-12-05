<!--
  The pane of a workspace with nothing in it yet. Headed by the workspace's
  name (the reader's own space: what it is, theirs alone, shown to others by a
  public link only), it says what can be made here, one line each, and leads
  to making one (`onAddBoard`, the shell's picker). In a shared workspace
  whose reader keeps a diary, it says the diary is in their own space; to its
  administrator it offers to invite members (`onInvite`, the people dialog).
-->
<script lang="ts">
  import PlusIcon from '@lucide/svelte/icons/plus';
  import UserPlusIcon from '@lucide/svelte/icons/user-plus';
  import UserRoundIcon from '@lucide/svelte/icons/user-round';
  import UsersRoundIcon from '@lucide/svelte/icons/users-round';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import type { NewKind } from '$lib/state/new-container.ts';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    /** The workspace is the reader's own space. */
    own: boolean;
    /** The name of a shared workspace, its heading. */
    name?: string | undefined;
    /** What can be made here, in the order the picker offers it. */
    kinds?: readonly NewKind[];
    /** The reader keeps diaries, in their own space alone. */
    diary?: boolean;
    /** Opens the picker of what to make; left out where the reader makes nothing. */
    onAddBoard?: (() => void) | undefined;
    /** Opens the people of the workspace; left out where the reader invites nobody. */
    onInvite?: (() => void) | undefined;
  }

  let { own, name, kinds = ['board'], diary = false, onAddBoard, onInvite }: Props = $props();
  nameWindow(() => [own ? m.own_space_name() : undefined]);

  /** A trip is not among `kinds` (`newKinds`): the picker offers it. */
  const KINDS: Record<Exclude<NewKind, 'trip'>, { name: () => string; hint: () => string }> = {
    board: { name: m.new_kind_board, hint: m.new_kind_board_hint },
    wiki: { name: m.new_kind_wiki, hint: m.new_kind_wiki_hint },
    course: { name: m.new_kind_course, hint: m.new_kind_course_hint },
    diary: { name: m.new_kind_diary, hint: m.new_kind_diary_hint },
  };
</script>

<div class="grid h-full place-items-center p-6 text-center" data-testid="workspace-start">
  <div class="flex w-full max-w-sm min-w-0 flex-col items-center gap-3">
    {#if own}
      <UserRoundIcon class="size-8 text-muted-foreground" aria-hidden="true" />
      <h1 class="text-lg font-semibold">{m.own_space_name()}</h1>
      <p class="text-muted-foreground">{m.own_space_start()}</p>
    {:else}
      <UsersRoundIcon class="size-8 text-muted-foreground" aria-hidden="true" />
      {#if name}
        <h1 class="max-w-full text-lg font-semibold wrap-anywhere">{name}</h1>
      {/if}
      <p class="text-muted-foreground">{m.app_no_boards()}</p>
    {/if}
    {#if onAddBoard && kinds.length > 0}
      <ul
        class="grid w-full gap-1 rounded-md border p-3 text-left text-sm"
        aria-label={m.workspace_start_kinds()}
        data-testid="workspace-start-kinds"
      >
        {#each kinds as kind (kind)}
          {#if kind !== 'trip'}
            <li>
              <span class="font-medium">{KINDS[kind].name()}</span>
              <span class="text-muted-foreground"> · {KINDS[kind].hint()}</span>
            </li>
          {/if}
        {/each}
      </ul>
    {/if}
    {#if !own && diary}
      <p class="text-xs text-muted-foreground" data-testid="workspace-start-diary">
        {m.workspace_start_diary()}
      </p>
    {/if}
    <div class="mt-1 flex flex-wrap justify-center gap-2">
      {#if onAddBoard}
        <Button class="roomy:min-h-touch" data-testid="workspace-start-add" onclick={onAddBoard}>
          <PlusIcon aria-hidden="true" />
          {m.shell_add_board()}
        </Button>
      {/if}
      {#if onInvite}
        <Button
          variant="outline"
          class="roomy:min-h-touch"
          aria-haspopup="dialog"
          data-testid="workspace-start-invite"
          onclick={onInvite}
        >
          <UserPlusIcon aria-hidden="true" />
          {m.workspace_start_invite()}
        </Button>
      {/if}
    </div>
  </div>
</div>
