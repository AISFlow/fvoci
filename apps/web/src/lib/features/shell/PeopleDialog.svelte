<!--
  The people of the workspace, in a dialog the sidebar opens for who administers
  it. What it shows is `PeoplePanel.svelte`, made anew each time it opens.
  While the link of an invitation made here is shown and was neither copied nor
  mailed, `Esc`, a press outside, its close button and "back" ask first
  (`close-guard.svelte.ts`): the link is not shown again.
-->
<script lang="ts">
  import XIcon from '@lucide/svelte/icons/x';

  import CloseGuardDialog from '$lib/components/close-guard/CloseGuardDialog.svelte';
  import { provideCloseGuard } from '$lib/components/close-guard/close-guard.svelte.ts';
  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { nameOfWorkspace } from '$lib/components/workspace-name.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { People } from '$lib/state/people-types.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import PeoplePanel from './PeoplePanel.svelte';
  import TeamsPanel from './TeamsPanel.svelte';
  import { administers, isGuest } from '$lib/state/people.ts';

  interface Props {
    open: boolean;
    workspace: Workspace;
    people: People;
    /** The whole address of the page of an invitation, by its token. */
    inviteLink: (token: string) => string;
  }

  let { open = $bindable(), workspace, people, inviteLink }: Props = $props();

  const workspaceName = $derived(nameOfWorkspace(workspace.info, m.shell_workspace_unnamed));
  const close = (): void => {
    open = false;
  };
  // The back button closes it, as the other dialogs: the page under it stays.
  const guard = provideCloseGuard(() => open, close);
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="flex max-h-[min(calc(90dvh-var(--keyboard)),44rem)] flex-col gap-0 p-0 sm:max-w-lg"
    showCloseButton={false}
    data-testid="people-dialog"
    onEscapeKeydown={(event: KeyboardEvent) => {
      guard.intercept(event, close);
    }}
    onInteractOutside={(event: Event) => {
      guard.intercept(event, close);
    }}
  >
    <Dialog.Header class="flex-row items-center gap-2 border-b p-4">
      <div class="min-w-0 flex-1">
        <Dialog.Title>{m.people_title()}</Dialog.Title>
        <Dialog.Description>
          {administers(workspace)
            ? m.people_description({ workspace: workspaceName })
            : m.groups_description({ workspace: workspaceName })}
        </Dialog.Description>
      </div>
      <IconButton
        label={m.ui_close()}
        onclick={() => {
          guard.close(close);
        }}
      >
        <XIcon />
      </IconButton>
    </Dialog.Header>
    {#if open}
      {#if administers(workspace)}
        <PeoplePanel {workspace} {people} {inviteLink} />
      {:else if !isGuest(workspace) && people.teams}
        <div class="min-h-0 overflow-y-auto p-4">
          <TeamsPanel {workspace} {people} teams={people.teams} />
        </div>
      {/if}
    {/if}
  </Dialog.Content>
</Dialog.Root>

<CloseGuardDialog {guard} />
