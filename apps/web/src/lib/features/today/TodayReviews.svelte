<!--
  The reviews of units due today on the hub of today, each opened at its unit.
  A long title is cut at the row's end, never wider than the phone.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TodayReviewEntry } from '$lib/state/backend.ts';

  interface Props {
    reviews: readonly TodayReviewEntry[];
    /** The space a review is in, as the hub names it. */
    spaceOf: (review: TodayReviewEntry) => string;
    onOpen: (review: TodayReviewEntry) => void;
  }

  let { reviews, spaceOf, onOpen }: Props = $props();
</script>

{#if reviews.length > 0}
  <section class="grid min-w-0 grid-cols-1 gap-2" data-testid="today-hub-reviews">
    <h3 class="text-sm font-semibold text-muted-foreground">{m.today_hub_reviews()}</h3>
    <ul class="grid grid-cols-1 gap-1.5">
      {#each reviews as review (review.id)}
        <li class="min-w-0">
          <button
            type="button"
            class="flex w-full min-w-0 flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left hover:bg-accent/50 sm:flex-row sm:items-center sm:justify-between sm:gap-3 roomy:min-h-touch"
            onclick={() => {
              onOpen(review);
            }}
          >
            <span class="block w-full min-w-0 truncate font-medium sm:w-auto sm:flex-1">
              {review.unitTitle || m.course_unit_untitled()}
            </span>
            <span
              class="block w-full min-w-0 truncate text-xs text-muted-foreground sm:w-auto sm:max-w-[60%]"
            >
              {spaceOf(review)} · {review.courseTitle || m.course_untitled()} · {review.scheduledDate}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}
