/**
 * The AI assistant of the backend that calls the server (api/ai.ts), against a
 * stand-in for `fetch`: the events of a stream read whole however the chunks
 * fall, a suggestion heard piece by piece, the refusals said on the stream
 * and before it, the whole answer of a server that sends no stream, whether a
 * workspace has it, and an organization's settings sent as the contract
 * says.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { eventsOf, ServerAssistant, ServerOrgAi } from '$lib/api/ai.ts';
import { Http } from '$lib/api/http.ts';
import { isBackendError } from '$lib/state/backend.ts';

import { setup } from './support.ts';

interface Sent {
  url: string;
  method: string;
  headers: Record<string, string>;
  body: unknown;
}

/** A body that comes in these chunks. */
function chunked(chunks: (string | Uint8Array)[]): ReadableStream<Uint8Array> {
  const encoder = new TextEncoder();
  return new ReadableStream({
    start(controller) {
      for (const chunk of chunks)
        controller.enqueue(typeof chunk === 'string' ? encoder.encode(chunk) : chunk);
      controller.close();
    },
  });
}

/** Answers every request with what `answer` makes, and keeps what was sent. */
function serve(answer: () => Response): Sent[] {
  const sent: Sent[] = [];
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    sent.push({
      url,
      method: init.method ?? 'GET',
      headers: init.headers as Record<string, string>,
      body: typeof init.body === 'string' ? JSON.parse(init.body) : undefined,
    });
    return Promise.resolve(answer());
  });
  return sent;
}

function stream(chunks: string[]): Response {
  return new Response(chunked(chunks), {
    status: 200,
    headers: { 'Content-Type': 'text/event-stream' },
  });
}

const json = (value: unknown, status = 200): Response =>
  new Response(JSON.stringify(value), {
    status,
    headers: { 'Content-Type': status >= 400 ? 'application/problem+json' : 'application/json' },
  });

const CARD = { kind: 'card', boardId: 'b1', cardId: 'c1' } as const;

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('the events of a stream', () => {
  it('are read whole where a chunk ends inside an event or inside a character', async () => {
    const encoded = new TextEncoder().encode('event: delta\ndata: {"text":"배포"}\n\n');
    // `배` is three bytes: the cut falls inside it.
    const cut = encoded.indexOf(0xeb) + 1;
    const events = [];
    for await (const event of eventsOf(
      chunked([
        encoded.slice(0, cut),
        encoded.slice(cut),
        ': a comment\n\nevent: done\r\ndata: {"result":"x",',
        '"model":"m"}\r\n\r\n',
      ]),
    ))
      events.push(event);
    expect(events).toEqual([
      { name: 'delta', data: { text: '배포' } },
      { name: 'done', data: { result: 'x', model: 'm' } },
    ]);
  });
});

