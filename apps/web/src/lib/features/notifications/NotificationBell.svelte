<!--
  The bell of the top bar: how many notifications the reader has not read,
  and, opened, the newest of them, the unread marked (`NotificationBellPanel`,
  loaded on first open). One is a link to its card or page: a plain click goes
  there (`onGo`, which marks it read), and ⌘/Ctrl or a middle click opens it
  in a new tab as any link does. "Mark all as read" marks those shown and what
  came before them.

  The count and the list come from the inbox (`NotificationInbox`), which
  keeps them up to date while the page is open; the list is read when the
  bell is opened.

  Each says under it whose agent did it, where an agent did (its token's
  name), and where it happened: the board, wiki or course, and the
  organization (`sourceOf`). In a narrow pane (a phone) the bell opens the
  same list as a sheet of the whole screen.

  The list is sorted as a mail inbox is: tabs of the inbox, the unread, the
  mentions, the cards given and the archive (`NotificationTabs`); each line
  marked read or unread and put away or back by its menu, a swipe of a
  finger (`NotificationRow`), or a key while the list has the focus (J and
  K, the arrows, Enter, E, U, ⇧U: `inbox-keys.ts`); and every one read put
  away at once.
-->
<script lang="ts" module>
  import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

  export const notificationPanelChunk = new LazyChunk(
    () => import('./NotificationBellPanel.svelte'),
  );
</script>

<script lang="ts">
  import BellIcon from '@lucide/svelte/icons/bell';
  import XIcon from '@lucide/svelte/icons/x';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import LazySurface from '$lib/components/lazy-dialog/LazySurface.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { closeOnBack } from '$lib/layout/back.svelte.ts';
  import { pane } from '$lib/layout/room.svelte.ts';
  import type { NotificationInbox } from '$lib/state/notification-inbox.svelte.ts';
  import type { Notification } from '$lib/state/notification-types.ts';
  import { Button } from '$lib/ui/button/index.js';
  import * as Dialog from '$lib/ui/dialog/index.js';
  import * as Popover from '$lib/ui/popover/index.js';

  import { bellLabel, unreadBadge } from './notification-words.ts';

  interface Props {
    inbox: NotificationInbox;
    /** The language times are written in. */
    locale: string;
    /** The address of a notification's card or page, for its link. */
    hrefOf: (notification: Notification) => string;
    /** Goes to a notification's card or page; the bell has closed by then. */
    onGo: (notification: Notification) => void;
    /** Where a notification happened, "board · organization"; empty where that is not known. */
    sourceOf: (notification: Notification) => string;
    /** Optional chunk override for deterministic intent-prefetch tests. */
    chunk?: typeof notificationPanelChunk | undefined;
    /** Whether pointer/focus intent may warm the panel chunk (false while locked/signed-out). */
    canPrefetch?: boolean | undefined;
  }

  let {
    inbox,
    locale,
    hrefOf,
    onGo,
    sourceOf,
    chunk: panelChunk = notificationPanelChunk,
    canPrefetch = true,
  }: Props = $props();

  /** The list as a sheet of the whole screen, as a narrow pane opens it. */
  let sheet = $state(false);
  let open = $state(false);
  let now = $state(Date.now());
  let went = false;

  const label = $derived(bellLabel(inbox.unread));

  // The back button closes the sheet, as the other dialogs: the page under it stays.
  closeOnBack(
    () => sheet,
    () => {
      sheetToggled(false);
    },
  );

  function toggled(next: boolean): void {
    if (next) panelChunk.ensure();
    if (next && pane.measured && !pane.columns) {
      sheetToggled(true);
      return;
    }
    open = next;
    shown(next);
  }

  function sheetToggled(next: boolean): void {
    if (next) panelChunk.ensure();
    sheet = next;
    shown(next);
  }

  function shown(next: boolean): void {
    if (next) {
      went = false;
      now = Date.now();
      void inbox.open();
    } else {
      inbox.close();
    }
  }

  function onItemClick(event: MouseEvent, notification: Notification): void {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return;
    event.preventDefault();
    went = true;
    [open, sheet] = [false, false];
    inbox.close();
    onGo(notification);
  }

  function onCloseAutoFocus(event: Event): void {
    if (!went) return;
    went = false;
    event.preventDefault();
  }
  function warmPanel(): void {
    if (!canPrefetch) return;
    panelChunk.load();
  }
