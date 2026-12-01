/**
 * Shared reactive state and lifecycle for an open item in a tree-structured
 * container (`PageStore` in a wiki, `UnitStore` in a course): fetches and
 * refreshes the document body alongside its `CommentThreadStore`, coordinates
 * the collaborative Yjs room (`CollaborativeBodyState`) and inline uploads
 * (`BodyUploads`), and clears broken speculative items on 403/404 or initial
 * load failure.
 */
import { sameDocNode } from '../editor/same-doc.ts';
import type { DocNode } from '../editor/schema.ts';

import { isBackendError, type BodyDocState, type UploadedFile } from './backend.ts';
import { BodyUploads } from './body-uploads.svelte.ts';
import { CollaborativeBodyState } from './collab-body.svelte.ts';
import { CommentThreadStore, type CommentThreadHost } from './comment-thread.svelte.ts';
import type { OpenHierarchyNode } from './hierarchy-writes.ts';
import type { WithReactions } from './reaction-types.ts';
import type { TransferOptions } from './transfers.svelte.ts';
import { mentionedIn } from './user-names.ts';
import type { LoadStatus, Workspace } from './workspace.svelte.ts';

export interface OpenTreeItemInit {
  readonly workspace: Workspace;
  readonly containerId: string;
  readonly itemId: string;
  readonly speculative?: boolean | undefined;
  readonly commentHost: Omit<
    CommentThreadHost,
    'workspace' | 'parentId' | 'containerId' | 'isSpeculative' | 'onCommented'
  >;
}

export abstract class OpenTreeItem<
  TNode extends { readonly id: string; readonly updatedAt: number },
  TDetail extends {
    readonly id: string;
    readonly updatedAt: number;
    readonly body: DocNode | null;
  },
