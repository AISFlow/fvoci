<!--
  The tabs of the hub of today (`All`, `Today's learning`, `Today's reviews`),
  each with how many it has once read: `N+` where the server listed only the
  first of them. The arrow keys, Home and End move between them, as a tab list's
  keys do.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';

  import type { TodayTab, TodayTabCount } from './today-tabs.ts';

  interface Props {
    tabs: readonly TodayTabCount[];
    active: TodayTab;
    /** The prefix of the ids the tabs and their panels are named by. */
    idPrefix: string;
    /** The counts are read: show them. */
    counted: boolean;
    onSelect: (tab: TodayTab, options?: { replace?: boolean }) => void;
  }

  let { tabs, active, idPrefix, counted, onSelect }: Props = $props();

  function onkeydown(event: KeyboardEvent): void {
    const order = tabs.map((tab) => tab.id);
    const index = order.indexOf(active);
    if (index === -1) return;
    const moves: Partial<Record<string, number>> = {
      ArrowRight: (index + 1) % order.length,
      ArrowLeft: (index - 1 + order.length) % order.length,
      Home: 0,
      End: order.length - 1,
    };
    const at = moves[event.key];
    const next = at === undefined ? undefined : order[at];
    if (!next) return;
    event.preventDefault();
    onSelect(next, { replace: true });
    const parent = (event.currentTarget as HTMLElement | null)?.parentElement;
    parent?.querySelector<HTMLButtonElement>(`[data-testid="today-tab-${next}"]`)?.focus();
  }
</script>

<div
  role="tablist"
  aria-label={m.today_hub_title()}
  class="inline-flex max-w-full flex-wrap justify-self-start rounded-lg border bg-muted/50 p-0.5"
  data-testid="today-hub-tabs"
  data-print-hide
>
  {#each tabs as tab (tab.id)}
    {@const selected = active === tab.id}
    <button
      type="button"
      role="tab"
      id="{idPrefix}-tab-{tab.id}"
      aria-selected={selected}
      aria-controls="{idPrefix}-panel-{tab.id}"
      tabindex={selected ? 0 : -1}
      data-testid="today-tab-{tab.id}"
      class={[
        'inline-flex min-h-8 items-center gap-1.5 rounded-md px-3 text-sm font-medium transition-colors roomy:min-h-touch',
        selected
          ? 'bg-background text-foreground shadow-xs'
          : 'text-muted-foreground hover:text-foreground',
      ]}
      onclick={() => {
        onSelect(tab.id);
      }}
      {onkeydown}
    >
      <span>{tab.label}</span>
      {#if counted}
        <span
          data-testid="today-tab-count-{tab.id}"
          class={[
            'inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 text-xs leading-none tabular-nums',
            tab.count > 0
              ? 'bg-primary/15 font-semibold text-foreground'
              : 'bg-muted text-muted-foreground',
          ]}
        >
          {tab.more ? `${tab.count}+` : tab.count}
        </span>
      {/if}
    </button>
  {/each}
</div>
