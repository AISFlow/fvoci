/**
 * A `304` to a request that asks whether what it keeps changed (`If-None-Match`,
 * its name in any case) is the server's answer; to any other request it is a
 * failure, as every answer is that is not a success.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Http } from '$lib/api/http.ts';
import { isBackendError } from '$lib/state/backend.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

const SNAPSHOT = '/api/v1/w/{workspaceId}/boards/{boardId}/snapshot';
const BOARD = { workspaceId: 'w1', boardId: 'b1' };

/** Answers every request `304`, and keeps the headers each was sent with. */
function unchanged(): Record<string, string>[] {
  const sent: Record<string, string>[] = [];
  vi.stubGlobal('fetch', (_url: string, init: RequestInit) => {
    sent.push(init.headers as Record<string, string>);
    return Promise.resolve(new Response(null, { status: 304 }));
  });
  return sent;
}

describe('a 304', () => {
  it.each(['If-None-Match', 'if-none-match', 'IF-NONE-MATCH'])(
    'answers a request asking with %s',
    async (name) => {
      const sent = unchanged();
      const answer = await new Http('').respond(SNAPSHOT, BOARD, { headers: { [name]: '"one"' } });
      expect(answer.status).toBe(304);
      expect(sent[0]?.[name]).toBe('"one"');
    },
  );

  it('is a failure of a request that asks with no tag', async () => {
    unchanged();
    await expect(new Http('').respond(SNAPSHOT, BOARD)).rejects.toSatisfy(isBackendError);
  });
});
