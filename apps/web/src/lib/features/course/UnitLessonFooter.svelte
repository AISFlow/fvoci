<!--
  Bottom lesson navigation bar for an open course unit:
  `[← Previous unit] · [Mark complete / Completed] · [Next unit →]`
  computed in flattened depth-first course outline order (`adjacentUnits`).
  Respects touch target sizing (`roomy:min-h-touch`) and mobile Safe-Area /
  virtual-keyboard bottom insets.

  Marked complete here, the unit's first review is offered right above the bar
  (`UnitReviewSuggest`), as the toggle in its head offers it there. Stepping to
  another unit starts the reader at its beginning: the course's pane, which is
  not drawn anew with the unit, is put back to its top and the new unit's head
  takes the focus, so keyboard and screen readers go on from there.
-->
<script lang="ts">
  import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
  import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
  import CircleIcon from '@lucide/svelte/icons/circle';
  import CircleCheckIcon from '@lucide/svelte/icons/circle-check';
  import { tick } from 'svelte';

  import { m } from '$lib/i18n/paraglide/messages.js';
  import { adjacentUnits } from '$lib/logic/page-tree.ts';
  import type { CourseStore } from '$lib/state/course.svelte.ts';
  import { Button } from '$lib/ui/button/index.js';

  import UnitReviewSuggest from './UnitReviewSuggest.svelte';

  interface Props {
    course: CourseStore;
    unitId: string;
    unitHref?: ((unitId: string) => string) | undefined;
    onOpenUnit?: ((unitId: string) => void) | undefined;
  }

  let { course, unitId, unitHref, onOpenUnit }: Props = $props();

  const { previous, next } = $derived(adjacentUnits(course.units, unitId));
  const canTrack = $derived(course.canTrackProgress);
  const completed = $derived(course.progress.isCompleted(unitId));
  const busy = $derived(course.progress.isBusy(unitId));
  const shown = $derived(previous !== undefined || next !== undefined || canTrack);
  let bar = $state<HTMLElement | null>(null);

  function unitLabel(title: string): string {
    return title || m.course_unit_untitled();
  }

  /** The head of `unitId` once it is drawn in `pane`, waiting a few turns for it. */
  async function headOf(pane: HTMLElement, unitId: string): Promise<HTMLElement | null> {
    const selector = `[data-testid="unit-view"][data-unit="${CSS.escape(unitId)}"] [data-testid="unit-heading"]`;
    for (let turn = 0; turn < 20; turn += 1) {
      const head = pane.querySelector<HTMLElement>(selector);
      if (head) return head;
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
    return null;
  }

  async function handleNavigate(event: MouseEvent, targetId: string): Promise<void> {
    if (!onOpenUnit) return;
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
      return;
    }
    event.preventDefault();
    // Found before the step: this bar is drawn anew with the next unit, the pane is not.
    const pane = bar?.closest<HTMLElement>('[data-course-pane]') ?? null;
    onOpenUnit(targetId);
    await tick();
    if (!pane) return;
    pane.scrollTop = 0;
    const head = await headOf(pane, targetId);
    if (!head) return;
    head.focus({ preventScroll: true });
    pane.scrollTop = 0;
  }
</script>

{#if shown}
  <UnitReviewSuggest {course} {unitId} at="foot" class="mt-2" />
  <nav
    bind:this={bar}
    aria-label={m.course_unit_lesson_nav()}
    data-testid="unit-lesson-footer"
    data-print-hide
    class="mt-2 flex flex-wrap items-center justify-between gap-2 border-t pt-4 pb-[calc(var(--safe-bottom)+var(--keyboard))]"
  >
    {#if previous}
      {@const prevTitle = unitLabel(previous.title)}
      <Button
        variant="outline"
        size="sm"
        href={unitHref ? unitHref(previous.id) : undefined}
        aria-label={m.course_unit_previous_to({ title: prevTitle })}
        title={prevTitle}
        data-testid="unit-lesson-prev"
        class="max-w-full min-w-0 gap-1.5 roomy:min-h-touch"
        onclick={(event: MouseEvent) => {
          void handleNavigate(event, previous.id);
        }}
      >
        <ArrowLeftIcon class="size-4 shrink-0" aria-hidden="true" />
        <span class="truncate">{m.course_unit_previous()}</span>
      </Button>
    {:else}
      <span class="hidden @columns/pane:block" aria-hidden="true"></span>
    {/if}

    {#if canTrack}
      <Button
        variant={completed ? 'default' : 'secondary'}
        size="sm"
        aria-pressed={completed}
        disabled={busy}
        data-testid="unit-lesson-complete"
        class="gap-1.5 roomy:min-h-touch"
        onclick={() => void course.toggleUnitComplete(unitId, 'foot')}
      >
        {#if completed}
          <CircleCheckIcon class="size-4 shrink-0" aria-hidden="true" />
          {m.course_unit_completed()}
        {:else}
          <CircleIcon class="size-4 shrink-0" aria-hidden="true" />
          {m.course_unit_mark_complete()}
        {/if}
      </Button>
    {/if}

    {#if next}
      {@const nextTitle = unitLabel(next.title)}
      <Button
        variant="outline"
        size="sm"
        href={unitHref ? unitHref(next.id) : undefined}
        aria-label={m.course_unit_next_to({ title: nextTitle })}
        title={nextTitle}
        data-testid="unit-lesson-next"
        class="ml-auto max-w-full min-w-0 gap-1.5 @columns/pane:ml-0 roomy:min-h-touch"
        onclick={(event: MouseEvent) => {
          void handleNavigate(event, next.id);
        }}
      >
        <span class="truncate">{m.course_unit_next()}</span>
        <ArrowRightIcon class="size-4 shrink-0" aria-hidden="true" />
      </Button>
    {:else}
      <span class="hidden @columns/pane:block" aria-hidden="true"></span>
    {/if}
  </nav>
{/if}
