/**
 * People asked for by their identifiers, from the server (`UserLookups`): a long list is
 * asked for in parts of `USERS_AT_ONCE`, and at most `LOOKUPS_AT_ONCE` requests are under
 * way at once, for one asking or many together, the rest waiting their turn. A request
 * without an answer is given up after `LOOKUP_TIMEOUT_MS`, and its turn goes on.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { LOOKUP_TIMEOUT_MS, LOOKUPS_AT_ONCE, USERS_AT_ONCE } from '$lib/api/user-lookups.ts';
import type { User } from '$lib/state/backend.ts';
import { UserNames } from '$lib/state/user-names.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import { serverBackend } from './support.ts';

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

/** A person as the server tells of them. */
function told(id: string): Record<string, unknown> {
  return {
    id,
    username: id,
    displayName: id,
    isAdmin: false,
    createdAt: 1,
    updatedAt: 1,
    firstName: '',
    lastName: '',
    latinFirstName: '',
    latinLastName: '',
    customName: '',
    nameShown: 'username',
    title: '',
    credentials: '',
  };
}

/** The requests for people: how many were under way at most, and whom each asked for. */
interface Lookups {
  most: number;
  asked: string[][];
}

/** Answers each lookup with everyone it asks for, a while later, counting those under way. */
function serveSlowly(): Lookups {
  const lookups: Lookups = { most: 0, asked: [] };
  let running = 0;
  vi.stubGlobal('fetch', async (_url: string, init: RequestInit) => {
    const ids = JSON.parse(init.body as string) as string[];
    lookups.asked.push(ids);
    running += 1;
    lookups.most = Math.max(lookups.most, running);
    await new Promise((done) => {
      setTimeout(done, 1);
    });
    running -= 1;
    return Response.json(ids.map(told));
  });
  return lookups;
}

/** The ids `0` … `count - 1`, as people. */
const people = (count: number) => Array.from({ length: count }, (_, at) => `p${String(at)}`);

describe('people asked for by their identifiers', () => {
  it('learns 3,000 people the snapshot did not tell of, a few requests at a time', async () => {
    const lookups = serveSlowly();
    const backend = serverBackend('/base');
    let users: User[] = [];
    const workspace = {
      info: { id: 'w1' },
      backend,
      get users() {
        return users;
      },
      set users(next: User[]) {
        users = next;
      },
      user: (id: string) => users.find((user) => user.id === id),
      report: vi.fn(),
    } as unknown as Workspace;
    const ids = people(3000);
    await new UserNames(workspace).learn(ids);
    expect(lookups.most).toBe(LOOKUPS_AT_ONCE);
    expect(lookups.asked).toHaveLength(3000 / USERS_AT_ONCE);
    expect(lookups.asked.every((part) => part.length <= USERS_AT_ONCE)).toBe(true);
    expect(users.map((user) => user.id).sort()).toEqual([...ids].sort());
  });

  it('keeps to the bound for askings that come together, each answered in full', async () => {
    const lookups = serveSlowly();
    const backend = serverBackend('/base');
    const answers = await Promise.all([
      backend.usersById('w1', people(1000)),
      backend.usersById('w1', people(600)),
      backend.usersById('w1', ['p1', 'p1']),
    ]);
    expect(lookups.most).toBe(LOOKUPS_AT_ONCE);
    expect(answers.map((found) => found.length)).toEqual([1000, 600, 1]);
  });

  it('gives up lookups that stall, hands their turns on, and asks for those people again', async () => {
    vi.useFakeTimers();
    const asked: string[][] = [];
    // The first requests never answer, and do not heed the signal either.
    vi.stubGlobal('fetch', (_url: string, init: RequestInit) => {
      const ids = JSON.parse(init.body as string) as string[];
      asked.push(ids);
      if (asked.length <= LOOKUPS_AT_ONCE) return new Promise<Response>(() => undefined);
      return Promise.resolve(Response.json(ids.map(told)));
    });
    const backend = serverBackend('/base');
    const stalled = people(LOOKUPS_AT_ONCE * USERS_AT_ONCE);
    const gaveUp = backend.usersById('w1', stalled).then(
      () => 'answered',
      (error: unknown) => error,
    );
    let later: string[] | undefined;
    void backend.usersById('w1', ['late']).then((found) => {
      later = found.map((user) => user.id);
    });

    await vi.advanceTimersByTimeAsync(LOOKUP_TIMEOUT_MS - 1);
    expect(asked).toHaveLength(LOOKUPS_AT_ONCE);
    expect(later).toBeUndefined();

    await vi.advanceTimersByTimeAsync(1);
    expect(await gaveUp).toMatchObject({ status: 0 });
    expect(later).toEqual(['late']);

    const again = await backend.usersById('w1', stalled.slice(0, 2));
    expect(again.map((user) => user.id)).toEqual(stalled.slice(0, 2));
  });
});
