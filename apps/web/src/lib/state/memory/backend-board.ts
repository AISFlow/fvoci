/**
 * Call gate (`latency`, `failNext`) and board-content operations (views, cards,
 * comments, attachments, and deleted cards) for `MemoryBackend`
 * (`state/memory/backend.ts`).
 */
import type { CardPreview } from '../../editor/card-preview.ts';
import type { DocNode } from '../../editor/schema.ts';
import type { BlockPatch, BoardView } from '../../logic/wire.ts';
import {
  BackendError,
  type Attachment,
  type Backend,
  type BoardViewWriteResult,
  type BodyWrite,
  type CardDetail,
  type CardDraft,
  type CardMovesInput,
  type CardMovesOutput,
  type CardRevertInput,
  type CardRevertOutput,
  type CardPatch,
  type CardPropertiesPatch,
  type CardSummary,
  type CardTelling,
  type Comment,
  type CommentVersion,
  type DeletedItem,
  type Paging,
  type UploadedFile,
  type ViewDraft,
} from '../backend.ts';
import type { WithReactions } from '../reaction-types.ts';
import { BlockTurns } from '../write.ts';

import * as blockOps from './block-ops.ts';
import * as boardAuth from './board-authority.ts';
import { batchPatchMemoryCards } from './card-batch.ts';
import { moveMemoryViewCards, revertMemoryCards } from './card-moves.ts';
import { pause } from './pause.ts';
import * as spaces from './spaces.ts';
import { deletedCardsOf } from './trash.ts';
import type { World } from './world.ts';

export type MemoryMethodName = keyof Backend | 'writeCardBody';

export class MemoryBoardBackend {
  readonly world: World;
  readonly userId: string;
  latency = 0;
  readonly #failures = new Map<MemoryMethodName, BackendError>();
  readonly #viewTurns = new BlockTurns();

  constructor(world: World, userId: string) {
    this.world = world;
    this.userId = userId;
  }

  failNext(method: MemoryMethodName, error: BackendError): void {
    this.#failures.set(method, error);
  }

  protected async gateWorkspace(method: MemoryMethodName, workspaceId: string): Promise<void> {
    await this.gate(method);
    spaces.checkWorkspace(this.world, this.userId, workspaceId);
  }

