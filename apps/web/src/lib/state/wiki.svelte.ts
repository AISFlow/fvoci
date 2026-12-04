/**
 * One open wiki: the wiki itself, its members, its tree of pages (`pageTree`),
 * and the currently open `PageStore`, built on `TreeContainer`.
 */
import { isEmptyDoc } from '../editor/schema.ts';
import type { PagePlace } from '../logic/page-moves.ts';
import type { Container } from '../logic/wire.ts';

import {
  type Change,
  type DeletedItem,
  type ImportPageOptions,
  type PageDraft,
  type Paging,
  type WikiPage,
  type WikiPageDetail,
  type Wikis,
} from './backend.ts';
import { containerOfWorkspace } from './board-parts.ts';
import { PageStore } from './page.svelte.ts';
import { TreeContainer, type ContainerLooks } from './tree-container.svelte.ts';
import { performPageLooks } from './wiki-parts.ts';
import type { Workspace } from './workspace.svelte.ts';
import { take } from './write.ts';

export interface PageLooks {
  title?: string;
  icon?: string;
}

export type WikiLooks = ContainerLooks;

export class WikiStore extends TreeContainer<WikiPage, WikiPageDetail, PageDraft, PageStore> {
  readonly kind = 'wiki' as const;
  readonly wikiId: string;

  pagesReady = $state(false);

  constructor(workspace: Workspace, wikiId: string) {
    super({
      workspace,
      containerId: wikiId,
      joinsByWrite: true,
      changeStep: 'changeWiki',
    });
    this.wikiId = wikiId;
  }

  get wiki(): Container | undefined {
    return this.container;
  }

  set wiki(wiki: Container | undefined) {
    this.container = wiki;
  }

  get pages(): WikiPage[] {
    return this.items;
  }

  set pages(pages: WikiPage[]) {
    this.items = pages;
  }

  get openPage(): PageStore | undefined {
    return this.openItem;
  }

  set openPage(page: PageStore | undefined) {
    this.openItem = page;
  }

  get speculativePageId(): string | undefined {
    return this.speculativeItemId;
  }

  set speculativePageId(pageId: string | undefined) {
    this.speculativeItemId = pageId;
  }

