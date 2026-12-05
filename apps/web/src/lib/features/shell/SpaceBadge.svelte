<!--
  Where the page is, at the head of the top bar: the reader's own space with a
  lock (clicking opens a privacy reassurance popover explaining operator/org
  isolation and 0% external AI/webhook transmission), a shared space by its
  organization's name (`space-names.ts`, from where two kanban columns fit),
  and "Guest" for a reader who is only a guest there.
-->
<script lang="ts">
  import BanIcon from '@lucide/svelte/icons/ban';
  import LinkIcon from '@lucide/svelte/icons/link';
  import LockIcon from '@lucide/svelte/icons/lock';
  import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { insets, pane } from '$lib/layout/room.svelte.ts';
  import { isOwnSpace } from '$lib/state/backend.ts';
  import { organizationNames } from '$lib/state/organization-names.svelte.ts';
  import { isGuest } from '$lib/state/people.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';
  import * as Popover from '$lib/ui/popover/index.js';

  import { spaceName } from './space-names.ts';

  let { workspace }: { workspace: Workspace } = $props();

  const uid = $props.id();
  let privacyOpen = $state(false);

  const orgNames = $derived(organizationNames(workspace));
  $effect(() => {
    orgNames.follow(workspace.workspaces);
  });

  const shown = $derived(workspace.info);
  const name = $derived(
    spaceName(shown, workspace.workspaces, (orgId: string | undefined) => orgNames.of(orgId)),
  );
  const guest = $derived(isGuest(workspace));
</script>

{#if shown && (isOwnSpace(shown) || guest || pane.columns)}
  <span class="flex min-w-0 shrink-[2] items-center gap-1 pl-1" data-testid="space-badge">
    {#if isOwnSpace(shown)}
      <Popover.Root bind:open={privacyOpen}>
        <Popover.Trigger>
          {#snippet child({ props }: { props: Record<string, unknown> })}
            <button
              {...props}
              type="button"
              data-own-space
              data-testid="own-space-badge"
              aria-label={m.own_space_privacy_trigger({ name })}
              class="inline-flex min-h-8 shrink-0 items-center justify-center gap-1 rounded-md px-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground roomy:min-h-touch roomy:min-w-touch"
            >
              <LockIcon class="size-4 shrink-0" aria-hidden="true" />
              <span class="sr-only @columns/pane:not-sr-only">{name}</span>
            </button>
          {/snippet}
        </Popover.Trigger>
        <Popover.Content
          align="start"
          collisionPadding={insets.collisionPadding}
          aria-labelledby="{uid}-privacy-title"
          class="w-80 max-w-[calc(100vw-1.5rem-var(--safe-left)-var(--safe-right))] gap-2.5 p-3.5"
          data-testid="own-space-privacy-popover"
        >
          <div class="flex items-start justify-between gap-2">
            <div class="flex items-center gap-1.5">
              <ShieldCheckIcon class="size-4 shrink-0 text-primary" aria-hidden="true" />
              <h2
                id="{uid}-privacy-title"
                class="text-sm leading-snug font-semibold text-foreground"
              >
                {m.own_space_privacy_title()}
              </h2>
            </div>
            <Popover.Close>
              {#snippet child({ props }: { props: Record<string, unknown> })}
                <IconButton
                  {...props}
                  label={m.ui_close()}
                  data-testid="close-own-space-privacy"
                  class="-mt-1 -mr-1 shrink-0 text-muted-foreground"
                >
                  <XIcon />
                </IconButton>
              {/snippet}
            </Popover.Close>
          </div>
          <ul class="grid gap-2 text-xs leading-relaxed text-muted-foreground">
            <li class="flex items-start gap-2">
              <LockIcon class="mt-0.5 size-3.5 shrink-0 text-foreground" aria-hidden="true" />
              <span>{m.own_space_privacy_no_admins()}</span>
            </li>
            <li class="flex items-start gap-2">
              <BanIcon class="mt-0.5 size-3.5 shrink-0 text-foreground" aria-hidden="true" />
              <span>{m.own_space_privacy_no_ai()}</span>
            </li>
            <li class="flex items-start gap-2">
              <LinkIcon class="mt-0.5 size-3.5 shrink-0 text-foreground" aria-hidden="true" />
              <span>{m.own_space_privacy_links()}</span>
            </li>
          </ul>
        </Popover.Content>
      </Popover.Root>
    {:else}
      <span class="min-w-0 truncate text-sm text-muted-foreground">
        {name}
      </span>
    {/if}
    {#if guest}
      <span
        class="shrink-0 rounded-md border px-1.5 py-0.5 text-xs text-muted-foreground"
        data-testid="guest-badge"
      >
        {m.people_role_guest()}
      </span>
    {/if}
    <span aria-hidden="true" class="hidden text-muted-foreground/60 @columns/pane:inline">/</span>
  </span>
{/if}
