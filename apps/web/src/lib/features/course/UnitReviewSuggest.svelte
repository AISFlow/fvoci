<!--
  The first review offered for a unit just marked complete (`course.reviewOffer`),
  shown where it was marked: below the toggle in the unit's head (`at` `head`) or
  right above the lesson bar at its foot (`foot`), so a reader who finished at the
  bottom of a long lesson is asked there. Planned, it says for when; skipped, or the
  unit marked incomplete again, it goes.
-->
<script lang="ts">
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { courseReviewIntervals, type ScheduleUnitReview } from '$lib/state/course-types.ts';
  import type { CourseStore, UnitCompletePlace } from '$lib/state/course.svelte.ts';
  import { courseReviews } from '$lib/state/unit-reviews.svelte.ts';

  import ReviewIntervalPicker from './ReviewIntervalPicker.svelte';

  interface Props {
    course: CourseStore;
    unitId: string;
    at: UnitCompletePlace;
    class?: string | undefined;
  }

  let { course, unitId, at, class: className }: Props = $props();

  const offer = $derived(
    course.canTrackProgress &&
      course.reviewOffer?.unitId === unitId &&
      course.reviewOffer.at === at &&
      course.progress.isCompleted(unitId)
      ? course.reviewOffer
      : undefined,
  );
  const reviewStore = $derived(courseReviews(course));
  const reviewIntervals = $derived(
    courseReviewIntervals(course.course?.properties as Record<string, unknown> | undefined),
  );

  async function schedule(selection: ScheduleUnitReview): Promise<void> {
    const targetId = unitId;
    const created = await reviewStore.scheduleReview(targetId, selection);
    if (created) course.reviewScheduled(targetId, created.scheduledDate);
  }
</script>

{#if offer?.scheduledDate !== undefined}
  <p
    class={['text-xs text-muted-foreground', className]}
    role="status"
    data-testid="review-scheduled-notice"
  >
    {m.review_scheduled_status({ date: offer.scheduledDate })}
  </p>
{:else if offer}
  <div class={className} data-print-hide>
    <ReviewIntervalPicker
      intervals={reviewIntervals}
      suggested={offer.days}
      title={m.review_suggest_title()}
      confirmLabel={m.review_suggest_confirm()}
      skipLabel={m.review_suggest_skip()}
      busy={reviewStore.reviewsBusy}
      testId="review-suggest-bar"
      onConfirm={schedule}
      onSkip={() => {
        course.dismissReviewOffer(unitId);
      }}
    />
  </div>
{/if}
