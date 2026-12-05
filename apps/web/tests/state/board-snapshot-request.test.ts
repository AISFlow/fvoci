/**
 * Opening a board (`readBoard`): from the server in one request
 * (`GET /w/{workspaceId}/boards/{boardId}/snapshot`) where it took five and a
 * lookup of the names, with the cards past a full first page read as `cards`
 * reads them; from a backend without it, read by read as before. The people the
 * snapshot brings are known at once and not asked for; whom it left out (one the
 * reader does not see) is not asked for by the reading that follows it, and
 * whom it named past its bound is asked for. A board read again is asked for
 * with the tag of its last answer, and a `304` is that answer, kept in memory
 * alone.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { KEPT_SNAPSHOTS } from '$lib/api/board-snapshot.ts';
import { MAX_PER_PAGE } from '$lib/state/page-reads.ts';
import type { Backend, BoardSnapshot, User } from '$lib/state/backend.ts';
import type { MemoryBackend } from '$lib/state/memory/backend.ts';

import { openFirstBoard, serverBackend, setup, type Setup } from './support.ts';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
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

/** A card of the cards API on the board `b1`, by `ada`. */
function card(id: string): Record<string, unknown> {
  return {
    id,
    boardId: 'b1',
    parentId: '',
    number: null,
    createdBy: 'u1',
    modifiedBy: 'u1',
    title: id,
    icon: '',
    isTemplate: false,
    order: id,
    properties: {},
    body: null,
    hasBody: false,
    tasksTotal: 0,
    tasksDone: 0,
    createdAt: 1,
    updatedAt: 1,
  };
}

/** A snapshot of the board `b1` of `w1` as the server answers it, with `cards`. */
function snapshotOf(cards: readonly Record<string, unknown>[]): Record<string, unknown> {
  return {
    board: {
      id: 'b1',
      workspaceId: 'w1',
      kind: 'board',
      title: 'Plan',
      createdBy: 'u1',
      modifiedBy: 'u1',
      visibility: 'private',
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
      updatedAt: 1,
    },
    views: [
      {
        id: 'v1',
        containerId: 'b1',
        parentId: '',
        createdBy: 'u1',
        modifiedBy: 'u1',
        type: 'view',
        title: 'Board',
        fields: { viewType: 'board' },
        createdAt: 1,
        updatedAt: 1,
      },
    ],
    cards,
    members: [{ containerId: 'b1', userId: 'u1', role: 'admin' }],
    permissions: { canEdit: true },
    usersComplete: true,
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
  };
}

/** Answers each request by `answer`, and keeps what was asked. */
function serve(answer: (url: string) => unknown): string[] {
  const asked: string[] = [];
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    asked.push(`${init.method ?? 'GET'} ${url}`);
    return Promise.resolve(
      new Response(JSON.stringify(answer(url)), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    );
  });
  return asked;
}

/** What a request to the snapshot carried: its tag, and how the browser's cache took part. */
interface Asked {
  ifNoneMatch: string | undefined;
  cache: RequestCache | undefined;
}

/**
 * Answers the snapshot as the server does: with the tag `etag` and, where the
 * request carries it, `304` and no body. The cards past the first page are
 * `later`.
 */
function serveTagged(
  etag: () => string,
  snapshot: () => Record<string, unknown>,
  later: () => unknown[] = () => [],
): Asked[] {
  const asked: Asked[] = [];
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    if (!url.includes('/snapshot')) {
      return Promise.resolve(Response.json(url.includes('page=1&') ? later() : []));
    }
    const headers = (init.headers ?? {}) as Record<string, string>;
    const ifNoneMatch = headers['If-None-Match'];
    asked.push({ ifNoneMatch, cache: init.cache });
    const tag = etag();
    if (ifNoneMatch === tag) return Promise.resolve(new Response(null, { status: 304 }));
    return Promise.resolve(
      new Response(JSON.stringify(snapshot()), {
        status: 200,
        headers: { 'Content-Type': 'application/json', ETag: tag },
      }),
    );
  });
  return asked;
}

