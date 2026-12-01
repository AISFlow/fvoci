/**
 * Course container creation/listing and depth-2 chapter/unit tree CRUD
 * operations for `MemoryCourses` (`memory/courses.ts`).
 */
import type { DocNode } from '../../editor/schema.ts';
import { createBoard, type Container } from '../../logic/wire.ts';
import { BackendError, type DeletedItem, type Paging } from '../backend.ts';
import type {
  CourseDraft,
  CourseUnit,
  CourseUnitDetail,
  UnitDraft,
  UnitKind,
  UnitMove,
  UnitPatch,
} from '../course-types.ts';
import type { WithReactions } from '../reaction-types.ts';

import { checkedWhole } from './bodies.ts';
import { writtenWhole } from './body-versions.ts';
import { fileAsNew } from './categories.ts';
import { memberRole } from './container-access.ts';
import {
  checkedUnitScheduleFields,
  checkedUnitTitle as checkedTitle,
  isCourseBlock,
  memoryRestoreUnit,
  patchedUnitScheduleFields,
  unitDetailOf as detailOf,
} from './course-unit-fields.ts';
import { PageTree, refuseLimit, type CourseLimits, type Place } from './page-tree.ts';
import { withMemoryReactions } from './reactions.ts';
import { fail } from './refuse.ts';
import { copy, memberOf, orderOf, scramble, unitOf } from './shapes.ts';
import { checkWorkspace } from './spaces.ts';
import { deletedUnitsOf, deletion } from './trash.ts';
import type { StoredBlock, StoredCard, World } from './world.ts';

export interface MemoryCourseContext {
  readonly world: World;
  readonly userId: string;
  readonly limits: CourseLimits;
}

const isCourse = (board: Container | undefined): board is Container => board?.kind === 'course';

function roleInCourse(ctx: MemoryCourseContext, courseId: string): string {
  return memberRole(ctx.world, ctx.userId, courseId, 'course');
}

function mayWriteCourse(ctx: MemoryCourseContext, courseId: string): void {
  const role = roleInCourse(ctx, courseId);
  if (role !== 'admin' && role !== 'editor') fail(403, 'access denied to the course');
}

function courseNodeOf(ctx: MemoryCourseContext, courseId: string, unitId: string): StoredBlock {
  const block = ctx.world.blocks.get(unitId);
  if (!block || !isCourseBlock(block) || block.containerId !== courseId) {
    fail(404, 'no such unit');
  }
  return block;
}

function courseNodesOf(world: World, courseId: string): StoredBlock[] {
  return world.blocksOf(courseId).filter(isCourseBlock);
}

function tellCourseUnits(world: World, courseId: string, blocks: readonly StoredBlock[]): void {
  world.tellContainer(courseId, {
    kind: 'units',
    containerId: courseId,
    units: blocks.map(unitOf),
  });
}

function courseTreeOf(world: World, courseId: string): PageTree {
  return new PageTree(
    courseNodesOf(world, courseId).map((block) => ({
      id: block.id,
      parentId: block.parentId,
      order: orderOf(block),
    })),
  );
}

function writeUnitPlace(world: World, node: StoredBlock, place: Place): StoredBlock[] {
  const now = world.now();
  const renumbered = place.renumbered.flatMap(([id, order]) => {
    const sibling = world.blocks.get(id);
    if (!sibling) return [];
    sibling.fields = { ...sibling.fields, order };
    sibling.updatedAt = now;
    return [sibling];
  });
  node.fields = { ...node.fields, order: place.order };
  return renumbered;
}

function checkUnitParent(
  world: World,
  courseId: string,
  kind: UnitKind,
  parentId: string,
  selfId?: string,
): void {
  if (parentId === '') return;
  if (kind === 'chapter') {
    fail(400, 'a chapter goes at the top of the course', { field: 'parentId' });
  }
  if (selfId !== undefined && parentId === selfId) {
    fail(400, 'the parent is the unit itself', { field: 'parentId' });
  }
  const parent = world.blocks.get(parentId);
  if (parent?.type !== 'chapter' || parent.containerId !== courseId) {
    fail(400, 'the parent is no chapter of the course', { field: 'parentId' });
  }
}

