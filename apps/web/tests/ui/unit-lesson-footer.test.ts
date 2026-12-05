/**
 * The lesson bar at a unit's foot (`UnitLessonFooter.svelte`) and the toggle in
 * its head (`UnitProgressControls.svelte`) offer the unit's first review in the
 * same way, each where it was pressed, from the course store
 * (`CourseStore.reviewOffer`); and stepping to the next unit puts the course's
 * pane back to its top and gives the new unit's head the focus.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';

import UnitLessonFooter from '$lib/features/course/UnitLessonFooter.svelte';
import UnitProgressControls from '$lib/features/course/UnitProgressControls.svelte';
import { CourseStore } from '$lib/state/course.svelte.ts';

import { setup } from '../state/support.ts';

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

async function twoUnits() {
  const made = setup();
  await made.workspace.load();
  const course = await made.backend.course.createCourse(made.world.workspace.id, {
    title: 'Networks',
    visibility: 'private',
  });
  const u1 = await made.backend.course.createUnit(course.id, { kind: 'unit', title: 'Links' });
  const u2 = await made.backend.course.createUnit(course.id, { kind: 'unit', title: 'Routing' });
  const store = new CourseStore(made.workspace, course.id);
  await store.load();
  store.showUnit(u1.id);
  return { made, store, u1, u2 };
}

/** The head and the foot of one unit, drawn together as its page draws them. */
function headAndFoot(store: CourseStore, unitId: string): { head: HTMLElement; foot: HTMLElement } {
  const head = document.createElement('div');
  const foot = document.createElement('div');
  document.body.append(head, foot);
  render(UnitProgressControls, { target: head, props: { course: store, unitId } });
  render(UnitLessonFooter, { target: foot, props: { course: store, unitId } });
  return { head, foot };
}

describe('the first review offered for a unit just completed', () => {
  it('is offered above the lesson bar when the bar marked it complete, and not in the head', async () => {
    const { store, u1 } = await twoUnits();
    const { head, foot } = headAndFoot(store, u1.id);

    await fireEvent.click(screen.getByTestId('unit-lesson-complete'));
    await waitFor(() => {
      expect(foot.querySelector('[data-testid="review-suggest-bar"]')).not.toBeNull();
    });
    expect(head.querySelector('[data-testid="review-suggest-bar"]')).toBeNull();
    expect(screen.getAllByTestId('review-suggest-bar')).toHaveLength(1);
    // Right above the bar: before it in the foot.
    const bar = foot.querySelector('[data-testid="review-suggest-bar"]');
    const nav = foot.querySelector('[data-testid="unit-lesson-footer"]');
    expect(bar && nav && bar.compareDocumentPosition(nav) & Node.DOCUMENT_POSITION_FOLLOWING).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
    expect(store.reviewOffer).toMatchObject({ unitId: u1.id, at: 'foot' });
    store.close();
  });

  it('is offered in the head when the head marked it complete, and not at the foot', async () => {
    const { store, u1 } = await twoUnits();
    const { head, foot } = headAndFoot(store, u1.id);

    await fireEvent.click(screen.getByTestId('unit-complete-toggle'));
    await waitFor(() => {
      expect(head.querySelector('[data-testid="review-suggest-bar"]')).not.toBeNull();
    });
    expect(foot.querySelector('[data-testid="review-suggest-bar"]')).toBeNull();
    store.close();
  });

  it('is planned from the foot, which then says for when', async () => {
    const { made, store, u1 } = await twoUnits();
    const { foot } = headAndFoot(store, u1.id);
    await fireEvent.click(screen.getByTestId('unit-lesson-complete'));
    await fireEvent.click(await screen.findByTestId('review-suggest-bar-confirm'));
    await waitFor(() => {
      expect(foot.querySelector('[data-testid="review-scheduled-notice"]')).not.toBeNull();
    });
    expect(screen.queryByTestId('review-suggest-bar')).toBeNull();
    const reviews = await made.backend.course.reviews.listMyCourseReviews(store.courseId);
    expect(reviews.map((review) => review.unitId)).toEqual([u1.id]);
    store.close();
  });

  it('goes when the unit is marked incomplete again, skipped, or another unit is shown', async () => {
    const { store, u1, u2 } = await twoUnits();
    expect(await store.toggleUnitComplete(u1.id, 'foot')).toBe(true);
    expect(store.reviewOffer?.unitId).toBe(u1.id);
    expect(await store.toggleUnitComplete(u1.id, 'foot')).toBe(true);
    expect(store.reviewOffer).toBeUndefined();

    expect(await store.toggleUnitComplete(u1.id, 'head')).toBe(true);
    store.dismissReviewOffer(u1.id);
    expect(store.reviewOffer).toBeUndefined();

    expect(await store.toggleUnitComplete(u1.id, 'head')).toBe(true);
    expect(await store.toggleUnitComplete(u1.id, 'head')).toBe(true);
    expect(store.reviewOffer?.at).toBe('head');
    store.showUnit(u2.id);
    expect(store.reviewOffer).toBeUndefined();
    store.close();
  });

  it('is not offered for a unit the reader left while it was being saved', async () => {
    const { made, store, u1, u2 } = await twoUnits();
    made.backend.latency = 20;
    const completing = store.toggleUnitComplete(u1.id, 'foot');
    store.showUnit(u2.id);
    expect(await completing).toBe(true);
    made.backend.latency = 0;
    expect(store.progress.isCompleted(u1.id)).toBe(true);
    expect(store.reviewOffer).toBeUndefined();
    store.close();
  });
});

describe('stepping to the next unit from the lesson bar', () => {
  it('puts the course pane back to its top and gives the next unit’s head the focus', async () => {
    const { store, u1, u2 } = await twoUnits();
    const pane = document.createElement('div');
    pane.setAttribute('data-course-pane', '');
    document.body.append(pane);
    render(UnitLessonFooter, {
      target: pane,
      props: {
        course: store,
        unitId: u1.id,
        unitHref: (id: string) => `/unit/${id}`,
        onOpenUnit: (id: string) => {
          // The page draws the next unit, head first, in the same pane.
          const view = document.createElement('article');
          view.dataset.testid = 'unit-view';
          view.dataset.unit = id;
          const heading = document.createElement('header');
          heading.dataset.testid = 'unit-heading';
          heading.tabIndex = -1;
          view.append(heading);
          pane.prepend(view);
        },
      },
    });
    pane.scrollTop = 900;

    await fireEvent.click(screen.getByTestId('unit-lesson-next'));
    const head = pane.querySelector<HTMLElement>(
      `[data-unit="${u2.id}"] [data-testid="unit-heading"]`,
    );
    await waitFor(() => {
      expect(document.activeElement).toBe(head);
    });
    expect(pane.scrollTop).toBe(0);
    store.close();
  });
});
