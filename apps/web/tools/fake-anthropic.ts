/**
 * The Anthropic Messages API, faked for the end-to-end tests against the real
 * server (`tools/live-server.ts`): the server's AI assistant is pointed at it
 * (`anthropic_api_url`, with the key `FAKE_ANTHROPIC_KEY`).
 *
 * A message is answered as the API streams one: `message_start`, a text block
 * in two deltas (the second held back a while, so that a test sees the page
 * show the first before the whole), `message_delta`, `message_stop`. A model is looked up to try a key.
 * Another key is refused (401). Every request is kept, and `GET /_fake/requests`
 * answers them (method, path, body), so that a test can say what reached the
 * provider and what never did.
 *
 * It listens on a port of the loopback interface that the system picks.
 */
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';

/** The key the live server is given as its operator's. */
export const FAKE_ANTHROPIC_KEY = 'sk-ant-live-fake-operator-key-0123456789';

/** The pieces of every non-quiz answer, in order. */
export const FAKE_ANSWER = ['- [ ] 배포 ', '준비'] as const;

/** The pieces of every self-check quiz answer, in order. */
export const FAKE_QUIZ_ANSWER = [
  '<details>\n<summary>Q1. 핵심 소유권 규칙은 무엇인가요?</summary>\n\n',
  '각 값은 하나의 소유자만 가집니다.\n\n</details>\n\n' +
    '<details>\n<summary>Q2. 불변 참조와 가변 참조는 동시에 쓸 수 있나요?</summary>\n\n' +
    '아니요, 같은 스코프에서 동시에 사용할 수 없습니다.\n\n</details>\n\n' +
    '<details>\n<summary>Q3. 스코프를 벗어나면 값은 어떻게 되나요?</summary>\n\n' +
    '소유자가 스코프를 벗어나면 자동으로 해제됩니다.\n\n</details>',
] as const;

/** How long the fake waits between two events of an answer, in milliseconds. */
const PAUSE = 50;

/** How long the second piece of the answer is held back when no explicit gate is armed, in ms. */
const HOLD = 1500;

/** Safety ceiling on an explicit `/_fake/hold` gate so an aborted test never hangs forever, in ms. */
const HOLD_TIMEOUT = 30_000;

interface StreamGate {
  wait: Promise<void>;
  release: () => void;
}

function makeGate(): StreamGate {
  let release = (): void => undefined;
  const wait = new Promise<void>((resolve) => {
    const timer = setTimeout(resolve, HOLD_TIMEOUT);
    timer.unref();
    release = () => {
      clearTimeout(timer);
      resolve();
    };
  });
  return { wait, release };
}

interface Kept {
  method: string;
  path: string;
  body: unknown;
}

const read = (request: IncomingMessage): Promise<string> =>
  new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    request.on('data', (chunk: Buffer) => chunks.push(chunk));
    request.on('end', () => {
      resolve(Buffer.concat(chunks).toString('utf8'));
    });
    request.on('error', reject);
  });

/** A request's body read as JSON: null for none, the text itself for what is no JSON. */
function parsed(text: string): unknown {
  if (text === '') return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}

function answerJson(response: ServerResponse, status: number, value: unknown): void {
  response.writeHead(status, { 'Content-Type': 'application/json' });
  response.end(JSON.stringify(value));
}

const event = (name: string, data: unknown): string =>
  `event: ${name}\ndata: ${JSON.stringify(data)}\n\n`;

async function stream(
  response: ServerResponse,
  model: string,
  pieces: readonly string[],
  gate?: StreamGate,
): Promise<void> {
  response.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' });
  const events = [
    event('message_start', {
      type: 'message_start',
      message: {
        id: 'msg_fake',
        type: 'message',
        role: 'assistant',
        content: [],
        model,
        usage: { input_tokens: 42, output_tokens: 1 },
      },
    }),
    event('content_block_start', {
      type: 'content_block_start',
      index: 0,
      content_block: { type: 'text', text: '' },
    }),
    ...pieces.map((text) =>
      event('content_block_delta', {
        type: 'content_block_delta',
        index: 0,
        delta: { type: 'text_delta', text },
      }),
    ),
    event('content_block_stop', { type: 'content_block_stop', index: 0 }),
    event('message_delta', {
      type: 'message_delta',
      delta: { stop_reason: 'end_turn' },
      usage: { output_tokens: 7 },
    }),
    event('message_stop', { type: 'message_stop' }),
  ];
  for (const [at, one] of events.entries()) {
    response.write(one);
    // The first piece is the third event (`at === 2`).
    if (at === 2 && gate) await gate.wait;
    else await new Promise((resolve) => setTimeout(resolve, at === 2 ? HOLD : PAUSE));
  }
  response.end();
}

/** Starts the fake; its address (`http://127.0.0.1:<port>`), and how to stop it. */
export async function startFakeAnthropic(): Promise<{ url: string; close: () => void }> {
  const kept: Kept[] = [];
  let armedGate: StreamGate | undefined;
  let activeGate: StreamGate | undefined;
  const server = createServer((request, response) => {
    void (async () => {
      const path = new URL(request.url ?? '/', 'http://fake').pathname;
      if (request.method === 'GET' && path === '/_fake/requests') {
        answerJson(response, 200, kept);
        return;
      }
      if (request.method === 'POST' && path === '/_fake/hold') {
        activeGate?.release();
        armedGate?.release();
        armedGate = makeGate();
        answerJson(response, 200, { held: true });
        return;
      }
      if (request.method === 'POST' && path === '/_fake/release') {
        activeGate?.release();
        armedGate?.release();
        activeGate = undefined;
        armedGate = undefined;
        answerJson(response, 200, { released: true });
        return;
      }
      const text = await read(request);
      const body = parsed(text);
      kept.push({ method: request.method ?? '', path, body });
      if (request.headers['x-api-key'] !== FAKE_ANTHROPIC_KEY) {
        answerJson(response, 401, { type: 'error', error: { type: 'authentication_error' } });
      } else if (request.method === 'GET' && path.startsWith('/v1/models/')) {
        answerJson(response, 200, { type: 'model', id: path.slice('/v1/models/'.length) });
      } else if (request.method === 'POST' && path === '/v1/messages') {
        const asked = body as { model?: unknown; system?: unknown } | null;
        const pieces =
          typeof asked?.system === 'string' && asked.system.includes('self-check quiz')
            ? FAKE_QUIZ_ANSWER
            : FAKE_ANSWER;
        const gate = armedGate;
        armedGate = undefined;
        activeGate = gate;
        try {
          await stream(response, typeof asked?.model === 'string' ? asked.model : '', pieces, gate);
        } finally {
          if (activeGate === gate) activeGate = undefined;
        }
      } else {
        answerJson(response, 404, { type: 'error', error: { type: 'not_found_error' } });
      }
    })();
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (address === null || typeof address === 'string') throw new Error('the fake has no port');
  return {
    url: `http://127.0.0.1:${String(address.port)}`,
    close: () => {
      activeGate?.release();
      armedGate?.release();
      activeGate = undefined;
      armedGate = undefined;
      server.close();
      server.closeAllConnections();
    },
  };
}
