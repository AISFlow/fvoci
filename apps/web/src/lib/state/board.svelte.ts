/**
 * One open board: its definition, views, cards and members, kept up to date
 * while it is open, and every change a screen can make to them.
 */
import {
  buildHierarchyIndex,
  statusPropertyOf,
  type HierarchyIndex,
} from '../logic/card-hierarchy.ts';
import type { BoardGroups, NoValueLabel } from '../logic/group.ts';
import type {
  BlockPatch,
  BoardView,
  Card,
  Container,
  ContainerMember,
  MemberRole,
  PropertyTemplate,
  PropertyValue,
} from '../logic/wire.ts';

import {
  READ_ONLY_PERMISSIONS,
  type CardDraft,
  type CardSummary,
  type ContainerPermissions,
  type ContainerRole,
  type ViewDraft,
} from './backend.ts';
import { joinOpenBoard } from './board-load.ts';
import {
  changeBoardCard,
  changeBoardContainer,
  changeBoardView,
  createBoardCard,
  createBoardView,
  deleteBoardView,
  duplicateBoardCard,
  rereadBoardViews,
} from './board-mutations.ts';
import {
  cardsOfBoardView,
  filteredCardsOfBoardView,
  groupingPropertyOf,
  groupsOfView,
  narrowBoardCards,
  roleOf,
  withCardProperty,
  withVisibility,
  type CardDrop,
} from './board-parts.ts';
import {
  BoardRuntime,
  canModifyBoardComment,
  effectiveBoardPermissions,
  isBoardJoinable,
} from './board-runtime.ts';
import { deleteBoardCards } from './board-sync.ts';
import { dropCardsOn } from './card-drop.ts';
import type { CardPreviews } from './card-previews.svelte.ts';
import type { CardStore } from './card.svelte.ts';
import { joinsOnWrite } from './join-on-write.ts';
import { noteMembership } from './memberships.svelte.ts';
import { orderMembers, orderViews } from './order.ts';
import type { LoadStatus, Workspace } from './workspace.svelte.ts';

export type { CardDrop } from './board-parts.ts';

export class BoardStore {
  readonly kind = 'board' as const;
  readonly workspace: Workspace;
  readonly boardId: string;

  get containerId(): string {
    return this.boardId;
  }
  get container(): Container | undefined {
    return this.board;
  }
  set container(board: Container | undefined) {
    this.board = board;
  }

  status = $state<LoadStatus>('idle');
  missing = $state(false);
  board = $state.raw<Container | undefined>(undefined);
  views = $state.raw<BoardView[]>([]);
  cards = $state.raw<CardSummary[]>([]);
  #members = $state.raw<ContainerMember[]>([]);
  /** Its members as read; whether the reader is one is told to the sidebar (`noteMembership`). */
  get members(): ContainerMember[] {
    return this.#members;
  }
  set members(members: ContainerMember[]) {
    this.#members = members;
    noteMembership(this.workspace, this.boardId, members);
  }
  permissions = $state.raw<ContainerPermissions>({ ...READ_ONLY_PERMISSIONS });
  permissionsRole = $state<MemberRole | undefined>(undefined);
  openCard = $state.raw<CardStore | undefined>(undefined);

  readonly orderedViews = $derived.by(() => orderViews(this.views, this.workspace.locale));
  readonly realCards = $derived(this.cards.filter((card) => !card.fields.isTemplate));
  readonly cardsById: ReadonlyMap<string, CardSummary> = $derived(
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- made anew from the cards, never mutated
    new Map(this.realCards.map((card) => [card.id, card])),
  );
  readonly hierarchy: HierarchyIndex<CardSummary> = $derived(buildHierarchyIndex(this.realCards));
  readonly statusProperty = $derived(statusPropertyOf(this.board?.cardProperties ?? []));

  readonly orderedMembers = $derived.by(() => {
    const nameOf = (id: string) => this.workspace.userName(id) ?? '';
    return orderMembers(this.members, nameOf, this.workspace.locale);
  });
  readonly people = $derived(
    this.orderedMembers.flatMap((member) => this.workspace.user(member.userId) ?? []),
  );

