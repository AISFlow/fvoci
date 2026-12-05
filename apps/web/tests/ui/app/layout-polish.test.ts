/**
 * Regression tests for `frontend-layout-polish`:
 * 1. `TopBar` + `container-bar-tools`: Wiki, Course, and Diary tool registration,
 *    clean teardown, and narrow `bar-menu` action folding.
 * 2. `TodayHubPage`: 3-tab switcher (`All`, `Today's learning`, `Today's reviews`),
 *    roving keyboard navigation, and zero duplicate inner `<h2>` heading.
 * 3. `UnitView` + `CourseUnitContent`: single-row `unit-meta-row` and inline
 *    `unit-notes-add` beside `CommentReactions` without empty `border-t`.
 * 4. `CardContent` + `CardAttachments` + `SubcardsSection`: folded empty sub-cards
 *    and attachments on one action row, drag-drop expansion, and empty `CardComments`
 *    without a redundant `"No comments yet."` paragraph.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { createRawSnippet, tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import CourseUnitContent from '../../../src/app/CourseUnitContent.svelte';
import DiaryPage from '../../../src/app/DiaryPage.svelte';
import { Router } from '../../../src/app/router.svelte.ts';
import TodayHubPage from '../../../src/app/TodayHubPage.svelte';
import CardContent from '$lib/features/card/CardContent.svelte';
import CourseHeader from '$lib/features/course/CourseHeader.svelte';
import CourseProgressBar from '$lib/features/course/CourseProgressBar.svelte';
import { hasCourseScheduleSummary } from '$lib/features/course/course-schedule-labels.ts';
import CourseSchedulePanel from '$lib/features/course/CourseSchedulePanel.svelte';
import CourseScreen from '$lib/features/course/CourseScreen.svelte';
import { UnitOpenings } from '$lib/features/course/unit-openings.svelte.ts';
import UnitView from '$lib/features/course/UnitView.svelte';
import {
  containerBarToolsOf,
  courseBarTools,
  diaryBarTools,
  narrowContainerActions,
  registerContainerBarTools,
  wikiBarTools,
} from '$lib/features/shell/container-bar-tools.svelte.ts';
import TopBar from '$lib/features/shell/TopBar.svelte';
import { CourseStore } from '$lib/state/course.svelte.ts';
import { UnitStore } from '$lib/state/unit.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';

import { openFirstBoard, settle, setup } from '../../state/support.ts';

afterEach(() => {
  vi.unstubAllGlobals();
  cleanup();
});

describe('TopBar container tools registry and narrow folding', () => {
  it('registers, renders, folds narrow actions, and tears down Wiki, Course, and Diary tools', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;

    const course = await made.backend.course.createCourse(wsId, {
      title: 'Linear Algebra',
      visibility: 'open',
    });
    await made.workspace.load();

    const onShare = vi.fn();
    const onTrash = vi.fn();
    const onAddMeeting = vi.fn();
    const onAddExam = vi.fn();
    const onEdit = vi.fn();
    const onDelete = vi.fn();

    // Mount TopBar BEFORE any container registers tools on `workspace` to guard
    // reactive subscription when `TopBar` evaluates `containerBarToolsOf` first.
    const view = render(TopBar, {
      workspace: made.workspace,
      containerId: course.id,
      sharedHref: (cid: string, token: string) => `/shared/${cid}?r=${token}`,
      menuButton: false,
      onOpenSidebar: () => undefined,
    });
    expect(screen.queryByTestId('share-course')).toBeNull();

    const unregister = registerContainerBarTools(made.workspace, course.id, () =>
      courseBarTools({
        title: 'Linear Algebra',
        canEdit: true,
        canManage: true,
        onShare,
        onTrash,
        onNewMeeting: onAddMeeting,
        onNewExam: onAddExam,
        onEdit,
        onDelete,
      }),
    );
    await tick();

    await fireEvent.click(screen.getByTestId('share-course'));
    expect(onShare).toHaveBeenCalledTimes(1);
    await fireEvent.click(screen.getByTestId('open-unit-trash'));
    expect(onTrash).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('course-menu')).toBeInTheDocument();

    const courseNarrowIds = narrowContainerActions(
      containerBarToolsOf(made.workspace, course.id),
    ).map((a) => a.id);
    expect(courseNarrowIds).toEqual([
      'share',
      'unit-trash',
      'add-meeting',
      'add-exam',
      'edit-course',
      'print',
      'delete-course',
    ]);

    unregister();
    await tick();
    expect(containerBarToolsOf(made.workspace, course.id)).toBeUndefined();
    expect(screen.queryByTestId('share-course')).toBeNull();
    expect(screen.queryByTestId('open-unit-trash')).toBeNull();
    expect(screen.queryByTestId('course-menu')).toBeNull();

    const wikiNarrowIds = narrowContainerActions(
      wikiBarTools({
        title: 'Handbook',
        canEdit: true,
        canManage: true,
        workspace: made.workspace,
        containerId: 'wiki-1',
        onShare,
        onTrash,
        onEdit,
        onDelete,
      }),
    ).map((a) => a.id);
    expect(wikiNarrowIds).toEqual([
      'share',
      'page-trash',
      'edit-wiki',
      'export',
      'export-markdown',
      'print',
      'delete-wiki',
    ]);

    const diaryNarrowIds = narrowContainerActions(
      diaryBarTools({
        title: 'My Diary',
        workspace: made.workspace,
        containerId: 'diary-1',
        onRename: vi.fn(),
        onTrash,
        onDelete,
      }),
    ).map((a) => a.id);
    expect(diaryNarrowIds).toEqual([
      'rename',
      'trash',
      'export',
      'export-markdown',
      'print',
      'delete',
    ]);

    // Rendered `bar-menu` invokes folded narrow actions for Course, Wiki, and Diary.
    const unregisterCourse2 = registerContainerBarTools(made.workspace, course.id, () =>
      courseBarTools({
        title: 'Linear Algebra',
        canEdit: true,
        canManage: true,
        onShare,
        onTrash,
        onNewMeeting: onAddMeeting,
        onNewExam: onAddExam,
        onEdit,
        onDelete,
      }),
    );
    await tick();
    const barMenu = screen.getByTestId('bar-menu');
    barMenu.focus();
    await fireEvent.click(barMenu);
    const menu = await screen.findByRole('menu');
    const addMeetingItem = menu.querySelector<HTMLElement>('[data-action="add-meeting"]');
    if (!addMeetingItem) throw new Error('missing add-meeting action in bar-menu');
    await fireEvent.click(addMeetingItem);
    await waitFor(() => {
      expect(onAddMeeting).toHaveBeenCalledTimes(1);
    });
    unregisterCourse2();
    view.unmount();

    // Real page mount & unmount (`DiaryPage`) registers and tears down `TopBar` tools cleanly.
    const ownWs = (await made.backend.workspaces()).find((w) => w.kind === 'personal');
    if (!ownWs) throw new Error('missing personal workspace');
    const diary = await made.backend.diary.createDiary(ownWs.id, { title: 'Daily Log' });
    await made.workspace.enter(ownWs.id);
    history.replaceState(null, '', `/w/${ownWs.id}/diaries/${diary.id}`);
    const router = new Router('');
    const barView = render(TopBar, {
      workspace: made.workspace,
      containerId: diary.id,
      sharedHref: (cid: string, token: string) => `/shared/${cid}?r=${token}`,
      menuButton: false,
      onOpenSidebar: () => undefined,
    });
    const diaryView = render(DiaryPage, { workspace: made.workspace, router });
    expect(await screen.findByTestId('diary-menu')).toBeInTheDocument();
    diaryView.unmount();
    await tick();
    expect(screen.queryByTestId('diary-menu')).toBeNull();
    barView.unmount();
  });
});

describe('TodayHubPage consolidated 3-tab switcher and route sync', () => {
  it('syncs /today, /learning/today, and /learning/reviews/today routes and refreshes All on return', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    history.replaceState(null, '', '/today');
    const router = new Router('');

    const view = render(TodayHubPage, { workspace: made.workspace, router });
    const pageEl = await screen.findByTestId('today-hub-page');
    expect(pageEl.querySelector('h2')).toBeNull();

    const tabAll = screen.getByTestId('today-tab-all');
    const tabLearning = screen.getByTestId('today-tab-learning');
    const tabReviews = screen.getByTestId('today-tab-reviews');
    expect(tabAll).toHaveAttribute('aria-selected', 'true');

    const historyBeforeArrow = history.length;
    await fireEvent.keyDown(tabAll, { key: 'ArrowRight' });
    expect(tabLearning).toHaveAttribute('aria-selected', 'true');
    expect(location.pathname).toBe(`/w/${wsId}/learning/today`);
    expect(history.length).toBe(historyBeforeArrow);
    expect(await screen.findByTestId('learning-today-view')).toBeInTheDocument();

    const accountTodaySpy = vi.spyOn(made.backend, 'accountToday');
    await fireEvent.click(tabReviews);
    expect(tabReviews).toHaveAttribute('aria-selected', 'true');
    expect(location.pathname).toBe(`/w/${wsId}/learning/reviews/today`);
    expect(await screen.findByTestId('today-reviews-screen')).toBeInTheDocument();

    accountTodaySpy.mockClear();
    await fireEvent.keyDown(tabReviews, { key: 'Home' });
    expect(tabAll).toHaveAttribute('aria-selected', 'true');
    expect(location.pathname).toBe('/today');
    expect(accountTodaySpy).toHaveBeenCalledTimes(1);

    view.unmount();

    // Deep-linking directly to `/w/<ws>/learning/reviews/today` opens the Reviews tab without h2.
    router.go({ workspaceId: wsId, reviewsToday: true });
    const deepView = render(TodayHubPage, { workspace: made.workspace, router });
    expect(await screen.findByTestId('today-reviews-screen')).toBeInTheDocument();
    expect(screen.getByTestId('today-tab-reviews')).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByTestId('today-hub-page').querySelector('h2')).toBeNull();
    deepView.unmount();
  });

  it('retains diaries and never shows today-hub-empty when switching from learning to All before initial load resolves (N2)', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const ownWs = (await made.backend.workspaces()).find((w) => w.kind === 'personal');
    if (!ownWs) throw new Error('missing personal workspace');
    await made.backend.diary.createDiary(ownWs.id, { title: 'Morning Pages' });

    const origDiaries = made.backend.diary.diaries.bind(made.backend.diary);
    let releaseDiaries: (() => void) | undefined;
    vi.spyOn(made.backend.diary, 'diaries').mockImplementation(async (id) => {
      if (!releaseDiaries) {
        await new Promise<void>((resolve) => {
          releaseDiaries = resolve;
        });
      }
      return origDiaries(id);
    });

    history.replaceState(null, '', `/w/${wsId}/learning/today`);
    const router = new Router('');
    const view = render(TodayHubPage, { workspace: made.workspace, router });

    await waitFor(() => {
      expect(releaseDiaries).toBeDefined();
    });
    expect(screen.getByTestId('today-tab-learning')).toHaveAttribute('aria-selected', 'true');

    // Switch to `All` tab BEFORE the initial diary fetch settles (`load({ diaries: false })` runs).
    await fireEvent.click(screen.getByTestId('today-tab-all'));
    expect(screen.getByTestId('today-tab-all')).toHaveAttribute('aria-selected', 'true');
    await tick();
    expect(screen.queryByTestId('today-hub-empty')).toBeNull();

    releaseDiaries?.();
    expect(await screen.findByText('Morning Pages')).toBeInTheDocument();
    expect(screen.queryByTestId('today-hub-empty')).toBeNull();

    view.unmount();
  });
});

describe('UnitView metadata row, CourseHeader empty guard, and CourseUnitContent inline notes', () => {
  it('omits empty course-header strip for unjoined viewer without schedule (T1) and folds empty unit notes', async () => {
    const made = setup();
    await made.workspace.load();
    const wsId = made.world.workspace.id;
    const openCourse = await made.backend.course.createCourse(wsId, {
      title: 'Open Seminar',
      visibility: 'open',
    });

    // Unjoined viewer (`made.other`) on an open course with no schedule: neither progress nor schedule renders.
    const otherWs = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWs.enter(wsId);
    const viewerCourse = new CourseStore(otherWs, openCourse.id);
    await viewerCourse.load();
    expect(viewerCourse.canTrackProgress).toBe(false);
    expect(viewerCourse.canEdit).toBe(false);
    expect(hasCourseScheduleSummary(viewerCourse)).toBe(false);

    const screenView = render(CourseScreen, {
      course: viewerCourse,
      unit: undefined,
      openings: new UnitOpenings(),
      onCreateFirstUnit: () => undefined,
      progress:
        viewerCourse.canTrackProgress || hasCourseScheduleSummary(viewerCourse)
          ? createRawSnippet(() => ({ render: () => '<div></div>' }))
          : undefined,
      tree: createRawSnippet(() => ({ render: () => '<div data-testid="stub-tree"></div>' })),
      missingUnit: createRawSnippet(() => ({ render: () => '<div></div>' })),
      body: createRawSnippet(() => ({ render: () => '<div></div>' })),
    });
    expect(screen.queryByTestId('course-header')).toBeNull();
    screenView.unmount();

    // Also verify `CourseHeader` renders nothing when `progress` is undefined, and renders cleanly when present.
    const emptyHeader = render(CourseHeader, { progress: undefined });
    expect(screen.queryByTestId('course-header')).toBeNull();
    emptyHeader.unmount();
    const barCheck = render(CourseProgressBar, { course: viewerCourse });
    const schedCheck = render(CourseSchedulePanel, { course: viewerCourse });
    expect(barCheck.container.textContent).toBe('');
    expect(schedCheck.container.textContent).toBe('');
    barCheck.unmount();
    schedCheck.unmount();
    viewerCourse.close();
    otherWs.close();

    const course = await made.backend.course.createCourse(wsId, {
      title: 'Algorithms',
      visibility: 'private',
    });
    const created = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Graph Traversal',
      amount: 30,
      amountUnit: 'minutes',
    });

    const courseStore = new CourseStore(made.workspace, course.id);
    await courseStore.load();
    const unitStore = new UnitStore(courseStore, created.id);
    await unitStore.load();
    await waitFor(() => {
      expect(unitStore.status).toBe('ready');
    });
    const unit = courseStore.units.find((u) => u.id === created.id);
    if (!unit) throw new Error('missing unit');
    const openings = new UnitOpenings();

    const view = render(UnitView, {
      course: courseStore,
      store: unitStore,
      unit,
      openings,
      body: createRawSnippet(() => ({ render: () => '<div></div>' })),
    });
    const metaRow = screen.getByTestId('unit-meta-row');
    expect(metaRow.querySelector('[data-testid="unit-progress-controls"]')).not.toBeNull();
    expect(metaRow.querySelector('[data-testid="unit-schedule-controls"]')).not.toBeNull();
    view.unmount();

    const contentView = render(CourseUnitContent, {
      workspace: made.workspace,
      store: courseStore,
      unit: unitStore,
      openings,
      outlined: () => undefined,
    });
    const footer = screen.getByTestId('unit-footer-actions');
    expect(footer.querySelector('[data-testid="unit-notes-add"]')).not.toBeNull();
    expect(screen.queryByTestId('unit-notes-panel')).toBeNull();

    await fireEvent.click(screen.getByTestId('unit-notes-add'));
    expect(await screen.findByTestId('unit-notes-panel')).toBeInTheDocument();

    contentView.unmount();
    unitStore.close();
    courseStore.close();
  });
});

describe('CardContent blank-card folding and empty CardComments cleanup', () => {
  it('folds empty sub-cards & attachments onto card-inline-actions, expands on drag/click, and omits empty comment filler', async () => {
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe = vi.fn();
        unobserve = vi.fn();
        disconnect = vi.fn();
      },
    );
    const made = setup();
    const { board } = await openFirstBoard(made);
    const created = await board.createCard({ title: '' });
    if (!created) throw new Error('failed to create blank card');
    const card = await board.showCard(created.id);
    await waitFor(() => {
      expect(card.status).toBe('ready');
    });

    const view = render(CardContent, {
      board,
      view: board.views[0],
      card,
      frame: 'dialog',
      cardHref: (id: string) => `/card/${id}`,
      onClose: () => undefined,
    });

    const inlineRow = screen.getByTestId('card-inline-actions');
    expect(inlineRow.querySelector('[data-testid="card-subcards-add"]')).not.toBeNull();
    const foldedRoot = screen.getByTestId('card-attachments');
    expect(inlineRow.contains(foldedRoot)).toBe(true);
    expect(screen.queryByTestId('card-subcards')).toBeNull();

    // Empty comments keep heading without "No comments yet." filler.
    const commentsSection = screen.getByTestId('card-comments');
    expect(commentsSection).toHaveTextContent('Comments 0');
    expect(commentsSection).not.toHaveTextContent('No comments yet.');

    // T3a: enter root -> enter child -> leave root -> leave child keeps SAME root node and balances `over`.
    const dt = { types: ['Files'], files: [] };
    const attachBtn = screen.getByTestId('attach');
    await fireEvent.dragEnter(foldedRoot, { dataTransfer: dt });
    await tick();
    expect(screen.getByTestId('card-attachments')).toBe(foldedRoot);
    expect(foldedRoot).toHaveAttribute('data-over', '');
    expect(foldedRoot).toHaveTextContent('Drop files here to attach them');

    await fireEvent.dragEnter(attachBtn, { dataTransfer: dt });
    await fireEvent.dragLeave(foldedRoot, { dataTransfer: dt });
    await tick();
    // Still inside child `attachBtn`: `data-over` stays active on the same root.
    expect(foldedRoot).toHaveAttribute('data-over', '');

    await fireEvent.dragLeave(attachBtn, { dataTransfer: dt });
    await tick();
    expect(foldedRoot).not.toHaveAttribute('data-over');
    expect(foldedRoot).not.toHaveTextContent('Drop files here');

    // T3b: cancelled drag (`dragend` on window) clears `data-over` without stranding open state.
    await fireEvent.dragEnter(foldedRoot, { dataTransfer: dt });
    await tick();
    expect(foldedRoot).toHaveAttribute('data-over', '');
    window.dispatchEvent(new Event('dragend'));
    await tick();
    expect(foldedRoot).not.toHaveAttribute('data-over');

    // Clicking "+ Sub-cards" expands full sub-cards section and focuses input.
    await fireEvent.click(screen.getByTestId('card-subcards-add'));
    await tick();
    expect(screen.getByTestId('card-subcards')).toBeInTheDocument();
    expect(document.activeElement).toBe(screen.getByTestId('subcard-new-input'));

    // T3d: dropping a file right onto the inline `card-attachments` root attaches it and expands to SECTION.
    const droppedFile = new File(['hello'], 'notes.txt', { type: 'text/plain' });
    const dropDt = { types: ['Files'], files: [droppedFile] };
    await fireEvent.dragEnter(foldedRoot, { dataTransfer: dropDt });
    await tick();
    expect(screen.getByTestId('card-attachments')).toBe(foldedRoot);
    await fireEvent.drop(foldedRoot, { dataTransfer: dropDt });
    await settle();
    const expandedSection = screen.getByTestId('card-attachments');
    expect(expandedSection.tagName).toBe('SECTION');
    expect(expandedSection).not.toHaveAttribute('data-over');
    expect(expandedSection).toHaveTextContent('notes.txt');

    view.unmount();
    board.closeCard();
    await settle();

    // T4: A card that OPENS with an existing sub-card (`subcardsExpanded` initially false)
    //     latches `SubcardsSection` so detaching the last sub-card keeps both draft value and focus!
    const parentCard = await board.createCard({ title: 'Parent with child' });
    if (!parentCard) throw new Error('failed to create parent card');
    const childCard = await board.createCard({ title: 'Initial child', parentId: parentCard.id });
    if (!childCard) throw new Error('failed to create child card');
    await settle();

    const openParent = await board.showCard(parentCard.id);
    await waitFor(() => {
      expect(openParent.status).toBe('ready');
    });

    const parentView = render(CardContent, {
      board,
      view: board.views[0],
      card: openParent,
      frame: 'dialog',
      cardHref: (id: string) => `/card/${id}`,
      onClose: () => undefined,
    });
    const newInput = screen.getByTestId<HTMLInputElement>('subcard-new-input');
    newInput.focus();
    await fireEvent.input(newInput, { target: { value: 'Preserved draft' } });
    expect(document.activeElement).toBe(newInput);

    await board.changeCard(childCard.id, (c) => ({ ...c, parentId: '' }), 'changeParent');
    await settle();

    const afterInput = screen.getByTestId<HTMLInputElement>('subcard-new-input');
    expect(afterInput).toBe(newInput);
    expect(afterInput.value).toBe('Preserved draft');
    expect(document.activeElement).toBe(newInput);

    parentView.unmount();
    board.closeCard();
    await settle();

    // N1: Focusing the folded Attach button and firing `change` on `attach-input` keeps focus
    //     on the expanded section's Attach button instead of losing it to `<body>` or dialog top.
    const focusCardSummary = await board.createCard({ title: 'Focus handoff card' });
    if (!focusCardSummary) throw new Error('failed to create focus card');
    const focusCard = await board.showCard(focusCardSummary.id);
    await waitFor(() => {
      expect(focusCard.status).toBe('ready');
    });

    const focusView = render(CardContent, {
      board,
      view: board.views[0],
      card: focusCard,
      frame: 'dialog',
      cardHref: (id: string) => `/card/${id}`,
      onClose: () => undefined,
    });
    const foldedAttachBtn = screen.getByTestId('attach');
    expect(screen.getByTestId('card-inline-actions').contains(foldedAttachBtn)).toBe(true);
    foldedAttachBtn.focus();
    expect(document.activeElement).toBe(foldedAttachBtn);

    const chosenFile = new File(['abc'], 'first.txt', { type: 'text/plain' });
    await fireEvent.change(screen.getByTestId('attach-input'), {
      target: { files: [chosenFile] },
    });
    await tick();

    const expandedAttachments = screen.getByTestId('card-attachments');
    expect(expandedAttachments.tagName).toBe('SECTION');
    const expandedAttachBtn = screen.getByTestId('attach');
    expect(expandedAttachments.contains(expandedAttachBtn)).toBe(true);
    expect(document.activeElement).toBe(expandedAttachBtn);

    await settle();
    focusView.unmount();
    board.closeCard();
    await settle();
  });
});
