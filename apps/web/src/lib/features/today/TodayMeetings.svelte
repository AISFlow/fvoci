<!--
  The meetings of courses today on the hub of today, each opened at its meeting,
  with its space and when it starts. A long title is cut at the row's end.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import type { TodayMeetingItem } from '$lib/state/backend.ts';

  interface Props {
    meetings: readonly TodayMeetingItem[];
    /** The space a meeting is in, as the hub names it. */
    spaceOf: (meeting: TodayMeetingItem) => string;
    /** When a meeting starts, as the reader reads times. */
    startsAt: (meeting: TodayMeetingItem) => string;
    onOpen: (meeting: TodayMeetingItem) => void;
  }

  let { meetings, spaceOf, startsAt, onOpen }: Props = $props();
</script>

{#if meetings.length > 0}
  <section class="grid min-w-0 grid-cols-1 gap-2" data-testid="today-hub-meetings">
    <h3 class="text-sm font-semibold text-muted-foreground">{m.today_hub_meetings()}</h3>
    <ul class="grid grid-cols-1 gap-1.5">
      {#each meetings as meeting (meeting.meetingId)}
        <li class="min-w-0">
          <button
            type="button"
            class="flex w-full min-w-0 flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left hover:bg-accent/50 sm:flex-row sm:items-center sm:justify-between sm:gap-3 roomy:min-h-touch"
            onclick={() => {
              onOpen(meeting);
            }}
          >
            <span class="block w-full min-w-0 truncate font-medium sm:w-auto sm:flex-1">
              {meeting.title}
            </span>
            <span
              class="block w-full min-w-0 truncate text-xs text-muted-foreground sm:w-auto sm:max-w-[60%]"
            >
              {spaceOf(meeting)} · {startsAt(meeting)}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}
