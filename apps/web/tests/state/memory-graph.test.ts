/**
 * The knowledge graph of the backend in memory (state/memory/graph.ts), as the
 * server answers it: what the reader reads, linked as bodies and card
 * relations link it; nothing of a board the reader is not on, whatever links
 * to it; centred, a board a body there shows a view of; and no graph of the
 * reader's own space.
 */
import { describe, expect, it } from 'vitest';

import type { DocNode } from '$lib/editor/schema.ts';
import { createBoardView } from '$lib/logic/wire.ts';
import { isBackendError } from '$lib/state/backend.ts';
import { ownSpaceOf } from '$lib/state/memory/spaces.ts';

import { setup } from './support.ts';

const naming = (...ids: string[]): DocNode => ({
  type: 'doc',
  content: [
    { type: 'paragraph', content: ids.map((id) => ({ type: 'reference', attrs: { id } })) },
  ],
});

async function status(promise: Promise<unknown>): Promise<number> {
  try {
    await promise;
  } catch (error) {
    if (isBackendError(error)) return error.status;
    throw error;
  }
  return 200;
}

function world() {
  const made = setup();
  const cards = [...made.world.blocks.values()].filter((block) => block.type === 'card');
  const [alpha, beta] = ['Alpha', 'Beta'].map((title) =>
    cards.find((card) => card.title === title),
  );
  if (!alpha || !beta) throw new Error('the seed has no such cards');
  const boardId = alpha.containerId;
  const write = async (cardId: string, body: DocNode): Promise<void> => {
    const now = await made.backend.card(boardId, cardId);
    await made.backend.writeCardBody(boardId, cardId, { body, readAt: now.updatedAt });
  };
  return { ...made, workspaceId: made.world.workspace.id, boardId, alpha, beta, write };
}

describe('the knowledge graph, in memory', () => {
  it('shows the board and its cards, and a body that names a card as an edge', async () => {
    const { backend, workspaceId, boardId, alpha, beta, write } = world();
    await write(alpha.id, naming(beta.id, alpha.id));
    const graph = await backend.graph.read(workspaceId, {});
    const ids = graph.nodes.map((node) => node.id);
    expect(ids).toEqual(expect.arrayContaining([boardId, alpha.id, beta.id]));
    expect(graph.edges).toContainEqual({
      sourceId: alpha.id,
      targetId: beta.id,
      kind: 'body_link',
    });
    expect(graph.edges.some((edge) => edge.sourceId === edge.targetId)).toBe(false);
    expect(graph.nodes.find((node) => node.id === beta.id)?.degree).toBe(1);
    expect(graph.nodes.every((node) => node.containerKind !== ('diary' as string))).toBe(true);
  });

  it('tells a reader taken off the board nothing of it, and refuses it as a center', async () => {
    const { backend, other, workspaceId, boardId, alpha, beta, write } = world();
    await write(alpha.id, naming(beta.id));
    await backend.removeMember(boardId, other.userId);
    const graph = await other.graph.read(workspaceId, {});
    const told = JSON.stringify(graph);
    for (const hidden of [boardId, alpha.id, beta.id, 'Alpha', 'Beta']) {
      expect(told).not.toContain(hidden);
    }
    expect(await status(other.graph.read(workspaceId, { containerId: boardId }))).toBe(404);
  });

  it('centred, takes in a board a body there shows a view of, and no other container', async () => {
    const { backend, workspaceId, boardId, alpha, write } = world();
    const { board: shown, view } = await backend.createBoard(
      workspaceId,
      { title: 'Shown' },
      { title: 'Plan', fields: createBoardView().fields },
    );
    const { board: unrelated } = await backend.createBoard(
      workspaceId,
      { title: 'Unrelated' },
      { title: 'Board', fields: createBoardView().fields },
    );
    await write(alpha.id, {
      type: 'doc',
      content: [{ type: 'boardView', attrs: { viewId: view.id } }],
    });
    const graph = await backend.graph.read(workspaceId, { containerId: boardId });
    const ids = graph.nodes.map((node) => node.id);
    expect(ids).toEqual(expect.arrayContaining([boardId, alpha.id, shown.id]));
    expect(ids).not.toContain(unrelated.id);
    expect(graph.edges).toContainEqual({
      sourceId: alpha.id,
      targetId: shown.id,
      kind: 'body_link',
    });

    const cut = await backend.graph.read(workspaceId, { containerId: boardId, limit: 2 });
    expect(cut.nodes.map((node) => node.id)).toEqual(expect.arrayContaining([boardId, alpha.id]));
    expect(cut.nodes).toHaveLength(2);
    expect(cut.truncated).toBe(true);
  });

  it('cuts the graph at the limit and says so', async () => {
    const { backend, workspaceId } = world();
    const graph = await backend.graph.read(workspaceId, { limit: 1 });
    expect(graph.nodes).toHaveLength(1);
    expect(graph.truncated).toBe(true);
  });

  it("has no graph of the reader's own space", async () => {
    const { backend, world: memory } = world();
    const own = ownSpaceOf(memory, backend.userId).id;
    expect(await status(backend.graph.read(own, {}))).toBe(404);
  });
});
