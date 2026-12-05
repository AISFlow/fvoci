<!--
  Personal `.ics` calendar subscription management in Account Settings:
  lets the reader issue a secret live feed URL for Apple Calendar (`webcal://`)
  and Google Calendar (`https://`), rotate it with a warning that the existing
  link will stop working immediately, or revoke it. Plaintext URLs are shown
  only once immediately after issuance or rotation and cleared when dismissed;
  closing the settings before either was copied is asked about (`holdClose`).
-->
<script lang="ts">
  import { onMount, tick } from 'svelte';

  import { holdClose } from '$lib/components/close-guard/close-guard.svelte.ts';
  import ConfirmDialog from '$lib/components/confirm/ConfirmDialog.svelte';
  import CopyButton from '$lib/components/copy-button/CopyButton.svelte';
  import { getLocale } from '$lib/i18n/paraglide/runtime.js';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { CalendarFeedStatus, IssuedCalendarFeed } from '$lib/state/calendar-feed.ts';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    read: () => Promise<CalendarFeedStatus>;
    issue: () => Promise<IssuedCalendarFeed>;
    revoke: () => Promise<void>;
  }

  let { read, issue, revoke }: Props = $props();

  const uid = $props.id();
  let feed = $state.raw<CalendarFeedStatus | undefined>(undefined);
  let issued = $state.raw<IssuedCalendarFeed | undefined>(undefined);
  let unread = $state(false);
  let busy = $state(false);
  let copied = $state<'https' | 'webcal' | undefined>(undefined);
  let status = $state('');
  let problem = $state('');
  let actionRef = $state<HTMLElement | null>(null);
  let asked = $state<'rotate' | 'revoke' | undefined>(undefined);
  let asking = $state(false);
  let seq = 0;

  const dates = $derived(new Intl.DateTimeFormat(getLocale(), { dateStyle: 'medium' }));
  holdClose(() => (issued && copied === undefined ? 'secret' : undefined));

  async function load(): Promise<void> {
    const token = ++seq;
    unread = false;
    try {
      const next = await read();
      if (token === seq) {
        feed = next;
        unread = false;
      }
    } catch {
      if (token === seq) {
        feed = undefined;
        unread = true;
      }
    }
  }

  onMount(() => {
    void load();
    return () => {
      seq += 1;
    };
  });

  function focusIssued(current: IssuedCalendarFeed) {
    return (node: HTMLElement): void => {
      if (current.httpsUrl) node.focus();
    };
  }

  async function createOrRotate(): Promise<void> {
    if (busy) return;
    const token = ++seq;
    busy = true;
    problem = '';
    status = '';
    try {
      const created = await issue();
      if (token !== seq) return;
      issued = created;
      copied = undefined;
      feed = { active: true, createdAt: created.createdAt };
      status = m.account_calendar_feed_issued_status();
    } catch {
      if (token === seq) problem = m.account_calendar_feed_failed();
    } finally {
      if (token === seq) busy = false;
    }
  }

  async function revokeFeed(): Promise<void> {
    if (busy) return;
    const token = ++seq;
    busy = true;
    problem = '';
    status = '';
    let revoked = false;
    try {
      await revoke();
      if (token !== seq) return;
      issued = undefined;
      copied = undefined;
      feed = { active: false };
      status = m.account_calendar_feed_revoked_status();
      revoked = true;
    } catch {
      if (token === seq) problem = m.account_calendar_feed_failed();
    } finally {
      if (token === seq) busy = false;
    }
    if (revoked) {
      await tick();
      if (token === seq) actionRef?.focus();
    }
  }

  /** One of the addresses was copied: the reader has the feed. */
  function copiedUrl(kind: 'https' | 'webcal'): void {
    problem = '';
    copied = kind;
  }

  function copyFailed(): void {
    problem = m.account_calendar_feed_copy_failed();
  }

  function ask(action: 'rotate' | 'revoke'): void {
    asked = action;
    asking = true;
  }

  function dismissIssued(): void {
    issued = undefined;
    copied = undefined;
    status = '';
    actionRef?.focus();
  }
</script>