  readonly role = $derived<MemberRole>(
    roleOf(this.members.find((member) => member.userId === this.workspace.me?.id)),
  );
  readonly joinable = $derived(isBoardJoinable(this.status, this.board, this.role));
  /** Joined by the reader's first write (`join-on-write.ts`): what they may do is a member's. */
  readonly joinsOnWrite = $derived.by(() =>
    joinsOnWrite(this.joinable, this.workspace, this.board?.minimumRole),
  );
  /** What the reader may do: as joined where a write joins, else as the role last read. */
  readonly effectivePermissions = $derived.by<ContainerPermissions>(() =>
    effectiveBoardPermissions(this),
  );
  readonly canEdit = $derived(this.effectivePermissions.canEdit);
  readonly canManageProperties = $derived(this.effectivePermissions.canManageProperties);
  readonly canManageVisibility = $derived(this.effectivePermissions.canManageVisibility);
  readonly canManageRoles = $derived(this.effectivePermissions.canManageRoles);
  readonly canDelete = $derived(this.effectivePermissions.canDelete);
  readonly canShare = $derived(this.effectivePermissions.canShare);
  readonly canComment = $derived(this.effectivePermissions.canComment);
  readonly canManageOthersComments = $derived(this.effectivePermissions.canManageOthersComments);
  readonly canReadCommentHistory = $derived(this.role !== '' || this.joinable);

  canDeleteComment(createdBy: string): boolean {
    return canModifyBoardComment(this.effectivePermissions, createdBy, this.workspace.me?.id);
  }
  canEditComment(createdBy: string): boolean {
    return this.canDeleteComment(createdBy);
  }

  visit = 0;
  evicted = false;
  joining = $state(false);
  revalidating = $state(false);
  readonly #runtime: BoardRuntime;

  constructor(workspace: Workspace, boardId: string) {
    this.workspace = workspace;
    this.boardId = boardId;
    this.#runtime = new BoardRuntime(this);
  }

  get previews(): CardPreviews {
    return this.#runtime.previews;
  }
  load(): Promise<void> {
    return this.#runtime.load();
  }
  markEvicted(): void {
    this.#runtime.markEvicted();
  }
  isClosed(): boolean {
    return this.#runtime.isClosed();
  }
  join(): Promise<boolean> {
    return joinOpenBoard(this);
  }
  /** Sends `write`, once the reader has joined where it is their first write on an open board. */
  writeJoined<T>(write: () => Promise<T>): Promise<T> {
    return this.#runtime.writeJoined(write);
  }
  park(): void {
    this.#runtime.park();
  }
  resume(): Promise<void> {
    return this.#runtime.resume();
  }
  /** Reads the board, its views and its cards again, keeping what is being written. */
  refresh(): Promise<void> {
    return this.#runtime.refresh();
  }
  close(): void {
    this.#runtime.close();
  }

  view(viewId: string | undefined): BoardView | undefined {
    return this.views.find((view) => view.id === viewId);
  }
  card(cardId: string | undefined): CardSummary | undefined {
    return this.cards.find((card) => card.id === cardId);
  }
  filteredCardsOf(view: BoardView): Card[] {
    return filteredCardsOfBoardView(this, view);
  }
  narrowCards(filtered: readonly Card[], searchText: string): Card[] {
    return narrowBoardCards(this, filtered, searchText);
  }
  cardsOf(view: BoardView, searchText = ''): Card[] {
    return cardsOfBoardView(this, view, searchText);
  }
  groupingOf(view: BoardView): PropertyTemplate | undefined {
    return groupingPropertyOf(this.board?.cardProperties ?? [], view);
  }
  groupsOf(view: BoardView, cards: readonly Card[], noValueLabel: NoValueLabel): BoardGroups {
    return groupsOfView(this.board?.cardProperties ?? [], view, cards, noValueLabel);
  }

  deleting(blockId: string, cardId?: string): void {
    this.#runtime.deleting(blockId, cardId);
  }
  receiveCard(card: CardSummary): void {
    this.#runtime.receiveCard(card);
  }
  /** Takes in the cards of one answer, the board's cards changed once for all of them. */
  receiveCards(cards: readonly CardSummary[]): void {
    this.#runtime.receiveCards(cards);
  }
  inOneStep<T>(gesture: (groupId: string) => Promise<T>, placedAtOnce = false): Promise<T> {
    return this.workspace.undo.group(gesture, placedAtOnce);
  }