function checkCourseCounts(
  ctx: MemoryCourseContext,
  courseId: string,
  addChapters: number,
  addUnits: number,
): void {
  const nodes = courseNodesOf(ctx.world, courseId);
  const chapters = nodes.filter((block) => block.type === 'chapter').length;
  const units = nodes.filter((block) => block.type === 'unit').length;
  if (addChapters > 0 && chapters + addChapters > ctx.limits.chapters) {
    refuseLimit('too_many_chapters', ctx.limits.chapters);
  }
  if (addUnits > 0 && units + addUnits > ctx.limits.units) {
    refuseLimit('too_many_units', ctx.limits.units);
  }
}

export function listMemoryCourses(world: World, userId: string, workspaceId: string): Container[] {
  checkWorkspace(world, userId, workspaceId);
  const theirs = [...world.containers.values()].filter(
    (board) =>
      isCourse(board) &&
      !board.isTemplate &&
      board.workspaceId === workspaceId &&
      (board.visibility === 'open' ||
        (world.members.get(board.id) ?? []).some((member) => member.userId === userId)),
  );
  return scramble(theirs).map(copy);
}

export function createMemoryCourse(
  world: World,
  userId: string,
  workspaceId: string,
  draft: CourseDraft,
): Container {
  checkWorkspace(world, userId, workspaceId);
  const now = world.now();
  const course: Container = {
    ...createBoard(),
    id: world.newId(),
    workspaceId,
    kind: 'course',
    createdBy: userId,
    modifiedBy: userId,
    visibility: draft.visibility,
    minimumRole: draft.minimumRole ?? 'commenter',
    title: draft.title,
    description: draft.description ?? '',
    icon: draft.icon ?? '',
    cardProperties: [],
    createdAt: now,
    updatedAt: now,
  };
  world.containers.set(course.id, course);
  world.members.set(course.id, [memberOf(course.id, userId, 'admin')]);
  world.tellContainer(course.id, { kind: 'container', container: copy(course) });
  world.tellUsers([userId], { kind: 'container', container: copy(course) });
  fileAsNew(world, userId, course);
  return copy(course);
}

export function listMemoryCourseUnits(ctx: MemoryCourseContext, courseId: string): CourseUnit[] {
  roleInCourse(ctx, courseId);
  return scramble(courseNodesOf(ctx.world, courseId)).map(unitOf);
}

export function readMemoryCourseUnit(
  ctx: MemoryCourseContext,
  courseId: string,
  unitId: string,
): WithReactions<CourseUnitDetail> {
  roleInCourse(ctx, courseId);
  return withMemoryReactions(ctx.world, detailOf(courseNodeOf(ctx, courseId, unitId)));
}

export function createMemoryCourseUnit(
  ctx: MemoryCourseContext,
  courseId: string,
  draft: UnitDraft,
): CourseUnitDetail {
  mayWriteCourse(ctx, courseId);
  const kind: UnitKind = draft.kind ?? 'unit';
  const title = checkedTitle(draft.title ?? '');
  const parentId = draft.parentId ?? '';
  checkUnitParent(ctx.world, courseId, kind, parentId);
  const scheduleFields = checkedUnitScheduleFields(kind, draft);
  checkCourseCounts(ctx, courseId, kind === 'chapter' ? 1 : 0, kind === 'unit' ? 1 : 0);
  const place = courseTreeOf(ctx.world, courseId).place(parentId, draft.after);
  const now = ctx.world.now();
  const made: StoredBlock = {
    id: ctx.world.newId(),
    containerId: courseId,
    parentId,
    createdBy: ctx.userId,
    modifiedBy: ctx.userId,
    type: kind,
    title,
    fields: scheduleFields,
    body: null,
    createdAt: now,
    updatedAt: now,
  };
  const renumbered = writeUnitPlace(ctx.world, made, place);
  ctx.world.blocks.set(made.id, made);
  tellCourseUnits(ctx.world, courseId, [...renumbered, made]);
  return detailOf(made);
}

