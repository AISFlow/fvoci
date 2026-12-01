/**
 * One open page of a wiki: its body, edited together in its room, and its
 * comment thread (`CommentThreadStore`), built on `OpenTreeItem`.
 */
import type { UploadedFile, WikiPage, WikiPageDetail, Wikis } from './backend.ts';
import type { CommentThreadApi } from './comment-thread.svelte.ts';
import { OpenTreeItem } from './open-tree-item.svelte.ts';
import type { WithReactions } from './reaction-types.ts';
import type { TransferOptions } from './transfers.svelte.ts';
import type { WikiStore } from './wiki.svelte.ts';

function wikisOf(wiki: WikiStore): Wikis {
  const wikis = wiki.workspace.backend.wiki;
  if (!wikis) throw new Error('this backend has no wikis');
  return wikis;
}

function pageCommentApi(wiki: WikiStore, pageId: string): CommentThreadApi {
  const wikiId = wiki.wikiId;
  return {
    list: () => wikisOf(wiki).comments(wikiId, pageId),
    create: (body) => wiki.writeJoined(() => wikisOf(wiki).createComment(wikiId, pageId, body)),
    patch: (commentId, write) =>
      wiki.writeJoined(() => wikisOf(wiki).patchComment(wikiId, pageId, commentId, write)),
    remove: (commentId) =>
      wiki.writeJoined(() => wikisOf(wiki).deleteComment(wikiId, pageId, commentId)),
    restore: (commentId) =>
      wiki.writeJoined(() => wikisOf(wiki).restoreComment(wikiId, pageId, commentId)),
    versions: (commentId) => wikisOf(wiki).commentVersions(wikiId, pageId, commentId),
  };
}

export class PageStore extends OpenTreeItem<WikiPage, WikiPageDetail> {
  readonly wiki: WikiStore;
  readonly pageId: string;

  meta = $state.raw<WikiPage | undefined>(undefined);

  constructor(wiki: WikiStore, pageId: string, options: { speculative?: boolean } = {}) {
    super({
      workspace: wiki.workspace,
      containerId: wiki.wikiId,
      itemId: pageId,
      speculative: options.speculative,
      commentHost: {
        joined: (write) => wiki.writeJoined(write),
        role: () => wiki.role,
        permissions: () => wiki.shownPermissions,
        joinable: () => wiki.joinable,
        api: pageCommentApi(wiki, pageId),
      },
    });
    this.wiki = wiki;
    this.pageId = pageId;
  }

  protected override itemTitle(): string {
    return this.meta?.title ?? '';
  }

  protected override readItem(): Promise<WithReactions<WikiPageDetail>> {
    const wikis = this.wiki.workspace.backend.wiki;
    if (!wikis) return Promise.reject(new Error('this backend has no wikis'));
    return wikis.page(this.wiki.wikiId, this.pageId);
  }

  protected override isStillSpeculative(): boolean {
    return this.wiki.speculativePageId === this.pageId;
  }

  protected override onSpeculativeFailed(): void {
    this.wiki.speculativeFailed(this.pageId);
  }

  protected override onApplyDetail(detail: WikiPageDetail): void {
    this.meta = {
      id: detail.id,
      wikiId: detail.wikiId,
      parentId: detail.parentId,
      title: detail.title,
      icon: detail.icon,
      order: detail.order,
      createdAt: detail.createdAt,
      updatedAt: detail.updatedAt,
    };
  }

  protected override onNodeChanged(page: WikiPage): void {
    if (!this.meta || page.updatedAt >= this.meta.updatedAt) this.meta = page;
  }

  protected override onRemembered(): void {
    this.wiki.workspace.rememberWikiPage(this.wiki.wikiId, this.pageId);
  }

  protected override onForgetRemembered(): void {
    this.wiki.workspace.forgetWikiPage(this.wiki.wikiId, this.pageId);
  }

  protected override sendUpload(file: File, options: TransferOptions): Promise<UploadedFile> {
    return this.wiki.writeJoined(() =>
      this.wiki.workspace.backend.upload(this.wiki.wikiId, file, options),
    );
  }

  /** Applies an authoritative restored `WikiPageDetail` immediately (W1.4). */
  applyRestored(detail: WikiPageDetail): void {
    if (this.isClosed) return;
    this.applyDetail(detail);
    this.wiki.receivePage(this.meta ?? detail);
  }

  pageChanged(page: WikiPage): void {
    this.itemChanged(page);
  }
}
