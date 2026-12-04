/**
 * One open course: the course container itself, its members, its outline of
 * chapters and units (`pageTree`), and the open `UnitStore`, built on
 * `TreeContainer` (`joinsByWrite: false` so learners enroll explicitly).
 */
import { isEmptyDoc } from '../editor/schema.ts';
import type { PagePlace } from '../logic/page-moves.ts';
import type { Container } from '../logic/wire.ts';

import type {
  Courses,
  CourseUnit,
  CourseUnitDetail,
  DeletedItem,
  Paging,
  UnitDraft,
} from './backend.ts';
import { containerOfWorkspace } from './board-parts.ts';
import { CourseMeetingsState } from './course-meetings.svelte.ts';
import { CourseProgress } from './course-progress.svelte.ts';
import { CourseScheduleState } from './course-schedule.svelte.ts';
import { applyCourseChange, refreshCourse, type CourseSyncHost } from './course-sync.ts';
import type {
  CourseLooks,
  CourseProgressSummary,
  ScheduledUnit,
  UnitProgress,
} from './course-types.ts';
export type { CourseLooks };
import { TreeContainer } from './tree-container.svelte.ts';
import type { TreeSource } from './tree-source.ts';
import { courseReviewIntervals } from './unit-review-types.ts';
import { UnitStore } from './unit.svelte.ts';
import type { Workspace } from './workspace.svelte.ts';
import { take } from './write.ts';

export type CourseStoreTab = 'units' | 'meetings' | 'exams';

/** Where a unit was marked complete: the toggle in its head, or the bar at its foot. */
export type UnitCompletePlace = 'head' | 'foot';

/**
 * A unit the reader just marked complete on its page, offered a first review where it
 * was marked (`at`): the days suggested, and once one is planned, its date.
 */
export interface ReviewOffer {
  unitId: string;
  at: UnitCompletePlace;
  days: number;
  scheduledDate?: string | undefined;
}