describe('a suggestion of the assistant', () => {
  it('asks for a stream about the card and hears each piece, then the whole', async () => {
    const sent = serve(() =>
      stream([
        'event: delta\ndata: {"text":"- [ ] 배포 "}\n\n',
        'event: delta\ndata: {"text":"준비"}\n\n',
        ': ping\n\n',
        'event: done\ndata: {"result":"- [ ] 배포 준비","model":"claude-opus-5-5","usage":null,"truncated":false}\n\n',
      ]),
    );
    const heard: string[] = [];
    const suggestion = await new ServerAssistant(new Http('')).suggest(
      'w1',
      { target: CARD, action: 'checklist', prompt: '  짧게  ' },
      (text) => heard.push(text),
    );
    expect(heard).toEqual(['- [ ] 배포 ', '준비']);
    expect(suggestion).toEqual({
      result: '- [ ] 배포 준비',
      model: 'claude-opus-5-5',
      truncated: false,
    });
    expect(sent).toHaveLength(1);
    expect(sent[0]?.url).toBe('/api/v1/w/w1/ai/assist');
    expect(sent[0]?.method).toBe('POST');
    expect(sent[0]?.headers.Accept).toContain('text/event-stream');
    expect(sent[0]?.headers['X-Requested-With']).toBe('XMLHttpRequest');
    expect(sent[0]?.body).toEqual({
      containerId: 'b1',
      blockId: 'c1',
      action: 'checklist',
      prompt: '짧게',
    });
  });

  it('names a page by its wiki, and sends no prompt that is only spaces', async () => {
    const sent = serve(() => stream(['event: done\ndata: {"result":"요약","model":"m"}\n\n']));
    await new ServerAssistant(new Http('')).suggest(
      'w1',
      { target: { kind: 'page', wikiId: 'k1', pageId: 'p1' }, action: 'summarize', prompt: ' ' },
      () => undefined,
    );
    expect(sent[0]?.body).toEqual({ containerId: 'k1', blockId: 'p1', action: 'summarize' });
  });

  it('names a course unit by its course and unit identifiers, supports quiz, and sends includeAttachments', async () => {
    const sent = serve(() => stream(['event: done\ndata: {"result":"단원 요약","model":"m"}\n\n']));
    const assistant = new ServerAssistant(new Http(''));
    const suggestion = await assistant.suggest(
      'w1',
      {
        target: { kind: 'unit', courseId: 'cr1', unitId: 'u1' },
        action: 'quiz',
        includeAttachments: false,
      },
      () => undefined,
    );
    expect(suggestion.result).toBe('단원 요약');
    expect(sent[0]?.body).toEqual({
      containerId: 'cr1',
      blockId: 'u1',
      action: 'quiz',
      includeAttachments: false,
    });
    await assistant.suggest(
      'w1',
      {
        target: { kind: 'unit', courseId: 'cr1', unitId: 'u1' },
        action: 'summarize',
        includeAttachments: true,
      },
      () => undefined,
    );
    expect(sent[1]?.body).toEqual({
      containerId: 'cr1',
      blockId: 'u1',
      action: 'summarize',
      includeAttachments: true,
    });
  });

  it('rejects with the reason an error event names, after the pieces before it', async () => {
    serve(() =>
      stream([
        'event: delta\ndata: {"text":"반"}\n\n',
        'event: error\ndata: {"status":409,"reason":"ai_refused"}\n\n',
      ]),
    );
    const heard: string[] = [];
    const asked = new ServerAssistant(new Http('')).suggest(
      'w1',
      { target: CARD, action: 'improve' },
      (text) => heard.push(text),
    );
    await expect(asked).rejects.toSatisfy(
      (error: unknown) =>
        isBackendError(error) && error.status === 409 && error.reason === 'ai_refused',
    );
    expect(heard).toEqual(['반']);
  });

  it('rejects as unavailable when the stream ends without its end', async () => {
    serve(() => stream(['event: delta\ndata: {"text":"반"}\n\n']));
    await expect(
      new ServerAssistant(new Http('')).suggest('w1', { target: CARD, action: 'improve' }, () => {
        /* heard */
      }),
    ).rejects.toSatisfy(
      (error: unknown) => isBackendError(error) && error.reason === 'ai_unavailable',
    );
  });

  it('rejects with the problem the server answered before any stream', async () => {
    serve(() => json({ title: 'Forbidden', status: 403, reason: 'ai_disabled' }, 403));
    await expect(
      new ServerAssistant(new Http('')).suggest('w1', { target: CARD, action: 'summarize' }, () => {
        /* heard */
      }),
    ).rejects.toSatisfy(
      (error: unknown) =>
        isBackendError(error) && error.status === 403 && error.reason === 'ai_disabled',
    );
  });

  it('takes the whole answer of a server that sends no stream', async () => {
    serve(() => json({ result: '요약', model: 'm', usage: null, truncated: true }));
    const heard: string[] = [];
    const suggestion = await new ServerAssistant(new Http('')).suggest(
      'w1',
      { target: CARD, action: 'summarize' },
      (text) => heard.push(text),
    );
    expect(suggestion).toEqual({ result: '요약', model: 'm', truncated: true });
    expect(heard).toEqual(['요약']);
  });
});

describe('whether a workspace has the assistant', () => {
  it('is read once for a while, and asked again after a failure', async () => {
    let answers = [
      json({ title: 'down', status: 503 }, 503),
      json({ title: 'down', status: 503 }, 503),
      json({ available: true }),
      json({ available: false }),
    ];
    const sent = serve(() => {
      const [first, ...rest] = answers;
      answers = rest;
      return first ?? json({ available: false });
    });
    const assistant = new ServerAssistant(new Http(''));
    expect(await assistant.available('w1')).toBe(false);
    expect(await assistant.availability('w1')).toBe('failed');
    expect(await assistant.available('w1')).toBe(true);
    expect(await assistant.available('w1')).toBe(true);
    expect(await assistant.availability('w2')).toBe('unavailable');
    expect(await assistant.availability('w2')).toBe('unavailable');
    expect(sent.map((one) => one.url)).toEqual([
      '/api/v1/w/w1/ai',
      '/api/v1/w/w1/ai',
      '/api/v1/w/w1/ai',
      '/api/v1/w/w2/ai',
    ]);
  });

  it('does not evict a newer cached availability answer when an expired earlier fetch fails late', async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: 1_000_000 });
    let rejectFirst: ((reason: unknown) => void) | undefined;
    const sent: string[] = [];
    let call = 0;
    vi.stubGlobal('fetch', (url: string) => {
      sent.push(url);
      call += 1;
      if (call === 1) {
        return new Promise<Response>((_resolve, reject) => {
          rejectFirst = reject;
        });
      }
      return Promise.resolve(json({ available: true }));
    });

    const assistant = new ServerAssistant(new Http(''));
    const first = assistant.availability('w1');

    // Advance past the 60s TTL and issue a fresh request that succeeds and populates the cache.
    vi.setSystemTime(1_061_000);
    expect(await assistant.availability('w1')).toBe('available');
    expect(sent).toHaveLength(2);

    // Now the stale first request rejects with a network failure — must NOT evict request #2's cache entry.
    rejectFirst?.(new TypeError('network down'));
    expect(await first).toBe('failed');

    expect(await assistant.availability('w1')).toBe('available');
    expect(sent).toHaveLength(2);
  });
});

