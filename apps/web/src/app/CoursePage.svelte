<!--
  One course (`/w/<workspace>/courses/<course>/<unit>`): its chapters and units
  as a depth-2 tree on the left, and the open unit's title, collaborative body,
  backlinks, comments, and body versions in the center. Composes
  `features/course/`, `features/wiki/` (`PageTree`, `MovePageDialog`,
  `PageViewers`, `OutlineButton`, `OutlineColumns`), `features/card/`
  (`CardBody`, `CardBacklinks`, `CardComments`, `CommentComposer`,
  `BodyVersions`), and `features/shell/` (`TrashDialog`, `ShareDialog`).
-->
<script lang="ts">
  import type { Editor as TiptapEditor } from '@tiptap/core';
  import { untrack, type Snippet } from 'svelte';

  import { holdSaveKey } from '$lib/editor/save-key.ts';
  import AiAssist from '$lib/features/ai/AiAssist.svelte';
  import BodyVersions from '$lib/features/card/BodyVersions.svelte';
  import { unitVersions, VersionsReading } from '$lib/features/card/body-versions.svelte.ts';
  import CourseExamsTab from '$lib/features/course/CourseExamsTab.svelte';
  import CourseMeetingsTab from '$lib/features/course/CourseMeetingsTab.svelte';
  import CourseProgressBar from '$lib/features/course/CourseProgressBar.svelte';
  import { hasCourseScheduleSummary } from '$lib/features/course/course-schedule-labels.ts';
  import CourseSchedulePanel from '$lib/features/course/CourseSchedulePanel.svelte';
  import CourseScreen from '$lib/features/course/CourseScreen.svelte';
  import UnitMenu from '$lib/features/course/UnitMenu.svelte';
  import { UnitOpenings } from '$lib/features/course/unit-openings.svelte.ts';
  import {
    courseBarTools,
    registerContainerBarTools,
  } from '$lib/features/shell/container-bar-tools.svelte.ts';
  import OutlineButton from '$lib/features/wiki/OutlineButton.svelte';
  import OutlineColumns from '$lib/features/wiki/OutlineColumns.svelte';
  import { PageOutline } from '$lib/features/wiki/page-outline.svelte.ts';
  import PageViewers from '$lib/features/wiki/PageViewers.svelte';
  import { TreeOpen } from '$lib/features/wiki/tree-open.svelte.ts';
  import WikiJoin from '$lib/features/wiki/WikiJoin.svelte';
  import { m } from '$lib/i18n/paraglide/messages.js';
  import { afterOwnSteps } from '$lib/layout/back.svelte.ts';
  import { paneWidths } from '$lib/layout/pane-widths.svelte.ts';
  import { nameWindow } from '$lib/layout/window-title.svelte.ts';
  import { courseTreeRules, type PagePlace } from '$lib/logic/page-moves.ts';
  import { ancestorsOf, firstUnit } from '$lib/logic/page-tree.ts';
  import { offersAssistant } from '$lib/state/assistant.ts';
  import type { CourseUnit } from '$lib/state/course-types.ts';
  import { CourseStore } from '$lib/state/course.svelte.ts';
  import { referenceTitles } from '$lib/state/reference-titles.svelte.ts';
  import type { UnitStore } from '$lib/state/unit.svelte.ts';
  import type { PageDraft } from '$lib/state/wiki-types.ts';
  import type { Workspace } from '$lib/state/workspace.svelte.ts';

  import { CoursePageState, redirectUnitIfNeeded } from './course-page-state.svelte.ts';
  import CourseDialogs from './CourseDialogs.svelte';
  import CourseUnitContent from './CourseUnitContent.svelte';
  import CourseUnitTree from './CourseUnitTree.svelte';
  import ManagedContainer from './ManagedContainer.svelte';
  import NotFound from './NotFound.svelte';
  import { referencePlaces } from './reference-places.ts';
  import { isSharedRoute, workspaceIdOf, type CourseTab, type Router } from './router.svelte.ts';
  import TimeTargetControl from './TimeTargetControl.svelte';

  let { workspace, router }: { workspace: Workspace; router: Router } = $props();

  $effect.pre(() => {
    referenceTitles(workspace).places = referencePlaces(router);
  });

  const uid = $props.id();
  const courseId = $derived(router.route.kind === 'course' ? router.route.courseId : undefined);
  const unitId = $derived(router.route.kind === 'course' ? router.route.unitId : undefined);
  const activeTab = $derived<CourseTab>(
    router.route.kind === 'course' ? (router.route.courseTab ?? 'units') : 'units',
  );
  const focusMeetingId = $derived(
    router.route.kind === 'course' ? router.route.meetingId : undefined,
  );

  const course = $derived(courseId ? new CourseStore(workspace, courseId) : undefined);

  /** The editor of the shown unit's body, once its room's editor is made: not reactive on purpose. */
  let unitEditor: { unitId: string; editor: TiptapEditor } | undefined;

  /** Puts a suggestion of the assistant at the end of the unit's body, as the reader's own change. */
  async function insertInto(targetUnitId: string, markdown: string): Promise<boolean> {
    const held = unitEditor;
    if (held?.unitId !== targetUnitId) return false;
    const { appendMarkdown } = await import('$lib/editor/append-markdown.ts');
    return appendMarkdown(held.editor, markdown);
  }
  // Named here alone, by the unit shown (the course's first where the address names none).
  nameWindow(() => {
    const openUnit = course?.openUnit;
    const unit = openUnit && course.unit(openUnit.unitId);
    return [
      unit && (unit.title || m.course_unit_untitled()),
      course?.course && (course.course.title || m.course_untitled()),
    ];
  });
  const rules = courseTreeRules<CourseUnit>();

  const open = $derived(
    course
      ? new TreeOpen(workspace.me?.id ?? '', course.courseId, 'fvoci:course-open:')
      : undefined,
  );
  const outline = new PageOutline();
  const openings = new UnitOpenings();
  const page = new CoursePageState({
    workspace: () => workspace,
    router: () => router,
    course: () => course,
    open: () => open,
  });
  /** The versions of the open unit; resets automatically on course, unit, or tab change. */
  let versions = $derived<{
    courseId: string | undefined;
    unitId: string | undefined;
    tab: CourseTab;
    reading: VersionsReading | undefined;
    open: boolean;
  }>({
    courseId,
    unitId,
    tab: activeTab,
    reading: undefined,
    open: false,
  });

  $effect(() => {
    const store = course;
    if (!store) return;
    let deactivate: (() => void) | undefined;
    let unregisterTools: (() => void) | undefined;
    untrack(() => {
      deactivate = workspace.activateContainer(store);
      unregisterTools = registerContainerBarTools(workspace, store.courseId, () =>
        store.status === 'ready' && !store.missing
          ? courseBarTools({
              title: store.course?.title || m.course_untitled(),
              canEdit: store.canEdit,
              canManage: store.canManage,
              workspace,
              containerId: store.courseId,
              joinable: store.joinable,
              onShare:
                !isSharedRoute(router.route) && !store.course?.isTemplate
                  ? () => {
                      page.openShare(store);
                    }
                  : undefined,
              onTrash: () => {
                page.openTrash(store);
              },
              // Opened once the tab's entry is in: on a phone the bar's menu steps
              // back as it closes, and the tab waits for that, so a dialog opened at
              // once would take its entry under the tab's, and "back" would leave it.
              onNewMeeting: () => {
                router.openCourseTab('meetings');
                afterOwnSteps(() => {
                  page.makingMeeting = true;
                });
              },
              onNewExam: () => {
                router.openCourseTab('exams');
                afterOwnSteps(() => {
                  page.makingExam = true;
                });
              },
              onEdit: () => {
                page.settingsOpen = true;
              },
              onDelete: () => {
                page.deleteCourseOpen = true;
              },
            })
          : undefined,
      );
      page.resetForCourse();
      void store.load({ unitId, activeTab });
    });
    return () => {
      unregisterTools?.();
      store.close();
      deactivate?.();
    };
  });

  // Refresh meetings or exams only when switching to those tabs (§1.3.1).
  $effect(() => {
    const shown = course;
    const tab = activeTab;
    if (shown?.status !== 'ready') return;
    untrack(() => {
      shown.setActiveTab(tab);
    });
  });

  // Without a unit in the address (or if it points at a chapter): open the first unit on the Units tab.
  $effect(() => {
    if (course?.status !== 'ready' || activeTab !== 'units') return;
    redirectUnitIfNeeded(course, unitId, router);
  });

  // Keep ancestors of the open unit unfolded in the outline tree.
  const above = $derived(course && unitId ? ancestorsOf(course.units, unitId).join(' ') : '');
  $effect(() => {
    const ids = above;
    const target = open;
    if (ids !== '' && target) {
      untrack(() => {
        target.set(ids.split(' '));
      });
    }
  });

  // When the shown unit is deleted, move to the first remaining unit (or empty state).
  $effect(() => {
    const removed = course?.openUnit?.removed;
    if (!course || !removed) return;
    if (removed.by === 'others') {
      page.notice = m.course_unit_gone({ title: removed.title || m.course_unit_untitled() });
    }
    router.openUnit(firstUnit(course.units)?.id, { replace: true });
  });

  $effect.pre(() => {
    course?.presence.setCard(unitId);
  });

  const placed = $derived(
    activeTab !== 'units' ||
      unitId !== undefined ||
      !course ||
      firstUnit(course.units) === undefined,
  );

  $effect(() => {
    const shown = course;
    if (shown?.status === 'ready' && !shown.missing && placed) {
      return untrack(() => {
        shown.presence.setCard(unitId);
        return shown.presence.start();
      });
    }
    return undefined;
  });

  $effect(() => {
    const shown = course;
    const id = unitId;
    if (shown?.status !== 'ready') return;
    const target = id && shown.unit(id)?.kind === 'chapter' ? undefined : id;
    untrack(() => {
      shown.showUnit(target);
    });
  });

  const hasUnits = $derived(course?.units.some((item) => item.kind !== 'chapter') ?? false);
  const reading = $derived(
    Boolean(
      course &&
      hasUnits &&
      !course.openUnit?.missing &&
      unitId &&
      course.unit(unitId)?.kind === 'unit',
    ),
  );
