<!--
  Floating chip that follows the pointer while a bar or undated card is dragged
  on the month or week grid.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { Point } from '$lib/logic/drop-target.ts';
  import { displayDay } from '$lib/logic/format.ts';

  import type { CardPreview } from './card-drag.svelte.ts';
  import type { Placed } from './placed.ts';

  interface Props {
    preview: CardPreview | undefined;
    at: Point | undefined;
    placed: Placed;
  }

  let { preview, at, placed }: Props = $props();

  const chip = $derived.by(() => {
    const card = preview ? placed.card(preview.id) : undefined;
    if (!preview || !card) return undefined;
    const days = preview.days;
    const locale = placed.locale;
    const when = !days
      ? undefined
      : days.first === days.last
        ? displayDay(days.first, locale)
        : m.gantt_days_range({
            first: displayDay(days.first, locale),
            last: displayDay(days.last, locale),
          });
    return { title: placed.title(card), when };
  });
</script>

{#if chip && at}
  <div
    data-testid="calendar-drag-chip"
    aria-hidden="true"
    class="pointer-events-none fixed z-50 flex max-w-60 flex-col rounded-sm bg-popover px-2 py-1 text-xs text-popover-foreground shadow-lg ring-1 ring-border"
    style:left="{at.x + 12}px"
    style:top="{at.y + 12}px"
  >
    <span class="truncate font-medium">{chip.title}</span>
    {#if chip.when}<span class="truncate text-muted-foreground">{chip.when}</span>{/if}
  </div>
{/if}
