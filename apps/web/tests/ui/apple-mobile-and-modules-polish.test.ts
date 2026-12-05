/**
 * Component and store integration tests for Wave 13E (`apple-mobile-and-modules-polish`):
 * - `UnitLessonFooter`: flattened chapter/unit prev/next navigation and completion toggle
 * - `YearCell` & `DayHeader`: read-only past-year expand, fold, explicit Edit, and Today highlight
 * - `TimeEntryForm` & `MyTimeScreen`: natural duration input, quick chips, past-date/kind defaults, and Start timer
 * - `TodayHubPage`, `TodayUnits`, & `SpaceBadge`: welcome card, tab counts, 1-tap unit complete, and privacy popover
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { createRawSnippet, tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Router } from '../../src/app/router.svelte.ts';
import TodayHubPage from '../../src/app/TodayHubPage.svelte';
import UnitLessonFooter from '$lib/features/course/UnitLessonFooter.svelte';
import DayHeader from '$lib/features/diary/DayHeader.svelte';
import YearCell from '$lib/features/diary/YearCell.svelte';
import SpaceBadge from '$lib/features/shell/SpaceBadge.svelte';
import TodayTabs from '$lib/features/today/TodayTabs.svelte';
import MyTimeScreen from '$lib/features/time/MyTimeScreen.svelte';
import type { CalendarDate } from '$lib/logic/dates.ts';
import type { MonthDay } from '$lib/logic/diary-days.ts';
import { CourseStore } from '$lib/state/course.svelte.ts';
import { DiaryStore } from '$lib/state/diary.svelte.ts';
import { timeTracker } from '$lib/state/time.svelte.ts';
import { closeOwnSpace } from '$lib/state/memory/spaces.ts';

import { setup } from '../state/support.ts';

afterEach(() => {
  vi.useRealTimers();
  cleanup();
  document.body.replaceChildren();
});

describe('UnitLessonFooter', () => {
  it('navigates across chapters in flattened order and toggles completion', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const course = await made.backend.course.createCourse(wsId, {
      title: 'Operating Systems',
      visibility: 'private',
    });
    const ch1 = await made.backend.course.createUnit(course.id, {
      kind: 'chapter',
      title: 'Chapter 1',
    });
    const u1 = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      parentId: ch1.id,
      title: 'Processes',
    });
    const ch2 = await made.backend.course.createUnit(course.id, {
      kind: 'chapter',
      title: 'Chapter 2',
    });
    const u2 = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      parentId: ch2.id,
      title: 'Virtual Memory',
    });

    const store = new CourseStore(made.workspace, course.id);
    await store.load();
    const opened: string[] = [];

    const { rerender } = render(UnitLessonFooter, {
      course: store,
      unitId: u1.id,
      unitHref: (id: string) => `/unit/${id}`,
      onOpenUnit: (id: string) => {
        opened.push(id);
      },
    });

    expect(screen.queryByTestId('unit-lesson-prev')).toBeNull();
    const nextBtn = screen.getByTestId('unit-lesson-next');
    expect(nextBtn.getAttribute('aria-label')).toContain('Virtual Memory');

    const completeBtn = screen.getByTestId('unit-lesson-complete');
    expect(completeBtn).toHaveAttribute('aria-pressed', 'false');
    await fireEvent.click(completeBtn);
    await waitFor(() => {
      expect(screen.getByTestId('unit-lesson-complete')).toHaveAttribute('aria-pressed', 'true');
    });

    await fireEvent.click(nextBtn);
    expect(opened).toEqual([u2.id]);

    await rerender({
      course: store,
      unitId: u2.id,
      unitHref: (id: string) => `/unit/${id}`,
      onOpenUnit: (id: string) => {
        opened.push(id);
      },
    });
    expect(screen.queryByTestId('unit-lesson-next')).toBeNull();
    expect(screen.getByTestId('unit-lesson-prev').getAttribute('aria-label')).toContain(
      'Processes',
    );
    store.close();
  });
});

describe('YearCell past-year read-only expand and DayHeader Today highlight', () => {
  it('expands a past-year entry read-only without calling onOpen, folds back, and calls onOpen on Edit', async () => {
    const made = setup();
    const ownWs = (await made.backend.workspaces()).find((w) => w.kind === 'personal');
    if (!ownWs) throw new Error('missing personal workspace');
    await made.workspace.enter(ownWs.id);
    const createdDiary = await made.backend.diary.createDiary(ownWs.id, { title: 'Three Years' });
    const entry = await made.backend.diary.createEntry(
      createdDiary.id,
      '2025-11-21' as CalendarDate,
    );
    await made.backend.diary.patchEntry(createdDiary.id, entry.id, {
      readAt: entry.updatedAt,
      body: {
        type: 'doc',
        content: [{ type: 'paragraph', content: [{ type: 'text', text: 'A long memory.' }] }],
      },
    });

    const diary = new DiaryStore(made.workspace, createdDiary.id);
    await diary.show('11-21' as MonthDay);
    const onOpen = vi.fn();

    render(YearCell, {
      diary,
      date: '2025-11-21' as CalendarDate,
      today: '2026-11-21' as CalendarDate,
      open: false,
      locale: 'en',
      onOpen,
      body: createRawSnippet(() => ({ render: () => '<div data-testid="stub-editor"></div>' })),
    });

    expect(screen.getByTestId('entry-preview')).toHaveTextContent('A long memory.');
    // A disclosure: folded, the preview's button says so; unfolded, the fold button says so
    // and names what it shows.
    expect(screen.getByTestId('entry-open')).toHaveAttribute('aria-expanded', 'false');
    await fireEvent.click(screen.getByTestId('entry-open'));
    await tick();
    const fold = screen.getByTestId('entry-fold');
    expect(fold).toHaveAttribute('aria-expanded', 'true');
    expect(document.getElementById(fold.getAttribute('aria-controls') ?? '')).toBe(
      screen.getByTestId('entry-expanded'),
    );

    // Expanded in-place read-only without invoking `onOpen` (current year editor stays undisturbed).
    expect(onOpen).not.toHaveBeenCalled();
    expect(screen.queryByTestId('entry-preview')).toBeNull();
    expect(screen.getByTestId('entry-expanded')).toHaveTextContent('A long memory.');
    expect(screen.getByTestId('diary-year')).toHaveAttribute('data-expanded', '');

    // Fold back to preview.
    await fireEvent.click(screen.getByTestId('entry-fold'));
    await tick();
    expect(screen.getByTestId('entry-preview')).toBeInTheDocument();

    // Explicit `[Edit]` button enters edit mode (`onOpen`).
    await fireEvent.click(screen.getByTestId('entry-edit'));
    expect(onOpen).toHaveBeenCalledOnce();
    diary.close();
  });

  it('highlights DayHeader Today button when viewing another day or a past year', async () => {
    const made = setup();
    const ownWs = (await made.backend.workspaces()).find((w) => w.kind === 'personal');
    if (!ownWs) throw new Error('missing personal workspace');
    const created = await made.backend.diary.createDiary(ownWs.id, { title: 'Notes' });
    const diary = new DiaryStore(made.workspace, created.id);

    const { rerender } = render(DayHeader, {
      calendar: diary.calendar,
      monthDay: '11-21' as MonthDay,
      today: '2026-11-21' as CalendarDate,
      openDate: '2026-11-21' as CalendarDate,
      locale: 'en',
      weekStart: 1,
      onStep: () => undefined,
      onToday: () => undefined,
      onPick: () => undefined,
    });

    const todayBtn = screen.getByTestId('diary-today');
    expect(todayBtn).toHaveAttribute('aria-current', 'date');
    expect(todayBtn).not.toHaveAttribute('data-highlighted');

    // Viewing a past year on the same month-day highlights `[Today]`.
    await rerender({
      calendar: diary.calendar,
      monthDay: '11-21' as MonthDay,
      today: '2026-11-21' as CalendarDate,
      openDate: '2025-11-21' as CalendarDate,
      locale: 'en',
      weekStart: 1,
      onStep: () => undefined,
      onToday: () => undefined,
      onPick: () => undefined,
    });
    expect(todayBtn).not.toHaveAttribute('aria-current');
    expect(todayBtn).toHaveAttribute('data-highlighted', '');
    diary.close();
  });
});

describe('MyTimeScreen natural duration, quick chips, anchor/kind defaults, and Start timer', () => {
  it('starts/stops live timer and logs entries on a past anchor with active kind, chips, and natural text', async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: Date.UTC(2026, 10, 24, 14, 0, 0) });
    const made = setup();
    await made.workspace.load();
    const tracker = timeTracker(made.workspace);
    if (!tracker) throw new Error('expected tracker');

    render(MyTimeScreen, {
      tracker,
      locale: 'en',
      regional: { timeZone: 'UTC', weekStart: 1, hourCycle: 'h23' },
      targetHref: () => undefined,
      onOpenTarget: () => undefined,
    });

    await waitFor(() => {
      expect(screen.getByTestId('time-empty-state')).toBeInTheDocument();
    });

    // Select `lecture` filter and start timer right from the header.
    await fireEvent.click(screen.getByTestId('time-filter-lecture'));
    await fireEvent.click(screen.getByTestId('time-start-timer-button'));
    await waitFor(() => {
      expect(tracker.active?.kind).toBe('lecture');
      expect(screen.getByTestId('time-stop-timer-button')).toBeInTheDocument();
    });
    await fireEvent.click(screen.getByTestId('time-stop-timer-button'));
    await waitFor(() => {
      expect(tracker.active).toBeNull();
    });

    // Step back to yesterday (2026-11-23) while keeping `lecture` filter active.
    await fireEvent.click(screen.getByTestId('time-period-prev'));
    await waitFor(() => {
      expect(screen.getByTestId('time-period-label').textContent).toContain('23');
    });

    await fireEvent.click(screen.getByTestId('time-add-button'));
    const startInput = await screen.findByTestId<HTMLInputElement>('time-form-started-at');
    expect(startInput.value.slice(0, 10)).toBe('2026-11-23');
    expect(screen.getByTestId('time-form-kind-lecture')).toHaveAttribute('aria-pressed', 'true');

    // Quick preset `1h` + `+30m` -> 1h 30m, then natural `"1시간 30분"` -> 90m.
    await fireEvent.click(screen.getByTestId('time-chip-60m'));
    await fireEvent.click(screen.getByTestId('time-chip-plus-30m'));
    const durInput = screen.getByTestId<HTMLInputElement>('time-form-duration');
    expect(durInput.value).toBe('1h 30m');

    await fireEvent.input(durInput, { target: { value: '1시간 30분' } });
    await fireEvent.click(screen.getByTestId('time-form-submit'));

    await waitFor(() => {
      expect(screen.getByTestId('time-summary-total').textContent).toContain('1h 30m');
    });
  });
});

describe('SpaceBadge privacy popover and TodayHubPage onboarding / counts / 1-tap unit complete', () => {
  it('opens and closes the personal-space privacy reassurance popover cleanly', async () => {
    const made = setup();
    await made.workspace.load();
    const ownWs = made.workspace.workspaces.find((w) => w.kind === 'personal');
    if (!ownWs) throw new Error('missing personal workspace');
    await made.workspace.enter(ownWs.id);

    render(SpaceBadge, { workspace: made.workspace });
    const badgeBtn = screen.getByTestId('own-space-badge');
    await fireEvent.click(badgeBtn);

    const popover = await screen.findByTestId('own-space-privacy-popover');
    expect(popover).toHaveTextContent('0%');
    await fireEvent.click(screen.getByTestId('close-own-space-privacy'));
    await waitFor(() => {
      expect(screen.queryByTestId('own-space-privacy-popover')).toBeNull();
    });
  });

  it('shows welcome card when empty, then tab counts and 1-tap unit completion when a unit is due', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    history.replaceState(null, '', '/today');
    const router = new Router('');

    const firstView = render(TodayHubPage, { workspace: made.workspace, router });
    const welcome = await screen.findByTestId('today-hub-empty');
    expect(welcome).toHaveAttribute('data-welcome', '');
    expect(screen.getByTestId('today-hub-start-diary')).toBeInTheDocument();
    expect(screen.getByTestId('today-tab-count-all').textContent).toBe('0');
    firstView.unmount();

    const course = await made.backend.course.createCourse(wsId, {
      title: 'Rust Intensive',
      visibility: 'private',
    });
    const unit = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Ownership & Borrowing',
    });
    const today = (await made.backend.accountToday()).today;
    await made.backend.course.putUnitSchedule(course.id, unit.id, { plannedDate: today });

    render(TodayHubPage, { workspace: made.workspace, router });
    const completeBtn = await screen.findByTestId('today-hub-unit-complete');
    expect(screen.getByTestId('today-tab-count-all').textContent).toBe('1');
    expect(screen.getByTestId('today-tab-count-learning').textContent).toBe('1');

    await fireEvent.click(completeBtn);
    await waitFor(() => {
      expect(screen.queryByTestId('today-hub-unit-complete')).toBeNull();
      expect(screen.getByTestId('today-tab-count-all').textContent).toBe('0');
    });
  });
});

describe('the hub of today, with more than it lists or a space it cannot open', () => {
  it('counts a tab whose list is cut short as at least what it shows', async () => {
    render(TodayTabs, {
      tabs: [
        { id: 'all', label: 'All', count: 50, more: true },
        { id: 'learning', label: 'Learning', count: 50, more: true },
        { id: 'reviews', label: 'Reviews', count: 3, more: false },
      ],
      active: 'all',
      idPrefix: 'tabs',
      counted: true,
      onSelect: () => undefined,
    });
    expect(screen.getByTestId('today-tab-count-all').textContent).toBe('50+');
    expect(screen.getByTestId('today-tab-count-learning').textContent).toBe('50+');
    expect(screen.getByTestId('today-tab-count-reviews').textContent).toBe('3');
  });

  it('counts a unit completed inside the Learning tab off its badge', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const course = await made.backend.course.createCourse(wsId, {
      title: 'Algorithms',
      visibility: 'private',
    });
    const today = (await made.backend.accountToday()).today;
    for (const title of ['Sorting', 'Graphs']) {
      const unit = await made.backend.course.createUnit(course.id, { kind: 'unit', title });
      await made.backend.course.putUnitSchedule(course.id, unit.id, { plannedDate: today });
    }
    history.replaceState(null, '', `/w/${wsId}/learning/today`);
    const router = new Router('');

    render(TodayHubPage, { workspace: made.workspace, router });
    const [first] = await screen.findAllByTestId('learning-item-complete');
    await waitFor(() => {
      expect(screen.getByTestId('today-tab-count-learning').textContent).toBe('2');
    });
    if (!first) throw new Error('nothing to complete');
    await fireEvent.click(first);
    await waitFor(() => {
      expect(screen.getByTestId('today-tab-count-learning').textContent).toBe('1');
      expect(screen.getByTestId('today-tab-count-all').textContent).toBe('1');
    });
  });

  it('does not welcome a reader whose own space is closed to the session, though nothing is due', async () => {
    const made = setup();
    closeOwnSpace(made.world, made.backend.userId, 'a long password');
    await made.workspace.load();
    // A server that counts only the shared spaces it could not open.
    const real = made.backend.accountToday.bind(made.backend);
    vi.spyOn(made.backend, 'accountToday').mockImplementation(async () => ({
      ...(await real()),
      lockedWorkspaceCount: 0,
    }));
    history.replaceState(null, '', '/today');
    const router = new Router('');

    render(TodayHubPage, { workspace: made.workspace, router });
    const empty = await screen.findByTestId('today-hub-empty');
    expect(empty).not.toHaveAttribute('data-welcome');
    expect(screen.queryByTestId('today-hub-start-diary')).toBeNull();
  });
});
