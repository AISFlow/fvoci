/**
 * The store of an open course (`state/course.svelte.ts`) over the backend in
 * memory: loads chapters and units as a 2-level tree, joins open courses,
 * follows live updates from others, undoes creation/rename/move/delete, and
 * rejects non-course container IDs.
 */
import { flushSync } from 'svelte';
import { describe, expect, it, vi } from 'vitest';

import { pageRows } from '$lib/logic/page-tree.ts';
import type { ContainerMember } from '$lib/logic/wire.ts';
import { keepVersion, unitVersions } from '$lib/features/card/body-versions.svelte.ts';
import {
  BackendError,
  READ_ONLY_PERMISSIONS,
  type Change,
  type ContainerPermissions,
} from '$lib/state/backend.ts';
import type { CourseUnit } from '$lib/state/course-types.ts';
import { CourseStore } from '$lib/state/course.svelte.ts';
import { referenceTitles } from '$lib/state/reference-titles.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';

import { settle, setup, text } from './support.ts';
import { watched } from './watched.svelte.ts';

async function openCourse(visibility: 'open' | 'private' = 'private') {
  const made = setup();
  await made.workspace.load();
  const workspaceId = made.world.workspace.id;
  const course = await made.backend.course.createCourse(workspaceId, {
    title: 'Onboarding',
    visibility,
  });
  const store = new CourseStore(made.workspace, course.id);
  await store.load();
  return { ...made, workspaceId, courseId: course.id, store };
}

const titles = (store: CourseStore): string[] =>
  pageRows<CourseUnit>(store.tree, () => true).map(
    (row) =>
      `${'  '.repeat(row.depth)}${row.page.kind === 'chapter' ? '[C] ' : ''}${row.page.title}`,
  );