</script>

<Popover.Root bind:open={() => open, toggled}>
  <Popover.Trigger>
    {#snippet child({ props }: { props: Record<string, unknown> })}
      <IconButton
        {...props}
        {label}
        data-testid="open-notifications"
        class="relative"
        onpointerenter={(event: PointerEvent) => {
          (props.onpointerenter as ((e: PointerEvent) => void) | undefined)?.(event);
          warmPanel();
        }}
        onfocusin={(event: FocusEvent) => {
          (props.onfocusin as ((e: FocusEvent) => void) | undefined)?.(event);
          warmPanel();
        }}
      >
        <BellIcon />
        {#if inbox.unread > 0}
          <span
            class="absolute top-0.5 right-0.5 min-w-4 rounded-full bg-primary px-1 text-[0.625rem] leading-4 font-semibold text-primary-foreground tabular-nums"
            data-testid="unread-notifications"
            aria-hidden="true"
          >
            {unreadBadge(inbox.unread)}
          </span>
        {/if}
      </IconButton>
    {/snippet}
  </Popover.Trigger>
  <Popover.Content
    align="end"
    role="dialog"
    aria-label={m.notifications_title()}
    data-testid="notifications"
    {onCloseAutoFocus}
    class="max-h-[min(32rem,calc(100dvh-4rem))] w-[min(24rem,calc(100vw-1rem-var(--safe-left)-var(--safe-right)))] gap-0 overflow-y-auto p-0"
  >
    {#if !panelChunk.value}
      <div class="flex items-center gap-2 border-b px-3 py-2">
        <h2 class="flex-1 font-semibold">{m.notifications_title()}</h2>
        <Button variant="ghost" size="sm" disabled data-testid="read-all-notifications">
          {m.notifications_read_all()}
        </Button>
      </div>
    {/if}
    <LazySurface chunk={panelChunk} loadingLabel={m.notifications_loading()}>
      {#snippet children(Panel)}
        <Panel mode="popover" {inbox} {locale} {now} {hrefOf} {sourceOf} {onItemClick} />
      {/snippet}
    </LazySurface>
  </Popover.Content>
</Popover.Root>

<Dialog.Root bind:open={() => sheet, sheetToggled}>
  <Dialog.Content
    data-testid="notifications"
    showCloseButton={false}
    {onCloseAutoFocus}
    class="top-0 left-0 flex h-dvh max-w-none translate-x-0 translate-y-0 flex-col gap-0 rounded-none p-0 pt-(--safe-top) pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) ring-0 sm:max-w-none"
  >
    {#if !panelChunk.value}
      <Dialog.Header class="shrink-0 flex-row items-center gap-2 border-b py-2 pr-2 pl-4">
        <Dialog.Title class="min-w-0 flex-1 text-base font-semibold">
          {m.notifications_title()}
        </Dialog.Title>
        <Button variant="ghost" size="sm" disabled data-testid="read-all-notifications">
          {m.notifications_read_all()}
        </Button>
        <Dialog.Close>
          {#snippet child({ props }: { props: Record<string, unknown> })}
            <IconButton {...props} label={m.ui_close()}>
              <XIcon />
            </IconButton>
          {/snippet}
        </Dialog.Close>
      </Dialog.Header>
    {/if}
    <LazySurface chunk={panelChunk} loadingLabel={m.notifications_loading()}>
      {#snippet children(Panel)}
        <Panel mode="sheet" {inbox} {locale} {now} {hrefOf} {sourceOf} {onItemClick} />
      {/snippet}
    </LazySurface>
  </Dialog.Content>
</Dialog.Root>