describe('a board read again', () => {
  it('is asked for with the tag of its last answer, and a 304 is that answer', async () => {
    let tag = '"one"';
    let title = 'Plan';
    const asked = serveTagged(
      () => tag,
      () => {
        const told = snapshotOf([card('c1')]);
        return { ...told, board: { ...(told.board as object), title } };
      },
    );
    const backend = serverBackend('/base');
    expect((await backend.boardSnapshot('b1')).board.title).toBe('Plan');
    title = 'Changed, but the server says it is not';
    const again = await backend.boardSnapshot('b1');
    expect(again.board.title).toBe('Plan');
    expect(again.cards.map((one) => one.id)).toEqual(['c1']);
    tag = '"two"';
    title = 'Renamed';
    expect((await backend.boardSnapshot('b1')).board.title).toBe('Renamed');
    expect(asked).toEqual([
      { ifNoneMatch: undefined, cache: 'no-store' },
      { ifNoneMatch: '"one"', cache: 'no-store' },
      { ifNoneMatch: '"one"', cache: 'no-store' },
    ]);
  });

  it('answers each reading with a board of its own, which a reader changing it leaves kept as it came', async () => {
    serveTagged(
      () => '"same"',
      () => snapshotOf([{ ...card('c1'), properties: { kind: 'bug' } }]),
    );
    const backend = serverBackend('/base');
    const first = await backend.boardSnapshot('b1');
    const firstCard = first.cards[0];
    if (!firstCard) throw new Error('a card');
    firstCard.fields.properties.kind = 'changed by its reader';
    first.board.cardProperties.push({ id: 'added', name: 'Added', type: 'text', options: [] });
    first.users.length = 0;
    for (const _ of [0, 1]) {
      const again = await backend.boardSnapshot('b1');
      expect(again.cards[0]?.fields.properties.kind).toBe('bug');
      expect(again.board.cardProperties).toEqual([]);
      expect(again.users.map((user) => user.id)).toEqual(['u1']);
      const againCard = again.cards[0];
      if (againCard) againCard.fields.properties.kind = 'changed again';
    }
  });

  it('reads the cards past a full first page again, though the first is the same', async () => {
    const full = Array.from({ length: MAX_PER_PAGE }, (_, at) => card(`c${String(at)}`));
    let later = [card('late')];
    serveTagged(
      () => '"same"',
      () => snapshotOf(full),
      () => later,
    );
    const backend = serverBackend('/base');
    expect((await backend.boardSnapshot('b1')).cards.at(-1)?.id).toBe('late');
    later = [card('later still')];
    const again = await backend.boardSnapshot('b1');
    expect(again.cards.at(-1)?.id).toBe('later still');
  });

  it('keeps the answers of the boards read last alone', async () => {
    const asked = serveTagged(
      () => '"tag"',
      () => snapshotOf([]),
    );
    const backend = serverBackend('/base');
    /** The tag `board` is asked for with, read now. */
    const askedWith = async (board: string) => {
      // Each board answers as `b1` does: the board is the server's, whichever is asked.
      await backend.boardSnapshot(board);
      return asked.at(-1)?.ifNoneMatch;
    };
    for (let at = 0; at < KEPT_SNAPSHOTS; at += 1) {
      expect(await askedWith(`b${String(at)}`)).toBeUndefined();
    }
    // As many boards as are kept: the first is asked for with its tag, and is then
    // the one read last.
    expect(await askedWith('b0')).toBe('"tag"');
    // One past them: the board read longest ago (`b1`) goes, the others stay.
    expect(await askedWith(`b${String(KEPT_SNAPSHOTS)}`)).toBeUndefined();
    expect(await askedWith('b1')).toBeUndefined();
    expect(await askedWith('b0')).toBe('"tag"');
  });
});

