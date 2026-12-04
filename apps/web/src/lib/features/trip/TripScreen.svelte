<!--
  A trip: its title, the thin bar of its sums (nights and days, distance,
  readiness, offline files, the companions' link), and four tabs: the plan of
  the days, bookings and vouchers, expenses and settling up, and what to do
  and pack before leaving with whom to call. The same for the reader's trip
  (`edit`, changes allowed by its role) and one read by its link (none).
-->
<script lang="ts">
  import SettingsIcon from '@lucide/svelte/icons/settings';
  import type { Snippet } from 'svelte';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { paneCovered } from '$lib/layout/over-pane.svelte.ts';
  import type { TripStore } from '$lib/state/trip.svelte.ts';

  import BookingsTab from './BookingsTab.svelte';
  import ExpensesTab from './ExpensesTab.svelte';
  import ItineraryTab from './ItineraryTab.svelte';
  import PrepTab from './PrepTab.svelte';
  import PrintSheet from './PrintSheet.svelte';
  import type { TripFiles } from './trip-files.ts';
  import type { TripShown, TripTabName } from './trip-format.ts';
  import TripSettingsDrawer from './TripSettingsDrawer.svelte';
  import TripSummaryBar from './TripSummaryBar.svelte';

  interface Props {
    trip: TripShown;
    /** The reader's trip, to change; none for one read by its link. */
    edit?: TripStore | undefined;
    files: TripFiles;
    locale: string;
    tab: TripTabName;
    onTab: (tab: TripTabName) => void;
    /** The reader's own space, where the trip's places stay unless let out. */
    own?: boolean;
    /** Tools at the end of the bar given by the page: the companions' link. */
    tools?: Snippet | undefined;
    /** A word from the page under the bar: what an import read. */
    notice?: Snippet | undefined;
  }

  let {
    trip,
    edit,
    files,
    locale,
    tab,
    onTab,
    own = false,
    tools: pageTools,
    notice,
  }: Props = $props();

  let settingsOpen = $state(false);
  let settingsKey = $state(0);
  let settingsButton = $state<HTMLElement | null>(null);

  const uid = $props.id();
  const TABS: readonly { id: TripTabName; label: () => string }[] = [
    { id: 'plan', label: m.trip_tab_plan },
    { id: 'bookings', label: m.trip_tab_bookings },
    { id: 'expenses', label: m.trip_tab_expenses },
    { id: 'prep', label: m.trip_tab_prep },
  ];

  /** Arrow keys move between the tabs, as a tab list does. */
  function onTabKey(event: KeyboardEvent): void {
    const at = TABS.findIndex((one) => one.id === tab);
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    const next = TABS[(at + step + TABS.length) % TABS.length];
    if (!next) return;
    onTab(next.id);
    document.getElementById(`${uid}-tab-${next.id}`)?.focus();
  }
</script>

<div class="trip-screen" data-testid="trip-screen">
  <!-- Under the plan's map, out over the pane on a phone, the head is not to be reached. -->
  <header class="trip-head" inert={paneCovered() || undefined}>
    <h1 class="trip-title" data-testid="trip-title">
      {#if trip.container.icon}<span aria-hidden="true">{trip.container.icon}</span>{/if}
      {trip.container.title || m.trip_untitled()}
    </h1>
    <TripSummaryBar {trip} {edit}>
      {#snippet tools()}
        {@render pageTools?.()}
        {#if edit?.canEdit}
          <IconButton
            bind:ref={settingsButton}
            label={m.trip_settings()}
            data-testid="trip-settings"
            onclick={() => {
              settingsKey += 1;
              settingsOpen = true;
            }}
          >
            <SettingsIcon />
          </IconButton>
        {/if}
      {/snippet}
    </TripSummaryBar>
    {#if edit?.problem}
      <p class="trip-problem" role="alert" data-testid="trip-problem">
        {m.trip_change_refused()}
        <button type="button" class="trip-problem-close" onclick={() => (edit.problem = undefined)}>
          {m.ui_close()}
        </button>
      </p>
    {/if}
    {#if notice}
      <div class="trip-notice" role="status" data-testid="trip-notice">{@render notice()}</div>
    {/if}
    <div
      class="trip-tabs"
      role="tablist"
      tabindex="-1"
      aria-label={m.trip_tabs()}
      onkeydown={onTabKey}
    >
      {#each TABS as one (one.id)}
        <button
          type="button"
          role="tab"
          id={`${uid}-tab-${one.id}`}
          aria-selected={tab === one.id}
          aria-controls={`${uid}-panel`}
          tabindex={tab === one.id ? 0 : -1}
          data-testid={`trip-tab-${one.id}`}
          class="trip-tab"
          onclick={() => {
            onTab(one.id);
          }}
        >
          {one.label()}
        </button>
      {/each}
    </div>
  </header>
  <div
    id={`${uid}-panel`}
    role="tabpanel"
    aria-labelledby={`${uid}-tab-${tab}`}
    class="trip-panel"
    data-tab={tab}
  >
    {#if tab === 'plan'}
      <ItineraryTab {trip} {edit} {files} />
    {:else if tab === 'bookings'}
      <BookingsTab {trip} {edit} {files} {locale} />
    {:else if tab === 'expenses'}
      <ExpensesTab {trip} {edit} {files} {locale} />
    {:else}
      <PrepTab {trip} {edit} />
    {/if}
  </div>
  <PrintSheet {trip} />
</div>

{#if edit && settingsOpen}
  {#key settingsKey}
    <TripSettingsDrawer
      bind:open={settingsOpen}
      {trip}
      {edit}
      {own}
      returnFocus={() => settingsButton}
    />
  {/key}
{/if}

<style>
  /* Roomy as the `roomy:` variant is: the density chosen, or a finger where none is. */
  :global([data-density='comfortable'])
    .trip-screen
    :global(:is(input[data-slot='input'], select, textarea)) {
    min-height: 2.75rem;
  }
  @media (pointer: coarse) {
    :global(html:not([data-density]))
      .trip-screen
      :global(:is(input[data-slot='input'], select, textarea)) {
      min-height: 2.75rem;
    }
  }
  .trip-screen {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .trip-head {
    display: grid;
    gap: 0.5rem;
    padding: 1rem 1rem 0;
    border-bottom: 1px solid var(--border);
    background: var(--background);
  }
  .trip-title {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    font-size: var(--text-xl);
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .trip-tabs {
    display: flex;
    gap: 0.25rem;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .trip-tab {
    min-height: 2.75rem;
    padding: 0 0.75rem;
    white-space: nowrap;
    color: var(--muted-foreground);
    border-bottom: 2px solid transparent;
    font-size: var(--text-sm);
  }
  .trip-tab[aria-selected='true'] {
    color: var(--foreground);
    border-bottom-color: var(--primary);
    font-weight: 600;
  }
  .trip-tab:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .trip-problem {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius-md);
    background: color-mix(in oklab, var(--destructive) 12%, transparent);
    color: var(--destructive);
    font-size: var(--text-sm);
  }
  .trip-problem-close {
    margin-inline-start: auto;
    min-height: 2.75rem;
    padding: 0 0.5rem;
    text-decoration: underline;
  }
  .trip-notice {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.5rem;
    align-items: center;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius-md);
    background: var(--muted);
    font-size: var(--text-sm);
  }
  .trip-panel {
    flex: 1;
    min-height: 0;
  }
  @media print {
    .trip-head {
      display: none;
    }
    .trip-screen {
      overflow: visible;
      height: auto;
    }
  }
</style>
