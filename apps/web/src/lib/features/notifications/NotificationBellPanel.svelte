<!--
  Opened list body of `NotificationBell.svelte`: tabs, keyboard/swipe actions,
  and relative timestamps, split into a lazy chunk so the top bar only carries
  the bell button and unread badge until opened.
-->
<script lang="ts">
  import ArchiveIcon from '@lucide/svelte/icons/archive';
  import CalendarCheckIcon from '@lucide/svelte/icons/calendar-check';
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { relativeTime } from '$lib/logic/format.ts';
  import { userDisplayName } from '$lib/logic/users.ts';
  import type { InboxTab, NotificationInbox } from '$lib/state/notification-inbox.svelte.ts';
  import type { Notification } from '$lib/state/notification-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';

  import { listKeys } from './inbox-keys.ts';
  import { notificationText } from './notification-words.ts';
  import NotificationRow from './NotificationRow.svelte';
  import NotificationTabs from './NotificationTabs.svelte';
  import type { RowActions } from './row-actions.ts';

  interface Props {
    mode: 'popover' | 'sheet';
    inbox: NotificationInbox;
    locale: string;
    now: number;
    hrefOf: (notification: Notification) => string;
    sourceOf: (notification: Notification) => string;
    onItemClick: (event: MouseEvent, notification: Notification) => void;
  }

  let { mode, inbox, locale, now, hrefOf, sourceOf, onItemClick }: Props = $props();

  const keysHintId = $props.id();

  function nameOf(notification: Notification): string | undefined {
    const actorId = notification.subject?.actorId;
    const user = actorId ? inbox.people.get(actorId) : undefined;
    return user ? userDisplayName(user) : undefined;
  }

  const actions: RowActions = {
    toggleRead: (notification) => void inbox.toggleRead(notification),
    toggleArchive: (notification) =>
      void (notification.archivedAt === 0
        ? inbox.archive(notification)
        : inbox.unarchive(notification)),
  };

  const canReadAll = $derived(inbox.listed && inbox.items.some((one) => one.readAt === 0));

  const keys = listKeys({
    of: (id) => inbox.items.find((one) => one.id === id),
    ...actions,
    readAll: () => {
      if (canReadAll) void inbox.readAll();
    },
  });
</script>

{#if mode === 'popover'}
  <div class="flex items-center gap-2 border-b px-3 py-2">
    <h2 class="flex-1 font-semibold">{m.notifications_title()}</h2>
    {@render readAll()}
  </div>
  {@render list()}
{:else}
  <Dialog.Header class="shrink-0 flex-row items-center gap-2 border-b py-2 pr-2 pl-4">
    <Dialog.Title class="min-w-0 flex-1 text-base font-semibold">
      {m.notifications_title()}
    </Dialog.Title>
    {@render readAll()}
    <Dialog.Close>
      {#snippet child({ props }: { props: Record<string, unknown> })}
        <IconButton {...props} label={m.ui_close()}>
          <XIcon />
        </IconButton>
      {/snippet}
    </Dialog.Close>
  </Dialog.Header>
  <div class="min-h-0 flex-1 overflow-y-auto">
    {@render list()}
  </div>
{/if}

{#snippet readAll()}
  {#if inbox.tab !== 'archived'}
    <IconButton
      label={m.notifications_archive_read()}
      disabled={!inbox.listed || !inbox.items.some((one) => one.readAt !== 0)}
      data-testid="archive-read-notifications"
      onclick={() => void inbox.archiveRead()}
    >
      <ArchiveIcon />
    </IconButton>
  {/if}
  <Button
    variant="ghost"
    size="sm"
    disabled={!canReadAll}
    data-testid="read-all-notifications"
    onclick={() => void inbox.readAll()}
  >
    {m.notifications_read_all()}
  </Button>
{/snippet}

{#snippet list()}
  <NotificationTabs tab={inbox.tab} onShow={(tab: InboxTab) => void inbox.show(tab)} />
  {#if !inbox.listed}
    <p class="p-4 text-muted-foreground">{m.notifications_loading()}</p>
  {:else if inbox.items.length === 0}
    <p class="p-4 text-muted-foreground" data-testid="no-notifications">
      {inbox.tab === 'all'
        ? m.notifications_empty()
        : inbox.tab === 'archived'
          ? m.notifications_archived_empty()
          : m.notifications_tab_empty()}
    </p>
  {:else}
    <ul class="grid overflow-x-hidden" aria-describedby={keysHintId} {@attach keys}>
      {#each inbox.items as notification (notification.id)}
        {@const unread = notification.readAt === 0}
        <NotificationRow
          {notification}
          text={notificationText(notification.subject, nameOf(notification))}
          href={notification.subject ? hrefOf(notification) : undefined}
          {actions}
          onclick={(event: MouseEvent) => {
            onItemClick(event, notification);
          }}
        >
          {#snippet line()}
            {@render lineOf(notification, unread)}
          {/snippet}
        </NotificationRow>
      {/each}
    </ul>
    <p id={keysHintId} class="hidden px-3 py-2 text-xs text-muted-foreground pointer-fine:block">
      {m.notifications_keys()}
    </p>
  {/if}
{/snippet}

{#snippet lineOf(notification: Notification, unread: boolean)}
  {@const source = sourceOf(notification)}
  <span
    class={['mt-1.5 size-2 shrink-0 rounded-full', unread ? 'bg-primary' : 'bg-transparent']}
    aria-hidden="true"
  ></span>
  <span class="grid min-w-0 flex-1 gap-0.5">
    <span class={['flex items-start gap-1.5', unread && 'font-medium']}>
      {#if notification.subject?.kind === 'review_due' || notification.subject?.kind === 'due_soon' || notification.subject?.kind === 'due_today'}
        <CalendarCheckIcon class="mt-0.5 size-3.5 shrink-0 text-primary" aria-hidden="true" />
      {/if}
      <span>{notificationText(notification.subject, nameOf(notification))}</span>
    </span>
    {#if notification.subject?.agentTokenName}
      <span class="truncate text-xs text-muted-foreground" data-testid="notification-agent">
        {m.agent_badge({ name: notification.subject.agentTokenName })}
      </span>
    {/if}
    {#if source}
      <span class="truncate text-xs text-muted-foreground" data-testid="notification-source">
        {source}
      </span>
    {/if}
    <span class="text-xs text-muted-foreground">
      {relativeTime(notification.updatedAt, locale, Math.max(now, notification.updatedAt))}
      {#if unread}<span class="sr-only">· {m.notifications_unread()}</span>{/if}
    </span>
  </span>
{/snippet}
