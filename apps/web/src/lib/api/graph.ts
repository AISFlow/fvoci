/**
 * The knowledge graph of a workspace on the server (`getWorkspaceGraph`).
 */
import type { GraphQuery, WorkspaceGraph, WorkspaceGraphs } from '../state/graph-types.ts';

import type { Schemas } from './convert.ts';
import type { RequestOptions } from './http.ts';
import type { WorkspacePath } from './requests.ts';

/** A request under the workspace `workspaceId`. */
type Ask = <T>(
  path: WorkspacePath,
  params: Record<string, string>,
  options: RequestOptions,
  workspaceId: string,
) => Promise<T>;

export class ServerGraph implements WorkspaceGraphs {
  readonly #ask: Ask;

  constructor(ask: Ask) {
    this.#ask = ask;
  }

  async read(
    workspaceId: string,
    asked: GraphQuery,
    signal?: AbortSignal,
  ): Promise<WorkspaceGraph> {
    const query: Record<string, string | number | undefined> = {
      kinds: asked.kinds?.join(','),
      containerId: asked.containerId,
      limit: asked.limit,
    };
    const graph = await this.#ask<Schemas['WorkspaceGraph']>(
      '/graph',
      {},
      signal ? { query, signal } : { query },
      workspaceId,
    );
    return graph;
  }
}