describe('an open course', () => {
  it('reads the course, its chapters and units as a tree, and the reader’s role', async () => {
    const made = setup();
    await made.workspace.load();
    const course = await made.backend.course.createCourse(made.world.workspace.id, {
      title: 'Onboarding',
      visibility: 'private',
    });
    const ch = await made.backend.course.createUnit(course.id, {
      kind: 'chapter',
      title: 'Chapter 1',
    });
    await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Unit 1',
      parentId: ch.id,
    });
    const store = new CourseStore(made.workspace, course.id);
    await store.load();
    expect(store.status).toBe('ready');
    expect(store.course?.title).toBe('Onboarding');
    expect(titles(store)).toEqual(['[C] Chapter 1', '  Unit 1']);
    expect([store.role, store.canEdit, store.canManage]).toEqual(['admin', true, true]);
    store.close();
  });

  it('reports missing when given a board ID instead of a course ID', async () => {
    const { workspace, backend, world } = setup();
    await workspace.load();
    const [board] = await backend.boards(world.workspace.id);
    const store = new CourseStore(workspace, board?.id ?? '');
    await store.load();
    expect(store.missing).toBe(true);
    expect(store.status).toBe('failed');
    store.close();
  });

  it('reads an open course unjoined and lets a workspace member join as commenter by default', async () => {
    const made = await openCourse('open');
    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    expect([store.joinable, store.missing, store.status, store.canEdit]).toEqual([
      true,
      false,
      'ready',
      false,
    ]);
    expect(await store.join()).toBe(true);
    expect([
      store.joinable,
      store.status,
      store.role,
      store.canEdit,
      store.permissions.canComment,
    ]).toEqual([false, 'ready', 'commenter', false, true]);
    store.close();
    made.store.close();
  });

  it('creates, moves, deletes, and undoes chapters and units', async () => {
    const made = await openCourse();
    const ch = await made.store.createUnit({ kind: 'chapter', title: 'Part 1' });
    const u1 = await made.store.createUnit({ kind: 'unit', title: 'Lesson 1', parentId: ch?.id });
    const u2 = await made.store.createUnit({ kind: 'unit', title: 'Lesson 2' });
    if (!ch || !u1 || !u2) throw new Error('expected units');
    expect(titles(made.store)).toEqual(['[C] Part 1', '  Lesson 1', 'Lesson 2']);

    await made.store.moveUnit(u2.id, { parentId: ch.id });
    expect(titles(made.store)).toEqual(['[C] Part 1', '  Lesson 1', '  Lesson 2']);

    await made.workspace.undoLast();
    expect(titles(made.store)).toEqual(['[C] Part 1', '  Lesson 1', 'Lesson 2']);

    const shown = made.store.showUnit(u1.id);
    await settle();
    expect(shown?.status).toBe('ready');

    await made.store.deleteUnit(ch.id);
    expect(titles(made.store)).toEqual(['Lesson 2']);
    expect(shown?.removed).toEqual({ by: 'reader', title: 'Lesson 1' });

    await made.workspace.undoLast();
    expect(titles(made.store)).toEqual(['[C] Part 1', '  Lesson 1', 'Lesson 2']);
    made.store.close();
  });

  it('follows live changes made by another editor', async () => {
    const made = await openCourse();
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const ch = await made.other.course.createUnit(made.courseId, {
      kind: 'chapter',
      title: 'Their Chapter',
    });
    const u = await made.other.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Their Unit',
      parentId: ch.id,
    });
    await settle();
    expect(titles(made.store)).toEqual(['[C] Their Chapter', '  Their Unit']);

    const shown = made.store.showUnit(u.id);
    await settle();
    await made.other.course.deleteUnit(made.courseId, ch.id);
    await settle();
    expect(titles(made.store)).toEqual([]);
    expect(shown?.missing).toBe(true);
    expect(shown?.removed).toEqual({ by: 'others', title: 'Their Unit' });
    made.store.close();
  });

  it('loads unit comments, receives live comment changes, toggles watching, and updates reference titles', async () => {
    const made = await openCourse('open');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const ch = await made.store.createUnit({ kind: 'chapter', title: 'Ch 1' });
    const u = await made.store.createUnit({ kind: 'unit', title: 'Unit A', parentId: ch?.id });
    if (!ch || !u) throw new Error('expected unit');

    const shown = made.store.showUnit(u.id);
    await settle();
    if (!shown) throw new Error('expected open unit');
    expect(shown.status).toBe('ready');
    expect(shown.comments.status).toBe('ready');
    expect(shown.canWatch).toBe(true);
    expect(shown.watching).toBe(true);

    // Toggle watching off and back on.
    await shown.setWatching(false);
    expect(shown.watching).toBe(false);
    await shown.setWatching(true);
    expect(shown.watching).toBe(true);

    // Add comment, receive live comment from other, delete and undo.
    expect(await shown.comments.addComment(text('Mine'))).toBe(true);
    const theirs = await made.other.course.createComment(made.courseId, u.id, text('Theirs'));
    await settle();
    expect(shown.comments.comments.map((c) => c.id)).toContain(theirs.id);

    const mine = shown.comments.comments.find((c) => c.id !== theirs.id);
    if (!mine) throw new Error('expected own comment');
    await shown.comments.deleteComment(mine.id);
    expect(shown.comments.comments.some((c) => c.id === mine.id)).toBe(false);
    await made.workspace.undoLast();
    expect(shown.comments.comments.some((c) => c.id === mine.id)).toBe(true);

    // Keep version works once room is open and writable.
    const outcome = await keepVersion(unitVersions(shown));
    expect(outcome).toBe('notNow');

    // ReferenceTitles tracks live renames of units.
    const titlesStore = referenceTitles(made.workspace);
    expect(titlesStore.of(u.id)).toBeUndefined();
    await settle();
    expect(titlesStore.of(u.id)).toMatchObject({ id: u.id, kind: 'unit', title: 'Unit A' });
    await made.store.changeUnitTitle(u.id, 'Unit A Renamed');
    await settle();
    expect(titlesStore.of(u.id)?.title).toBe('Unit A Renamed');

    made.store.close();
  });

  it('closes and clears the open unit when the course is deleted or access is revoked, and opens a fresh store on recovery', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Lesson 1',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    const firstOpen = store.showUnit(unit.id);
    await settle();
    expect(firstOpen?.status).toBe('ready');

    // A containerDeleted event on a private course marks it missing and drops openUnit.
    await made.backend.deleteContainer(made.courseId);
    await settle();
    expect(store.missing).toBe(true);
    expect(store.openUnit).toBeUndefined();

    // Restoring the course and reloading creates a fresh UnitStore instead of reusing the stale one.
    await made.backend.restoreContainer(made.courseId);
    await store.load();
    expect(store.missing).toBe(false);
    const secondOpen = store.showUnit(unit.id);
    await settle();
    expect(secondOpen).toBeDefined();
    expect(secondOpen).not.toBe(firstOpen);
    expect(secondOpen?.status).toBe('ready');

    // A 404/403 on reload (e.g., member removed) also marks missing and clears openUnit.
    await made.backend.removeMember(made.courseId, made.other.userId);
    await store.load();
    expect(store.missing).toBe(true);
    expect(store.openUnit).toBeUndefined();

    store.close();
    made.store.close();
  });

  it('reports 401 session expiry on course resync and unit refresh', async () => {
    const made = setup();
    let emit: ((change: Change) => void) | undefined;
    const origWatch = made.backend.watchContainer.bind(made.backend);
    made.backend.watchContainer = (id, listener) => {
      const stop = origWatch(id, listener);
      emit = listener;
      return stop;
    };
    await made.workspace.load();
    const course = await made.backend.course.createCourse(made.world.workspace.id, {
      title: 'Session Check',
      visibility: 'private',
    });
    const unit = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Unit 1',
    });
    const store = new CourseStore(made.workspace, course.id);
    await store.load();
    const open = store.showUnit(unit.id);
    await settle();
    expect(open?.status).toBe('ready');

    // 401 during UnitStore.refresh() reports session expiration to Workspace.
    made.backend.course.unit = () => Promise.reject(new BackendError(401, { detail: 'expired' }));
    await open?.refresh();
    expect(made.workspace.status).toBe('signedOut');

    // Reset workspace status and verify 401 during CourseStore resync also reports it.
    made.workspace.status = 'ready';
    made.backend.container = () => Promise.reject(new BackendError(401, { detail: 'expired' }));
    emit?.({ kind: 'resync' });
    await settle();
    expect(made.workspace.status).toBe('signedOut');

    // A late 401 from resync after store.close() must not sign out the workspace.
    made.workspace.status = 'ready';
    let rejectLate: ((reason?: unknown) => void) | undefined;
    made.backend.container = () =>
      new Promise((_, reject) => {
        rejectLate = reject;
      });
    emit?.({ kind: 'resync' });
    store.close();
    rejectLate?.(new BackendError(401, { detail: 'late' }));
    await settle();
    expect(made.workspace.status).toBe('ready');
  });

  it('does not evict an open course when a member is removed, and tears down openUnit on join 404', async () => {
    const made = await openCourse('open');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Open Unit',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const evictSpy = vi.spyOn(otherWorkspace, 'evictContainer');
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    store.showUnit(unit.id);
    await settle();

    // Removing the member from an open course keeps it readable (joinable) without eviction.
    await made.backend.removeMember(made.courseId, made.other.userId);
    await settle();
    expect(store.joinable).toBe(true);
    expect(evictSpy).not.toHaveBeenCalled();

    // If the course disappears before join() finishes, join() evicts and tears down openUnit.
    made.other.joinContainer = () => Promise.reject(new BackendError(404, { detail: 'gone' }));
    expect(await store.join()).toBe(false);
    expect([store.missing, store.status, store.openUnit]).toEqual([true, 'failed', undefined]);
    expect(evictSpy).toHaveBeenCalledWith(made.courseId);

    store.close();
    made.store.close();
  });

  it('does not resurrect units deleted via blocksDeleted while load() is in flight, and lists an open course on load', async () => {
    const made = setup();
    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    await made.workspace.load();

    const course = await made.backend.course.createCourse(made.world.workspace.id, {
      title: 'Live Delete Race',
      visibility: 'open',
    });
    const keep = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Keep Unit',
    });
    const gone = await made.backend.course.createUnit(course.id, {
      kind: 'unit',
      title: 'Deleted During Load',
    });

    // Capture a pre-delete snapshot of `units` that resolves AFTER `blocksDeleted` arrives.
    const staleSnapshot = await made.other.course.units(course.id);
    let releaseUnits = (): void => undefined;
    const unitsGate = new Promise<void>((resolve) => {
      releaseUnits = resolve;
    });
    vi.spyOn(made.other.course, 'units').mockImplementationOnce(async () => {
      await unitsGate;
      return staleSnapshot;
    });

    // Simulate opening an open course created after `otherWorkspace.containers` was loaded.
    otherWorkspace.containers = otherWorkspace.containers.filter((c) => c.id !== course.id);

    const store = new CourseStore(otherWorkspace, course.id);
    const loading = store.load();
    await settle();

    // Delete `gone` while `load()` is still awaiting `reads`: `watchContainer` delivers `blocksDeleted`.
    await made.backend.course.deleteUnit(course.id, gone.id);
    await settle();

    releaseUnits();
    await loading;

    expect(store.units.map((u) => u.id)).toEqual([keep.id]);
    expect(otherWorkspace.containers.some((c) => c.id === course.id)).toBe(true);
    expect(store.joinsOnWrite).toBe(false);
    expect(store.canEdit).toBe(false);
    store.close();
  });

  it('clears speculative openUnit when initial speculative #fetchBody fails with 404, 403, or 500', async () => {
    const made = await openCourse('private');
    const valid = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Valid Unit',
    });

    for (const status of [404, 403, 500] as const) {
      let releaseUnits = (): void => undefined;
      const unitsGate = new Promise<CourseUnit[]>((resolve) => {
        releaseUnits = () => {
          resolve([valid]);
        };
      });
      vi.spyOn(made.backend.course, 'units').mockReturnValueOnce(unitsGate);
      vi.spyOn(made.backend.course, 'unit').mockRejectedValueOnce(
        new BackendError(status, { detail: `err-${status}` }),
      );

      const store = new CourseStore(made.workspace, made.courseId);
      const loading = store.load({ unitId: `speculative-${status}` });
      expect(store.openUnit?.unitId).toBe(`speculative-${status}`);

      await vi.waitFor(() => {
        expect(store.openUnit).toBeUndefined();
      });
      expect(made.workspace.problems).toEqual([]);

      releaseUnits();
      await loading;
      expect(store.status).toBe('ready');
      expect(store.openUnit).toBeUndefined();
      store.close();
    }

    made.store.close();
  });

  it('drops units deleted on the server while access was revoked, restoring 1/1 (100%) progress on reload', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const u1 = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Unit 1',
    });
    const u2 = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Unit 2',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    expect(await store.toggleUnitComplete(u1.id)).toBe(true);
    expect([
      store.progress.completedUnits,
      store.progress.totalUnits,
      store.progress.percent,
    ]).toEqual([1, 2, 50]);

    // Revoke access -> `containerDeleted` marks `missing === true` while `store.units` still holds `[u1, u2]`.
    await made.backend.removeMember(made.courseId, made.other.userId);
    await settle();
    expect(store.missing).toBe(true);

    // Delete `u2` on the server while `other` has no access.
    await made.backend.course.deleteUnit(made.courseId, u2.id);

    // Re-invite `other` and trigger `container` update -> `store.load()` reloads over existing `store.units`.
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    await made.backend.patchContainer(made.courseId, { title: 'Onboarding Reloaded' });
    await vi.waitFor(() => {
      expect(store.status).toBe('ready');
      expect(store.missing).toBe(false);
    });

    expect(store.units.map((u) => u.id)).toEqual([u1.id]);
    expect([
      store.progress.completedUnits,
      store.progress.totalUnits,
      store.progress.percent,
    ]).toEqual([1, 1, 100]);

    store.close();
    made.store.close();
  });

  it('notifies openUnit.gone("others", beforeTitle) when a ready openUnit is absent after load() reloads', async () => {
    const made = await openCourse('open');
    await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Remaining Unit',
    });
    const doomed = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Deleted While Reloading',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    const shown = store.showUnit(doomed.id);
    await settle();
    expect(shown?.status).toBe('ready');

    // Simulate `doomed` deleted on the backend without a live `blocksDeleted` message before `load()` runs again.
    const remaining = (await made.other.course.units(made.courseId)).filter(
      (u) => u.id !== doomed.id,
    );
    vi.spyOn(made.other.course, 'units').mockResolvedValueOnce(remaining);

    await store.load();
    expect(store.units.some((u) => u.id === doomed.id)).toBe(false);
    expect(shown?.missing).toBe(true);
    expect(shown?.removed).toEqual({ by: 'others', title: 'Deleted While Reloading' });

    store.close();
    made.store.close();
  });

  it('keeps initial body and status ready when unitChanged arrives during initial load and follow-up re-read fails with 500', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Lesson 1',
    });
    await made.backend.course.patchUnit(made.courseId, unit.id, {
      body: text('Initial Body'),
      readAt: unit.updatedAt,
    });
    const initialDetail = await made.backend.course.unit(made.courseId, unit.id);

    let resolveFirst: ((detail: typeof initialDetail) => void) | undefined;
    const firstGate = new Promise<typeof initialDetail>((resolve) => {
      resolveFirst = resolve;
    });
    vi.spyOn(made.backend.course, 'unit')
      .mockReturnValueOnce(firstGate)
      .mockRejectedValueOnce(new BackendError(500, { detail: 'transient' }));

    const shown = made.store.showUnit(unit.id);
    if (!shown) throw new Error('expected open unit');
    expect(shown.status).toBe('loading');

    // Live summary update arrives while initial `#fetchBody('first')` is still loading.
    const latest = await made.other.course.unit(made.courseId, unit.id);
    await made.other.course.patchUnit(made.courseId, unit.id, {
      body: text('Newer Body'),
      readAt: latest.updatedAt,
    });
    await settle();
    expect(shown.status).toBe('loading');

    // Initial read resolves with the older snapshot; `#catchUp` triggers `#rereadBody`, which fails with 500.
    resolveFirst?.(initialDetail);
    await settle();

    expect(shown.status).toBe('ready');
    expect(shown.body).toEqual(text('Initial Body'));
    expect(made.workspace.problems).toEqual([]);

    made.store.close();
  });

  it('keeps newer demoted permissions when members or workspaceRole updates race with load() or each other', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();

    // 1. Demotion during an in-flight `load()` must not be overwritten by `load()`'s older permissions.
    let releaseUnits = (): void => undefined;
    const unitsGate = new Promise<CourseUnit[]>((resolve) => {
      releaseUnits = () => {
        resolve([]);
      };
    });
    vi.spyOn(made.other.course, 'units').mockReturnValueOnce(unitsGate);

    const store = new CourseStore(otherWorkspace, made.courseId);
    const loading = store.load();
    await settle();

    await made.backend.setMemberRole(made.courseId, made.other.userId, 'viewer');
    await settle();
    expect(store.permissions.canEdit).toBe(false);

    releaseUnits();
    await loading;
    expect(store.status).toBe('ready');
    expect(store.permissions.canEdit).toBe(false);
    expect(store.canEdit).toBe(false);

    // 2. Two overlapping `refreshPermissions()` calls resolving out of order keep the newer one.
    let resolveFirst: ((permissions: ContainerPermissions) => void) | undefined;
    let resolveSecond: ((permissions: ContainerPermissions) => void) | undefined;
    const firstPerms = new Promise<ContainerPermissions>((resolve) => {
      resolveFirst = resolve;
    });
    const secondPerms = new Promise<ContainerPermissions>((resolve) => {
      resolveSecond = resolve;
    });
    vi.spyOn(made.other, 'myPermissions')
      .mockReturnValueOnce(firstPerms)
      .mockReturnValueOnce(secondPerms);

    await made.backend.setMemberRole(made.courseId, made.other.userId, 'editor');
    await made.backend.setMemberRole(made.courseId, made.other.userId, 'viewer');
    await settle();

    resolveSecond?.({ ...READ_ONLY_PERMISSIONS, canEdit: false });
    await settle();
    expect(store.permissions.canEdit).toBe(false);

    resolveFirst?.({ ...READ_ONLY_PERMISSIONS, canEdit: true, canComment: true });
    await settle();
    expect(store.permissions.canEdit).toBe(false);
    expect(store.canEdit).toBe(false);

    store.close();
    made.store.close();
  });

  it('marks an open ready unit removed by others when deleted on the server before join() reloads', async () => {
    const made = await openCourse('open');
    await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Remaining Unit',
    });
    const doomed = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Deleted Before Join',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    const shown = store.showUnit(doomed.id);
    await settle();
    expect(shown?.status).toBe('ready');

    const remaining = (await made.other.course.units(made.courseId)).filter(
      (u) => u.id !== doomed.id,
    );
    vi.spyOn(made.other.course, 'units').mockResolvedValueOnce(remaining);

    expect(await store.join()).toBe(true);
    expect(store.units.some((u) => u.id === doomed.id)).toBe(false);
    expect(store.openUnit).toBe(shown);
    expect(shown?.missing).toBe(true);
    expect(shown?.removed).toEqual({ by: 'others', title: 'Deleted Before Join' });

    store.close();
    made.store.close();
  });

  it('preserves a unit created while load() reloads over an already-populated store', async () => {
    const made = await openCourse('private');
    const existing = await made.store.createUnit({ kind: 'unit', title: 'Existing Unit' });
    if (!existing) throw new Error('expected existing unit');

    const staleSnapshot = await made.backend.course.units(made.courseId);
    let releaseUnits = (): void => undefined;
    const unitsGate = new Promise<CourseUnit[]>((resolve) => {
      releaseUnits = () => {
        resolve(staleSnapshot);
      };
    });
    vi.spyOn(made.backend.course, 'units').mockReturnValueOnce(unitsGate);

    const reloading = made.store.load();
    await settle();

    const createdDuringLoad = await made.store.createUnit({
      kind: 'unit',
      title: 'Created During Load',
    });
    if (!createdDuringLoad) throw new Error('expected created unit');

    releaseUnits();
    await reloading;

    expect(made.store.units.map((u) => u.id)).toEqual([existing.id, createdDuringLoad.id]);
    made.store.close();
  });

  it('has canEdit === true the moment status becomes ready when members WS refreshPermissions() resolves after units() during join()', async () => {
    const made = await openCourse('open');
    await made.store.setMinimumRole('editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Lesson 1',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();

    // Hold the WS `members` frame from `joinContainer` so it arrives while `reload()` (`load()`) is in flight,
    // matching the live server where HTTP 200 on POST /join beats the WebSocket broadcast by a few milliseconds.
    let heldMembersChange: Change | undefined;
    let activeListener: ((change: Change) => void) | undefined;
    const realWatch = made.other.watchContainer.bind(made.other);
    let holdNextMembers = false;
    vi.spyOn(made.other, 'watchContainer').mockImplementation((id, onChange) => {
      activeListener = onChange;
      return realWatch(id, (change) => {
        if (holdNextMembers && change.kind === 'members') {
          holdNextMembers = false;
          heldMembersChange = change;
          return;
        }
        onChange(change);
      });
    });

    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load({ unitId: unit.id });
    expect([store.status, store.joinable, store.canEdit]).toEqual(['ready', true, false]);
    holdNextMembers = true;

    const unitsSnapshot = await made.other.course.units(made.courseId);
    let releaseUnits = (): void => undefined;
    const unitsGate = new Promise<CourseUnit[]>((resolve) => {
      releaseUnits = () => {
        resolve(unitsSnapshot);
      };
    });
    vi.spyOn(made.other.course, 'units').mockReturnValueOnce(unitsGate);

    const realMyPermissions = made.other.myPermissions.bind(made.other);
    let myPermCalls = 0;
    let resolveRefreshPermissions: ((perms: ContainerPermissions) => void) | undefined;
    const refreshPermissionsGate = new Promise<ContainerPermissions>((resolve) => {
      resolveRefreshPermissions = resolve;
    });
    vi.spyOn(made.other, 'myPermissions').mockImplementation((id) => {
      myPermCalls += 1;
      // Call #1 is `load()`'s `myPermissions`; call #2 is `refreshPermissions()` from the WS `members` event.
      if (myPermCalls === 2) return refreshPermissionsGate;
      return realMyPermissions(id);
    });

    const snapshots: { status: string; canEdit: boolean; joinable: boolean }[] = [];
    const stopEffect = watched(() => {
      snapshots.push({
        status: store.status,
        canEdit: store.canEdit,
        joinable: store.joinable,
      });
    });
    snapshots.length = 0;

    try {
      // Also capture state synchronously at the exact line `CourseStore.load()` sets `this.status = 'ready'`.
      let atReadyMoment: { status: string; canEdit: boolean; joinable: boolean } | undefined;
      const realRefreshAll = store.events.refreshAll.bind(store.events);
      vi.spyOn(store.events, 'refreshAll').mockImplementation(() => {
        atReadyMoment = {
          status: store.status,
          canEdit: store.canEdit,
          joinable: store.joinable,
        };
        return realRefreshAll();
      });

      const joining = store.join();
      await settle();
      expect(store.status).toBe('loading');
      expect(heldMembersChange?.kind).toBe('members');

      // Deliver the WS `members` event while `load()` is in flight; `refreshPermissions()` starts call #2.
      if (!heldMembersChange || !activeListener) throw new Error('expected held members change');
      activeListener(heldMembersChange);
      await settle();
      expect(myPermCalls).toBe(2);

      // `units()` finishes BEFORE `refreshPermissions()` call #2 resolves:
      // `load()` applies its own fresh `canEdit: true` (`permSeq > appliedSeq`) and waits for pending `refreshPermissions()`
      // before exposing `status === 'ready'`.
      releaseUnits();
      await settle();
      expect(store.permissions.canEdit).toBe(true);
      expect(store.status).toBe('loading');

      const latestPerms = await realMyPermissions(made.courseId);
      resolveRefreshPermissions?.(latestPerms);
      expect(await joining).toBe(true);
      flushSync();

      expect(atReadyMoment).toEqual({ status: 'ready', canEdit: true, joinable: false });
      const readySnapshots = snapshots.filter((entry) => entry.status === 'ready');
      expect(readySnapshots.length).toBeGreaterThan(0);
      for (const entry of readySnapshots) {
        expect(entry).toEqual({ status: 'ready', canEdit: true, joinable: false });
      }
      expect([store.status, store.canEdit, store.joinable, store.joining]).toEqual([
        'ready',
        true,
        false,
        false,
      ]);
    } finally {
      stopEffect();
      store.close();
      made.store.close();
    }
  });

  it('keeps joinable true when a members WS event arrives before joinContainer() resolves, until reload() transitions status', async () => {
    const made = await openCourse('open');
    await made.store.setMinimumRole('editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Lesson 1',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load({ unitId: unit.id });
    expect([store.status, store.joinable, store.canEdit]).toEqual(['ready', true, false]);

    // Simulate WS `members` broadcast arriving before HTTP 200 of `POST /join` resolves.
    const realJoin = made.other.joinContainer.bind(made.other);
    let releaseJoinHttp: ((member: ContainerMember) => void) | undefined;
    let joinedMember: ContainerMember | undefined;
    vi.spyOn(made.other, 'joinContainer').mockImplementation(async (id) => {
      joinedMember = await realJoin(id);
      return new Promise<ContainerMember>((resolve) => {
        releaseJoinHttp = resolve;
      });
    });

    const unitsSnapshot = await made.other.course.units(made.courseId);
    let releaseUnits = (): void => undefined;
    const unitsGate = new Promise<CourseUnit[]>((resolve) => {
      releaseUnits = () => {
        resolve(unitsSnapshot);
      };
    });
    vi.spyOn(made.other.course, 'units').mockReturnValueOnce(unitsGate);

    const transitions: { status: string; joinable: boolean; canEdit: boolean }[] = [];
    const stopEffect = watched(() => {
      transitions.push({
        status: store.status,
        joinable: store.joinable,
        canEdit: store.canEdit,
      });
    });
    transitions.length = 0;

    try {
      const joining = store.join();
      await settle();

      // WS `members` already set `role === 'editor'`, yet `joinContainer()` has not resolved:
      // `joinable` must stay `true` while `status === 'ready'` so `course-join` does not unmount over read-only `<h1>`.
      expect(store.role).toBe('editor');
      expect(store.status).toBe('ready');
      expect(store.joining).toBe(true);
      expect(store.joinable).toBe(true);

      // Resolve `joinContainer()` HTTP 200 -> `reload()` transitions `status` to `'loading'` and `joinable` to `false`.
      if (!joinedMember || !releaseJoinHttp) throw new Error('expected pending join HTTP');
      releaseJoinHttp(joinedMember);
      await settle();
      expect(store.status).toBe('loading');
      expect(store.joining).toBe(true);
      expect(store.joinable).toBe(false);

      // Finish `reload()` -> transitions directly to `status === 'ready'` with `joinable === false` and `canEdit === true`.
      releaseUnits();
      expect(await joining).toBe(true);
      flushSync();

      expect([store.status, store.joining, store.joinable, store.canEdit]).toEqual([
        'ready',
        false,
        false,
        true,
      ]);
      // Never exposed `status === 'ready'` with `joinable === false` while `canEdit === false`,
      // and never bounced `joinable` back to `true` after `status === 'loading'`.
      const sawLoadingIndex = transitions.findIndex((t) => t.status === 'loading');
      expect(sawLoadingIndex).toBeGreaterThanOrEqual(0);
      for (const beforeReload of transitions.slice(0, sawLoadingIndex)) {
        if (beforeReload.status === 'ready') expect(beforeReload.joinable).toBe(true);
      }
      for (const afterReload of transitions.slice(sawLoadingIndex)) {
        expect(afterReload.joinable).toBe(false);
        if (afterReload.status === 'ready') expect(afterReload.canEdit).toBe(true);
      }
    } finally {
      stopEffect();
      store.close();
      made.store.close();
    }
  });

  it('invalidates an in-flight load() when a private course receives containerDeleted', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Secret Lesson',
    });

    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);
    await store.load();
    expect(store.course?.visibility).toBe('private');

    const staleUnits = await made.other.course.units(made.courseId);
    let releaseUnits = (): void => undefined;
    const unitsGate = new Promise<CourseUnit[]>((resolve) => {
      releaseUnits = () => {
        resolve(staleUnits);
      };
    });
    vi.spyOn(made.other.course, 'units').mockReturnValueOnce(unitsGate);

    const reloading = store.load({ unitId: unit.id });
    expect(store.isSpeculativeUnit(unit.id)).toBe(true);
    await settle();

    // Delete the private course while `reloading` is still awaiting `unitsGate`.
    await made.backend.deleteContainer(made.courseId);
    await settle();
    expect([store.missing, store.status, store.openUnit, store.isSpeculativeUnit(unit.id)]).toEqual(
      [true, 'failed', undefined, false],
    );

    releaseUnits();
    await reloading;
    await settle();

    expect(store.missing).toBe(true);
    expect(store.status).toBe('failed');
    expect(store.openUnit).toBeUndefined();

    store.close();
    made.store.close();
  });

  it('re-reads once instead of treating a stale initial 404 as terminal when live unitChanged arrived during loading (bounded to one retry)', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const unit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Restored Lesson',
    });

    // 1. Stale initial 404 resolves after live `unitChanged` queued `#news`: recovers to `'ready'`.
    let rejectInitial404: ((err: Error) => void) | undefined;
    const stale404Gate = new Promise<never>((_, reject) => {
      rejectInitial404 = reject;
    });
    const realUnit = made.backend.course.unit.bind(made.backend.course);
    const unitSpy = vi
      .spyOn(made.backend.course, 'unit')
      .mockImplementationOnce(() => stale404Gate)
      .mockImplementation((courseId, unitId) => realUnit(courseId, unitId));

    const shown = made.store.showUnit(unit.id);
    if (!shown) throw new Error('expected open unit');
    expect(shown.status).toBe('loading');

    // Live update/restoration broadcast arrives while initial `#fetchBody('first')` is still in flight.
    const latest = await made.other.course.unit(made.courseId, unit.id);
    await made.other.course.patchUnit(made.courseId, unit.id, {
      body: text('Restored Body'),
      readAt: latest.updatedAt,
    });
    await settle();
    expect(shown.status).toBe('loading');

    rejectInitial404?.(new BackendError(404, { detail: 'not found before restore' }));
    await settle();

    expect(unitSpy).toHaveBeenCalledTimes(2);
    expect(shown.missing).toBe(false);
    expect(shown.status).toBe('ready');
    expect(shown.body).toEqual(text('Restored Body'));

    // 2. Bounded against infinite retry: if both `'first'` and `'retry'` fail with 404 despite `#news`, stops after 1 retry.
    const secondUnit = await made.backend.course.createUnit(made.courseId, {
      kind: 'unit',
      title: 'Repeatedly Failing Lesson',
    });
    let rejectAttempt1: ((err: Error) => void) | undefined;
    let rejectAttempt2: ((err: Error) => void) | undefined;
    unitSpy.mockReset();
    unitSpy
      .mockImplementationOnce(
        () =>
          new Promise<never>((_, reject) => {
            rejectAttempt1 = reject;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise<never>((_, reject) => {
            rejectAttempt2 = reject;
          }),
      );

    const bounded = made.store.showUnit(secondUnit.id);
    if (!bounded) throw new Error('expected second open unit');
    bounded.unitChanged({ ...secondUnit, updatedAt: secondUnit.updatedAt + 1_000 });
    rejectAttempt1?.(new BackendError(404, { detail: 'attempt 1' }));
    await settle();
    expect(unitSpy).toHaveBeenCalledTimes(2);
    expect(bounded.status).toBe('loading');

    // Queue another `#news` during `'retry'` and reject `'retry'` too -> must NOT issue a 3rd call.
    bounded.unitChanged({ ...secondUnit, updatedAt: secondUnit.updatedAt + 2_000 });
    rejectAttempt2?.(new BackendError(404, { detail: 'attempt 2' }));
    await settle();

    expect(unitSpy).toHaveBeenCalledTimes(2);
    expect(bounded.missing).toBe(true);
    expect(bounded.status).toBe('failed');

    made.store.close();
  });

  it('settles load() without waiting on stale older refreshPermissions() and falls back to read-only if the latest refresh fails', async () => {
    const made = await openCourse('private');
    await made.backend.addMember(made.courseId, made.other.userId, 'editor');
    const otherWorkspace = new Workspace({ backend: made.other, locale: () => 'en' });
    await otherWorkspace.load();
    const store = new CourseStore(otherWorkspace, made.courseId);

    try {
      // 1. Stale slow `refreshPermissions()` A (`seq = 2`) must not block `load()` once newer B (`seq = 3`) applies.
      let releaseUnits1 = (): void => undefined;
      vi.spyOn(made.other.course, 'units').mockReturnValueOnce(
        new Promise<CourseUnit[]>((resolve) => {
          releaseUnits1 = () => {
            resolve([]);
          };
        }),
      );
      const realPerms = made.other.myPermissions.bind(made.other);
      let resolveSlowStaleA: ((perms: ContainerPermissions) => void) | undefined;
      let calls = 0;
      const permSpy = vi.spyOn(made.other, 'myPermissions').mockImplementation((id) => {
        calls += 1;
        if (calls === 2) {
          return new Promise<ContainerPermissions>((resolve) => {
            resolveSlowStaleA = resolve;
          });
        }
        return realPerms(id);
      });

      const loading1 = store.load();
      await settle();

      // Trigger slow `refreshPermissions()` A (`seq = 2`) then fast `refreshPermissions()` B (`seq = 3`).
      await made.backend.setMemberRole(made.courseId, made.other.userId, 'viewer');
      await made.backend.setMemberRole(made.courseId, made.other.userId, 'editor');
      await settle();

      // Release `units()` while A (`seq = 2`) is STILL unresolved -> `load()` settles immediately because `appliedSeq === 3 >= 2`.
      releaseUnits1();
      await loading1;
      expect([store.status, store.canEdit]).toEqual(['ready', true]);
      resolveSlowStaleA?.({ ...READ_ONLY_PERMISSIONS, canEdit: false });
      await settle();
      expect(store.canEdit).toBe(true);

      // 2. If a demotion's `refreshPermissions()` is the latest request and fails, `load()` falls back to read-only instead of exposing stale `canEdit: true`.
      permSpy.mockReset();
      let releaseUnits2 = (): void => undefined;
      vi.spyOn(made.other.course, 'units').mockReturnValueOnce(
        new Promise<CourseUnit[]>((resolve) => {
          releaseUnits2 = () => {
            resolve([]);
          };
        }),
      );
      let permCall2 = 0;
      let rejectLatestRefresh: ((err: Error) => void) | undefined;
      permSpy.mockImplementation((id) => {
        permCall2 += 1;
        if (permCall2 === 2) {
          return new Promise<ContainerPermissions>((_, reject) => {
            rejectLatestRefresh = reject;
          });
        }
        return realPerms(id);
      });

      const loading2 = store.load();
      await settle();

      // Demote to `viewer` while `loading2` already read `canEdit: true` (`permCall2 === 1`), starting `permCall2 === 2`.
      await made.backend.setMemberRole(made.courseId, made.other.userId, 'viewer');
      await settle();
      releaseUnits2();
      await settle();
      expect(store.status).toBe('loading');

      rejectLatestRefresh?.(new BackendError(500, { detail: 'permissions unavailable' }));
      await loading2;

      expect(store.status).toBe('ready');
      expect(store.permissions).toEqual(READ_ONLY_PERMISSIONS);
      expect(store.canEdit).toBe(false);

      // 3. Stalled older refresh A (`seq` superseded) must NOT keep `load()` stuck in `'loading'` once newer refresh B fails.
      permSpy.mockReset();
      let releaseUnits3 = (): void => undefined;
      vi.spyOn(made.other.course, 'units').mockReturnValueOnce(
        new Promise<CourseUnit[]>((resolve) => {
          releaseUnits3 = () => {
            resolve([]);
          };
        }),
      );
      await made.backend.setMemberRole(made.courseId, made.other.userId, 'editor');
      await settle();

      let permCall3 = 0;
      let resolveStalledA: ((perms: ContainerPermissions) => void) | undefined;
      let rejectNewerB: ((err: Error) => void) | undefined;
      permSpy.mockImplementation((id) => {
        permCall3 += 1;
        // Call 1: `loading3`'s `myPermissions` (`canEdit: true`).
        if (permCall3 === 2) {
          // Stalled older refresh A: never resolves before `loading3` finishes.
          return new Promise<ContainerPermissions>((resolve) => {
            resolveStalledA = resolve;
          });
        }
        if (permCall3 === 3) {
          // Newer refresh B: fails with 500, superseding stalled A.
          return new Promise<ContainerPermissions>((_, reject) => {
            rejectNewerB = reject;
          });
        }
        return realPerms(id);
      });

      const loading3 = store.load();
      await settle();

      // Trigger refresh A (`permCall3 === 2`) then refresh B (`permCall3 === 3`), release `units()`, and fail B while A stays stalled.
      await made.backend.setMemberRole(made.courseId, made.other.userId, 'commenter');
      await made.backend.setMemberRole(made.courseId, made.other.userId, 'viewer');
      await settle();
      releaseUnits3();
      await settle();
      expect(store.status).toBe('loading');

      rejectNewerB?.(new BackendError(500, { detail: 'newer refresh failed' }));
      await loading3;

      expect(store.status).toBe('ready');
      expect(store.permissions).toEqual(READ_ONLY_PERMISSIONS);
      expect(store.canEdit).toBe(false);

      // Even when stalled A eventually resolves with `canEdit: true`, `#failedSeq` rejects it.
      resolveStalledA?.({ ...READ_ONLY_PERMISSIONS, canEdit: true, canComment: true });
      await settle();
      expect(store.permissions).toEqual(READ_ONLY_PERMISSIONS);
      expect(store.canEdit).toBe(false);
    } finally {
      store.close();
      made.store.close();
    }
  });
});