<section class="grid gap-3 border-t pt-4" aria-labelledby="{uid}-title" data-testid="calendar-feed">
  <div class="grid min-w-0 gap-0.5">
    <h3 id="{uid}-title" class="font-medium">{m.account_calendar_feed_title()}</h3>
    <p class="text-xs text-muted-foreground">{m.account_calendar_feed_hint()}</p>
  </div>

  <p class="text-sm text-muted-foreground empty:hidden" role="status">{status}</p>
  <p class="text-sm text-destructive empty:hidden" role="alert">{problem}</p>

  {#if issued}
    <div
      {@attach focusIssued(issued)}
      tabindex="-1"
      class="grid min-w-0 gap-3 rounded-md border p-3 outline-none"
      data-testid="calendar-feed-issued"
    >
      <p class="text-xs text-muted-foreground">{m.account_calendar_feed_once_warning()}</p>

      <div class="grid min-w-0 gap-1.5">
        <p id="{uid}-https" class="text-sm font-medium">{m.account_calendar_feed_https_label()}</p>
        <div
          role="group"
          aria-labelledby="{uid}-https"
          class="flex min-w-0 flex-wrap items-center gap-2"
        >
          <code
            class="min-w-0 flex-1 overflow-x-auto rounded bg-muted p-2 font-mono text-xs break-all"
            translate="no"
            data-testid="calendar-feed-https-url"
          >
            {issued.httpsUrl}
          </code>
          <CopyButton
            class="shrink-0"
            text={issued.httpsUrl}
            label={m.account_calendar_feed_copy()}
            testId="calendar-feed-copy-https"
            onCopied={() => {
              copiedUrl('https');
            }}
            onFailed={copyFailed}
          />
        </div>
      </div>

      <div class="grid min-w-0 gap-1.5">
        <p id="{uid}-webcal" class="text-sm font-medium">
          {m.account_calendar_feed_webcal_label()}
        </p>
        <div
          role="group"
          aria-labelledby="{uid}-webcal"
          class="flex min-w-0 flex-wrap items-center gap-2"
        >
          <code
            class="min-w-0 flex-1 overflow-x-auto rounded bg-muted p-2 font-mono text-xs break-all"
            translate="no"
            data-testid="calendar-feed-webcal-url"
          >
            {issued.webcalUrl}
          </code>
          <CopyButton
            class="shrink-0"
            text={issued.webcalUrl}
            label={m.account_calendar_feed_copy()}
            testId="calendar-feed-copy-webcal"
            onCopied={() => {
              copiedUrl('webcal');
            }}
            onFailed={copyFailed}
          />
        </div>
      </div>

      <Button
        variant="outline"
        class="justify-self-start roomy:min-h-touch"
        onclick={dismissIssued}
        data-testid="calendar-feed-done"
      >
        {m.account_calendar_feed_done()}
      </Button>
    </div>
  {/if}

  {#if unread}
    <div class="flex min-h-8 flex-wrap items-center gap-3 roomy:min-h-touch">
      <p class="min-w-0 flex-1 text-sm" role="alert">{m.app_problem_load()}</p>
      <Button variant="outline" class="roomy:min-h-touch" onclick={() => void load()}>
        {m.app_retry()}
      </Button>
    </div>
  {:else if feed === undefined}
    <p class="text-sm text-muted-foreground">{m.app_loading()}</p>
  {:else if feed.active}
    <div class="grid min-w-0 gap-2" data-testid="calendar-feed-active">
      <div class="grid min-w-0 gap-0.5 text-xs text-muted-foreground">
        <p class="text-sm font-medium text-foreground">{m.account_calendar_feed_active()}</p>
        <p>
          {#if feed.createdAt !== undefined}
            {m.account_calendar_feed_created({ date: dates.format(feed.createdAt) })} ·
          {/if}
          {#if feed.lastUsedAt !== undefined}
            {m.account_calendar_feed_last_used({ date: dates.format(feed.lastUsedAt) })}
          {:else}
            {m.account_calendar_feed_never_used()}
          {/if}
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          bind:ref={actionRef}
          variant="outline"
          class="roomy:min-h-touch"
          disabled={busy}
          onclick={() => {
            ask('rotate');
          }}
          data-testid="calendar-feed-rotate"
        >
          {m.account_calendar_feed_rotate()}
        </Button>
        <Button
          variant="outline"
          class="roomy:min-h-touch"
          disabled={busy}
          onclick={() => {
            ask('revoke');
          }}
          data-testid="calendar-feed-revoke"
        >
          {m.account_calendar_feed_revoke()}
        </Button>
      </div>
    </div>
  {:else}
    <div class="flex min-h-8 flex-wrap items-center gap-3 roomy:min-h-touch">
      <p class="min-w-0 flex-1 text-sm text-muted-foreground">
        {m.account_calendar_feed_inactive()}
      </p>
      <Button
        bind:ref={actionRef}
        variant="outline"
        class="roomy:min-h-touch"
        disabled={busy}
        onclick={() => void createOrRotate()}
        data-testid="calendar-feed-issue"
      >
        {m.account_calendar_feed_issue()}
      </Button>
    </div>
  {/if}
</section>

<ConfirmDialog
  bind:open={asking}
  title={asked === 'rotate'
    ? m.account_calendar_feed_rotate_title()
    : m.account_calendar_feed_revoke_title()}
  description={asked === 'rotate'
    ? m.account_calendar_feed_rotate_info()
    : m.account_calendar_feed_revoke_info()}
  confirmLabel={asked === 'rotate'
    ? m.account_calendar_feed_rotate()
    : m.account_calendar_feed_revoke()}
  destructive
  focusAfter={() => actionRef}
  onConfirm={() => {
    if (asked === 'rotate') void createOrRotate();
    else if (asked === 'revoke') void revokeFeed();
  }}
/>
