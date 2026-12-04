<!--
  The thin bar of a trip's sums: `N박 M일`, the distance of all its days, how
  ready it is (tasks done and things packed), and its offline files (.gpx,
  .geojson, .ics, and a page to print). Then the tools the page gives (the
  companions' link, the settings).
-->
<script lang="ts">
  import DownloadIcon from '@lucide/svelte/icons/download';
  import type { Snippet } from 'svelte';

  import ActionMenu from '$lib/components/menu/ActionMenu.svelte';
  import type { MenuAction } from '$lib/components/menu/actions.ts';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { nightsAndDays, readiness, totalKm } from '$lib/logic/trip-timeline.ts';
  import { saveBlob } from '$lib/save.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';
  import type { TripExportFormat } from '$lib/state/trip-types.ts';
  import { Button } from '$lib/ui/button/index.js';

  import type { TripShown } from './trip-format.ts';

  interface Props {
    trip: TripShown;
    edit?: TripStore | undefined;
    tools?: Snippet | undefined;
  }

  let { trip, edit, tools }: Props = $props();

  const span = $derived(nightsAndDays(trip.settings, trip.days));
  const distance = $derived(totalKm(trip.days));
  const ready = $derived(readiness(trip.tasks, trip.packingItems));
  let menuOpen = $state(false);
  let saving = $state(false);

  async function save(format: TripExportFormat): Promise<void> {
    if (!edit || saving) return;
    saving = true;
    try {
      const api = await edit.api();
      const file = await api.exportFile(edit.workspaceId, edit.tripId, format);
      saveBlob(file.bytes, file.name);
    } catch (error) {
      edit.problem = error;
    } finally {
      saving = false;
    }
  }

  const actions = $derived<MenuAction[]>([
    ...(edit
      ? (['gpx', 'geojson', 'ics'] as const).map((format) => ({
          id: format,
          label: m.trip_export_as({ format: `.${format}` }),
          run: () => void save(format),
        }))
      : []),
    {
      id: 'print',
      label: m.trip_print_page(),
      separated: edit !== undefined,
      run: () => {
        window.print();
      },
    },
  ]);
</script>

<div class="trip-sums" data-testid="trip-summary">
  <span class="trip-sum" data-testid="trip-span">
    {span.days > 0
      ? m.trip_nights_days({ nights: span.nights, days: span.days })
      : m.trip_no_dates()}
  </span>
  <span class="trip-sum" data-testid="trip-total-km">{m.trip_total_km({ km: distance })}</span>
  <span class="trip-sum trip-ready" data-testid="trip-readiness">
    <span class="trip-ready-bar" aria-hidden="true">
      <span style:width={`${String(ready)}%`}></span>
    </span>
    {m.trip_readiness({ percent: ready })}
  </span>
  <span class="trip-tools">
    <ActionMenu bind:open={menuOpen} title={m.trip_offline_files()} {actions} align="end">
      {#snippet trigger(props: Record<string, unknown>)}
        <Button
          {...props}
          variant="ghost"
          size="sm"
          class="roomy:min-h-touch"
          data-testid="trip-export"
        >
          <DownloadIcon />
          {m.trip_offline_files()}
        </Button>
      {/snippet}
    </ActionMenu>
    {@render tools?.()}
  </span>
</div>

<style>
  /* On a phone the sums and the tools wrap onto as many lines as they need, none past the edge. */
  .trip-sums {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    align-items: center;
    min-width: 0;
    font-size: var(--text-sm);
    color: var(--muted-foreground);
    font-variant-numeric: tabular-nums;
  }
  .trip-sum {
    min-width: 0;
  }
  .trip-ready {
    display: inline-flex;
    gap: 0.375rem;
    align-items: center;
  }
  .trip-ready-bar {
    display: inline-block;
    width: 3rem;
    height: 0.375rem;
    overflow: hidden;
    border-radius: 999px;
    background: var(--muted);
  }
  .trip-ready-bar > span {
    display: block;
    height: 100%;
    background: var(--primary);
  }
  .trip-tools {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    align-items: center;
    justify-content: flex-end;
    min-width: 0;
    max-width: 100%;
    margin-inline-start: auto;
  }
</style>
