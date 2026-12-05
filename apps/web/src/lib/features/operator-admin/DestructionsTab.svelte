<!--
  Tab 4 of `/admin`: De-identified personal data destruction register
  (`privacy_destruction_log`, PIPA Article 21) with cursor pagination and
  formula-safe CSV / JSON downloads.
-->
<script lang="ts">
  import DownloadIcon from '@lucide/svelte/icons/download';
  import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { PrivacyDestructionKind } from '$lib/state/backend.ts';
  import type { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
  import { Badge } from '$lib/ui/badge/index.js';
  import { Button } from '$lib/ui/button/index.js';

  import {
    destroyedItemsSummary,
    destructionCsvText,
    downloadOperatorCsv,
    downloadOperatorJson,
    formatOperatorTimestamp,
    operatorErrorMessage,
  } from './operator-export.ts';

  interface Props {
    store: OperatorAdminStore;
    locale: string;
    timeZone: string;
  }

  let { store, locale, timeZone }: Props = $props();

  const uid = $props.id();
  const problem = $derived(
    store.destructionError ? operatorErrorMessage(store.destructionError) : '',
  );

  const KIND_LABELS: Record<PrivacyDestructionKind, () => string> = {
    account_erased_grace: m.operator_destruction_kind_grace,
    account_erased_operator: m.operator_destruction_kind_operator,
    expired_signup_purged: m.operator_destruction_kind_signup,
  };

  async function refresh(): Promise<void> {
    await store.loadDestructions({ reset: true }).catch(() => undefined);
  }

  async function loadMore(): Promise<void> {
    await store.loadDestructions({ reset: false }).catch(() => undefined);
  }
</script>

<section
  class="grid gap-4 rounded-lg border bg-card p-5"
  aria-labelledby="{uid}-title"
  data-testid="operator-destructions-tab"
>
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div class="grid gap-1">
      <h2 id="{uid}-title" class="text-base font-semibold">
        {m.operator_destruction_title()}
      </h2>
      <p class="text-xs text-muted-foreground">{m.operator_destruction_description()}</p>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <Button
        type="button"
        size="sm"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={store.destructionLoading}
        data-testid="operator-destruction-refresh"
        onclick={() => void refresh()}
      >
        <RefreshCwIcon class="size-3.5" aria-hidden="true" />
        <span>{m.operator_refresh()}</span>
      </Button>
      <Button
        type="button"
        size="sm"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={store.destructionEntries.length === 0}
        data-testid="operator-destruction-export-json"
        onclick={() => {
          downloadOperatorJson(store.destructionEntries, 'fvoci-privacy-destruction-log', timeZone);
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
        disabled={store.destructionEntries.length === 0}
        data-testid="operator-destruction-export-csv"
        onclick={() => {
          downloadOperatorCsv(
            destructionCsvText(store.destructionEntries),
            'fvoci-privacy-destruction-log',
            timeZone,
          );
        }}
      >
        <DownloadIcon class="size-3.5" aria-hidden="true" />
        <span>{m.operator_export_csv()}</span>
      </Button>
    </div>
  </div>

  {#if problem}
    <div class="flex flex-wrap items-center gap-3" data-testid="operator-destruction-problem">
      <p class="text-sm text-destructive" role="alert">{problem}</p>
      <Button
        type="button"
        size="sm"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={store.destructionLoading}
        data-testid="operator-destruction-retry"
        onclick={() => void refresh()}
      >
        {m.operator_retry()}
      </Button>
    </div>
  {/if}

  <div class="overflow-x-auto rounded-md border" style="-webkit-overflow-scrolling: touch">
    <table class="w-full min-w-160 border-collapse text-left text-xs">
      <thead class="border-b bg-muted/50 text-muted-foreground">
        <tr>
          <th class="px-3 py-2 font-medium">{m.operator_col_destroyed_at()}</th>
          <th class="px-3 py-2 font-medium">{m.operator_col_kind()}</th>
          <th class="px-3 py-2 font-medium">{m.operator_col_channel()}</th>
          <th class="px-3 py-2 font-medium">{m.operator_col_subject_ref()}</th>
          <th class="px-3 py-2 font-medium">{m.operator_col_destroyed_items()}</th>
          <th class="px-3 py-2 font-medium">{m.operator_col_reason()}</th>
        </tr>
      </thead>
      <tbody class="divide-y" data-testid="operator-destruction-rows">
        {#if store.destructionEntries.length === 0}
          {#if store.destructionLoading || !problem}
            <tr>
              <td colspan="6" class="px-3 py-4 text-center text-muted-foreground">
                {store.destructionLoading ? m.operator_loading() : m.operator_empty_register()}
              </td>
            </tr>
          {/if}
        {:else}
          {#each store.destructionEntries as entry (entry.id)}
            <tr>
              <td class="px-3 py-2 whitespace-nowrap tabular-nums">
                {formatOperatorTimestamp(entry.createdAt, locale, timeZone, m.operator_none())}
              </td>
              <td class="px-3 py-2 whitespace-nowrap">
                <Badge variant="outline">{KIND_LABELS[entry.kind]()}</Badge>
              </td>
              <td class="px-3 py-2 whitespace-nowrap">{entry.actorChannel}</td>
              <td class="max-w-48 truncate px-3 py-2 font-mono" title={entry.subjectRef}>
                {entry.subjectRef}
              </td>
              <td class="px-3 py-2 font-mono tabular-nums">
                {destroyedItemsSummary(entry.destroyedItems)}
              </td>
              <td class="max-w-64 truncate px-3 py-2" title={entry.reason}>
                {entry.reason || m.operator_none()}
              </td>
            </tr>
          {/each}
        {/if}
      </tbody>
    </table>
  </div>

  {#if store.destructionNextBefore}
    <div>
      <Button
        type="button"
        size="sm"
        variant="outline"
        class="roomy:min-h-touch"
        disabled={store.destructionLoading}
        data-testid="operator-destruction-load-more"
        onclick={() => void loadMore()}
      >
        {store.destructionLoading ? m.operator_working() : m.operator_load_more()}
      </Button>
    </div>
  {/if}
</section>
