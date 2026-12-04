<!--
  Tab 3 of `/admin`: PIPA 2-year operator access log (`operator_audit_log`, with
  uninspected filter) and 3-year administrator privilege grant/revocation history
  (`admin_privilege_log`), with cursor pagination and formula-safe CSV / JSON exports.
-->
<script lang="ts">
  import DownloadIcon from '@lucide/svelte/icons/download';
  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Badge } from '$lib/ui/badge/index.js';
  import { Button } from '$lib/ui/button/index.js';
  import { Switch } from '$lib/ui/switch/index.js';

  import {
    auditCsvText,
    downloadOperatorCsv,
    downloadOperatorJson,
    formatOperatorTimestamp,
    operatorErrorMessage,
    privilegeCsvText,
  } from './operator-export.ts';

  interface Props {
    store: OperatorAdminStore;
    locale: string;
    timeZone: string;
  }

  let { store, locale, timeZone }: Props = $props();

  const uid = $props.id();
  const auditProblem = $derived(store.auditError ? operatorErrorMessage(store.auditError) : '');
  const privilegeProblem = $derived(
    store.privilegeError ? operatorErrorMessage(store.privilegeError) : '',
  );

  async function refreshAudit(uninspectedOnly?: boolean): Promise<void> {
    await store.loadAudit({ reset: true, uninspectedOnly }).catch(() => undefined);
  }

  async function moreAudit(): Promise<void> {
    await store.loadAudit({ reset: false }).catch(() => undefined);
  }

  async function refreshPrivileges(): Promise<void> {
    await store.loadPrivileges({ reset: true }).catch(() => undefined);
  }

  async function morePrivileges(): Promise<void> {
    await store.loadPrivileges({ reset: false }).catch(() => undefined);
  }
</script>