  protected async gate(method: MemoryMethodName, signal?: AbortSignal): Promise<void> {
    await pause(this.latency);
    if (signal?.aborted) throw new BackendError(0, { detail: 'the call was given up' });
    const failure = this.#failures.get(method);
    if (failure && this.#failures.delete(method)) throw failure;
  }

  async views(boardId: string): Promise<BoardView[]> {
    await this.gate('views');
    return blockOps.listMemoryViews(this, boardId);
  }
  async createView(boardId: string, draft: ViewDraft): Promise<BoardView> {
    await this.gate('createView');
    return blockOps.createMemoryView(this, boardId, draft);
  }
  async writeView(boardId: string, draft: ViewDraft): Promise<BoardViewWriteResult> {
    await this.gate('writeView');
    return boardAuth.writeMemoryView(this, boardId, draft);
  }
  async moveView(b: string, v: string, after: string | null): Promise<BoardViewWriteResult> {
    await this.gate('moveView');
    return boardAuth.moveMemoryView(this, b, v, after);
  }
  async duplicateView(
    b: string,
    v: string,
    title?: string,
    after?: string | null,
  ): Promise<BoardViewWriteResult> {
    await this.gate('duplicateView');
    return boardAuth.duplicateMemoryView(this, b, v, title, after);
  }
  patchView(boardId: string, viewId: string, patch: BlockPatch): Promise<BoardView> {
    return this.#viewTurns.patchView(viewId, patch, async (sent) => {
      await this.gate('patchView');
      return blockOps.patchMemoryView(this, boardId, viewId, sent);
    });
  }
  async deleteView(boardId: string, viewId: string): Promise<void> {
    await this.gate('deleteView');
    boardAuth.deleteMemoryBlockOf(this, boardId, viewId, 'view');
  }
  async restoreView(boardId: string, viewId: string): Promise<void> {
    await this.gate('restoreView');
    boardAuth.restoreMemoryBlockOf(this, boardId, viewId, 'view');
  }

  async cards(boardId: string): Promise<CardSummary[]> {
    await this.gate('cards');
    return blockOps.listMemoryCards(this, boardId);
  }
  async cardPreviews(boardId: string): Promise<Map<string, CardPreview>> {
    await this.gate('cardPreviews');
    return blockOps.listMemoryCardPreviews(this, boardId);
  }
  async card(boardId: string, cardId: string): Promise<WithReactions<CardDetail>> {
    await this.gate('card');
    return blockOps.readMemoryCard(this, boardId, cardId);
  }
  async createCard(boardId: string, draft: CardDraft): Promise<CardSummary> {
    await this.gate('createCard');
    return blockOps.createMemoryCard(this, boardId, draft);
  }
  async duplicateCard(boardId: string, cardId: string, asTemplate?: boolean): Promise<CardSummary> {
    await this.gate('duplicateCard');
    return boardAuth.duplicateMemoryCard(this, boardId, cardId, asTemplate);
  }
  async moveViewCards(b: string, v: string, move: CardMovesInput): Promise<CardMovesOutput> {
    await this.gate('moveViewCards');
    return moveMemoryViewCards(this, b, v, move);
  }
  async revertCards(b: string, cards: readonly CardRevertInput[]): Promise<CardRevertOutput> {
    await this.gate('revertCards');
    return revertMemoryCards(this, b, cards);
  }
  async batchPatchCards(b: string, ids: readonly string[], p: CardPropertiesPatch) {
    await this.gate('batchPatchCards');
    return batchPatchMemoryCards(this, b, ids, p);
  }
  async batchDeleteCards(boardId: string, cardIds: readonly string[]): Promise<void> {
    await this.gate('batchDeleteCards');
    boardAuth.batchDeleteMemoryCards(this, boardId, cardIds);
  }
  async batchRestoreCards(boardId: string, cardIds: readonly string[]): Promise<CardSummary[]> {
    await this.gate('batchRestoreCards');
    return boardAuth.batchRestoreMemoryCards(this, boardId, cardIds);
  }
  async patchCard(b: string, c: string, patch: CardPatch, _t?: CardTelling): Promise<CardSummary> {
    await this.gate('patchCard');
    return blockOps.patchMemoryCard(this, b, c, patch);
  }
  async writeCardBody(boardId: string, cardId: string, write: BodyWrite): Promise<CardDetail> {
    await this.gate('writeCardBody');
    return blockOps.writeMemoryCardBody(this, boardId, cardId, write);
  }
  async deletedCards(boardId: string, paging?: Paging): Promise<DeletedItem[]> {
    await this.gate('deletedCards');
    return deletedCardsOf(this.world, this.userId, boardId, paging);
  }

  async comments(boardId: string, cardId: string): Promise<WithReactions<Comment>[]> {
    await this.gate('comments');
    return blockOps.listMemoryComments(this, boardId, cardId);
  }
  async createComment(boardId: string, cardId: string, body: DocNode): Promise<Comment> {
    await this.gate('createComment');
    return blockOps.createMemoryComment(this, boardId, cardId, body);
  }
  async patchComment(b: string, c: string, write: BodyWrite, _cardId: string): Promise<Comment> {
    await this.gate('patchComment');
    return blockOps.patchMemoryComment(this, b, c, write);
  }
  async deleteComment(b: string, cardId: string, c: string): Promise<void> {
    await this.gate('deleteComment');
    boardAuth.deleteMemoryComment(this, b, cardId, c);
  }
  async restoreComment(b: string, cardId: string, c: string): Promise<Comment> {
    await this.gate('restoreComment');
    return boardAuth.restoreMemoryComment(this, b, cardId, c);
  }
  async commentVersions(b: string, c: string, _cardId: string): Promise<CommentVersion[]> {
    await this.gate('commentVersions');
    return boardAuth.memoryCommentVersions(this, b, c);
  }

  async attachments(boardId: string, cardId: string): Promise<Attachment[]> {
    await this.gate('attachments');
    return blockOps.listMemoryAttachments(this, boardId, cardId);
  }
  async createAttachment(b: string, c: string, file: UploadedFile): Promise<Attachment> {
    await this.gate('createAttachment');
    return blockOps.createMemoryAttachment(this, b, c, file);
  }
  async deleteAttachment(b: string, c: string, attachmentId: string): Promise<void> {
    await this.gate('deleteAttachment');
    boardAuth.deleteMemoryBlockOf(this, b, attachmentId, 'attachment', c);
  }
  async restoreAttachment(b: string, c: string, attachmentId: string): Promise<void> {
    await this.gate('restoreAttachment');
    boardAuth.restoreMemoryBlockOf(this, b, attachmentId, 'attachment', c);
  }
}