/** Answers the snapshot as `snapshot` and every lookup of people with nobody, keeping whom each asked for. */
function serveLookups(snapshot: Record<string, unknown>): string[][] {
  const lookups: string[][] = [];
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    if (url.endsWith('/users')) lookups.push(JSON.parse(init.body as string) as string[]);
    return Promise.resolve(Response.json(url.endsWith('/users') ? [] : snapshot));
  });
  return lookups;
}

/** Lets the task end, and what it put off run. */
const taskEnded = () =>
  new Promise((done) => {
    setTimeout(done, 0);
  });

describe('whom a snapshot said its reader does not see', () => {
  it('is left unasked by the reading that follows it, and asked for once the task is over', async () => {
    const lookups = serveLookups(snapshotOf([{ ...card('c1'), createdBy: 'unseen' }]));
    const backend = serverBackend('/base');
    await backend.boardSnapshot('b1');
    expect(await backend.usersById('w1', ['unseen'])).toEqual([]);
    await backend.usersById('w1', ['unseen', 'u9']);
    expect(lookups).toEqual([['u9']]);
    await backend.usersById('w2', ['unseen']);
    expect(lookups.at(-1)).toEqual(['unseen']);
    await taskEnded();
    await backend.usersById('w1', ['unseen']);
    expect(lookups.at(-1)).toEqual(['unseen']);
  });

  it('is whom any snapshot of the workspace read in the task said', async () => {
    const lookups: string[][] = [];
    vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
      if (!url.endsWith('/users')) {
        const maker = url.includes('/boards/b2/') ? 'unseen2' : 'unseen1';
        return Promise.resolve(Response.json(snapshotOf([{ ...card('c1'), createdBy: maker }])));
      }
      lookups.push(JSON.parse(init.body as string) as string[]);
      return Promise.resolve(Response.json([]));
    });
    const backend = serverBackend('/base');
    await Promise.all([backend.boardSnapshot('b1'), backend.boardSnapshot('b2')]);
    await backend.usersById('w1', ['unseen1', 'unseen2', 'u9']);
    expect(lookups).toEqual([['u9']]);
  });

  it('is nobody past its bound: whom it named and did not tell of is asked for', async () => {
    const board = snapshotOf([{ ...card('c1'), createdBy: 'unseen' }]);
    const lookups = serveLookups({ ...board, usersComplete: false });
    const backend = serverBackend('/base');
    await backend.boardSnapshot('b1');
    await backend.usersById('w1', ['unseen']);
    expect(lookups).toEqual([['unseen']]);
  });
});

describe('the snapshot of a board from the server', () => {
  it('is asked for once, with the people it names', async () => {
    const asked = serve(() => snapshotOf([card('c1')]));
    const backend = serverBackend('/base');
    const read = await backend.boardSnapshot('b1');
    expect(asked).toEqual(['GET /base/api/v1/w/w1/boards/b1/snapshot']);
    expect(read.board).toMatchObject({ id: 'b1', workspaceId: 'w1', kind: 'board' });
    expect(read.views.map((view) => view.id)).toEqual(['v1']);
    expect(read.cards.map((one) => [one.id, one.containerId])).toEqual([['c1', 'b1']]);
    expect(read.members).toEqual([
      {
        containerId: 'b1',
        userId: 'u1',
        role: 'admin',
        synthetic: false,
        inheritedRole: undefined,
      },
    ]);
    expect(read.users).toMatchObject([{ id: 'u1', username: 'ada', email: '' }]);
    // The board is known to be in its workspace, as reading it alone makes it.
    expect(backend.fileUrl('b1', 'f.txt')).toBe('/base/api/v1/w/w1/containers/b1/files/f.txt');
  });

  it('reads the cards past a full first page as the cards are read', async () => {
    const full = Array.from({ length: MAX_PER_PAGE }, (_, at) => card(`c${String(at)}`));
    const asked = serve((url) => {
      if (url.includes('/snapshot')) return snapshotOf(full);
      return url.includes('page=1&') ? [card('c999'), card('late')] : [];
    });
    const read = await serverBackend('/base').boardSnapshot('b1');
    expect(asked).toEqual([
      'GET /base/api/v1/w/w1/boards/b1/snapshot',
      'GET /base/api/v1/w/w1/boards/b1/cards?page=1&perPage=1000',
      'GET /base/api/v1/w/w1/boards/b1/cards?page=2&perPage=1000',
    ]);
    // A card read on two pages, as the list moved meanwhile, is kept once, where it came first.
    expect(read.cards).toHaveLength(MAX_PER_PAGE + 1);
    expect(read.cards.at(-1)?.id).toBe('late');
  });
});