<div class="grid gap-6" data-testid="operator-registers-tab">
  <section
    class="grid gap-4 rounded-lg border bg-card p-5"
    aria-labelledby="{uid}-audit-title"
    data-testid="operator-audit-section"
  >
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="grid gap-1">
        <h2 id="{uid}-audit-title" class="text-base font-semibold">
          {m.operator_audit_title()}
        </h2>
        <p class="text-xs text-muted-foreground">{m.operator_audit_description()}</p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <label class="flex items-center gap-2 text-xs roomy:min-h-touch">
          <Switch
            bind:checked={
              () => store.auditUninspectedOnly,
              (checked: boolean) => {
                void refreshAudit(checked);
              }
            }
            disabled={store.auditLoading}
            data-testid="operator-audit-uninspected-filter"
          />
          <span>{m.operator_audit_uninspected_only()}</span>
        </label>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.auditLoading}
          data-testid="operator-audit-refresh"
          onclick={() => void refreshAudit()}
        >
          <RefreshCwIcon class="size-3.5" aria-hidden="true" />
          <span>{m.operator_refresh()}</span>
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.auditEntries.length === 0}
          data-testid="operator-audit-export-json"
          onclick={() => {
            downloadOperatorJson(store.auditEntries, 'fvoci-operator-audit-log', timeZone);
          }}
        >
          <DownloadIcon class="size-3.5" aria-hidden="true" />
          <span>{m.operator_export_json()}</span>
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.auditEntries.length === 0}
          data-testid="operator-audit-export-csv"
          onclick={() => {
            downloadOperatorCsv(
              auditCsvText(store.auditEntries),
              'fvoci-operator-audit-log',
              timeZone,
            );
          }}
        >
          <DownloadIcon class="size-3.5" aria-hidden="true" />
          <span>{m.operator_export_csv()}</span>
        </Button>
      </div>
    </div>

    {#if auditProblem}
      <div class="flex flex-wrap items-center gap-3" data-testid="operator-audit-problem">
        <p class="text-sm text-destructive" role="alert">{auditProblem}</p>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.auditLoading}
          data-testid="operator-audit-retry"
          onclick={() => void refreshAudit()}
        >
          {m.operator_retry()}
        </Button>
      </div>
    {/if}

    <div class="overflow-x-auto rounded-md border" style="-webkit-overflow-scrolling: touch">
      <table class="w-full min-w-160 border-collapse text-left text-xs">
        <thead class="border-b bg-muted/50 text-muted-foreground">
          <tr>
            <th class="px-3 py-2 font-medium">{m.operator_col_time()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_action()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_channel()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_outcome()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_reason()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_ip()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_inspected()}</th>
          </tr>
        </thead>
        <tbody class="divide-y" data-testid="operator-audit-rows">
          {#if store.auditEntries.length === 0}
            {#if store.auditLoading || !auditProblem}
              <tr>
                <td colspan="7" class="px-3 py-4 text-center text-muted-foreground">
                  {store.auditLoading ? m.operator_loading() : m.operator_empty_register()}
                </td>
              </tr>
            {/if}
          {:else}
            {#each store.auditEntries as entry (entry.id)}
              <tr>
                <td class="px-3 py-2 whitespace-nowrap tabular-nums">
                  {formatOperatorTimestamp(entry.createdAt, locale, timeZone, m.operator_none())}
                </td>
                <td class="px-3 py-2 font-mono">{entry.action}</td>
                <td class="px-3 py-2 whitespace-nowrap">{entry.actorChannel}</td>
                <td class="px-3 py-2 whitespace-nowrap">
                  <Badge variant={entry.outcome === 'succeeded' ? 'secondary' : 'destructive'}>
                    {entry.outcome}
                  </Badge>
                </td>
                <td class="max-w-64 truncate px-3 py-2" title={entry.reason}>
                  {entry.reason || m.operator_none()}
                </td>
                <td class="px-3 py-2 font-mono whitespace-nowrap">
                  {entry.clientIp || m.operator_none()}
                </td>
                <td class="px-3 py-2 whitespace-nowrap">
                  {#if entry.inspectedAt !== null && entry.inspectedAt !== undefined}
                    <Badge variant="secondary">{m.operator_inspected_yes()}</Badge>
                  {:else}
                    <Badge variant="outline">{m.operator_inspected_no()}</Badge>
                  {/if}
                </td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    </div>

    {#if store.auditNextBefore}
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.auditLoading}
          data-testid="operator-audit-load-more"
          onclick={() => void moreAudit()}
        >
          {store.auditLoading ? m.operator_working() : m.operator_load_more()}
        </Button>
      </div>
    {/if}
  </section>

  <section
    class="grid gap-4 rounded-lg border bg-card p-5"
    aria-labelledby="{uid}-privilege-title"
    data-testid="operator-privilege-section"
  >
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="grid gap-1">
        <h2 id="{uid}-privilege-title" class="text-base font-semibold">
          {m.operator_privilege_title()}
        </h2>
        <p class="text-xs text-muted-foreground">{m.operator_privilege_description()}</p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.privilegeLoading}
          data-testid="operator-privilege-refresh"
          onclick={() => void refreshPrivileges()}
        >
          <RefreshCwIcon class="size-3.5" aria-hidden="true" />
          <span>{m.operator_refresh()}</span>
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.privilegeEntries.length === 0}
          data-testid="operator-privilege-export-json"
          onclick={() => {
            downloadOperatorJson(store.privilegeEntries, 'fvoci-admin-privilege-log', timeZone);
          }}
        >
          <DownloadIcon class="size-3.5" aria-hidden="true" />
          <span>{m.operator_export_json()}</span>
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.privilegeEntries.length === 0}
          data-testid="operator-privilege-export-csv"
          onclick={() => {
            downloadOperatorCsv(
              privilegeCsvText(store.privilegeEntries),
              'fvoci-admin-privilege-log',
              timeZone,
            );
          }}
        >
          <DownloadIcon class="size-3.5" aria-hidden="true" />
          <span>{m.operator_export_csv()}</span>
        </Button>
      </div>
    </div>

    {#if privilegeProblem}
      <div class="flex flex-wrap items-center gap-3" data-testid="operator-privilege-problem">
        <p class="text-sm text-destructive" role="alert">{privilegeProblem}</p>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.privilegeLoading}
          data-testid="operator-privilege-retry"
          onclick={() => void refreshPrivileges()}
        >
          {m.operator_retry()}
        </Button>
      </div>
    {/if}

    <div class="overflow-x-auto rounded-md border" style="-webkit-overflow-scrolling: touch">
      <table class="w-full min-w-140 border-collapse text-left text-xs">
        <thead class="border-b bg-muted/50 text-muted-foreground">
          <tr>
            <th class="px-3 py-2 font-medium">{m.operator_col_time()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_privilege_change()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_target_user()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_channel()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_reason()}</th>
            <th class="px-3 py-2 font-medium">{m.operator_col_ip()}</th>
          </tr>
        </thead>
        <tbody class="divide-y" data-testid="operator-privilege-rows">
          {#if store.privilegeEntries.length === 0}
            {#if store.privilegeLoading || !privilegeProblem}
              <tr>
                <td colspan="6" class="px-3 py-4 text-center text-muted-foreground">
                  {store.privilegeLoading ? m.operator_loading() : m.operator_empty_register()}
                </td>
              </tr>
            {/if}
          {:else}
            {#each store.privilegeEntries as entry (entry.id)}
              <tr>
                <td class="px-3 py-2 whitespace-nowrap tabular-nums">
                  {formatOperatorTimestamp(entry.createdAt, locale, timeZone, m.operator_none())}
                </td>
                <td class="px-3 py-2 whitespace-nowrap">
                  <Badge variant={entry.granted ? 'default' : 'destructive'}>
                    {entry.granted
                      ? m.operator_privilege_granted()
                      : m.operator_privilege_revoked()}
                  </Badge>
                </td>
                <td class="px-3 py-2 font-mono">{entry.targetUserId}</td>
                <td class="px-3 py-2 whitespace-nowrap">{entry.actorChannel}</td>
                <td class="max-w-64 truncate px-3 py-2" title={entry.reason}>
                  {entry.reason || m.operator_none()}
                </td>
                <td class="px-3 py-2 font-mono whitespace-nowrap">
                  {entry.clientIp || m.operator_none()}
                </td>
              </tr>
            {/each}
          {/if}
        </tbody>
      </table>
    </div>

    {#if store.privilegeNextBefore}
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          class="roomy:min-h-touch"
          disabled={store.privilegeLoading}
          data-testid="operator-privilege-load-more"
          onclick={() => void morePrivileges()}
        >
          {store.privilegeLoading ? m.operator_working() : m.operator_load_more()}
        </Button>
      </div>
    {/if}
  </section>
</div>
