/**
 * The AI assistant on the server: whether a workspace has it (`getAiStatus`),
 * its suggestion about a card or a page streamed as server-sent events
 * (`aiAssist` with `Accept: text/event-stream`: `delta`, then `done` or
 * `error`), and an organization's settings of it (`getOrgAiSettings`,
 * `putOrgAiSettings`, `testOrgAi`). A key is sent to be stored or tried, and
 * never read back.
 */
import {
  BackendError,
  ERROR_STATUSES,
  isBackendError,
  type ErrorStatus,
} from '../state/problems.ts';
import type {
  AiAsk,
  AiAvailability,
  AiSuggestion,
  Assistant,
  OrgAi,
  OrgAiChange,
  OrgAiSettings,
  OrgAiTest,
} from '../state/assistant.ts';

import type { Schemas } from './convert.ts';
import type { Http } from './http.ts';

/** The media type of a stream of server-sent events. */
const EVENT_STREAM = 'text/event-stream';

/** How long whether a workspace has the assistant is taken as read, in milliseconds. */
const AVAILABLE_FOR = 60_000;

/** One event of a stream: its name, and its data read as JSON (`undefined` for data that is none). */
export interface StreamEvent {
  name: string;
  data: unknown;
}

/** The event of one block of `field: value` lines; undefined for a block without data. */
function eventOf(block: string): StreamEvent | undefined {
  let name = 'message';
  const data: string[] = [];
  for (const line of block.split('\n')) {
    if (line.startsWith('event:')) name = line.slice(6).trim();
    else if (line.startsWith('data:')) data.push(line.slice(5).replace(/^ /, ''));
  }
  if (data.length === 0) return undefined;
  try {
    return { name, data: JSON.parse(data.join('\n')) as unknown };
  } catch {
    return { name, data: undefined };
  }
}

/**
 * The events of a stream of server-sent events, each as it is whole: a chunk
 * may end inside an event, or inside a character.
 */
export async function* eventsOf(body: ReadableStream<Uint8Array>): AsyncGenerator<StreamEvent> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let pending = '';
  try {
    for (;;) {
      const { value, done } = await reader.read();
      pending += done ? decoder.decode() : decoder.decode(value, { stream: true });
      pending = pending.replace(/\r/g, '');
      let end = pending.indexOf('\n\n');
      while (end >= 0) {
        const event = eventOf(pending.slice(0, end));
        pending = pending.slice(end + 2);
        if (event) yield event;
        end = pending.indexOf('\n\n');
      }
      if (done) return;
    }
  } finally {
    reader.releaseLock();
  }
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null;

/** The status an `error` event names, as the boundary knows statuses. */
function statusOf(value: unknown): ErrorStatus {
  return (ERROR_STATUSES as readonly unknown[]).includes(value) ? (value as ErrorStatus) : 503;
}

/** The suggestion a `done` event, or a whole answer, holds. */
function suggestionOf(value: unknown): AiSuggestion {
  if (!isRecord(value) || typeof value.result !== 'string')
    throw new BackendError(503, { reason: 'ai_unavailable' });
  return {
    result: value.result,
    model: typeof value.model === 'string' ? value.model : '',
    truncated: value.truncated === true,
  };
}

/** What a request about `ask` sends. */
function requestOf(ask: AiAsk): Schemas['AiAssistRequest'] {
  let containerId: string;
  let blockId: string;
  switch (ask.target.kind) {
    case 'card':
      [containerId, blockId] = [ask.target.boardId, ask.target.cardId];
      break;
    case 'page':
      [containerId, blockId] = [ask.target.wikiId, ask.target.pageId];
      break;
    case 'unit':
      [containerId, blockId] = [ask.target.courseId, ask.target.unitId];
      break;
  }
  const prompt = ask.prompt?.trim();
  return {
    containerId,
    blockId,
    action: ask.action,
    ...(prompt ? { prompt } : {}),
    ...(ask.language ? { language: ask.language } : {}),
    ...(ask.includeAttachments !== undefined ? { includeAttachments: ask.includeAttachments } : {}),
  };
}

export class ServerAssistant implements Assistant {
  readonly #http: Http;
  readonly #available = new Map<string, { at: number; answer: Promise<AiAvailability> }>();

  constructor(http: Http) {
    this.#http = http;
  }

  availability(workspaceId: string): Promise<AiAvailability> {
    const now = Date.now();
    const known = this.#available.get(workspaceId);
    if (known && now - known.at < AVAILABLE_FOR) return known.answer;
    const pending: { at: number; answer: Promise<AiAvailability> } = {
      at: now,
      answer: this.#http
        .request<Schemas['AiStatus']>('/api/v1/w/{workspaceId}/ai', { workspaceId })
        .then((status): AiAvailability => (status.available ? 'available' : 'unavailable'))
        .catch((error: unknown): AiAvailability => {
          if (isBackendError(error) && (error.status === 403 || error.status === 404)) {
            return 'unavailable';
          }
          if (this.#available.get(workspaceId) === pending) {
            this.#available.delete(workspaceId);
          }
          return 'failed';
        }),
    };
    this.#available.set(workspaceId, pending);
    return pending.answer;
  }

  available(workspaceId: string): Promise<boolean> {
    return this.availability(workspaceId).then((state) => state === 'available');
  }

  async suggest(
    workspaceId: string,
    ask: AiAsk,
    onText: (text: string) => void,
    signal?: AbortSignal,
  ): Promise<AiSuggestion> {
    const response = await this.#http.respond(
      '/api/v1/w/{workspaceId}/ai/assist',
      { workspaceId },
      {
        method: 'POST',
        json: requestOf(ask),
        headers: { Accept: `${EVENT_STREAM}, application/problem+json` },
        ...(signal ? { signal } : {}),
      },
    );
    const type = response.headers.get('Content-Type') ?? '';
    // Something between that does not pass a stream on answered with the whole.
    if (!type.startsWith(EVENT_STREAM) || !response.body) {
      const whole = suggestionOf(await response.json());
      onText(whole.result);
      return whole;
    }
    for await (const event of eventsOf(response.body)) {
      const data = isRecord(event.data) ? event.data : {};
      if (event.name === 'delta' && typeof data.text === 'string') onText(data.text);
      else if (event.name === 'done') return suggestionOf(data);
      else if (event.name === 'error') {
        const reason = typeof data.reason === 'string' ? data.reason : 'ai_unavailable';
        throw new BackendError(statusOf(data.status), { reason });
      }
    }
    throw new BackendError(503, { reason: 'ai_unavailable' });
  }
}

export class ServerOrgAi implements OrgAi {
  readonly #http: Http;

  constructor(http: Http) {
    this.#http = http;
  }

  settings(orgId: string): Promise<OrgAiSettings> {
    return this.#http.request<Schemas['OrgAiSettingsView']>('/api/v1/org/{orgId}/ai', { orgId });
  }

  save(orgId: string, change: OrgAiChange): Promise<OrgAiSettings> {
    const json: Schemas['OrgAiSettingsChange'] = change;
    return this.#http.request<Schemas['OrgAiSettingsView']>(
      '/api/v1/org/{orgId}/ai',
      { orgId },
      { method: 'PUT', json },
    );
  }

  test(orgId: string, apiKey?: string, model?: string): Promise<OrgAiTest> {
    const json: Schemas['OrgAiTestRequest'] = {
      ...(apiKey ? { apiKey } : {}),
      ...(model ? { model } : {}),
    };
    return this.#http.request<Schemas['OrgAiTestResult']>(
      '/api/v1/org/{orgId}/ai/test',
      { orgId },
      { method: 'POST', json },
    );
  }
}
