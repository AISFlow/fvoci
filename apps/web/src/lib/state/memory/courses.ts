/**
 * The courses of the backend in memory (`Backend.course`), following the server
 * rules (`crates/store/src/courses.rs`, `page_places.rs`):
 * - A course is a container of kind `course` (no template, no card properties).
 * - Chapters (`type: 'chapter'`) are title-only top-level groupings (`parentId === ''`,
 *   `body === null`, no collab room).
 * - Units (`type: 'unit'`) sit at the top or directly under a chapter (`depth <= 2`).
 * - Independent limits: 200 chapters (`too_many_chapters`) and 2,000 units (`too_many_units`).
 * - Deleting a chapter deletes its units together as one trash entry; restoring a unit
 *   whose chapter is gone restores it last at the top.
 */
import type { DocNode } from '../../editor/schema.ts';
import type { Container } from '../../logic/wire.ts';
import type { BackendError, DeletedItem, Paging } from '../backend.ts';
import type {
  CourseDraft,
  CourseExamsApi,
  CourseMeetingsApi,
  CourseProgressSummary,
  Courses,
  CourseScheduleUpdate,
  CourseScheduleView,
  CourseUnit,
  CourseUnitDetail,
  RedistributeScheduleRequest,
  UnitDraft,
  UnitMove,
  UnitPatch,
  UnitProgress,
  UnitProgressUpdate,
  UnitScheduleUpdate,
  WorkspaceLearningToday,
} from '../course-types.ts';
import type { WithReactions } from '../reaction-types.ts';

import { MemoryBodyVersions } from './body-versions.ts';
import { memoryCourseExams } from './course-exams.ts';
import { memoryCourseMeetings } from './course-meetings.ts';
import {
  memoryDeleteCourseSchedule,
  memoryGetCourseSchedule,
  memoryGetWorkspaceLearningToday,
  memoryPutCourseSchedule,
  memoryPutUnitSchedule,
  memoryRedistributeCourseSchedule,
  memoryRedistributeMyCourseSchedule,
} from './course-schedules.ts';
import {
  createMemoryCourse,
  createMemoryCourseUnit,
  deletedMemoryCourseUnits,
  deleteMemoryCourseUnit,
  listMemoryCourses,
  listMemoryCourseUnits,
  moveMemoryCourseUnit,
  patchMemoryCourseUnit,
  readMemoryCourseUnit,
  restoreMemoryCourseUnit,
  type MemoryCourseContext,
} from './course-units.ts';
import { MemoryPageComments, type OnPage } from './page-comments.ts';
import { DEFAULT_COURSE_LIMITS, type CourseLimits } from './page-tree.ts';
import { memoryMyProgress, memoryProgressSummary, memoryPutUnitProgress } from './unit-progress.ts';
import { MemoryUnitReviews } from './unit-reviews.ts';
import {
  memoryUnwatchUnit,
  memoryWatchingUnits,
  memoryWatchUnit,
  setUnitWatch,
} from './unit-watch.ts';
import type { WikiHost } from './wikis.ts';
import type { World } from './world.ts';

export class MemoryCourses extends MemoryPageComments implements Courses {
  readonly #host: WikiHost;
  readonly #failures = new Map<keyof Courses, BackendError>();
  /** The limits a memory course is held to; a test may lower them to reach them. */
  limits: CourseLimits = DEFAULT_COURSE_LIMITS;
  #bodyVersions: MemoryBodyVersions | undefined;
  readonly meetings: CourseMeetingsApi;
  readonly exams: CourseExamsApi;
  #reviews: MemoryUnitReviews | undefined;

