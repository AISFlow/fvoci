/**
 * Shared comment HTTP operations (`comments`, `createComment`, `patchComment`,
 * `deleteComment`, `restoreComment`, `commentVersions`) for container items
 * whose comments live under `/{containers}/{containerId}/{items}/{itemId}/comments`
 * (`ServerWikis` and `ServerCourses`).
 */
import type { DocNode } from '../editor/schema.ts';
import {
  BackendError,
  type BodyWrite,
  type Comment,
  type CommentVersion,
} from '../state/backend.ts';
import type { WithReactions } from '../state/reaction-types.ts';
import type { BlockTurns } from '../state/write.ts';

import { commentOf, commentVersionOf, wireBody, type Schemas } from './convert.ts';
import type { RequestOptions } from './http.ts';
import { withReactions } from './reactions.ts';
import type { WorkspacePath } from './requests.ts';

export type ItemCommentRequest = <T>(
  path: WorkspacePath,
  params: Record<string, string>,
  options?: RequestOptions,
  workspaceId?: string,
) => Promise<T>;

export interface ItemCommentEndpoints {
  readonly list: WorkspacePath;
  readonly one: WorkspacePath;
  readonly restore: WorkspacePath;
  readonly versions: WorkspacePath;
  readonly containerKey: string;
  readonly itemKey: string;
}

export class ServerItemComments {
  readonly #request: ItemCommentRequest;
  readonly #turns: BlockTurns;
  readonly #endpoints: ItemCommentEndpoints;

  constructor(request: ItemCommentRequest, turns: BlockTurns, endpoints: ItemCommentEndpoints) {
    this.#request = request;
    this.#turns = turns;
    this.#endpoints = endpoints;
  }

  #params(containerId: string, itemId: string, commentId?: string): Record<string, string> {
    const base = {
      [this.#endpoints.containerKey]: containerId,
      [this.#endpoints.itemKey]: itemId,
    };
    return commentId === undefined ? base : { ...base, commentId };
  }

  async comments(containerId: string, itemId: string): Promise<WithReactions<Comment>[]> {
    const blocks = await this.#request<Schemas['CommentWithReactions'][]>(
      this.#endpoints.list,
      this.#params(containerId, itemId),
    );
    return blocks.map((block) => withReactions(commentOf(block), block));
  }

  async createComment(containerId: string, itemId: string, body: DocNode): Promise<Comment> {
    const request: Schemas['NewPageComment'] = { body: wireBody(body) };
    return commentOf(
      await this.#request<Schemas['Block']>(
        this.#endpoints.list,
        this.#params(containerId, itemId),
        {
          method: 'POST',
          json: request,
        },
      ),
    );
  }

  patchComment(
    containerId: string,
    itemId: string,
    commentId: string,
    write: BodyWrite,
  ): Promise<Comment> {
    if (!write.body) {
      return Promise.reject(new BackendError(400, { detail: 'a comment has a text' }));
    }
    const request: Schemas['PageCommentPatch'] = {
      body: wireBody(write.body),
      readAt: write.readAt,
    };
    return this.#turns.run(commentId, async () =>
      commentOf(
        await this.#request<Schemas['Block']>(
          this.#endpoints.one,
          this.#params(containerId, itemId, commentId),
          { method: 'PATCH', json: request },
        ),
      ),
    );
  }

  async deleteComment(containerId: string, itemId: string, commentId: string): Promise<void> {
    await this.#request(this.#endpoints.one, this.#params(containerId, itemId, commentId), {
      method: 'DELETE',
    });
  }

  async restoreComment(containerId: string, itemId: string, commentId: string): Promise<Comment> {
    return commentOf(
      await this.#request<Schemas['Block']>(
        this.#endpoints.restore,
        this.#params(containerId, itemId, commentId),
        { method: 'POST' },
      ),
    );
  }

  async commentVersions(
    containerId: string,
    itemId: string,
    commentId: string,
  ): Promise<CommentVersion[]> {
    const versions = await this.#request<Schemas['CommentVersion'][]>(
      this.#endpoints.versions,
      this.#params(containerId, itemId, commentId),
    );
    return versions.map(commentVersionOf);
  }
}
