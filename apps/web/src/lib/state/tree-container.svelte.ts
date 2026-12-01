/**
 * Shared reactive state and lifecycle for tree-structured containers
 * (`WikiStore` and `CourseStore`): container metadata, members, permissions,
 * optional `JoinOnWrite` (`true` for wikis, `false` for courses so learners
 * enroll explicitly), `HierarchyWriteQueue` reconciliation, live change
 * handling, background resync, and container join/sharing mutations.
 */
import type { PagePlace } from '../logic/page-moves.ts';
import { pageTree } from '../logic/page-tree.ts';
import type { Container, ContainerMember, MemberRole } from '../logic/wire.ts';

import {
  isBackendError,
  READ_ONLY_PERMISSIONS,
  type Change,
  type ContainerPermissions,
  type ContainerRole,
} from './backend.ts';
import { roleOf } from './board-parts.ts';
import { ContainerPresence } from './board-presence.svelte.ts';
import { isCommentBlock } from './changes.ts';
import type { CommentThreadStore } from './comment-thread.svelte.ts';
import {
  HierarchyWriteQueue,
  type HierarchyNode,
  type OpenHierarchyNode,
} from './hierarchy-writes.ts';
import { joinedPermissions, JoinOnWrite, joinsOnWrite, listOpened } from './join-on-write.ts';
import { MemberWrites, type Shareable } from './member-writes.ts';
import { noteMembership } from './memberships.svelte.ts';
import { orderMembers } from './order.ts';
import { PermissionsGate } from './permissions-gate.ts';
import { memberId } from './user-names.ts';
import type { LoadStatus, Workspace } from './workspace.svelte.ts';
import { reread } from './write.ts';

export interface ContainerLooks {
  title?: string;
  description?: string;
  icon?: string;
  visibility?: Container['visibility'];
  minimumRole?: Container['minimumRole'];
}

export interface OpenTreeItemLike extends OpenHierarchyNode {
  readonly status: LoadStatus;
  readonly missing: boolean;
  readonly comments: CommentThreadStore;
  load(): Promise<void>;
  refresh(): Promise<void>;
  close(): void;
  settleBody(): Promise<void>;
}

export interface TreeContainerInit {
  readonly workspace: Workspace;
  readonly containerId: string;
  /** True only for `WikiStore`; `CourseStore` requires explicit enrollment (`WikiJoin` `kind="course"`). */
  readonly joinsByWrite: boolean;
  readonly changeStep: 'changeWiki' | 'changeCourse';
}

export interface CommonChangeOptions {
  reload: () => void;
  /** Whether removing the reader from an open container still evicts its cache (`WikiStore`). */
  readonly evictOpenOnRemoval?: boolean;
  onMembersChanged?: (
    previous: readonly ContainerMember[],
    next: readonly ContainerMember[],
  ) => void;
}

export abstract class TreeContainer<
  TNode extends HierarchyNode,
  TDetail extends TNode,
  TDraft,
  TOpen extends OpenTreeItemLike,
