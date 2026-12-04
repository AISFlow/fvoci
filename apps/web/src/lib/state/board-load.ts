/** Reads a board's content and learns the names it carries beyond current membership. */
import type { BoardView, Container, ContainerMember } from '../logic/wire.ts';

import {
  BackendError,
  isBackendError,
  READ_ONLY_PERMISSIONS,
  type Backend,
  type BoardSnapshot,
  type CardSummary,
  type ContainerPermissions,
  type User,
} from './backend.ts';
import { assignedIds, authorIds, memberId } from './user-names.ts';
import { containerOfWorkspace } from './board-parts.ts';
import { listOpened } from './join-on-write.ts';
import type { LoadStatus, Workspace } from './workspace.svelte.ts';

/** Target state of a `BoardStore` when a load or refresh fails. */
export interface BoardFailureHost {
  readonly workspace: Workspace;
  readonly boardId: string;
  readonly openCard: { readonly missing: boolean } | undefined;
  status: LoadStatus;
  missing: boolean;
  board: Container | undefined;
  views: BoardView[];
  cards: CardSummary[];
  members: ContainerMember[];
  permissions: ContainerPermissions;
  permissionsRole: ContainerMember['role'] | '' | undefined;
  closeCard(): void;
  isClosed(): boolean;
}

/** Joins an open board and reloads it on success; handles 404 by evicting cache and marking missing. */
export async function joinOpenBoard(
  host: BoardFailureHost & { joining: boolean; load(): Promise<void> },
): Promise<boolean> {
  if (host.joining) return false;
  host.joining = true;
  try {
    await host.workspace.backend.joinContainer(host.boardId);
  } catch (error) {
    if (isBackendError(error) && error.status === 404) {
      host.workspace.evictContainer(host.boardId);
      host.missing = true;
    } else host.workspace.report('save', error);
    return false;
  } finally {
    host.joining = false;
  }
  if (host.isClosed()) return false;
  await host.load();
  return host.status === 'ready';
}

/**
 * Handles a failed board load or refresh, clearing sensitive cached state on
 * 403/404. A 403 is explained by reading the board again; what that finds is
 * not taken once another reading was asked.
 */
export async function handleBoardLoadFailure(
  host: BoardFailureHost,
  error: unknown,
): Promise<void> {
  host.status = 'failed';
  if (isBackendError(error) && (error.status === 403 || error.status === 404)) {
    host.workspace.evictContainer(host.boardId);
    if (!host.openCard?.missing) host.closeCard();
    [host.board, host.views, host.cards, host.members, host.permissions, host.permissionsRole] = [
      undefined,
      [],
      [],
      [],
      { ...READ_ONLY_PERMISSIONS },
      undefined,
    ];
    if (error.status === 404) {
      host.missing = true;
      return;
    }
    const explained = await explainBoardRefusal(host.workspace, host.boardId);
    // A reading asked meanwhile, read or under way, says for itself what the board is.
    if (host.isClosed() || !stillFailed(host)) return;
    if (explained.kind === 'missing') {
      host.missing = true;
      return;
    }
  }
  host.workspace.report('load', error);
}

/** Whether the host's reading failed still, asked after a wait in which another may have been asked. */
function stillFailed(host: BoardFailureHost): boolean {
  return host.status === 'failed';
}

/** Handles a failed board refresh: reports 401, evicts on 403/404, and updates active state. */
export async function handleBoardRefreshFailure(
  host: BoardFailureHost,
  error: unknown,
  isCurrent: () => boolean,
): Promise<void> {
  if (isBackendError(error) && error.status === 401) {
    host.workspace.report('load', error);
    return;
  }
  const accessLost = isBackendError(error) && (error.status === 403 || error.status === 404);
  if (accessLost) host.workspace.evictContainer(host.boardId);
  if (!isCurrent()) return;
  if (accessLost) await handleBoardLoadFailure(host, error);
  else host.workspace.report('load', error);
}

/**
 * Reads the board `boardId` of the workspace shown: at once where the backend
 * can (`boardSnapshot`), whose answer brings the names it carries, else read by
 * read. Whom the reading names and the backend did not bring is asked for.
 */
export async function readBoard(workspace: Workspace, boardId: string) {
  const backend = workspace.backend;
  const visit = workspace.info;
  const { board, views, cards, members, permissions, users } = backend.boardSnapshot
    ? await backend.boardSnapshot(boardId)
    : await readOneByOne(backend, boardId, visit?.id);
  ofWorkspace(board, visit?.id);
  if (workspace.info === visit) {
    seedUsers(workspace, users);
    const memberIds = members.map(memberId);
    const named = [...authorIds(cards), ...assignedIds(cards, board.cardProperties)];
    void workspace.learnUsers([board.createdBy, ...named, ...memberIds], { members: memberIds });
    listOpened(workspace, board);
  }
  return [board, views, cards, members, permissions] as const;
}

/** The five reads of a board, together: what a backend without `boardSnapshot` reads it by. */
async function readOneByOne(
  backend: Backend,
  boardId: string,
  workspaceId: string | undefined,
): Promise<BoardSnapshot> {
  const [board, views, cards, members, permissions] = await Promise.all([
    containerOfWorkspace(backend, boardId, workspaceId),
    backend.views(boardId),
    backend.cards(boardId),
    backend.members(boardId),
    backend.myPermissions(boardId),
  ]);
  return { board, views, cards, members, permissions, users: [] };
}

/**
 * Checks that `board` is a board of the workspace `workspaceId`, as
 * `containerOfWorkspace` does: one of another workspace or kind is not found
 * there (404), and nor is a template the server ships with.
 */
function ofWorkspace(board: Container, workspaceId: string | undefined): void {
  if (board.workspaceId !== workspaceId) {
    throw new BackendError(404, { detail: 'the board is of another workspace' });
  }
  if (board.kind !== 'board') throw new BackendError(404, { detail: 'the board is no board' });
}

/**
 * Keeps the people a board was read with whom the visit does not know yet, as
 * a lookup of their names keeps them: one known is left as it is.
 */
function seedUsers(workspace: Workspace, users: readonly User[]): void {
  const added = users.filter((user) => !workspace.user(user.id));
  if (added.length > 0) workspace.users = [...workspace.users, ...added];
}

/**
 * Classifies a 403 refusal on a board: an open non-template board of the
 * workspace may be joined (`joinable`), a 404 or board of another workspace is
 * `missing`, and anything else is an unexplained refusal (`forbidden`).
 */
export async function explainBoardRefusal(
  workspace: Workspace,
  boardId: string,
): Promise<{ kind: 'joinable'; board: Container } | { kind: 'missing' } | { kind: 'forbidden' }> {
  try {
    const board = await containerOfWorkspace(workspace.backend, boardId, workspace.info?.id);
    if (board.visibility !== 'open' || board.isTemplate) return { kind: 'forbidden' };
    return { kind: 'joinable', board };
  } catch (error) {
    return isBackendError(error) && error.status === 404
      ? { kind: 'missing' }
      : { kind: 'forbidden' };
  }
}
