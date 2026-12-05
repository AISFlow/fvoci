<!--
  The tools of the workspace in the sidebar: the first diary of the own space,
  the trash, its people, the reader's time, the organization and the operator
  console, each where the reader has it. Beside the board they stand at its
  foot (`Sidebar.svelte`), the diary over "Add" and the rest under it (`part`).
  In a phone's drawer (`part="drawer"`) they end the list that scrolls, set off
  by a line, so that the foot keeps only "Add", the workspaces and the account
  and the list keeps its room.
-->
<script lang="ts">
  import BuildingIcon from '@lucide/svelte/icons/building-2';
  import ClockIcon from '@lucide/svelte/icons/clock';
  import NotebookPenIcon from '@lucide/svelte/icons/notebook-pen';
  import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
  import Trash2Icon from '@lucide/svelte/icons/trash-2';
  import UsersIcon from '@lucide/svelte/icons/users';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { administers, isGuest, peopleOf } from '$lib/state/people.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import SidebarNavButton from './SidebarNavButton.svelte';

  interface Props {
    workspace: Workspace;
    /** `diary` and `rest` beside the board, around "Add"; `drawer` all of them, at the end of the list. */
    part: 'diary' | 'rest' | 'drawer';
    ownSpace: boolean;
    firstDiaryOffered: boolean;
    meTime: boolean;
    timeHref: string | undefined;
    orgHref: string | undefined;
    onOpenDiary: () => void;
    onOpenTrash: () => void;
    onOpenPeople: () => void;
    onOpenTime: (() => void) | undefined;
    onOpenOperatorAdmin: (() => void) | undefined;
  }

  let {
    workspace,
    part,
    ownSpace,
    firstDiaryOffered,
    meTime,
    timeHref,
    orgHref,
    onOpenDiary,
    onOpenTrash,
    onOpenPeople,
    onOpenTime,
    onOpenOperatorAdmin,
  }: Props = $props();

  const ROW =
    'flex min-h-8 w-full items-center gap-2 rounded-md px-2 text-left hover:bg-sidebar-accent roomy:min-h-touch';

  /** The workspace is open to the session, and the reader more than a guest in it. */
  const makes = $derived(Boolean(workspace.info) && !isGuest(workspace));
  const access = $derived(peopleOf(workspace));
  const shows = $derived({
    diary: makes && firstDiaryOffered,
    people:
      access !== undefined &&
      !isGuest(workspace) &&
      !ownSpace &&
      (administers(workspace) || Boolean(access.people.teams)),
    time: Boolean(timeHref && workspace.me?.id),
    organization: Boolean(orgHref) && !ownSpace,
    operator: workspace.me?.isAdmin === true && onOpenOperatorAdmin !== undefined,
  });
  /** Anything to show in the drawer: else no line sets off nothing. */
  const any = $derived(makes || Object.values(shows).some(Boolean));
</script>

{#snippet diary()}
  {#if shows.diary}
    <button type="button" data-testid="open-diary" class={ROW} onclick={onOpenDiary}>
      <NotebookPenIcon class="size-5 shrink-0 p-0.5" aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">{m.shell_open_diary()}</span>
    </button>
  {/if}
{/snippet}

{#snippet rest()}
  {#if makes}
    <button
      type="button"
      data-testid="open-trash"
      aria-haspopup="dialog"
      class={ROW}
      onclick={onOpenTrash}
    >
      <Trash2Icon class="size-5 shrink-0 p-0.5" aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">{m.shell_trash()}</span>
    </button>
  {/if}
  {#if shows.people}
    <button
      type="button"
      data-testid="open-people"
      aria-haspopup="dialog"
      class={ROW}
      onclick={onOpenPeople}
    >
      <UsersIcon class="size-5 shrink-0 p-0.5" aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">{m.people_title()}</span>
    </button>
  {/if}
  {#if shows.time}
    <SidebarNavButton
      testId="open-my-time"
      active={meTime}
      label={m.time_title()}
      onclick={() => onOpenTime?.()}
      icon={ClockIcon}
    />
  {/if}
  {#if shows.organization}
    <a href={orgHref} data-testid="open-organization" class={ROW}>
      <BuildingIcon class="size-5 shrink-0 p-0.5" aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">{m.shell_organization()}</span>
    </a>
  {/if}
  {#if shows.operator && onOpenOperatorAdmin}
    <SidebarNavButton
      testId="open-operator-admin"
      active={false}
      label={m.shell_operator_admin()}
      onclick={onOpenOperatorAdmin}
      icon={ShieldCheckIcon}
    />
  {/if}
{/snippet}

{#if part === 'diary'}
  {@render diary()}
{:else if part === 'rest'}
  {@render rest()}
{:else if any}
  <div class="mt-2 border-t pt-2" data-testid="sidebar-drawer-tools">
    {@render diary()}
    {@render rest()}
  </div>
{/if}