> implements Shareable {
  readonly workspace: Workspace;
  readonly containerId: string;

  status = $state<LoadStatus>('idle');
  missing = $state(false);
  joining = $state(false);
  /** Holds `joinable` across early WS `members` until `joinContainer` hands off to `reload()`. */
  #awaitingJoin = $state(false);
  speculativeItemId = $state<string | undefined>(undefined);
  container = $state.raw<Container | undefined>(undefined);
  protected items = $state.raw<TNode[]>([]);
  #members = $state.raw<ContainerMember[]>([]);
  /** Its members as read; whether the reader is one is told to the sidebar (`noteMembership`). */
  get members(): ContainerMember[] {
    return this.#members;
  }
  set members(members: ContainerMember[]) {
    this.#members = members;
    noteMembership(this.workspace, this.containerId, members);
  }
  permissions = $state.raw<ContainerPermissions>({ ...READ_ONLY_PERMISSIONS });
  protected openItem = $state.raw<TOpen | undefined>(undefined);
  moving = $state(0);

  readonly settling = $derived.by(() => this.moving > 0 || this.workspace.undoBusy);
  readonly tree = $derived(pageTree(this.items));
  readonly orderedMembers = $derived.by(() =>
    orderMembers(
      this.members,
      (userId) => this.workspace.userName(userId) ?? '',
      this.workspace.locale,
    ),
  );
  readonly role = $derived<MemberRole>(
    roleOf(this.members.find((member) => member.userId === this.workspace.me?.id)),
  );
  readonly joinable = $derived(
    this.status === 'ready' &&
      this.container?.visibility === 'open' &&
      (this.role === '' || (this.joining && this.#awaitingJoin)),
  );
  readonly joinsOnWrite = $derived.by(
    () =>
      this.#joinsByWrite &&
      joinsOnWrite(this.joinable && this.role === '', this.workspace, this.container?.minimumRole),
  );
  readonly shownPermissions = $derived.by(() =>
    this.joinsOnWrite
      ? joinedPermissions(this.container?.minimumRole, this.workspace.info?.role === 'admin')
      : this.permissions,
  );
  readonly canEdit = $derived(this.shownPermissions.canEdit);
  readonly canManage = $derived(
    this.shownPermissions.canManageVisibility || this.shownPermissions.canManageRoles,
  );
  readonly canDelete = $derived(this.shownPermissions.canDelete);
  readonly canShare = $derived(this.shownPermissions.canShare);

  readonly presence: ContainerPresence;
  protected readonly writes: HierarchyWriteQueue<TNode, TDetail, TDraft>;
  protected readonly people: MemberWrites;
  protected readonly permGate: PermissionsGate;
  readonly #joinOnWrite: JoinOnWrite | undefined;
  readonly #joinsByWrite: boolean;
  readonly #changeStep: 'changeWiki' | 'changeCourse';

  #stopWatching: (() => void) | undefined;
  #closed = false;
  #readings = 0;

  constructor(init: TreeContainerInit) {
    this.workspace = init.workspace;
    this.containerId = init.containerId;
    this.#joinsByWrite = init.joinsByWrite;
    this.#changeStep = init.changeStep;
    this.presence = new ContainerPresence(init);
    this.people = new MemberWrites(this);
    this.permGate = new PermissionsGate({
      read: () => this.workspace.backend.myPermissions(this.containerId),
      isClosed: () => this.#closed,
      currentReading: () => this.#readings,
      apply: (permissions) => {
        this.permissions = permissions;
      },
    });
    this.#joinOnWrite = init.joinsByWrite
      ? new JoinOnWrite(this, () => this.refreshPermissions())
      : undefined;
    this.writes = new HierarchyWriteQueue({
      workspace: init.workspace,
      nodes: () => this.items,
      setNodes: (items) => {
        this.items = items;
      },
      openNode: () => this.openItem,
      takeNode: (node) => {
        this.takeItem(node);
      },
      reread: () => {
        this.rereadContainer();
      },
      create: (draft) => this.sendCreateItem(draft),
      hasBody: (itemId) => this.itemHasBody(itemId),
      remove: (itemId) => this.sendDeleteItem(itemId),
      restore: (itemId) => this.sendRestoreItem(itemId),
      move: (itemId, to) => this.sendMoveItem(itemId, to),
      duplicate: (itemId, title) => this.sendDuplicateItem(itemId, title),
      patchTitle: (itemId, title) => this.sendPatchItemTitle(itemId, title),
    });
  }

  protected abstract takeItem(node: TNode): void;
  protected abstract rereadContainer(): void;
  protected abstract sendCreateItem(draft: TDraft): Promise<TDetail>;
  protected abstract itemHasBody(itemId: string): Promise<boolean>;
  protected abstract sendDeleteItem(itemId: string): Promise<void>;
  protected abstract sendRestoreItem(itemId: string): Promise<TNode>;
  protected abstract sendMoveItem(itemId: string, to: PagePlace): Promise<TNode>;

  protected sendDuplicateItem(_itemId: string, _title: string): Promise<TDetail> {
    return Promise.reject(new Error('duplicate is not supported'));
  }

  protected sendPatchItemTitle(_itemId: string, _title: string): Promise<TNode> {
    return Promise.reject(new Error('patchTitle is not supported'));
  }

  protected findItem(itemId: string | undefined): TNode | undefined {
    return this.items.find((item) => item.id === itemId);
  }

  isClosed(): boolean {
    return this.#closed;
  }

  protected nextReading(): number {
    this.#readings += 1;
    return this.#readings;
  }

  protected currentReading(): number {
    return this.#readings;
  }

  protected beginWatch(onChange: (change: Change) => void): void {
    this.#stopWatching?.();
    this.#stopWatching = this.workspace.backend.watchContainer(this.containerId, onChange);
  }

  settleBody(): Promise<void> {
    return this.openItem?.settleBody() ?? Promise.resolve();
  }

  close(): void {
    this.#closed = true;
    this.#stopWatching?.();
    this.#stopWatching = undefined;
    this.openItem?.close();
    this.openItem = undefined;
  }

  protected showItem(
    itemId: string | undefined,
    speculative: boolean,
    create: (id: string, speculative: boolean) => TOpen,
  ): TOpen | undefined {
    const open = this.openItem;
    if (open && open.id === itemId && !open.missing) {
      if (!speculative) this.speculativeItemId = undefined;
      return open;
    }
    this.speculativeItemId = speculative ? itemId : undefined;
    this.openItem?.close();
    this.openItem = itemId === undefined ? undefined : create(itemId, speculative);
    void this.openItem?.load();
    return this.openItem;
  }

  protected clearSpeculativeItem(itemId: string): void {
    if (this.speculativeItemId !== itemId) return;
    this.speculativeItemId = undefined;
    if (this.openItem?.id === itemId) {
      this.openItem.close();
      this.openItem = undefined;
    }
  }

  takeContainer(next: Container): void {
    if (!this.container || this.container.updatedAt <= next.updatedAt) this.container = next;
  }

  protected applyLoadedContainer(
    loaded: Container,
    members: ContainerMember[],
    permissions: ContainerPermissions,
    membersTold: number,
    permSeq: number,
  ): void {
    void this.workspace.learnUsers(members.map(memberId), { members: true });
    this.takeContainer(loaded);
    listOpened(this.workspace, loaded);
    this.permGate.take(permissions, permSeq);
    if (membersTold === this.people.told) this.members = members;
  }

  protected applyLoadedItems(
    loaded: readonly TNode[],
    before: readonly string[],
    mark: number,
  ): void {
    const read = this.writes.admitted(loaded, mark);
    this.items = reread(this.items, read, before, (n) => this.writes.receive(n));
    this.writes.remember(this.items);
  }

  protected applyRefreshedItems(
    loaded: readonly TNode[],
    before: readonly string[],
    mark: number,
  ): void {
    const shown = this.openItem;
    const title = (shown && this.findItem(shown.id)?.title) ?? '';
    const read = this.writes.admitted(loaded, mark);
    this.items = reread(this.items, read, before, (item) => this.writes.receive(item));
    this.writes.remember(this.items);
    if (shown && !this.findItem(shown.id)) {
      if (!this.writes.isDeleting(shown.id)) shown.gone('others', title);
    } else if (shown) void shown.refresh();
  }

  protected handleLoadFailure(error: unknown, reading: number): void {
    if (this.#closed || reading !== this.#readings) return;
    this.speculativeItemId = undefined;
    this.openItem?.close();
    this.openItem = undefined;
    if (isBackendError(error) && (error.status === 403 || error.status === 404)) {
      this.workspace.evictContainer(this.containerId);
      this.missing = true;
    } else this.workspace.report('load', error);
    this.status = 'failed';
  }

  protected handleRefreshFailure(error: unknown, reading: number, reload: () => void): void {
    if (this.#closed || reading !== this.#readings) return;
    if (isBackendError(error) && error.status === 401) {
      this.workspace.report('load', error);
      return;
    }
    if (isBackendError(error) && (error.status === 403 || error.status === 404)) {
      this.workspace.evictContainer(this.containerId);
      reload();
    }
  }

  protected async refreshPermissions(): Promise<void> {
    await this.permGate.refresh();
  }

  #markMissingContainer(): void {
    this.nextReading();
    this.speculativeItemId = undefined;
    this.openItem?.close();
    this.openItem = undefined;
    this.workspace.evictContainer(this.containerId);
    [this.missing, this.status] = [true, 'failed'];
  }

  protected applyCommonChange(change: Change, options: CommonChangeOptions): boolean {
    switch (change.kind) {
      case 'container':
        if (change.container.id !== this.containerId) return true;
        if (this.missing) options.reload();
        else this.takeContainer(change.container);
        return true;
      case 'containerDeleted':
        if (change.containerId !== this.containerId) return true;
        if (options.evictOpenOnRemoval) this.workspace.evictContainer(this.containerId);
        if (this.container?.visibility === 'open' && !this.#closed) {
          options.reload();
        } else {
          this.#markMissingContainer();
        }
        return true;
      case 'blocks':
        for (const block of change.blocks) {
          if (isCommentBlock(block)) this.openItem?.comments.receive(block);
        }
        return true;
      case 'reactions':
        this.openItem?.comments.receiveReactions(change.blockId, change.reactions);
        return true;
      case 'members': {
        if (change.containerId !== this.containerId) return true;
        const previous = this.members;
        const next = change.members;
        this.people.told += 1;
        this.members = next;
        const meId = this.workspace.me?.id;
        const removedMe = Boolean(meId && !next.some((m) => memberId(m) === meId));
        if (removedMe && (options.evictOpenOnRemoval || this.container?.visibility !== 'open')) {
          this.workspace.evictContainer(this.containerId);
        }
        options.onMembersChanged?.(previous, next);
        void this.workspace.learnUsers(next.map(memberId), { members: true });
        void this.refreshPermissions();
        return true;
      }
      case 'workspaceRole':
        if (change.userId === this.workspace.me?.id) void this.refreshPermissions();
        return true;
      case 'resync':
        this.rereadContainer();
        return true;
      default:
        return false;
    }
  }

  protected async joinContainer(reload: () => Promise<void>): Promise<boolean> {
    if (this.joining) return false;
    this.joining = true;
    this.#awaitingJoin = true;
    try {
      try {
        await this.workspace.backend.joinContainer(this.containerId);
      } catch (error) {
        if (isBackendError(error) && error.status === 404) this.#markMissingContainer();
        else this.workspace.report('save', error);
        return false;
      } finally {
        this.#awaitingJoin = false;
      }
      if (!this.#closed) await reload();
      return this.status === 'ready';
    } finally {
      this.joining = false;
    }
  }

  /** Sends `write`, joining first only when `joinsByWrite` is enabled (`WikiStore`). */
  writeJoined<T>(write: () => Promise<T>): Promise<T> {
    return this.#joinOnWrite ? this.#joinOnWrite.run(this.containerId, write) : write();
  }

  protected async moveItem(
    itemId: string,
    to: PagePlace,
    stepName: 'movePage' | 'moveUnit',
  ): Promise<boolean> {
    this.moving += 1;
    try {
      return await this.writes.move(itemId, to, stepName);
    } finally {
      this.moving -= 1;
    }
  }

  protected async changeContainer(
    looks: ContainerLooks,
    step: 'changeWiki' | 'changeCourse' | 'changeVisibility' | 'changeMinimumRole' = this
      .#changeStep,
  ): Promise<void> {
    const before = this.container;
    if (!before) return;
    const back: ContainerLooks = {
      ...(looks.title === undefined ? {} : { title: before.title }),
      ...(looks.description === undefined ? {} : { description: before.description }),
      ...(looks.icon === undefined ? {} : { icon: before.icon ?? '' }),
      ...(looks.visibility === undefined ? {} : { visibility: before.visibility }),
      ...(looks.minimumRole === undefined ? {} : { minimumRole: before.minimumRole }),
    };
    const write = async (to: ContainerLooks, from: ContainerLooks): Promise<void> => {
      if (this.container) this.container = { ...this.container, ...to };
      try {
        const changed = await this.workspace.backend.patchContainer(this.containerId, to);
        this.takeContainer(changed);
        this.workspace.receiveContainer(changed);
      } catch (error) {
        if (this.container) this.container = { ...this.container, ...from };
        throw error;
      }
    };
    try {
      await this.workspace.undo.perform(
        () => write(looks, back),
        () => write(back, looks),
        step,
      );
    } catch (error) {
      this.workspace.report('save', error);
    }
  }

  setOpen(open: boolean): Promise<void> {
    return this.changeContainer({ visibility: open ? 'open' : 'private' }, 'changeVisibility');
  }

  setMinimumRole(role: ContainerRole): Promise<void> {
    return this.changeContainer({ minimumRole: role }, 'changeMinimumRole');
  }

  addMember(userId: string, role: ContainerRole): Promise<void> {
    return this.people.add(userId, role);
  }

  setMemberRole(userId: string, role: ContainerRole): Promise<void> {
    return this.people.setRole(userId, role);
  }

  removeMember(userId: string): Promise<void> {
    return this.people.remove(userId);
  }
}