export class CourseStore
  extends TreeContainer<CourseUnit, CourseUnitDetail, UnitDraft, UnitStore>
  implements TreeSource<CourseUnit>
{
  readonly kind = 'course' as const;
  readonly courseId: string;

  readonly canTrackProgress = $derived(this.status === 'ready' && this.role !== '');

  /**
   * The first review offered for the unit just marked complete here, by either toggle: gone
   * once skipped, when the unit is marked incomplete again, or when another unit is shown.
   */
  reviewOffer = $state.raw<ReviewOffer | undefined>(undefined);

  #activeTab: CourseStoreTab = 'units';
  #watchingIds: Set<string> | undefined;
  #watchingLoad: Promise<Set<string> | undefined> | undefined;

  readonly progress: CourseProgress;
  readonly schedule: CourseScheduleState;
  readonly events: CourseMeetingsState;
  readonly #sync: CourseSyncHost;

  constructor(workspace: Workspace, courseId: string) {
    super({
      workspace,
      containerId: courseId,
      joinsByWrite: false,
      changeStep: 'changeCourse',
    });
    this.courseId = courseId;
    const base = {
      courseId,
      workspace,
      courses: () => this.#courses,
      canTrack: () => this.canTrackProgress,
      isClosed: () => this.isClosed(),
    };
    this.progress = new CourseProgress({
      ...base,
      units: () => this.units,
      onCompletionChanged: (unitId, completed) => {
        this.schedule.reconcileCompletion(unitId, completed);
      },
    });
    this.schedule = new CourseScheduleState({
      ...base,
      canEdit: () => this.canEdit,
      takeUnit: (unit) => {
        this.receiveUnit(unit);
      },
      applyProgress: (row) => {
        this.progress.applyRow(row);
      },
      refreshMine: () => void this.progress.refreshMine(),
      syncUnitDates: (units) => {
        this.#syncUnitDates(units);
      },
    });
    this.events = new CourseMeetingsState({
      ...base,
      canEdit: () => this.canEdit,
      canManageRoles: () => this.permissions.canManageRoles,
    });
    this.#sync = {
      store: this,
      courses: () => this.#courses,
      writes: this.writes,
      people: this.people,
      permGate: this.permGate,
      activeTab: () => this.#activeTab,
      isClosed: () => this.isClosed(),
      nextReading: () => this.nextReading(),
      currentReading: () => this.currentReading(),
      clearWatchingCache: () => {
        this.#watchingIds = undefined;
      },
      takeCourse: (course) => {
        this.takeContainer(course);
      },
      applyCommonChange: (change, reload, onMembersChanged) =>
        this.applyCommonChange(change, { reload, onMembersChanged }),
      applyRefreshedUnits: (units, before, mark) => {
        this.applyRefreshedItems(units, before, mark);
      },
      handleRefreshFailure: (error, reading, reload) => {
        this.handleRefreshFailure(error, reading, reload);
      },
      refreshActiveTab: () => {
        this.#refreshActiveTab();
      },
    };
  }

  get course(): Container | undefined {
    return this.container;
  }

  set course(course: Container | undefined) {
    this.container = course;
  }

  get units(): CourseUnit[] {
    return this.items;
  }

  set units(units: CourseUnit[]) {
    this.items = units;
  }

  get pages(): readonly CourseUnit[] {
    return this.items;
  }

  get openUnit(): UnitStore | undefined {
    return this.openItem;
  }

  set openUnit(unit: UnitStore | undefined) {
    this.openItem = unit;
  }

  get #courses(): Courses {
    const courses = this.workspace.backend.course;
    if (!courses) throw new Error('this backend has no courses');
    return courses;
  }

  page(id: string | undefined): CourseUnit | undefined {
    return this.findItem(id);
  }

  unit(unitId: string | undefined): CourseUnit | undefined {
    return this.findItem(unitId);
  }

  protected override sendCreateItem(draft: UnitDraft): Promise<CourseUnitDetail> {
    return this.#courses.createUnit(this.courseId, draft);
  }

  protected override async itemHasBody(unitId: string): Promise<boolean> {
    const { kind, body } = await this.#courses.unit(this.courseId, unitId);
    return kind === 'unit' && body !== null && !isEmptyDoc(body);
  }

  protected override sendDeleteItem(unitId: string): Promise<void> {
    return this.#courses.deleteUnit(this.courseId, unitId);
  }

  protected override sendRestoreItem(unitId: string): Promise<CourseUnitDetail> {
    return this.#courses.restoreUnit(this.courseId, unitId);
  }

  protected override sendMoveItem(unitId: string, to: PagePlace): Promise<CourseUnitDetail> {
    return this.#courses.moveUnit(this.courseId, unitId, to);
  }

  protected override sendPatchItemTitle(unitId: string, title: string): Promise<CourseUnitDetail> {
    return this.#courses.patchUnit(this.courseId, unitId, { title });
  }

  protected override rereadContainer(): void {
    void refreshCourse(this.#sync);
  }

  async isWatchingUnit(unitId: string): Promise<boolean | undefined> {
    if (this.#watchingIds) return this.#watchingIds.has(unitId);
    const workspaceId = this.workspace.info?.id;
    const meId = this.workspace.me?.id;
    if (!workspaceId || !meId) return undefined;
    this.#watchingLoad ??= this.#courses
      .watching(workspaceId, meId)
      .then((ids) => {
        // eslint-disable-next-line svelte/prefer-svelte-reactivity -- non-rendered subscription cache
        const set = new Set(ids);
        this.#watchingIds = set;
        return set;
      })
      .catch(() => undefined)
      .finally(() => {
        this.#watchingLoad = undefined;
      });
    const set = await this.#watchingLoad;
    return set?.has(unitId);
  }

  noteWatching(unitId: string, watching: boolean): void {
    if (!this.#watchingIds) return;
    if (watching) this.#watchingIds.add(unitId);
    else this.#watchingIds.delete(unitId);
  }

  isSpeculativeUnit(unitId: string): boolean {
    return this.speculativeItemId === unitId;
  }

  clearSpeculativeUnit(unitId: string): void {
    this.clearSpeculativeItem(unitId);
  }

  setActiveTab(tab: CourseStoreTab): void {
    const changed = this.#activeTab !== tab;
    this.#activeTab = tab;
    if (changed && this.status === 'ready') this.#refreshActiveTab();
  }

  #refreshActiveTab(): void {
    if (this.#activeTab === 'meetings') void this.events.refreshMeetings();
    else if (this.#activeTab === 'exams') void this.events.refreshExams();
  }

  async load(options: { unitId?: string; activeTab?: CourseStoreTab } = {}): Promise<void> {
    this.status = 'loading';
    this.missing = false;
    const reading = this.nextReading();
    const before = this.units.map((unit) => unit.id);
    const beforeTitle = (this.openUnit && this.unit(this.openUnit.unitId)?.title) ?? '';
    const membersTold = this.people.told;
    const mark = this.writes.forgettings;
    const progressMark = this.progress.writeVersion;
    const scheduleMark = this.schedule.writeVersion;
    if (options.activeTab) this.#activeTab = options.activeTab;
    const initialUnitId = this.#activeTab === 'units' ? options.unitId : undefined;
    try {
      this.beginWatch((change) => {
        applyCourseChange(this.#sync, change);
      });
      const backend = this.workspace.backend;
      const workspaceId = this.workspace.info?.id;
      const permSeq = this.permGate.nextSeq();
      const reads = Promise.all([
        containerOfWorkspace(backend, this.courseId, workspaceId, 'course'),
        this.#courses.units(this.courseId),
        backend.members(this.courseId),
        backend.myPermissions(this.courseId),
        this.#courses.myProgress(this.courseId, workspaceId),
        this.#courses.progressSummary(this.courseId, workspaceId),
        this.#courses.schedule(this.courseId, workspaceId),
      ]);
      if (initialUnitId) this.showUnit(initialUnitId, { speculative: true });
      else this.speculativeItemId = undefined;

      const [course, units, members, permissions, progress, summary, schedule] = await reads;
      if (this.isClosed() || reading !== this.currentReading()) return;
      this.applyLoadedContainer(course, members, permissions, membersTold, permSeq);
      const pendingPermissions = this.permGate.pendingAfter(permSeq);
      if (pendingPermissions) {
        await pendingPermissions;
        if (this.isClosed() || reading !== this.currentReading()) return;
      }
      this.applyLoadedItems(units, before, mark);
      this.progress.take(progress, summary, progressMark);
      this.schedule.take(schedule, scheduleMark);
      if (this.speculativeItemId) {
        const node = this.unit(this.speculativeItemId);
        if (!node || node.kind === 'chapter') this.clearSpeculativeUnit(this.speculativeItemId);
        this.speculativeItemId = undefined;
      } else if (this.openUnit?.status === 'ready' && !this.unit(this.openUnit.unitId)) {
        this.openUnit.gone('others', beforeTitle);
      }
      this.status = 'ready';
      // Both, not the tab shown alone: a tab of meetings or exams shows once it holds one.
      void this.events.refreshAll();
    } catch (error) {
      this.handleLoadFailure(error, reading);
    }
  }

  join(): Promise<boolean> {
    return this.joinContainer(() =>
      this.load({ activeTab: this.#activeTab, unitId: this.openUnit?.unitId }),
    );
  }

  showUnit(
    unitId: string | undefined,
    options: { speculative?: boolean } = {},
  ): UnitStore | undefined {
    if (this.reviewOffer && this.reviewOffer.unitId !== unitId) this.reviewOffer = undefined;
    return this.showItem(
      unitId,
      Boolean(options.speculative),
      (id, speculative) => new UnitStore(this, id, { speculative }),
    );
  }

  receiveUnit(unit: CourseUnit): void {
    if (this.writes.receive(unit)) this.takeItem(unit);
  }

  protected override takeItem(unit: CourseUnit): void {
    if (unit.courseId !== this.courseId || !this.writes.admits(unit)) return;
    const isNew = unit.kind === 'unit' && !this.units.some((existing) => existing.id === unit.id);
    this.units = take(this.units, unit);
    if (isNew && this.canTrackProgress) void this.progress.refreshMine();
    const shown = this.openUnit;
    if (shown?.unitId !== unit.id) return;
    if (shown.missing) void shown.load();
    else shown.unitChanged(unit);
  }

  createUnit(draft: UnitDraft): Promise<CourseUnitDetail | undefined> {
    return this.writes.create(draft, 'createUnit');
  }

  moveUnit(unitId: string, to: PagePlace): Promise<boolean> {
    return this.moveItem(unitId, to, 'moveUnit');
  }

  deleteUnit(unitId: string): Promise<boolean> {
    return this.writes.remove(unitId, 'deleteUnit');
  }

  async deletedUnits(paging?: Paging): Promise<DeletedItem[]> {
    await this.writes.deletionsAnswered();
    return this.#courses.deletedUnits(this.courseId, paging);
  }

  restoreUnit(unitId: string): Promise<void> {
    return this.writes.restore(unitId);
  }

  changeUnitTitle(unitId: string, title: string): Promise<void> {
    return this.writes.changeTitle(unitId, title, 'changeUnitTitle');
  }

  changeCourse(
    looks: CourseLooks,
    step: 'changeCourse' | 'changeVisibility' | 'changeMinimumRole' = 'changeCourse',
  ): Promise<void> {
    return this.changeContainer(looks, step);
  }

  #syncUnitDates(scheduled: readonly ScheduledUnit[]): void {
    const byId: Record<string, ScheduledUnit | undefined> = Object.fromEntries(
      scheduled.map((item) => [item.unitId, item]),
    );
    this.units = this.units.map((unit) => {
      const next = byId[unit.id];
      return next ? { ...unit, scheduledDate: next.scheduledDate } : unit;
    });
  }

  get myProgress(): ReadonlyMap<string, UnitProgress> {
    return this.progress.myProgress;
  }

  get progressSummary(): CourseProgressSummary | null {
    return this.progress.progressSummary;
  }

  /**
   * Marks the unit complete, or incomplete again. Marked complete on the unit shown, its
   * first review is offered where it was marked (`at`); marked incomplete, the offer goes.
   */
  async toggleUnitComplete(unitId: string, at: UnitCompletePlace = 'head'): Promise<boolean> {
    const wasCompleted = this.progress.isCompleted(unitId);
    const ok = await this.progress.toggleComplete(unitId);
    if (!ok) return false;
    if (!wasCompleted && this.progress.isCompleted(unitId)) {
      // The reader went to another unit meanwhile: nothing is offered there.
      if (this.openUnit && this.openUnit.unitId !== unitId) return true;
      const intervals = courseReviewIntervals(this.course?.properties);
      const days = this.progress.of(unitId)?.suggestedNextIntervalDays ?? intervals[0] ?? 1;
      this.reviewOffer = { unitId, at, days };
    } else if (this.reviewOffer?.unitId === unitId) {
      this.reviewOffer = undefined;
    }
    return true;
  }

  /** The offered review was planned for `scheduledDate`: told where it was offered. */
  reviewScheduled(unitId: string, scheduledDate: string): void {
    const offer = this.reviewOffer;
    if (offer?.unitId === unitId) this.reviewOffer = { ...offer, scheduledDate };
  }

  /** The offered review was declined. */
  dismissReviewOffer(unitId: string): void {
    if (this.reviewOffer?.unitId === unitId) this.reviewOffer = undefined;
  }

  setUnitLastPosition(unitId: string, position: string | null): Promise<boolean> {
    return this.progress.setLastPosition(unitId, position);
  }

  refreshProgressSummary(): Promise<void> {
    return this.progress.refreshSummary();
  }
}
