/**
 * Course-specific live change and background resync coordination for
 * `CourseStore` (`course.svelte.ts`); container-common change/resync handling
 * lives on `TreeContainer`.
 */
import type { Container, ContainerMember } from '../logic/wire.ts';

import type {
  Change,
  ContainerPermissions,
  Courses,
  CourseUnit,
  CourseUnitDetail,
  UnitDraft,
} from './backend.ts';
import type { CourseStore, CourseStoreTab } from './course.svelte.ts';
import type { HierarchyWriteQueue } from './hierarchy-writes.ts';
import type { MemberWrites } from './member-writes.ts';
import type { PermissionsGate } from './permissions-gate.ts';
import { memberId } from './user-names.ts';

export interface CourseSyncHost {
  readonly store: CourseStore;
  readonly courses: () => Courses;
  readonly writes: HierarchyWriteQueue<CourseUnit, CourseUnitDetail, UnitDraft>;
  readonly people: MemberWrites;
  readonly permGate: PermissionsGate;
  activeTab(): CourseStoreTab;
  isClosed(): boolean;
  nextReading(): number;
  currentReading(): number;
  clearWatchingCache(): void;
  takeCourse(course: Container): void;
  applyCommonChange(
    change: Change,
    reload: () => void,
    onMembersChanged: (
      previous: readonly ContainerMember[],
      next: readonly ContainerMember[],
    ) => void,
  ): boolean;
  applyRefreshedUnits(units: readonly CourseUnit[], before: readonly string[], mark: number): void;
  handleRefreshFailure(error: unknown, reading: number, reload: () => void): void;
  refreshActiveTab(): void;
}

export function applyCourseChange(host: CourseSyncHost, change: Change): void {
  const { store, writes } = host;
  const reload = (): void => {
    void store.load({ activeTab: host.activeTab() });
  };
  const handled = host.applyCommonChange(change, reload, (previous, next) => {
    const removed = previous.some((p) => !next.some((n) => memberId(n) === memberId(p)));
    const meId = store.workspace.me?.id;
    if (meId && !next.some((m) => memberId(m) === meId)) {
      store.progress.clearMine();
      store.schedule.clearMine();
      store.events.clearMine();
      host.clearWatchingCache();
    } else if (removed && host.activeTab() === 'exams') {
      void store.events.refreshExams();
    }
  });
  if (handled) return;

  switch (change.kind) {
    case 'units':
      for (const unit of change.units) store.receiveUnit(unit);
      void store.schedule.refresh();
      break;
    case 'blocksDeleted': {
      const hadUnit = store.units.some((unit) => change.blockIds.includes(unit.id));
      writes.forget(change.blockIds, 'others');
      store.openUnit?.comments.forget(change.blockIds);
      if (hadUnit) void store.schedule.refresh();
      break;
    }
    default:
      break;
  }
}

export async function refreshCourse(host: CourseSyncHost): Promise<void> {
  const { store, writes, people } = host;
  if (store.status !== 'ready' || host.isClosed()) return;
  const reading = host.nextReading();
  const before = store.units.map((unit) => unit.id);
  const mark = writes.forgettings;
  const membersTold = people.told;
  const permSeq = host.permGate.nextSeq();
  const progressMark = store.progress.writeVersion;
  const scheduleMark = store.schedule.writeVersion;
  host.clearWatchingCache();
  try {
    const courses = host.courses();
    const workspaceId = store.workspace.info?.id;
    const [course, units, members, permissions, progress, summary, schedule]: [
      Container,
      CourseUnit[],
      ContainerMember[],
      ContainerPermissions,
      Awaited<ReturnType<Courses['myProgress']>>,
      Awaited<ReturnType<Courses['progressSummary']>>,
      Awaited<ReturnType<Courses['schedule']>>,
    ] = await Promise.all([
      store.workspace.backend.container(store.courseId),
      courses.units(store.courseId),
      store.workspace.backend.members(store.courseId),
      store.workspace.backend.myPermissions(store.courseId),
      courses.myProgress(store.courseId, workspaceId),
      courses.progressSummary(store.courseId, workspaceId),
      courses.schedule(store.courseId, workspaceId),
    ]);
    if (host.isClosed() || reading !== host.currentReading()) return;
    host.permGate.take(permissions, permSeq);
    const pendingPermissions = host.permGate.pendingAfter(permSeq);
    if (pendingPermissions) {
      await pendingPermissions;
      if (host.isClosed() || reading !== host.currentReading()) return;
    }
    host.takeCourse(course);
    if (membersTold === people.told) store.members = members;
    store.progress.take(progress, summary, progressMark);
    store.schedule.take(schedule, scheduleMark);
    host.refreshActiveTab();
    // The meetings and the exams too, which bring their tabs: the server tells nobody of them.
    void store.events.refreshAll();
    host.applyRefreshedUnits(units, before, mark);
  } catch (error) {
    host.handleRefreshFailure(error, reading, () => {
      void store.load({ activeTab: host.activeTab() });
    });
  }
}