/** Gives the memory backend of `made` a snapshot made of its own reads, telling `told` of the people. */
function withSnapshot(
  made: Setup,
  told: (users: User[]) => User[],
): MemoryBackend & Required<Pick<Backend, 'boardSnapshot'>> {
  const backend = made.backend;
  const asked = async (boardId: string): Promise<BoardSnapshot> => {
    const [board, views, cards, members, permissions] = await Promise.all([
      backend.container(boardId),
      backend.views(boardId),
      backend.cards(boardId),
      backend.members(boardId),
      backend.myPermissions(boardId),
    ]);
    const users = told([...made.world.users.values()]);
    return { board, views, cards, members, permissions, users };
  };
  return Object.assign(backend, { boardSnapshot: vi.fn(asked) });
}

/** The world of `made` with every card written by `other`, who is no member of the board any more. */
function writtenByOneWhoLeft(made: Setup): void {
  const { world, other } = made;
  const stored = [...world.containers.values()][0];
  if (!stored) throw new Error('no board');
  for (const block of world.blocksOf(stored.id)) {
    if (block.type !== 'card') continue;
    block.createdBy = other.userId;
    block.modifiedBy = other.userId;
  }
  world.members.set(
    stored.id,
    (world.members.get(stored.id) ?? []).filter((member) => member.userId !== other.userId),
  );
  vi.spyOn(made.backend, 'users').mockResolvedValue(
    [...world.users.values()].filter((user) => user.id !== other.userId),
  );
}

describe('opening a board', () => {
  it('knows the people its snapshot brings, and asks for none of them', async () => {
    const made = setup();
    writtenByOneWhoLeft(made);
    const backend = withSnapshot(made, (users) => users);
    const byId = vi.spyOn(backend, 'usersById');
    const { board, workspace, other } = await openFirstBoard(made);
    expect(board.status).toBe('ready');
    expect(backend.boardSnapshot).toHaveBeenCalledTimes(1);
    expect(workspace.userName(other.userId)).toBeTruthy();
    expect(byId).not.toHaveBeenCalled();
  });

  it('asks for whom the snapshot left out, and only for them', async () => {
    const made = setup();
    writtenByOneWhoLeft(made);
    const { other } = made;
    const backend = withSnapshot(made, (users) => users.filter((user) => user.id !== other.userId));
    const byId = vi.spyOn(backend, 'usersById').mockResolvedValue([]);
    const { board } = await openFirstBoard(made);
    expect(board.status).toBe('ready');
    await vi.waitFor(() => {
      expect(byId).toHaveBeenCalledTimes(1);
    });
    expect(byId.mock.calls[0]?.[1]).toEqual([other.userId]);
  });

  it('does not open a board of another workspace that the snapshot answered', async () => {
    const made = setup();
    const backend = withSnapshot(made, (users) => users);
    const read = backend.boardSnapshot;
    Object.assign(backend, {
      boardSnapshot: async (id: string) => {
        const snapshot = await read(id);
        return { ...snapshot, board: { ...snapshot.board, workspaceId: 'elsewhere' } };
      },
    });
    const { board } = await openFirstBoard(made);
    expect(board.missing).toBe(true);
    expect(board.cards).toEqual([]);
  });

  it('reads a backend without it read by read, as before', async () => {
    const made = setup();
    expect('boardSnapshot' in made.backend).toBe(false);
    const views = vi.spyOn(made.backend, 'views');
    const { board } = await openFirstBoard(made);
    expect(board.status).toBe('ready');
    expect(views).toHaveBeenCalled();
  });
});