  constructor(host: WikiHost) {
    super();
    this.#host = host;
    this.meetings = memoryCourseMeetings(host, () => this.#enter('meetings'));
    this.exams = memoryCourseExams(host, () => this.#enter('exams'));
  }

  get #world(): World {
    return this.#host.world;
  }

  get #ctx(): MemoryCourseContext {
    return { world: this.#world, userId: this.#host.userId, limits: this.limits };
  }

  get reviews(): MemoryUnitReviews {
    return (this.#reviews ??= new MemoryUnitReviews(this.#host, () => this.#enter('reviews')));
  }

  get bodyVersions(): MemoryBodyVersions {
    return (this.#bodyVersions ??= new MemoryBodyVersions(
      this.#world,
      this.#host.userId,
      () => this.#enter('bodyVersions'),
      'unit',
    ));
  }

  protected enter(method: keyof Courses): Promise<void> {
    return this.#enter(method);
  }

  protected on(courseId: string, unitId: string): OnPage {
    return {
      world: this.#world,
      userId: this.#host.userId,
      wikiId: courseId,
      pageId: unitId,
      containerKind: 'course',
      blockType: 'unit',
    };
  }

  override async createComment(courseId: string, unitId: string, body: DocNode) {
    const comment = await super.createComment(courseId, unitId, body);
    const course = this.#world.containers.get(courseId);
    if (course && !course.isTemplate && course.workspaceId === this.#world.workspace.id) {
      setUnitWatch(this.#world, this.#host.userId, unitId, true);
    }
    return comment;
  }

  /** Makes the next call of `method` reject with `error`, once. */
  failNext(method: keyof Courses, error: BackendError): void {
    this.#failures.set(method, error);
  }

  async #enter(method: keyof Courses): Promise<void> {
    if (this.#host.latency > 0)
      await new Promise((resolve) => setTimeout(resolve, this.#host.latency));
    else await Promise.resolve();
    const failure = this.#failures.get(method);
    if (failure) {
      this.#failures.delete(method);
      throw failure;
    }
  }

  async courses(workspaceId: string): Promise<Container[]> {
    await this.#enter('courses');
    return listMemoryCourses(this.#world, this.#host.userId, workspaceId);
  }

  async createCourse(workspaceId: string, draft: CourseDraft): Promise<Container> {
    await this.#enter('createCourse');
    return createMemoryCourse(this.#world, this.#host.userId, workspaceId, draft);
  }

  async units(courseId: string): Promise<CourseUnit[]> {
    await this.#enter('units');
    return listMemoryCourseUnits(this.#ctx, courseId);
  }

  async unit(courseId: string, unitId: string): Promise<WithReactions<CourseUnitDetail>> {
    await this.#enter('unit');
    return readMemoryCourseUnit(this.#ctx, courseId, unitId);
  }

  async createUnit(courseId: string, draft: UnitDraft): Promise<CourseUnitDetail> {
    await this.#enter('createUnit');
    return createMemoryCourseUnit(this.#ctx, courseId, draft);
  }

  async patchUnit(courseId: string, unitId: string, patch: UnitPatch): Promise<CourseUnitDetail> {
    await this.#enter('patchUnit');
    return patchMemoryCourseUnit(this.#ctx, courseId, unitId, patch);
  }

  async moveUnit(courseId: string, unitId: string, to: UnitMove): Promise<CourseUnitDetail> {
    await this.#enter('moveUnit');
    return moveMemoryCourseUnit(this.#ctx, courseId, unitId, to);
  }

  async deleteUnit(courseId: string, unitId: string): Promise<void> {
    await this.#enter('deleteUnit');
    deleteMemoryCourseUnit(this.#ctx, courseId, unitId);
  }

  async deletedUnits(courseId: string, paging?: Paging): Promise<DeletedItem[]> {
    await this.#enter('deletedUnits');
    return deletedMemoryCourseUnits(this.#ctx, courseId, paging);
  }

  async restoreUnit(courseId: string, unitId: string): Promise<CourseUnitDetail> {
    await this.#enter('restoreUnit');
    return restoreMemoryCourseUnit(this.#ctx, courseId, unitId);
  }

  async watching(workspaceId: string, userId: string): Promise<string[]> {
    await this.#enter('watching');
    return memoryWatchingUnits(this.#world, this.#host.userId, workspaceId, userId);
  }

  async watchUnit(workspaceId: string, unitId: string, userId: string): Promise<void> {
    await this.#enter('watchUnit');
    memoryWatchUnit(this.#world, this.#host.userId, workspaceId, unitId, userId);
  }

  async unwatchUnit(workspaceId: string, unitId: string, userId: string): Promise<void> {
    await this.#enter('unwatchUnit');
    memoryUnwatchUnit(this.#world, this.#host.userId, workspaceId, unitId, userId);
  }

  async myProgress(courseId: string): Promise<UnitProgress[]> {
    await this.#enter('myProgress');
    return memoryMyProgress(this.#world, this.#host.userId, courseId);
  }

  async putUnitProgress(
    courseId: string,
    unitId: string,
    update: UnitProgressUpdate,
  ): Promise<UnitProgress> {
    await this.#enter('putUnitProgress');
    return memoryPutUnitProgress(this.#world, this.#host.userId, courseId, unitId, update);
  }

  async progressSummary(courseId: string): Promise<CourseProgressSummary> {
    await this.#enter('progressSummary');
    return memoryProgressSummary(this.#world, this.#host.userId, courseId);
  }

  async schedule(courseId: string): Promise<CourseScheduleView> {
    await this.#enter('schedule');
    return memoryGetCourseSchedule(this.#world, this.#host.userId, courseId);
  }

  async putSchedule(courseId: string, update: CourseScheduleUpdate): Promise<CourseScheduleView> {
    await this.#enter('putSchedule');
    return memoryPutCourseSchedule(this.#world, this.#host.userId, courseId, update);
  }

  async deleteSchedule(courseId: string): Promise<void> {
    await this.#enter('deleteSchedule');
    memoryDeleteCourseSchedule(this.#world, this.#host.userId, courseId);
  }

  async redistributeSchedule(
    courseId: string,
    request: RedistributeScheduleRequest,
  ): Promise<CourseScheduleView> {
    await this.#enter('redistributeSchedule');
    return memoryRedistributeCourseSchedule(this.#world, this.#host.userId, courseId, request);
  }

  async redistributeMySchedule(
    courseId: string,
    request: RedistributeScheduleRequest,
  ): Promise<CourseScheduleView> {
    await this.#enter('redistributeMySchedule');
    return memoryRedistributeMyCourseSchedule(this.#world, this.#host.userId, courseId, request);
  }

  async putUnitSchedule(
    courseId: string,
    unitId: string,
    update: UnitScheduleUpdate,
  ): Promise<UnitProgress> {
    await this.#enter('putUnitSchedule');
    return memoryPutUnitSchedule(this.#world, this.#host.userId, courseId, unitId, update);
  }

  async learningToday(workspaceId: string): Promise<WorkspaceLearningToday> {
    await this.#enter('learningToday');
    return memoryGetWorkspaceLearningToday(this.#world, this.#host.userId, workspaceId);
  }
}
