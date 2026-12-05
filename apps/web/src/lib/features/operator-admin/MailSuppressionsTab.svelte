<!--
  Tab 5 of `/admin`: the suppression list of outgoing mail. An address is posted to be
  looked up or suppressed, and is never shown back: the list names each address by its
  keyed digest. Looking up, suppressing and lifting take the reason the form holds,
  and the server records each one in `operator_audit_log`.
-->
<script lang="ts">
  import MailXIcon from '@lucide/svelte/icons/mail-x';
  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
  import SearchIcon from '@lucide/svelte/icons/search';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { MailEventSource, MailSuppressionReason } from '$lib/state/compliance-types.ts';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Badge } from '$lib/ui/badge/index.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Input } from '$lib/ui/input/index.js';
  import { Label } from '$lib/ui/label/index.js';

  import { formatOperatorTimestamp, operatorErrorMessage } from './operator-export.ts';

  interface Props {
    store: OperatorAdminStore;
    locale: string;
    timeZone: string;
  }

  let { store, locale, timeZone }: Props = $props();

  const uid = $props.id();
  const mail = $derived(store.mail);
  const listProblem = $derived(mail.error ? operatorErrorMessage(mail.error) : '');

  let address = $state('');
  let reason = $state('');
  let working = $state(false);
  let problem = $state('');
  /** How often the address was edited: not shown, so not reactive. */
  let edits = 0;

  const REASON_LABELS: Record<MailSuppressionReason, () => string> = {
    hard_bounce: m.operator_mail_reason_hard_bounce,
    complaint: m.operator_mail_reason_complaint,
    manual: m.operator_mail_reason_manual,
    soft_bounce_threshold: m.operator_mail_reason_soft_bounce_threshold,
  };

  const SOURCE_LABELS: Record<MailEventSource, () => string> = {
    ses: m.operator_mail_source_ses,
    oci: m.operator_mail_source_oci,
    cloudflare: m.operator_mail_source_cloudflare,
    relay: m.operator_mail_source_relay,
    operator: m.operator_mail_source_operator,
  };

  interface FormFields {
    address: string;
    reason: string;
  }

  /**
   * Runs `action` with the form's trimmed fields, saying what is missing or went
   * wrong; a missing field takes the focus, also from a row's button.
   */
  async function run(needsAddress: boolean, action: (fields: FormFields) => Promise<unknown>) {
    if (working) return;
    const input = { address: address.trim(), reason: reason.trim() };
    if (needsAddress && input.address === '') {
      problem = m.operator_mail_address_required();
      document.getElementById(`${uid}-address`)?.focus();
      return;
    }
    if (input.reason === '') {
      problem = m.operator_reason_required();
      document.getElementById(`${uid}-reason`)?.focus();
      return;
    }
    working = true;
    problem = '';
    const editsBefore = edits;
    try {
      await action(input);
    } catch (error) {
      // A refusal of the address the form named before an edit is of none it names now.
      if (!needsAddress || edits === editsBefore) problem = operatorErrorMessage(error);
    } finally {
      working = false;
    }
  }

  /** Takes the address typed: an answer shown, or under way, is of the one before. */
  function editAddress(value: string): void {
    address = value;
    edits += 1;
    mail.forgetLookup();
  }

  function lookUp(event: SubmitEvent): void {
    event.preventDefault();
    void run(true, (input) => mail.lookUp(input.address, input.reason));
  }

  function time(ms: number): string {
    return formatOperatorTimestamp(ms, locale, timeZone, m.operator_none());
  }
</script>