> implements OpenHierarchyNode {
  readonly id: string;

  status = $state<LoadStatus>('idle');
  missing = $state(false);
  removed = $state.raw<{ by: 'others' | 'reader'; title: string } | undefined>(undefined);
  body = $state.raw<DocNode | null>(null);

  readonly #workspace: Workspace;
  readonly #containerId: string;
  #readAt = 0;
  #closed = false;
  #speculative: boolean;
  #news: TNode | undefined;
  #readings = 0;
  #shown = false;

  readonly comments: CommentThreadStore;
  readonly #collab: CollaborativeBodyState;
  readonly #bodyUploads: BodyUploads;

  constructor(init: OpenTreeItemInit) {
    this.id = init.itemId;
    this.#workspace = init.workspace;
    this.#containerId = init.containerId;
    this.#speculative = Boolean(init.speculative);
    this.#bodyUploads = new BodyUploads(() => this.#workspace);
    this.#collab = new CollaborativeBodyState({
      workspace: init.workspace,
      probeStillThere: () => this.readItem(),
      onGone: () => {
        this.gone();
      },
      onDocReleased: () => {
        this.#catchUp();
      },
    });
    this.comments = new CommentThreadStore({
      ...init.commentHost,
      workspace: init.workspace,
      parentId: init.itemId,
      containerId: init.containerId,
      isSpeculative: () => this.#speculative,
      onCommented: () => {
        this.onCommented?.();
      },
    });
  }

  protected abstract readItem(): Promise<WithReactions<TDetail>>;
  protected abstract isStillSpeculative(): boolean;
  protected abstract onSpeculativeFailed(): void;
  protected abstract sendUpload(file: File, options: TransferOptions): Promise<UploadedFile>;

  protected isNonBodyItem(_detail: TDetail): boolean {
    return false;
  }

  protected onApplyDetail?(detail: TDetail): void;
  protected onNodeChanged?(node: TNode): void;
  protected onRemembered?(): void;
  protected onForgetRemembered?(): void;
  protected onCommented?(): void;
  protected itemTitle?(): string;

  protected extraRead(): Promise<void> | undefined {
    return undefined;
  }

  get fallbackTitle(): string {
    return this.itemTitle?.() ?? '';
  }

  get room(): BodyDocState | undefined {
    return this.#collab.room;
  }

  get lost(): readonly string[] {
    return this.#collab.lost;
  }

  protected get isClosed(): boolean {
    return this.#closed;
  }

  async load(): Promise<void> {
    this.status = 'loading';
    await Promise.all([this.#readBody(), this.comments.read(), this.extraRead()]);
  }

  async refresh(): Promise<void> {
    if (this.status !== 'ready') return;
    await Promise.all([
      this.#busy() ? undefined : this.#rereadBody(),
      this.comments.reread(),
      this.extraRead(),
    ]);
  }

  protected applyDetail(detail: TDetail): void {
    this.#readAt = detail.updatedAt;
    this.onApplyDetail?.(detail);
    if (!sameDocNode(detail.body, this.body)) this.body = detail.body;
    void this.#workspace.learnUsers(mentionedIn(detail.body));
  }

  /** The first reading of the body: a failure is told (unless speculative). */
  #readBody(): Promise<void> {
    return this.#fetchBody('first');
  }

  /** The body read again when it changed: a failure waits for the next change. */
  #rereadBody(): Promise<void> {
    return this.#fetchBody('again');
  }

  async #fetchBody(kind: 'first' | 'retry' | 'again'): Promise<void> {
    const initial = kind !== 'again';
    this.#readings += 1;
    const reading = this.#readings;
    const mark = this.comments.reactionsMark();
    try {
      const { reactions, ...rest } = await this.readItem();
      const detail = rest as unknown as TDetail;
      if (this.#closed || reading !== this.#readings) return;
      if (this.isNonBodyItem(detail)) {
        if (this.#isSpeculative()) this.onSpeculativeFailed();
        else this.gone();
        return;
      }
      // A reaction changes nothing of the item: they are taken whatever its `updatedAt`.
      this.comments.takeReactions(reactions, mark);
      if (!initial && detail.updatedAt <= this.#readAt) return;
      this.applyDetail(detail);
      [this.status, this.missing] = ['ready', false];
      this.#shown = true;
      this.#speculative = false;
      this.onRemembered?.();
      this.#catchUp();
    } catch (error) {
      if (this.#closed || reading !== this.#readings) return;
      if (isBackendError(error) && error.status === 401) {
        this.#news = undefined;
        this.onForgetRemembered?.();
        if (initial) this.status = 'failed';
        this.#workspace.report('load', error);
      } else if (kind === 'first' && this.#news !== undefined) {
        this.#news = undefined;
        await Promise.all([this.#fetchBody('retry'), this.comments.reread(), this.extraRead()]);
      } else if (isBackendError(error) && (error.status === 404 || error.status === 403)) {
        this.#news = undefined;
        this.onForgetRemembered?.();
        if (this.#isSpeculative()) this.onSpeculativeFailed();
        else this.gone();
      } else if (initial) {
        this.#news = undefined;
        this.status = 'failed';
        if (this.#isSpeculative()) this.onSpeculativeFailed();
        else this.#workspace.report('load', error);
      }
    }
  }

  #isSpeculative(): boolean {
    return this.#speculative && this.isStillSpeculative();
  }

  close(): void {
    this.#closed = true;
    this.comments.close();
    this.closeBody();
    this.#bodyUploads.giveUp();
  }

  gone(by?: 'others' | 'reader', title = ''): void {
    if (by && this.#shown && !this.removed) this.removed = { by, title };
    this.#readings += 1;
    this.#news = undefined;
    this.missing = true;
    this.status = 'failed';
    this.closeBody();
  }

  protected itemChanged(node: TNode): void {
    if (node.id !== this.id || this.missing) return;
    this.onNodeChanged?.(node);
    if (node.updatedAt <= this.#readAt) return;
    if (this.#busy() || this.status === 'loading') {
      this.#news = node;
      return;
    }
    void this.#rereadBody();
  }

  #busy(): boolean {
    return this.#closed || this.#collab.hasDoc;
  }

  #catchUp(): void {
    const news = this.#news;
    if (!news || this.#busy() || this.status === 'loading') return;
    this.#news = undefined;
    this.itemChanged(news);
  }

  // --------------------------------------------------------------- body

  openBody(): void {
    if (this.#closed || this.missing) return;
    this.#collab.open(
      this.#workspace.backend,
      this.#workspace.info?.id,
      this.#containerId,
      this.id,
    );
  }

  closeBody(): void {
    this.#collab.close();
  }

  retryBody(): void {
    this.#collab.retry();
  }

  settleBody(): Promise<void> {
    return this.#collab.settle();
  }

  sayLost(why: string): void {
    this.#collab.sayLost(why);
  }

  dismissLost(): void {
    this.#collab.dismissLost();
  }

  uploadFile(file: File): Promise<string> {
    return this.#bodyUploads.run(file, (options) => this.sendUpload(file, options));
  }
}
