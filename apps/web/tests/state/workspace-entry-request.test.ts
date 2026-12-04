/**
 * What the reader enters a workspace with (`readWorkspace`, `entryOf`): from
 * the server in one request (`GET /w/{workspaceId}/entry`) where it used to
 * take seven, the people, the sidebar and the lists of each kind; from memory,
 * which has no such request, list by list as before. A workspace the server
 * does not let the reader into is none to enter.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { modulesOf, readWorkspace } from '$lib/state/workspace-entry.ts';

import { serverBackend, setup } from './support.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

const NAME = {
  firstName: '',
  lastName: '',
  latinFirstName: '',
  latinLastName: '',
  customName: '',
  nameShown: 'username',
  title: '',
  credentials: '',
};

const CONTAINER = {
  workspaceId: 'w2',
  createdBy: 'u1',
  modifiedBy: 'u1',
  visibility: 'open',
  minimumRole: 'editor',
  description: '',
  icon: '',
  showDescription: false,
  isTemplate: false,
  isBuiltin: false,
  templateVersion: 0,
  properties: {},
  cardProperties: [],
  createdAt: 1,
  updatedAt: 2,
};

/** The entry of a workspace as the server answers it. */
const ENTRY = {
  users: [
    {
      id: 'u1',
      username: 'ada',
      displayName: 'Ada',
      isAdmin: false,
      createdAt: 1,
      updatedAt: 1,
      ...NAME,
    },
  ],
  categories: [
    {
      id: 'c1',
      name: 'Boards',
      userId: 'u1',
      workspaceId: 'w2',
      type: 'system',
      collapsed: false,
      sortOrder: 0,
      createdAt: 1,
      updatedAt: 1,
      containerMetadata: [
        { containerId: 'b1', hidden: false },
        { containerId: 'k1', hidden: true },
      ],
    },
  ],
  containers: [
    { ...CONTAINER, id: 'b1', kind: 'board', title: 'Plan' },
    { ...CONTAINER, id: 'k1', kind: 'wiki', title: 'Notes' },
    { ...CONTAINER, id: 't1', kind: 'trip', title: 'Coast' },
  ],
};

/** Answers every request with `answer`, and keeps what was asked. */
function serve(status: number, answer: unknown): string[] {
  const asked: string[] = [];
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    asked.push(`${init.method ?? 'GET'} ${url}`);
    return Promise.resolve(
      new Response(JSON.stringify(answer), {
        status,
        headers: { 'Content-Type': 'application/json' },
      }),
    );
  });
  return asked;
}

describe('entering a workspace', () => {
  it('asks the server once, for the people, the sidebar and every list together', async () => {
    const asked = serve(200, ENTRY);
    const backend = serverBackend('/base');
    const read = await readWorkspace(backend, { id: 'w2', title: 'Team', kind: 'personal' });
    expect(asked).toEqual(['GET /base/api/v1/w/w2/entry']);
    expect(read?.users).toMatchObject([{ id: 'u1', username: 'ada', email: '' }]);
    expect(read?.categories).toMatchObject([
      { id: 'c1', containerIds: ['b1', 'k1'], hiddenContainerIds: ['k1'] },
    ]);
    expect(read?.containers.map((one) => [one.id, one.kind])).toEqual([
      ['b1', 'board'],
      ['k1', 'wiki'],
      ['t1', 'trip'],
    ]);
    // Each container is known to be in its workspace, as a list of its kind makes it.
    expect(backend.fileUrl('t1', 'f1.txt')).toBe('/base/api/v1/w/w2/containers/t1/files/f1.txt');
  });

  it('is none to enter when the server does not let the reader in', async () => {
    const asked = serve(404, { type: '/problems/not-found', title: 'Not Found', status: 404 });
    const read = await readWorkspace(serverBackend('/base'), { id: 'w9', title: '' });
    expect(read).toBeUndefined();
    expect(asked).toEqual(['GET /base/api/v1/w/w9/entry']);
  });

  it('reads memory list by list, as before', async () => {
    const { backend, world } = setup();
    expect('workspaceEntry' in backend).toBe(false);
    const read = await readWorkspace(backend, world.workspace);
    expect(read).toEqual({
      users: await backend.users(world.workspace.id),
      containers: await modulesOf(backend, world.workspace),
      categories: await backend.categories(world.workspace.id),
    });
    expect(read?.containers.length).toBeGreaterThan(0);
  });
});
