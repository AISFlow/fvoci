/** A small world and the stores over it, for the tests of the state. */
import { afterEach, vi } from 'vitest';

import { loadTemplates, seedWorld, type SeedTemplate } from '$lib/state/memory/seed.ts';
import { ServerBackend } from '$lib/api/backend.ts';
import { MemoryBackend } from '$lib/state/memory/backend.ts';
import type { World } from '$lib/state/memory/world.ts';
import type { BoardStore } from '$lib/state/board.svelte.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';
import { resetDeviceTimeZoneForTests } from '$lib/state/device-time-zone.svelte.ts';
import type { DocNode } from '$lib/editor/schema.ts';

export const STATUS = 'status';
export const OWNER = 'owner';

/** One board: a select property with three options, a person property, three cards, one view. */
export const SMALL: SeedTemplate = {
  key: 'small',
  onboarding: false,
  board: {
    id: 'b',
    title: 'Small',
    description: '',
    icon: '',
    showDescription: false,
    cardProperties: [
      {
        id: STATUS,
        name: 'Status',
        type: 'select',
        options: [
          { id: 'todo', label: 'To do', color: 'blue' },
          { id: 'doing', label: 'Doing', color: 'yellow' },
          { id: 'done', label: 'Done', color: 'green' },
        ],
      },
      { id: OWNER, name: 'Owner', type: 'person', options: [] },
    ],
  },
  views: [
    {
      id: 'v',
      title: 'Board',
      fields: {
        viewType: 'board',
        groupBy: STATUS,
        visibleGroups: ['todo', 'doing', 'done', ''],
        hiddenGroups: [],
        sort: [],
        filter: { operation: 'and', filters: [] },
      },
    },
  ],
  cards: [
    {
      id: 'c1',
      title: 'Alpha',
      fields: { icon: '', isTemplate: false, order: 'V', properties: { [STATUS]: 'todo' } },
      body: text('first body'),
    },
    {
      id: 'c2',
      title: 'Beta',
      fields: { icon: '', isTemplate: false, order: 'W', properties: { [STATUS]: 'todo' } },
      body: null,
    },
    {
      id: 'c3',
      title: 'Gamma',
      fields: { icon: '', isTemplate: false, order: 'X', properties: { [STATUS]: 'doing' } },
      body: null,
    },
  ],
  files: [],
};

export function text(value: string): DocNode {
  return {
    type: 'doc',
    content: [{ type: 'paragraph', content: [{ type: 'text', text: value }] }],
  };
}

export interface Setup {
  world: World;
  backend: MemoryBackend;
  /** The same world as another member of the boards. */
  other: MemoryBackend;
  workspace: Workspace;
}

/** Workspaces made by `setup` in the test running now, closed when it ends so no room or timer outlives it. */
const opened: Workspace[] = [];

afterEach(() => {
  for (const workspace of opened.splice(0)) workspace.close();
});

/** The world of `templates` and a workspace over it, in the language `locale` says (English). */
export function setup(
  templates: readonly SeedTemplate[] = [SMALL],
  locale: () => string = () => 'en',
): Setup {
  const { world, readerId } = seedWorld(templates);
  // Each test is a page of its own, as far as the device's zone told is concerned.
  resetDeviceTimeZoneForTests();
  const backend = new MemoryBackend(world, readerId);
  const otherId = [...world.users.keys()].find((id) => id !== readerId);
  if (!otherId) throw new Error('the seed has one person only');
  const workspace = new Workspace({ backend, locale });
  opened.push(workspace);
  return { world, backend, other: backend.as(otherId), workspace };
}

/** The board `workspace` opens when nothing else is asked of it meanwhile. */
export async function boardOpened(workspace: Workspace, boardId: string): Promise<BoardStore> {
  const board = await workspace.openBoard(boardId);
  if (!board) throw new Error(`board ${boardId} was asked for and did not open`);
  return board;
}

/** The workspace loaded and its first board open. */
export async function openFirstBoard(
  made: Setup = setup(),
): Promise<Setup & { board: BoardStore }> {
  await made.workspace.load();
  const first = made.workspace.sidebar.flatMap((entry) => entry.containers)[0];
  if (!first) throw new Error('the seed has no board');
  const board = await boardOpened(made.workspace, first.id);
  return { ...made, board };
}

/** Lets the change messages of the world (sent in microtasks) arrive. */
export async function settle(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
}

export { loadTemplates };

/** The workspace a server backend of the tests is in: the paths of its boards are under it. */
export const SERVER_WORKSPACE = 'w1';

/** A server backend under `basePath` that has entered `SERVER_WORKSPACE`. */
export function serverBackend(basePath: string): ServerBackend {
  const backend = new ServerBackend(basePath);
  backend.enter(SERVER_WORKSPACE);
  return backend;
}

/** What the runtime says of itself, as it was before a test made the browser travel. */
const RESOLVED_OPTIONS: (this: Intl.DateTimeFormat) => Intl.ResolvedDateTimeFormatOptions =
  Reflect.get(Intl.DateTimeFormat.prototype, 'resolvedOptions');

/**
 * The browser says it is in `zone` from now on (`browserTimeZone()`), until the mocks are
 * restored (`vi.restoreAllMocks()`); said again, the later wins.
 */
export function browserTravelsTo(zone: string): void {
  vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockImplementation(function (
    this: Intl.DateTimeFormat,
  ) {
    return { ...RESOLVED_OPTIONS.call(this), timeZone: zone };
  });
}
