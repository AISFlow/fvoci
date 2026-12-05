/**
 * Reactive dialog/transient state and course/chapter/unit actions for
 * `CoursePage.svelte`.
 */
import type { TreeOpen } from '$lib/features/wiki/tree-open.svelte.ts';
import type { PagePlace } from '$lib/logic/page-moves.ts';
import { ancestorsOf, firstUnit } from '$lib/logic/page-tree.ts';
import type { CourseUnit } from '$lib/state/course-types.ts';
import type { CourseStore } from '$lib/state/course.svelte.ts';
import { whileHere } from '$lib/state/here.ts';
import { unitTrash, type Trash } from '$lib/state/trash.svelte.ts';
import type { PageDraft } from '$lib/state/wiki-types.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import type { Router } from './router.svelte.ts';

export type ChapterDialogState = { mode: 'create' } | { mode: 'rename'; chapter: CourseUnit };

export interface CoursePageStateSource {
  workspace: () => Workspace;
  router: () => Router;
  course: () => CourseStore | undefined;
  open: () => TreeOpen | undefined;
}

export function redirectUnitIfNeeded(
  store: CourseStore,
  unitId: string | undefined,
  router: Router,
): void {
  if (!unitId) {
    const first = firstUnit(store.units);
    if (first) router.openUnit(first.id, { replace: true });
    return;
  }
  const node = store.unit(unitId);
  if (node?.kind === 'chapter') {
    const child = firstUnit(store.units.filter((u) => u.parentId === node.id));
    const fallback = child ?? firstUnit(store.units);
    router.openUnit(fallback?.id, { replace: true });
  }
}

export class CoursePageState {
  readonly #source: CoursePageStateSource;

  joined = $state(false);
  notice = $state<string | undefined>(undefined);
  made = $state<string | undefined>(undefined);
  creating = $state(false);
  deleting = $state.raw<CourseUnit | undefined>(undefined);
  deleteOpen = $state(false);
  moving = $state<string | undefined>(undefined);
  movingOpen = $state(false);
  chapterDialog = $state.raw<ChapterDialogState>({ mode: 'create' });
  chapterOpen = $state(false);
  settingsOpen = $state(false);
  sharing = $state(false);
  deleteCourseOpen = $state(false);
  makingMeeting = $state(false);
  makingExam = $state(false);
  trash = $state.raw<Trash | undefined>(undefined);
  trashOpen = $state(false);

  constructor(source: CoursePageStateSource) {
    this.#source = source;
  }

  resetForCourse(): void {
    this.notice = undefined;
    this.joined = false;
    this.made = undefined;
    [this.trash, this.trashOpen, this.sharing] = [undefined, false, false];
    [this.makingMeeting, this.makingExam] = [false, false];
    [this.deleteOpen, this.movingOpen, this.chapterOpen, this.settingsOpen, this.deleteCourseOpen] =
      [false, false, false, false, false];
  }

  readonly dismissNotice = (): void => {
    this.notice = undefined;
  };

  readonly openUnit = (id: string): void => {
    this.made = undefined;
    this.#source.router().openUnit(id);
  };

  readonly openNewChapter = (): void => {
    this.chapterDialog = { mode: 'create' };
    this.chapterOpen = true;
  };

  readonly openRenameChapter = (chapter: CourseUnit): void => {
    this.chapterDialog = { mode: 'rename', chapter };
    this.chapterOpen = true;
  };

  readonly openDeleteItem = (item: CourseUnit): void => {
    this.deleting = item;
    this.deleteOpen = true;
  };

  readonly openMoveTo = (chosen: CourseUnit): void => {
    [this.moving, this.movingOpen] = [chosen.id, true];
  };

  openTrash(store: CourseStore): void {
    this.trash = unitTrash(store);
    this.trashOpen = true;
    void this.trash.read();
  }

  openShare(store: CourseStore): void {
    this.sharing = true;
    void store.refreshProgressSummary();
  }

  async createUnit(store: CourseStore, draft: PageDraft, onCreated?: () => void): Promise<void> {
    if (this.creating) return;
    this.creating = true;
    try {
      const created = await whileHere(store.workspace, () =>
        store.createUnit({
          kind: 'unit',
          ...(draft.title === undefined ? {} : { title: draft.title }),
          ...(draft.parentId === undefined ? {} : { parentId: draft.parentId }),
          ...(draft.after === undefined ? {} : { after: draft.after }),
        }),
      );
      if (!created || this.#source.course() !== store) return;
      if (created.parentId) this.#source.open()?.set([created.parentId]);
      onCreated?.();
      this.made = undefined;
      this.#source.router().openUnit(created.id);
      this.made = created.id;
    } finally {
      this.creating = false;
    }
  }

  async submitChapter(store: CourseStore, title: string): Promise<void> {
    if (this.chapterDialog.mode === 'rename') {
      await store.changeUnitTitle(this.chapterDialog.chapter.id, title);
      return;
    }
    if (this.creating) return;
    this.creating = true;
    try {
      const created = await whileHere(store.workspace, () =>
        store.createUnit({ kind: 'chapter', title }),
      );
      if (created && this.#source.course() === store) this.#source.open()?.set([created.id]);
    } finally {
      this.creating = false;
    }
  }

  moveUnit(store: CourseStore, id: string, to: PagePlace): Promise<boolean> {
    if (to.parentId !== '') {
      this.#source.open()?.set([to.parentId, ...ancestorsOf(store.units, to.parentId)]);
    }
    return store.moveUnit(id, to);
  }

  async deleteCourse(store: CourseStore): Promise<void> {
    const workspace = this.#source.workspace();
    const router = this.#source.router();
    const done = await whileHere(workspace, async () => {
      await workspace.deleteContainer(store.courseId);
      return true;
    });
    if (!done || workspace.containers.some((left) => left.id === store.courseId)) return;
    if (router.route.kind !== 'course' || router.route.courseId !== store.courseId) return;
    const next = workspace.sidebar.flatMap((entry) => entry.containers)[0];
    if (next) router.openContainer(next);
    else router.go({ workspaceId: workspace.info?.id }, { replace: true });
  }
}