export function patchMemoryCourseUnit(
  ctx: MemoryCourseContext,
  courseId: string,
  unitId: string,
  patch: UnitPatch,
): CourseUnitDetail {
  mayWriteCourse(ctx, courseId);
  const node = courseNodeOf(ctx, courseId, unitId);
  if (node.type === 'chapter' && patch.body !== undefined) {
    fail(400, 'a chapter has no body', { field: 'body' });
  }
  const title = patch.title === undefined ? undefined : checkedTitle(patch.title);
  const nextFields = patchedUnitScheduleFields(node, patch);
  if (patch.body !== undefined && patch.readAt === undefined) {
    fail(400, 'a body is written with the time it was read', { field: 'readAt' });
  }
  const body: DocNode | null | undefined =
    patch.body === undefined ? undefined : checkedWhole(ctx.world, courseId, unitId, patch.body);
  if (patch.readAt !== undefined && patch.readAt !== node.updatedAt) {
    throw new BackendError(409, { detail: 'the unit changed since it was read' });
  }
  const write = (): void => {
    if (title !== undefined) node.title = title;
    if (body !== undefined) node.body = body;
    if (nextFields !== undefined) node.fields = nextFields;
    node.updatedAt = ctx.world.now();
    node.modifiedBy = ctx.userId;
  };
  if (body === undefined) write();
  else writtenWhole(ctx.world, node as StoredCard, body, ctx.userId, write);
  if (body !== undefined) ctx.world.bodyWritten?.(unitId);
  tellCourseUnits(ctx.world, courseId, [node]);
  return detailOf(node);
}

export function moveMemoryCourseUnit(
  ctx: MemoryCourseContext,
  courseId: string,
  unitId: string,
  to: UnitMove,
): CourseUnitDetail {
  mayWriteCourse(ctx, courseId);
  const node = courseNodeOf(ctx, courseId, unitId);
  const kind: UnitKind = node.type === 'chapter' ? 'chapter' : 'unit';
  const parentId = to.parentId ?? '';
  checkUnitParent(ctx.world, courseId, kind, parentId, unitId);
  const tree = courseTreeOf(ctx.world, courseId);
  if (node.parentId === parentId && tree.isAt(unitId, parentId, to.after)) return detailOf(node);
  const place = tree.place(parentId, to.after, unitId);
  const renumbered = writeUnitPlace(ctx.world, node, place);
  node.parentId = parentId;
  node.updatedAt = ctx.world.now();
  node.modifiedBy = ctx.userId;
  tellCourseUnits(ctx.world, courseId, [...renumbered, node]);
  return detailOf(node);
}

export function deleteMemoryCourseUnit(
  ctx: MemoryCourseContext,
  courseId: string,
  unitId: string,
): void {
  mayWriteCourse(ctx, courseId);
  const node = courseNodeOf(ctx, courseId, unitId);
  const gone = [node];
  for (const above of gone) gone.push(...ctx.world.childrenOf(above.id));
  ctx.world.deletedBlocks.set(unitId, {
    containerId: courseId,
    blocks: gone,
    ...deletion({ world: ctx.world, userId: ctx.userId }),
  });
  for (const block of gone) ctx.world.blocks.delete(block.id);
  ctx.world.tellContainer(courseId, {
    kind: 'blocksDeleted',
    containerId: courseId,
    blockIds: [unitId],
  });
}

export function deletedMemoryCourseUnits(
  ctx: MemoryCourseContext,
  courseId: string,
  paging?: Paging,
): DeletedItem[] {
  mayWriteCourse(ctx, courseId);
  return deletedUnitsOf(ctx.world, courseId, paging);
}

export function restoreMemoryCourseUnit(
  ctx: MemoryCourseContext,
  courseId: string,
  unitId: string,
): CourseUnitDetail {
  mayWriteCourse(ctx, courseId);
  return memoryRestoreUnit({
    world: ctx.world,
    userId: ctx.userId,
    courseId,
    unitId,
    tree: courseTreeOf(ctx.world, courseId),
    checkCounts: (chapters, units) => {
      checkCourseCounts(ctx, courseId, chapters, units);
    },
    writePlace: (node, place) => writeUnitPlace(ctx.world, node, place),
    tellUnits: (blocks) => {
      tellCourseUnits(ctx.world, courseId, blocks);
    },
  });
}
