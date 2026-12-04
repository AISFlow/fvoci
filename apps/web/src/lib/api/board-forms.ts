/**
 * The intake forms of boards on the server: the operations under
 * `/w/{workspaceId}/boards/{boardId}/forms` of the contract (`listBoardForms`,
 * `createBoardForm`, `updateBoardForm`, `rotateBoardFormToken`,
 * `deleteBoardForm`). Fetched as its own chunk the first time a board's
 * forms are read (`ServerRequests.boardForms`).
 */
import type {
  BoardForm,
  BoardFormPatch,
  BoardForms,
  BoardFormSettings,
} from '../state/board-form-types.ts';

import type { Schemas } from './convert.ts';
import type { Http } from './http.ts';
import { underWorkspace } from './requests.ts';

/**
 * A form as the contract has it, as the web keeps it: the counts of its draws as
 * numbers, and the strategy of its assignment, which is uniform where it is left out.
 */
function boardFormOf(form: Schemas['BoardForm']): BoardForm {
  const counts: Record<string, number> = {};
  for (const [option, count] of Object.entries(form.assignmentCounts)) {
    if (typeof count === 'number') counts[option] = count;
  }
  return {
    id: form.id,
    boardId: form.boardId,
    token: form.token,
    title: form.title,
    description: form.description,
    enabled: form.enabled,
    submitLabel: form.submitLabel,
    thankYouMessage: form.thankYouMessage,
    titleFieldLabel: form.titleFieldLabel,
    fields: form.fields.map(({ showWhen, ...field }) =>
      showWhen ? { ...field, showWhen } : field,
    ),
    defaultProperties: form.defaultProperties,
    consentRequired: form.consentRequired,
    consentText: form.consentText,
    ...(form.randomAssignment
      ? {
          randomAssignment: {
            ...form.randomAssignment,
            strategy: form.randomAssignment.strategy ?? 'uniform',
          },
        }
      : {}),
    assignmentCounts: counts,
    submissionCount: form.submissionCount,
    createdBy: form.createdBy,
    createdAt: form.createdAt,
    updatedAt: form.updatedAt,
  };
}

/** The settings of a form as a request sends them: an assignment left out where there is none. */
function settingsJson(settings: BoardFormSettings): Schemas['NewBoardForm'] {
  const { randomAssignment, ...rest } = settings;
  return randomAssignment ? { ...rest, randomAssignment } : rest;
}

export class ServerBoardForms implements BoardForms {
  readonly #http: Http;

  constructor(http: Http) {
    this.#http = http;
  }

  async list(workspaceId: string, boardId: string): Promise<BoardForm[]> {
    const forms = await this.#http.request<Schemas['BoardForm'][]>(
      underWorkspace('/boards/{boardId}/forms'),
      { workspaceId, boardId },
    );
    return forms.map(boardFormOf);
  }

  async create(workspaceId: string, boardId: string, settings: BoardFormSettings) {
    const made = await this.#http.request<Schemas['BoardForm']>(
      underWorkspace('/boards/{boardId}/forms'),
      { workspaceId, boardId },
      { method: 'POST', json: settingsJson(settings) },
    );
    return boardFormOf(made);
  }

  async update(workspaceId: string, boardId: string, formId: string, patch: BoardFormPatch) {
    const json: Schemas['BoardFormPatch'] = patch;
    const changed = await this.#http.request<Schemas['BoardForm']>(
      underWorkspace('/boards/{boardId}/forms/{formId}'),
      { workspaceId, boardId, formId },
      { method: 'PATCH', json },
    );
    return boardFormOf(changed);
  }

  async rotate(workspaceId: string, boardId: string, formId: string) {
    const rotated = await this.#http.request<Schemas['BoardForm']>(
      underWorkspace('/boards/{boardId}/forms/{formId}/rotate-token'),
      { workspaceId, boardId, formId },
      { method: 'POST' },
    );
    return boardFormOf(rotated);
  }

  async remove(workspaceId: string, boardId: string, formId: string): Promise<void> {
    await this.#http.request(
      underWorkspace('/boards/{boardId}/forms/{formId}'),
      { workspaceId, boardId, formId },
      { method: 'DELETE' },
    );
  }
}