<div class="grid gap-6" data-testid="operator-mail-tab">
  <section class="grid gap-4 rounded-lg border bg-card p-5" aria-labelledby="{uid}-title">
    <div class="grid gap-1">
      <h2 id="{uid}-title" class="text-base font-semibold">{m.operator_mail_title()}</h2>
      <p class="text-sm text-muted-foreground">{m.operator_mail_description()}</p>
    </div>

    <form class="grid gap-3 sm:grid-cols-2" onsubmit={lookUp}>
      <div class="grid gap-1.5">
        <Label for="{uid}-address">{m.operator_mail_address_label()}</Label>
        <Input
          id="{uid}-address"
          type="email"
          autocomplete="off"
          bind:value={() => address, editAddress}
          placeholder={m.operator_mail_address_placeholder()}
          data-testid="operator-mail-address"
          class="roomy:h-touch roomy:text-base"
        />
      </div>
      <div class="grid gap-1.5">
        <Label for="{uid}-reason">{m.operator_reason_label()}</Label>
        <Input
          id="{uid}-reason"
          bind:value={reason}
          placeholder={m.operator_mail_reason_placeholder()}
          data-testid="operator-mail-reason"
          class="roomy:h-touch roomy:text-base"
        />
      </div>
      <div class="flex flex-wrap items-center gap-2 sm:col-span-2">
        <Button
          type="submit"
          class="roomy:min-h-touch"
          disabled={working}
          data-testid="operator-mail-lookup"
        >
          <SearchIcon class="size-4" aria-hidden="true" />
          <span>{m.operator_mail_lookup()}</span>
        </Button>
        <Button
          type="button"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={working}
          data-testid="operator-mail-suppress"
          onclick={() => void run(true, (input) => mail.suppress(input.address, input.reason))}
        >
          <MailXIcon class="size-4" aria-hidden="true" />
          <span>{m.operator_mail_suppress()}</span>
        </Button>
        {#if problem}
          <p class="text-sm text-destructive" role="alert" data-testid="operator-mail-problem">
            {problem}
          </p>
        {/if}
      </div>
    </form>

    {#if mail.lookup}
      {@const found = mail.lookup.suppression}
      <div
        class="grid gap-1.5 rounded-md border bg-muted/40 px-4 py-3 text-sm"
        role="status"
        aria-label={m.operator_mail_lookup_label()}
        data-testid="operator-mail-lookup-result"
      >
        <code class="truncate font-mono text-xs" title={mail.lookup.addressRef}>
          {mail.lookup.addressRef}
        </code>
        {#if found}
          <p class="flex flex-wrap items-center gap-2">
            <Badge variant="destructive">{REASON_LABELS[found.reason]()}</Badge>
            <span>{m.operator_mail_listed({ at: time(found.suppressedAt) })}</span>
          </p>
        {:else}
          <p>{m.operator_mail_not_listed()}</p>
        {/if}
        <p class="text-muted-foreground">
          {m.operator_mail_soft_bounces({ count: mail.lookup.softBounces })}
        </p>
      </div>
    {/if}
  </section>

  <section class="grid gap-4 rounded-lg border bg-card p-5" aria-labelledby="{uid}-list-title">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="grid gap-1">
        <h2 id="{uid}-list-title" class="text-base font-semibold">
          {m.operator_mail_list_title()}
        </h2>
        <p class="text-xs text-muted-foreground">{m.operator_mail_lift_hint()}</p>
      </div>
      <Button
        type="button"
        size="sm"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={mail.loading}
        data-testid="operator-mail-refresh"
        onclick={() => void mail.load({ reset: true })}
      >
        <RefreshCwIcon class="size-3.5" aria-hidden="true" />
        <span>{m.operator_refresh()}</span>
      </Button>
    </div>

    {#if listProblem}
      <p class="text-sm text-destructive" role="alert" data-testid="operator-mail-list-problem">
        {listProblem}
      </p>
    {/if}

    <div class="overflow-x-auto rounded-md border" style="-webkit-overflow-scrolling: touch">
      <table class="w-full min-w-160 border-collapse text-left text-xs">
        <thead class="border-b bg-muted/50 text-muted-foreground">
          <tr>
            <th class="px-3 py-2 font-medium">{m.operator_mail_col_suppressed_at()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_reason()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_mail_col_source()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_mail_col_address_ref()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_mail_col_events()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_mail_col_last_seen()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_action()}</th>
          </tr>
        </thead>
        <tbody class="divide-y" data-testid="operator-mail-rows">
          {#if mail.entries.length === 0}
            {#if mail.loading || !listProblem}
              <tr>
                <td colspan="7" class="px-3 py-4 text-center text-muted-foreground">
                  {mail.loading ? m.operator_loading() : m.operator_empty_register()}
                </td>
              </tr>
            {/if}
          {:else}
            {#each mail.entries as entry (entry.id)}
              <tr data-testid="operator-mail-row">
                <td class="px-3 py-2 whitespace-nowrap tabular-nums">{time(entry.suppressedAt)}</td>
                <td class="px-3 py-2 whitespace-nowrap">
                  <Badge variant="outline">{REASON_LABELS[entry.reason]()}</Badge>
                </td>
                <td class="px-3 py-2 whitespace-nowrap">{SOURCE_LABELS[entry.source]()}</td>
                <td class="max-w-48 truncate px-3 py-2 font-mono" title={entry.addressRef}>
                  {entry.addressRef}
                </td>
                <td class="px-3 py-2 tabular-nums">{entry.eventCount}</td>
                <td class="px-3 py-2 whitespace-nowrap tabular-nums">{time(entry.lastSeenAt)}</td>
                <td class="px-3 py-2">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    class="roomy:min-h-touch"
                    disabled={working}
                    data-testid="operator-mail-lift"
                    onclick={() => void run(false, (input) => mail.lift(entry.id, input.reason))}
                  >
                    {m.operator_mail_lift()}
                  </Button>
                </td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    </div>

    {#if mail.nextBefore}
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={mail.loading}
          data-testid="operator-mail-load-more"
          onclick={() => void mail.load({ reset: false })}
        >
          {mail.loading ? m.operator_working() : m.operator_load_more()}
        </Button>
      </div>
    {/if}
  </section>
</div>
