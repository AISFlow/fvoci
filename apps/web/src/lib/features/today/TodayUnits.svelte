<!--
  The units due today on the hub of today: each opened by its title, marked
  complete in one tap, or put off on the reader's own plan by a day, three, or
  a week at a press. Marked complete here, no first review is offered: the
  unit's page offers it. A long course or unit title is cut at the row's end, so
  the row and its buttons stay within a phone's width.
-->
<script lang="ts">
  import CheckIcon from '@lucide/svelte/icons/check';

  import IconButton from '$lib/components/icon-button/IconButton.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TodayUnitEntry } from '$lib/state/backend.ts';
  import type { TodayHubStore } from '$lib/state/today-hub.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  interface Props {
    store: TodayHubStore;
    spaceOf: (unit: TodayUnitEntry) => string;
    onOpen: (unit: TodayUnitEntry) => void;
  }

  let { store, spaceOf, onOpen }: Props = $props();

  const PUT_OFF_DAYS = [1, 3, 7] as const;
  const units = $derived(store.data?.units ?? []);
</script>

{#if units.length > 0}
  <section class="grid min-w-0 grid-cols-1 gap-2" data-testid="today-hub-units">
    <h3 class="text-sm font-semibold text-muted-foreground">{m.today_hub_learning()}</h3>
    <ul class="grid grid-cols-1 gap-1.5">
      {#each units as unit (unit.unitId)}
        {@const title = unit.title || m.course_unit_untitled()}
        <li class="flex min-w-0 flex-wrap items-center gap-1 rounded-md border pr-1">
          <button
            type="button"
            class="flex max-w-full min-w-48 flex-1 flex-col items-start gap-0.5 rounded-md px-3 py-2 text-left hover:bg-accent/50 sm:flex-row sm:items-center sm:justify-between sm:gap-3 roomy:min-h-touch"
            onclick={() => {
              onOpen(unit);
            }}
          >
            <span class="block w-full min-w-0 truncate font-medium sm:w-auto sm:flex-1">
              {title}
            </span>
            <span
              class="block w-full min-w-0 truncate text-xs text-muted-foreground sm:w-auto sm:max-w-[60%]"
            >
              {spaceOf(unit)} · {unit.courseTitle || m.course_untitled()} · {unit.effectiveDate}
            </span>
          </button>
          <span
            class="ml-auto flex shrink-0 items-center gap-1 pb-1 sm:pb-0"
            data-print-hide
            data-testid="today-hub-put-off"
          >
            <IconButton
              label={m.today_hub_unit_complete({ title })}
              data-testid="today-hub-unit-complete"
              onclick={() => void store.completeUnit(unit)}
            >
              <CheckIcon />
            </IconButton>
            {#each PUT_OFF_DAYS as days (days)}
              <Button
                variant="ghost"
                size="sm"
                class="tabular-nums roomy:min-h-touch roomy:min-w-touch"
                aria-label={m.today_hub_put_off({ title, days })}
                onclick={() => void store.putOff(unit, days)}
              >
                +{days}
              </Button>
            {/each}
          </span>
        </li>
      {/each}
    </ul>
  </section>
{/if}