  get #wikis(): Wikis {
    const wikis = this.workspace.backend.wiki;
    if (!wikis) throw new Error('this backend has no wikis');
    return wikis;
  }

  page(pageId: string | undefined): WikiPage | undefined {
    return this.findItem(pageId);
  }

  takeWiki(wiki: Container): void {
    this.takeContainer(wiki);
  }

  protected override sendCreateItem(draft: PageDraft): Promise<WikiPageDetail> {
    return this.writeJoined(() => this.#wikis.createPage(this.wikiId, draft));
  }

  protected override async itemHasBody(pageId: string): Promise<boolean> {
    const { body } = await this.#wikis.page(this.wikiId, pageId);
    return body !== null && !isEmptyDoc(body);
  }

  protected override sendDeleteItem(pageId: string): Promise<void> {
    return this.writeJoined(() => this.#wikis.deletePage(this.wikiId, pageId));
  }

  protected override sendRestoreItem(pageId: string): Promise<WikiPageDetail> {
    return this.writeJoined(() => this.#wikis.restorePage(this.wikiId, pageId));
  }

  protected override sendMoveItem(pageId: string, to: PagePlace): Promise<WikiPageDetail> {
    return this.writeJoined(() => this.#wikis.movePage(this.wikiId, pageId, to));
  }

  protected override sendDuplicateItem(pageId: string, title: string): Promise<WikiPageDetail> {
    return this.writeJoined(() => this.#wikis.duplicatePage(this.wikiId, pageId, title));
  }

  protected override rereadContainer(): void {
    void this.#refresh();
  }

  async load(options: { pageId?: string; speculative?: boolean } = {}): Promise<void> {
    this.status = 'loading';
    this.missing = false;
    this.pagesReady = false;
    const reading = this.nextReading();
    const before = this.pages.map((page) => page.id);
    const membersTold = this.people.told;
    const mark = this.writes.forgettings;
    const initialPageId = options.pageId;
    const speculative = Boolean(initialPageId && options.speculative);
    try {
      this.beginWatch((change) => {
        this.#apply(change);
      });
      const backend = this.workspace.backend;
      const wikiRead = containerOfWorkspace(backend, this.wikiId, this.workspace.info?.id, 'wiki');
      const membersRead = backend.members(this.wikiId);
      const permSeq = this.permGate.nextSeq();
      const permissionsRead = backend.myPermissions(this.wikiId);
      const pagesRead = this.#wikis.pages(this.wikiId);
      pagesRead.catch(() => undefined);
      if (initialPageId) this.showPage(initialPageId, speculative);
      else this.speculativePageId = undefined;

      const [wiki, members, permissions] = await Promise.all([
        wikiRead,
        membersRead,
        permissionsRead,
      ]);
      if (this.isClosed() || reading !== this.currentReading()) return;
      this.applyLoadedContainer(wiki, members, permissions, membersTold, permSeq);
      const earlyPending = this.permGate.pendingAfter(permSeq);
      if (earlyPending) {
        await earlyPending;
        if (this.isClosed() || reading !== this.currentReading()) return;
      }
      if (initialPageId && (wiki.visibility === 'open' || this.role !== '')) this.status = 'ready';

      const pages = await pagesRead;
      if (this.isClosed() || reading !== this.currentReading()) return;
      const latePending = this.permGate.pendingAfter(permSeq);
      if (latePending) {
        await latePending;
        if (this.isClosed() || reading !== this.currentReading()) return;
      }
      this.applyLoadedItems(pages, before, mark);
      this.pagesReady = true;
      this.status = 'ready';
      const remembered = this.workspace.rememberedWikiPage(this.wikiId);
      if (remembered && !this.page(remembered)) {
        this.workspace.forgetWikiPage(this.wikiId, remembered);
      }
      if (this.speculativePageId && !this.page(this.speculativePageId)) {
        this.speculativeFailed(this.speculativePageId);
      } else if (this.openPage?.status === 'ready' && !this.page(this.openPage.pageId)) {
        this.openPage.gone('others', this.openPage.meta?.title ?? '');
      }
    } catch (error) {
      this.handleLoadFailure(error, reading);
    }
  }

  speculativeFailed(pageId: string): void {
    this.workspace.forgetWikiPage(this.wikiId, pageId);
    this.clearSpeculativeItem(pageId);
  }

  join(): Promise<boolean> {
    return this.joinContainer(() => this.load());
  }

  showPage(pageId: string | undefined, speculative = false): PageStore | undefined {
    return this.showItem(
      pageId,
      speculative,
      (id, spec) => new PageStore(this, id, { speculative: spec }),
    );
  }

  // ------------------------------------------------------------ changes

  #apply(change: Change): void {
    if (
      this.applyCommonChange(change, {
        reload: () => void this.load(),
        evictOpenOnRemoval: true,
      })
    ) {
      return;
    }
    switch (change.kind) {
      case 'pages':
        for (const page of change.pages) this.receivePage(page);
        break;
      case 'blocksDeleted': {
        this.writes.forget(change.blockIds, 'others');
        const remembered = this.workspace.rememberedWikiPage(this.wikiId);
        if (
          remembered &&
          (change.blockIds.includes(remembered) || (this.pagesReady && !this.page(remembered)))
        ) {
          this.workspace.forgetWikiPage(this.wikiId, remembered);
        }
        this.openPage?.comments.forget(change.blockIds);
        break;
      }
      default:
        break;
    }
  }

  receivePage(page: WikiPage): void {
    if (this.writes.receive(page)) this.takeItem(page);
  }

  protected override takeItem(page: WikiPage): void {
    if (page.wikiId !== this.wikiId || !this.writes.admits(page)) return;
    this.pages = take(this.pages, page);
    const shown = this.openPage;
    if (shown?.pageId !== page.id) return;
    if (shown.missing) void shown.load();
    else shown.pageChanged(page);
  }

  async #refresh(): Promise<void> {
    if (this.status !== 'ready' || !this.pagesReady || this.isClosed()) return;
    const reading = this.nextReading();
    const before = this.pages.map((page) => page.id);
    const mark = this.writes.forgettings;
    const membersTold = this.people.told;
    const permSeq = this.permGate.nextSeq();
    try {
      const [wiki, pages, members, permissions] = await Promise.all([
        this.workspace.backend.container(this.wikiId),
        this.#wikis.pages(this.wikiId),
        this.workspace.backend.members(this.wikiId),
        this.workspace.backend.myPermissions(this.wikiId),
      ]);
      if (this.isClosed() || reading !== this.currentReading()) return;
      this.permGate.take(permissions, permSeq);
      const pendingPermissions = this.permGate.pendingAfter(permSeq);
      if (pendingPermissions) {
        await pendingPermissions;
        if (this.isClosed() || reading !== this.currentReading()) return;
      }
      this.takeWiki(wiki);
      if (membersTold === this.people.told) this.members = members;
      this.applyRefreshedItems(pages, before, mark);
    } catch (error) {
      this.handleRefreshFailure(error, reading, () => void this.load());
    }
  }

  // ------------------------------------------------------------- writes

  createPage(draft: PageDraft): Promise<WikiPageDetail | undefined> {
    return this.writes.create(draft, 'createPage');
  }

  /**
   * Imports a `.hwp`, `.hwpx`, or `.docx` document as a new editable page in
   * this wiki. Rejects with `BackendError` so the import dialog can show
   * specific 422/413/400 explanations inline.
   */
  async importDocumentPage(file: File, options?: ImportPageOptions): Promise<WikiPageDetail> {
    const made = await this.writeJoined(() =>
      this.#wikis.importDocumentPage(this.wikiId, file, options),
    );
    this.takeItem(made);
    return made;
  }

  movePage(pageId: string, to: PagePlace): Promise<boolean> {
    return this.moveItem(pageId, to, 'movePage');
  }

  duplicatePage(pageId: string, title: string): Promise<WikiPageDetail | undefined> {
    return this.writes.duplicate(pageId, title, 'duplicatePage');
  }

  async deletePage(pageId: string): Promise<boolean> {
    const done = await this.writes.remove(pageId, 'deletePage');
    const remembered = this.workspace.rememberedWikiPage(this.wikiId);
    if (done && remembered && !this.page(remembered)) {
      this.workspace.forgetWikiPage(this.wikiId, remembered);
    }
    return done;
  }

  async deletedPages(paging?: Paging): Promise<DeletedItem[]> {
    await this.writes.deletionsAnswered();
    return this.#wikis.deletedPages(this.wikiId, paging);
  }

  restorePage(pageId: string): Promise<void> {
    return this.writes.restore(pageId);
  }

  changePage(pageId: string, looks: PageLooks): Promise<void> {
    return performPageLooks(this, this.#wikis, pageId, looks);
  }

  changeWiki(
    looks: WikiLooks,
    step: 'changeWiki' | 'changeVisibility' | 'changeMinimumRole' = 'changeWiki',
  ): Promise<void> {
    return this.changeContainer(looks, step);
  }
}
