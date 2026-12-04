/**
 * The AI assistant: whether the members of a workspace's organization may ask
 * it, its suggestions about a card of a board, a page of a wiki, or a unit of
 * a course, and the organization's settings of it for its administrators.
 *
 * What it is asked about is a card, a page, or a course unit and nothing else:
 * there is no way to name a diary's entry here (`AiTarget`), and the server
 * answers one, by any identifier, as what is not there. A suggestion changes
 * nothing: the reader copies it, or one who may edit puts it at the end of the
 * body.
 */

import type { WorkspaceInfo } from './workspace-types.ts';

/**
 * Whether the reader may be offered the assistant in a workspace at all: one of
 * an organization's, where they are no guest. A guest is refused it, and the
 * reader's own space never has it; whether this one has it is `available`.
 */
export const offersAssistant = (info: WorkspaceInfo | undefined): boolean =>
  info !== undefined && info.kind !== 'personal' && info.role !== 'guest';

/** What the assistant is asked to do. */
export type AiAction = 'summarize' | 'improve' | 'checklist' | 'quiz';

/** What the assistant is asked about: a card of a board, a page of a wiki, or a unit of a course. */
export type AiTarget =
  | { kind: 'card'; boardId: string; cardId: string }
  | { kind: 'page'; wikiId: string; pageId: string }
  | { kind: 'unit'; courseId: string; unitId: string };

export interface AiAsk {
  target: AiTarget;
  action: AiAction;
  /** The reader's own words, at most `AI_MAX_PROMPT_CHARS`. */
  prompt?: string;
  /** The language to answer in, as a tag (`ko`, `en-US`); the document's own without it. */
  language?: string;
  /** Whether extracted text of files currently attached to the block is sent with it (defaults to true). */
  includeAttachments?: boolean;
}

/** The most characters of the reader's own words a request takes. */
export const AI_MAX_PROMPT_CHARS = 2000;

/** What the assistant suggested, whole. */
export interface AiSuggestion {
  result: string;
  /** The model that answered. */
  model: string;
  /**
   * The answer stopped at its length limit: what came is a beginning. A
   * rewrite cut short is not put in the body.
   */
  truncated: boolean;
}

export type AiAvailability = 'available' | 'unavailable' | 'failed';

export interface Assistant {
  /**
   * Whether the members of the workspace's organization may ask it: turned on,
   * with a key to use. Never in a user's own space.
   */
  available(workspaceId: string): Promise<boolean>;
  /**
   * Detailed workspace availability: `'unavailable'` when genuinely turned off or
   * disallowed, `'failed'` when a transient error prevented checking so the UI can retry.
   */
  availability?(workspaceId: string): Promise<AiAvailability>;
  /**
   * Asks the assistant: `onText` hears each piece as it comes, and the whole
   * suggestion is what it resolves with. Rejects with a `BackendError`: 400
   * (`errors` at `/blockId` with reason `too_long` when `improve` is asked on a
   * document longer than the assistant's context), 403 `ai_disabled`, 503
   * `ai_not_configured`, `ai_key_unreadable` or `ai_unavailable`, 409
   * `ai_refused` (what was heard is not to be used), 429 `ai_rate_limited`;
   * 404 for what is not there for the reader.
   */
  suggest(
    workspaceId: string,
    ask: AiAsk,
    onText: (text: string) => void,
    signal?: AbortSignal,
  ): Promise<AiSuggestion>;
}

/** Where a backend keeps the assistant; absent on shared links, where nobody is signed in. */
export interface AssistantOfBackend {
  readonly assistant: Assistant | undefined;
}

/** Whose key a request of the organization uses. */
export type AiKeySource = 'org' | 'operator' | 'none';

/** The organization's settings of the assistant, as its administrators read them. */
export interface OrgAiSettings {
  enabled: boolean;
  provider: string;
  /** Empty: the server's default (`defaultModel`). */
  model: string;
  defaultModel: string;
  hasOrgApiKey: boolean;
  /** The last characters of the organization's key (`…abcd`); empty without one. */
  keyHint: string;
  operatorKeyAvailable: boolean;
  effectiveSource: AiKeySource;
  updatedAt: number;
}

/** A change of the settings: `apiKey` stores a new key, `clearApiKey` removes the stored one. */
export interface OrgAiChange {
  enabled: boolean;
  model: string;
  apiKey?: string;
  clearApiKey?: boolean;
}

export type AiTestOutcome =
  'ok' | 'key_rejected' | 'model_not_found' | 'rate_limited' | 'unreachable' | 'no_key';

export interface OrgAiTest {
  outcome: AiTestOutcome;
  source: AiKeySource;
  model: string;
}

/** The assistant of an organization, for its administrators (404 for anybody else). */
export interface OrgAi {
  settings(orgId: string): Promise<OrgAiSettings>;
  /** 409 `secret_key_required` for a key on a server that cannot seal it. */
  save(orgId: string, change: OrgAiChange): Promise<OrgAiSettings>;
  /** Tries `apiKey`, or without it the key a request would use now. */
  test(orgId: string, apiKey?: string, model?: string): Promise<OrgAiTest>;
}