</script>

<!-- A unit shown, the keys that keep a version of its body never open the browser save dialog. -->
<svelte:window
  onkeydown={(event: KeyboardEvent) => {
    if (course?.openUnit) holdSaveKey(event);
  }}
  onpagehide={() => {
    void course?.settleBody();
  }}
/>

{#if !course || course.status === 'idle' || course.status === 'loading'}
  <div class="grid h-full place-items-center p-6">
    <p class="text-muted-foreground" role="status">{m.app_loading()}</p>
  </div>
{:else if course.missing}
  {@const store = course}
  <ManagedContainer
    {workspace}
    {store}
    kind="course"
    shown={() => workspace.activeContainer === store}
    {router}
    onJoined={() => {
      page.joined = true;
    }}
  />
{:else if course.status === 'failed'}
  <div class="grid h-full place-items-center p-6 text-center">
    <p class="text-muted-foreground" role="alert">{m.app_problem_load()}</p>
  </div>
{:else if open}
  {@const store = course}
  {@const treeOpen = open}
  <div class="flex h-full min-h-0 flex-col">
    {#if store.joinable}
      <WikiJoin
        kind="course"
        joining={store.joining}
        onJoin={() => {
          void store.join().then((done) => {
            page.joined = done;
          });
        }}
      />
    {/if}
    {#snippet progressHeader()}<CourseProgressBar course={store} /><CourseSchedulePanel
        course={store}
      />{/snippet}
    <div data-print-document-title data-testid="print-document-title" class="hidden">
      {store.course?.title || m.course_untitled()}
    </div>
    <div class="min-h-0 flex-1">
      <CourseScreen
        course={store}
        unit={store.openUnit}
        {openings}
        {activeTab}
        onSelectTab={(tab: CourseTab) => {
          router.openCourseTab(tab);
        }}
        autofocusUnit={page.made === store.openUnit?.unitId}
        creating={page.creating}
        notice={page.notice}
        takeFocus={page.joined}
        onDismissNotice={page.dismissNotice}
        onCreateFirstUnit={() => void page.createUnit(store, {})}
        bind:makingMeeting={page.makingMeeting}
        bind:makingExam={page.makingExam}
        showBar={outline.mode === 'button' || (reading && outline.where === 'button')}
        stickyBar={outline.mode === 'button'}
        scrollAttach={outline.follow}
        barAttach={outline.bar}
        progress={store.canTrackProgress || hasCourseScheduleSummary(store)
          ? progressHeader
          : undefined}
      >
        {#snippet meetingsTab()}
          <CourseMeetingsTab course={store} {focusMeetingId} onOpenUnit={page.openUnit} />
        {/snippet}
        {#snippet examsTab()}
          <CourseExamsTab course={store} />
        {/snippet}
        {#snippet tree({ closeDrawer }: { closeDrawer: (restoreFocus?: boolean) => void })}
          <CourseUnitTree
            course={store}
            {treeOpen}
            {rules}
            creating={page.creating}
            pageHref={(id: string) =>
              router.href({
                workspaceId: workspaceIdOf(router.route),
                courseId,
                unitId: id,
              })}
            {closeDrawer}
            onOpenUnit={page.openUnit}
            onCreateUnit={(draft: PageDraft, onCreated?: () => void) => {
              void page.createUnit(store, draft, onCreated);
            }}
            onNewChapter={page.openNewChapter}
            onRenameChapter={page.openRenameChapter}
            onDeleteItem={page.openDeleteItem}
            onMoveUnit={(id: string, to: PagePlace) => page.moveUnit(store, id, to)}
            onMoveTo={page.openMoveTo}
          />
        {/snippet}
        {#snippet outlineButton()}
          {#if outline.mode === 'button'}
            <OutlineButton {outline} id="{uid}-outline" />
          {/if}
        {/snippet}
        {#snippet outlineWrap(content: Snippet)}
          <OutlineColumns {outline} id="{uid}-outline" wide={paneWidths.wideContent}>
            {@render content()}
          </OutlineColumns>
        {/snippet}
        {#snippet viewers(id: string)}
          <PageViewers wiki={store} pageId={id} of="unit" large />
        {/snippet}
        {#snippet unitActions(unit: UnitStore)}
          {@const shown = store.unit(unit.unitId)}
          {#if shown?.kind === 'unit'}
            {@const assistant = workspace.backend.assistant}
            {@const workspaceId = store.course?.workspaceId}
            {#if assistant && workspaceId && offersAssistant(workspace.info) && !isSharedRoute(router.route) && workspace.me?.id}
              {#key unit.unitId}
                <AiAssist
                  {assistant}
                  {workspaceId}
                  target={{ kind: 'unit', courseId: store.courseId, unitId: unit.unitId }}
                  canEdit={store.canEdit}
                  insert={(markdown: string) => insertInto(unit.unitId, markdown)}
                />
              {/key}
            {/if}
            {#if !isSharedRoute(router.route) && !store.course?.isTemplate && workspace.backend.time && workspace.me?.id}
              <TimeTargetControl
                {workspace}
                workspaceId={store.course?.workspaceId}
                containerId={store.courseId}
                blockId={unit.unitId}
                defaultKind="lecture"
              />
            {/if}
            <UnitMenu
              course={store}
              unit={shown}
              {openings}
              onVersions={() => {
                versions = {
                  courseId: versions.courseId,
                  unitId: versions.unitId,
                  tab: versions.tab,
                  reading: new VersionsReading(unitVersions(unit)),
                  open: true,
                };
              }}
            />
          {/if}
        {/snippet}
        {#snippet missingUnit()}
          <NotFound {router} />
        {/snippet}
        {#snippet body(unit: UnitStore)}
          <CourseUnitContent
            {workspace}
            {store}
            {unit}
            {openings}
            outlined={outline.source}
            unitHref={(id: string) =>
              router.href({
                workspaceId: workspaceIdOf(router.route),
                courseId,
                unitId: id,
              })}
            onOpenUnit={page.openUnit}
            onEditor={(editor: TiptapEditor) => {
              unitEditor = { unitId: unit.unitId, editor };
            }}
          />
        {/snippet}
      </CourseScreen>
    </div>
  </div>

  {#if versions.reading && activeTab === 'units'}
    <BodyVersions
      bind:open={
        () => versions.open,
        (next: boolean) => {
          versions = { ...versions, open: next };
        }
      }
      reading={versions.reading}
      container={store}
      of="unit"
    />
  {/if}

  <CourseDialogs
    {workspace}
    {store}
    {router}
    {rules}
    moving={page.moving}
    bind:movingOpen={page.movingOpen}
    onMoveUnit={(id: string, to: PagePlace) => void page.moveUnit(store, id, to)}
    chapterDialog={page.chapterDialog}
    bind:chapterOpen={page.chapterOpen}
    onSubmitChapter={(title: string) => void page.submitChapter(store, title)}
    deleting={page.deleting}
    bind:deleteOpen={page.deleteOpen}
    trash={page.trash}
    bind:trashOpen={page.trashOpen}
    bind:sharing={page.sharing}
    bind:settingsOpen={page.settingsOpen}
    bind:deleteCourseOpen={page.deleteCourseOpen}
    onDeleteCourse={() => void page.deleteCourse(store)}
  />
{/if}