  changeCard(
    cardId: string,
    change: (card: CardSummary) => Card,
    description = 'changeCard',
    groupId?: string,
  ): Promise<void> {
    return changeBoardCard(this, this.#runtime.cardWrites, cardId, change, description, groupId);
  }

  /** Resolves once no write of one of `cardIds` alone is under way: what is read then is what it stored. */
  async settled(cardIds: Iterable<string>): Promise<void> {
    await Promise.all([...cardIds].map((cardId) => this.#runtime.cardWrites.settled(cardId)));
  }

  async setCardProperty(
    cardId: string,
    propertyId: string,
    value: PropertyValue | undefined,
    groupId?: string,
  ): Promise<void> {
    await this.changeCard(
      cardId,
      (card) => withCardProperty(card, propertyId, value),
      'changeProperty',
      groupId,
    );
  }

  async setCardTitle(cardId: string, title: string): Promise<void> {
    await this.changeCard(cardId, (card) => ({ ...card, title }), 'changeTitle');
  }

  async setCardIcon(cardId: string, icon: string): Promise<void> {
    await this.changeCard(
      cardId,
      (card) => ({ ...card, fields: { ...card.fields, icon } }),
      'changeIcon',
    );
  }

  createCard(draft: CardDraft, groupId?: string): Promise<CardSummary | undefined> {
    return createBoardCard(this, draft, groupId);
  }
  duplicateCard(cardId: string, asTemplate?: boolean): Promise<CardSummary | undefined> {
    return duplicateBoardCard(this, cardId, asTemplate);
  }
  deleteCards(cardIds: readonly string[]): Promise<void> {
    return deleteBoardCards(this, cardIds);
  }
  async dropCards(drop: CardDrop): Promise<void> {
    await dropCardsOn(this, drop);
  }

  changeView(
    viewId: string,
    change: (view: BoardView) => BoardView,
    description = 'changeView',
    groupId?: string,
  ): Promise<void> {
    return changeBoardView(this, this.#runtime.viewWrites, viewId, change, description, groupId);
  }

  async setViewFields(
    viewId: string,
    fields: Partial<BoardView['fields']>,
    description = 'changeView',
    groupId?: string,
  ): Promise<void> {
    await this.changeView(
      viewId,
      (view) => ({ ...view, fields: { ...view.fields, ...fields } }),
      description,
      groupId,
    );
  }

  writeView(viewId: string, forward: BlockPatch, backward: BlockPatch): Promise<void> {
    return this.#runtime.viewWrites.write(viewId, forward, backward);
  }
  keepViewInverse(viewId: string, backward: BlockPatch): () => Promise<void> | undefined {
    return this.#runtime.viewWrites.keep(viewId, backward);
  }
  rereadViews(waitForId?: string): Promise<void> {
    return rereadBoardViews(this, this.#runtime.viewWrites, this.#runtime.isInactive, waitForId);
  }
  createView(draft: ViewDraft): Promise<BoardView | undefined> {
    return createBoardView(this, draft);
  }
  deleteView(viewId: string): Promise<void> {
    return deleteBoardView(this, viewId);
  }

  changeBoard(
    change: (board: Container) => Container,
    description = 'changeBoard',
    groupId?: string,
  ): Promise<void> {
    return changeBoardContainer(this, this.#runtime.boardWrites, change, description, groupId);
  }

  moveProperty(propertyId: string, step: -1 | 1, among?: readonly string[]): Promise<void> {
    return this.#runtime.moveProperty(propertyId, step, among);
  }
  async setOpen(open: boolean): Promise<void> {
    await this.changeBoard((board) => withVisibility(board, open), 'changeVisibility');
  }
  async setMinimumRole(role: ContainerRole): Promise<void> {
    await this.changeBoard((board) => ({ ...board, minimumRole: role }), 'changeMinimumRole');
  }
  addMember(userId: string, role: ContainerRole): Promise<void> {
    return this.#runtime.people.add(userId, role);
  }
  setMemberRole(userId: string, role: ContainerRole): Promise<void> {
    return this.#runtime.people.setRole(userId, role);
  }
  removeMember(userId: string): Promise<void> {
    return this.#runtime.people.remove(userId);
  }

  showCard(cardId: string): Promise<CardStore> {
    return this.#runtime.showCard(cardId);
  }
  closeCard(): void {
    this.#runtime.closeCard();
  }
}