describe('the settings of an organization', () => {
  it('stores a key and tries one as the contract says, and tries the one in use with nothing', async () => {
    const view = {
      enabled: true,
      provider: 'anthropic',
      model: '',
      defaultModel: 'claude-opus-5-5',
      hasOrgApiKey: true,
      keyHint: '…wxyz',
      operatorKeyAvailable: false,
      effectiveSource: 'org',
      updatedAt: 1,
    };
    const sent = serve(() => json(view));
    const ai = new ServerOrgAi(new Http(''));
    await ai.save('o1', { enabled: true, model: '', apiKey: 'sk-ant-key' });
    await ai.test('o1', 'sk-ant-other', 'claude-opus-5-5');
    await ai.test('o1');
    expect(sent.map(({ url, method, body }) => ({ url, method, body }))).toEqual([
      {
        url: '/api/v1/org/o1/ai',
        method: 'PUT',
        body: { enabled: true, model: '', apiKey: 'sk-ant-key' },
      },
      {
        url: '/api/v1/org/o1/ai/test',
        method: 'POST',
        body: { apiKey: 'sk-ant-other', model: 'claude-opus-5-5' },
      },
      { url: '/api/v1/org/o1/ai/test', method: 'POST', body: {} },
    ]);
  });
});

describe('MemoryAssistant personal workspace guard', () => {
  it('checks container/block/diary (404) before refusing personal workspaces with 403 ai_disabled', async () => {
    const made = setup();
    made.world.aiEnabled = true;
    made.world.workspace = { ...made.world.workspace, kind: 'personal' };
    const { assistant } = made.backend;
    if (!assistant?.availability) throw new Error('missing memory assistant');

    const board = [...made.world.containers.values()].find((one) => one.kind === 'board');
    const card = [...made.world.blocks.values()].find(
      (one) => one.containerId === board?.id && one.type === 'card',
    );
    if (!board || !card) throw new Error('missing seeded board/card');
    made.world.containers.set('d1', { ...board, id: 'd1', kind: 'diary' });
    made.world.members.set('d1', made.world.members.get(board.id) ?? []);
    made.world.blocks.set('e1', { ...card, id: 'e1', containerId: 'd1', type: 'card' });

    expect(await assistant.availability(made.world.workspace.id)).toBe('unavailable');

    // Missing blocks and diaries return 404 before personal-workspace 403 ai_disabled, matching App::ai_assist.
    await expect(
      assistant.suggest(
        made.world.workspace.id,
        { target: { kind: 'card', boardId: board.id, cardId: 'missing' }, action: 'summarize' },
        () => undefined,
      ),
    ).rejects.toSatisfy((error: unknown) => isBackendError(error) && error.status === 404);
    await expect(
      assistant.suggest(
        made.world.workspace.id,
        { target: { kind: 'card', boardId: 'd1', cardId: 'e1' }, action: 'summarize' },
        () => undefined,
      ),
    ).rejects.toSatisfy((error: unknown) => isBackendError(error) && error.status === 404);

    // A real readable board card in a personal workspace returns 403 ai_disabled,
    // while `quiz` on a non-unit returns 400 `/action` `invalid`.
    await expect(
      assistant.suggest(
        made.world.workspace.id,
        { target: { kind: 'card', boardId: board.id, cardId: card.id }, action: 'quiz' },
        () => undefined,
      ),
    ).rejects.toSatisfy(
      (error: unknown) =>
        isBackendError(error) &&
        error.status === 400 &&
        error.refusalAt('/action')?.reason === 'invalid',
    );
    await expect(
      assistant.suggest(
        made.world.workspace.id,
        { target: { kind: 'card', boardId: board.id, cardId: card.id }, action: 'summarize' },
        () => undefined,
      ),
    ).rejects.toSatisfy(
      (error: unknown) =>
        isBackendError(error) && error.status === 403 && error.reason === 'ai_disabled',
    );
  });
});
