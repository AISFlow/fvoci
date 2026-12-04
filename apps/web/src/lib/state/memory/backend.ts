/**
 * In-memory backend matching the server contract for tests and standalone mode.
 * Lists are scrambled (`scramble`) so screens cannot rely on backend order.
 * Helpers for tests: `as`, `failNext`, `latency`.
 */
import type { FileDetails } from '../../editor/files.ts';
import type { AccountPatch } from '../../logic/person-names.ts';
import type { BoardView, Container, ContainerMember, ContainerPatch } from '../../logic/wire.ts';
import type { Assistant } from '../assistant.ts';
import type { WorkspaceGraphs } from '../graph-types.ts';
import type {
  AccountSettings,
  AccountSettingsPatch,
  AccountToday,
  Backend,
  BoardDraft,
  BodyDoc,
  BodyDocHears,
  Category,
  CategoryDraft,
  CategoryPatch,
  ChangeListener,
  ContainerPermissions,
  ContainerRole,
  CopiedContainerOutput,
  CopyToWorkspaceInput,
  DeletedItem,
  DownloadedFile,
  DownloadOptions,
  ImportOptions,
  ImportSummary,
  Paging,
  PublicLink,
  PublicLinkChange,
  UploadedFile,
  UploadOptions,
  User,
  UserOrganization,
  ViewDraft,
  WorkspaceInfo,
  WorkspaceToday,
} from '../backend.ts';

import { changeName, keepSettings, settingsOf } from './account.ts';
import { MemoryAssistant } from './assistant.ts';
import { MemoryBoardBackend } from './backend-board.ts';
import * as boardAuth from './board-authority.ts';
import { openMemoryRoom } from './bodies.ts';
import { MemoryBodyVersions } from './body-versions.ts';
import { MemoryCardActivity } from './card-activity.ts';
import { MemoryCategories } from './categories.ts';
import { memberFileUrl, memoryPermissionsOf } from './container-access.ts';
import * as containerOps from './container-ops.ts';
import { MemoryContentSearch } from './content-search.ts';
import { MemoryCourses } from './courses.ts';
import { MemoryDiaries } from './diaries.ts';
import { MemoryFavorites } from './favorites.ts';
import { MemoryFileVersions } from './file-versions.ts';
import { fileDetailsOf, readableBlob, storeUpload } from './files.ts';
import { MemoryMarkdowns } from './markdowns.ts';
import { MemoryNotifications } from './notifications.ts';
import { MemoryPresence } from './presence.ts';
import { MemoryPrivacy } from './privacy.ts';
import { MemoryReactions } from './reactions.ts';
import { MemoryReferences } from './references.ts';
import { fail } from './refuse.ts';
import { storeScreenState } from './screen-state.ts';
import { searchBoardsOf } from './search.ts';
import { visibleTemplates } from './seed-templates.ts';
import { copy, LIMITS, memberOf } from './shapes.ts';
import * as spaces from './spaces.ts';
import { MemoryTime } from './time.ts';
import { deletedContainersOf } from './trash.ts';
import { MemoryWatches } from './unit-watch.ts';
import { usersAmong, usersMatching, usersNamed } from './users.ts';
import { MemorySpreadsheetImports } from './spreadsheet-import.ts';
import { MemoryWikis } from './wikis.ts';
import type { World } from './world.ts';
import type { Trips } from '../trip-types.ts';

export { LIMITS, memberOf };

export class MemoryBackend extends MemoryBoardBackend implements Backend {
  readonly presence: MemoryPresence;
  readonly wiki = new MemoryWikis(this);
  readonly diary = new MemoryDiaries(this);
  readonly course = new MemoryCourses(this);
  readonly bodyVersions: MemoryBodyVersions;
  readonly cardActivity = new MemoryCardActivity(this, () => this.gate('cardActivity'));
  readonly search: MemoryContentSearch;
  readonly references = new MemoryReferences(this, () => this.gate('references'));
  readonly fileVersions = new MemoryFileVersions(this, () => this.gate('fileVersions'));
  readonly notifications = new MemoryNotifications(this, () => this.gate('notifications'));
  readonly watches = new MemoryWatches(this, () => this.gate('watches'));
  readonly favorites = new MemoryFavorites(this, () => this.gate('favorites'));
  #trips: Promise<Trips> | undefined;
  /** Built on demand (`trips.ts`), with the screen of a trip. */
  readonly trips = (): Promise<Trips> =>
    (this.#trips ??= import('./trips.ts').then(
      ({ MemoryTrips }) => new MemoryTrips(this.world, this.userId, () => this.gate('trips')),
    ));
  /** Built on demand (`graph.ts`): the screen of a graph is seldom opened. */
  readonly graph: WorkspaceGraphs = {
    read: async (workspaceId, query) => {
      await this.gate('graph');
      const { memoryGraph } = await import('./graph.ts');
      return memoryGraph(this.world, this.userId, workspaceId, query);
    },
  };
  readonly markdown = new MemoryMarkdowns(this, (signal) => this.gate('markdown', signal));
  readonly reactions = new MemoryReactions(this, () => this.gate('reactions'));
  readonly time = new MemoryTime(this, () => this.gate('time'));
  readonly spreadsheets = new MemorySpreadsheetImports(this, () => this.gate('spreadsheets'));
  readonly privacy: MemoryPrivacy;
  readonly #assistant: MemoryAssistant;
  readonly #categories = new MemoryCategories(this, (method, workspaceId) =>
    this.gateWorkspace(method, workspaceId),
  );

  constructor(world: World, userId: string) {
    super(world, userId);
    this.presence = new MemoryPresence(world, userId);
    this.bodyVersions = new MemoryBodyVersions(world, userId, () => this.gate('bodyVersions'));
    this.search = new MemoryContentSearch(world, userId, () => this.gate('search'));
    this.privacy = new MemoryPrivacy(world, userId, () => this.gate('privacy'));
    this.#assistant = new MemoryAssistant(world, userId);
  }

  /** Absent in memory by default (`world.aiEnabled === false`): nothing is sent anywhere. */
  get assistant(): Assistant | undefined {
    return this.world.aiEnabled ? this.#assistant : undefined;
  }

  as(userId: string): MemoryBackend {
    if (!this.world.users.has(userId)) throw new Error(`no user ${userId}`);
    return new MemoryBackend(this.world, userId);
  }

  async me(): Promise<User> {
    await this.gate('me');
    return copy(this.world.users.get(this.userId) ?? fail(401, 'no session'));
  }
  async patchMe(patch: AccountPatch): Promise<User> {
    await this.gate('patchMe');
    return copy(changeName(this.world, this.userId, patch));
  }
  async confirmPassword(password: string): Promise<void> {
    await this.gate('confirmPassword');
    spaces.confirmPassword(this.world, this.userId, password);
  }
  async workspaces(): Promise<WorkspaceInfo[]> {
    await this.gate('workspaces');
    this.#checkNotSuspended();
    return spaces.workspacesOf(this.world, this.userId);
  }
  async organizations(): Promise<UserOrganization[]> {
    await this.gate('organizations');
    return spaces.organizationsOf(this.world, this.userId);
  }
  async users(workspaceId: string): Promise<User[]> {
    await this.gateWorkspace('users', workspaceId);
    return usersAmong(this.world, spaces.workersOf(this.world, workspaceId));
  }
  async usersById(workspaceId: string, userIds: string[]): Promise<User[]> {
    await this.gateWorkspace('usersById', workspaceId);
    return usersNamed(this.world, this.userId, workspaceId, userIds);
  }
  async searchUsers(workspaceId: string, query: string): Promise<User[]> {
    await this.gate('searchUsers');
    return usersMatching(await this.users(workspaceId), query);
  }
  async settings(): Promise<AccountSettings> {
    await this.gate('settings');
    this.#checkNotSuspended();
    return copy(settingsOf(this.world, this.userId));
  }
  #checkNotSuspended(): void {
    const user = this.world.users.get(this.userId);
    if (user?.processingSuspendedAt !== undefined) {
      fail(403, 'processing is suspended for this account', { reason: 'processing_suspended' });
    }
  }
  async patchSettings(patch: AccountSettingsPatch): Promise<AccountSettings> {
    await this.gate('patchSettings');
    return copy(keepSettings(this.world, this.userId, patch));
  }
  async screenState(): Promise<Record<string, string>> {
    await this.gate('screenState');
    return { ...this.world.screenState.get(this.userId) };
  }
  async patchScreenState(updated: Record<string, string>, deleted: string[] = []): Promise<void> {
    await this.gate('patchScreenState');
    storeScreenState(this.world, this.userId, updated, deleted);
  }
  async boards(workspaceId: string): Promise<Container[]> {
    await this.gate('boards');
    this.#checkNotSuspended();
    spaces.checkWorkspace(this.world, this.userId, workspaceId);
    return containerOps.boardsOfMemoryWorkspace(this, workspaceId);
  }
  /** The trips the reader reads, with the boards: none of the code of a trip (`trips.ts`) for it. */
  async tripList(workspaceId: string): Promise<Container[]> {
    await this.gate('tripList');
    this.#checkNotSuspended();
    spaces.checkWorkspace(this.world, this.userId, workspaceId);
    return containerOps.boardsOfMemoryWorkspace(this, workspaceId, 'trip');
  }
  async trashRetentionDays(): Promise<number> {
    await this.gate('trashRetentionDays');
    return 30;
  }
  async myPermissions(id: string): Promise<ContainerPermissions> {
    await this.gate('myPermissions');
    return memoryPermissionsOf(this.world, this.userId, id);
  }
  async copyContainerToWorkspace(
    id: string,
    req: CopyToWorkspaceInput,
  ): Promise<CopiedContainerOutput> {
    await this.gate('copyContainerToWorkspace');
    return containerOps.copyMemoryContainerToWorkspace(this, id, req);
  }
  async accountToday(): Promise<AccountToday> {
    await this.gate('accountToday');
    return boardAuth.memoryAccountToday(this);
  }
  async workspaceToday(workspaceId: string): Promise<WorkspaceToday> {
    await this.gateWorkspace('workspaceToday', workspaceId);
    return boardAuth.memoryWorkspaceToday(this, workspaceId);
  }
  async container(id: string): Promise<Container> {
    await this.gate('container');
    return copy(containerOps.containerInWorld(this.world, id));
  }
  async createBoard(
    w: string,
    d: BoardDraft,
    v: ViewDraft,
  ): Promise<{ board: Container; view: BoardView }> {
    await this.gateWorkspace('createBoard', w);
    return containerOps.createMemoryBoard(this, w, d, v);
  }
  async patchContainer(id: string, patch: ContainerPatch): Promise<Container> {
    await this.gate('patchContainer');
    return containerOps.patchMemoryContainer(this, id, patch);
  }
  async reorderCardProperties(boardId: string, propertyIds: string[]): Promise<string[]> {
    await this.gate('reorderCardProperties');
    return containerOps.reorderMemoryCardProperties(this, boardId, propertyIds);
  }
  async deleteContainer(id: string): Promise<void> {
    await this.gate('deleteContainer');
    containerOps.deleteMemoryContainer(this, id);
  }
  async restoreContainer(id: string): Promise<Container> {
    await this.gate('restoreContainer');
    return containerOps.restoreMemoryContainer(this, id);
  }
  async deletedContainers(workspaceId: string, paging?: Paging): Promise<DeletedItem[]> {
    await this.gateWorkspace('deletedContainers', workspaceId);
    return deletedContainersOf(this.world, this.userId, workspaceId, paging);
  }
  async searchBoards(workspaceId: string, query: string): Promise<Container[]> {
    await this.gateWorkspace('searchBoards', workspaceId);
    return searchBoardsOf(this.world, this.userId, workspaceId, query);
  }
  async templates(workspaceId: string): Promise<Container[]> {
    await this.gateWorkspace('templates', workspaceId);
    return visibleTemplates(this.world, this.userId, workspaceId).map(copy);
  }
  async duplicateContainer(id: string, asTemplate: boolean, to: string): Promise<Container> {
    await this.gateWorkspace('duplicateContainer', to);
    return containerOps.duplicateMemoryContainer(this, id, asTemplate, to);
  }
  async onboard(workspaceId: string): Promise<string> {
    await this.gateWorkspace('onboard', workspaceId);
    return containerOps.onboardMemoryWorkspace(this, workspaceId);
  }

  async exportContainer(id: string, options?: DownloadOptions): Promise<DownloadedFile> {
    await this.gate('exportContainer', options?.signal);
    return containerOps.exportMemoryContainer(this, id, options);
  }
  async exportWorkspace(workspaceId: string, options?: DownloadOptions): Promise<DownloadedFile> {
    await this.gate('exportWorkspace', options?.signal);
    return containerOps.exportMemoryWorkspace(this, workspaceId, options);
  }
  async importArchive(w: string, file: File, options?: ImportOptions): Promise<ImportSummary> {
    await this.gate('importArchive', options?.signal);
    return containerOps.importMemoryArchive(this, w, file, options);
  }

  async joinContainer(id: string): Promise<ContainerMember> {
    await this.gate('joinContainer');
    return containerOps.joinMemoryContainer(this, id);
  }
  async members(id: string): Promise<ContainerMember[]> {
    await this.gate('members');
    return containerOps.memoryMembers(this, id);
  }
  async addMember(id: string, userId: string, role: ContainerRole): Promise<ContainerMember> {
    await this.gate('addMember');
    return containerOps.addMemoryMember(this, id, userId, role);
  }
  async setMemberRole(id: string, userId: string, role: ContainerRole): Promise<ContainerMember> {
    await this.gate('setMemberRole');
    return containerOps.setMemoryMemberRole(this, id, userId, role);
  }
  async removeMember(id: string, userId: string): Promise<void> {
    await this.gate('removeMember');
    containerOps.removeMemoryMember(this, id, userId);
  }
  async publicLink(id: string): Promise<PublicLink> {
    await this.gate('publicLink');
    return containerOps.memoryPublicLink(this, id);
  }
  async setPublicLink(id: string, change: PublicLinkChange): Promise<PublicLink> {
    await this.gate('setPublicLink');
    return containerOps.setMemoryPublicLink(this, id, change);
  }

  categories(workspaceId: string): Promise<Category[]> {
    return this.#categories.categories(workspaceId);
  }
  createCategory(workspaceId: string, draft: CategoryDraft): Promise<Category> {
    return this.#categories.createCategory(workspaceId, draft);
  }
  patchCategory(workspaceId: string, categoryId: string, patch: CategoryPatch): Promise<Category> {
    return this.#categories.patchCategory(workspaceId, categoryId, patch);
  }
  deleteCategory(workspaceId: string, categoryId: string): Promise<void> {
    return this.#categories.deleteCategory(workspaceId, categoryId);
  }
  reorderCategories(workspaceId: string, categoryIds: string[]): Promise<void> {
    return this.#categories.reorderCategories(workspaceId, categoryIds);
  }
  moveContainerToCategory(w: string, id: string, c: string, index: number): Promise<void> {
    return this.#categories.moveContainerToCategory(w, id, c, index);
  }
  setContainerHidden(w: string, c: string, id: string, hidden: boolean): Promise<void> {
    return this.#categories.setContainerHidden(w, c, id, hidden);
  }

  async upload(id: string, file: File, options: UploadOptions = {}): Promise<UploadedFile> {
    await this.gate('upload', options.signal);
    containerOps.containerInWorld(this.world, id);
    return storeUpload(this, id, file, options, (signal) => this.gate('upload', signal));
  }
  async fileBytes(id: string, fileId: string): Promise<Blob> {
    await this.gate('fileBytes');
    return readableBlob(this.world, this.userId, id, fileId);
  }
  async fileDetails(id: string, fileId: string): Promise<FileDetails> {
    await this.gate('fileDetails');
    return fileDetailsOf(this.world, this.userId, id, fileId);
  }
  fileUrl(id: string, fileId: string): string | undefined {
    return memberFileUrl(this.world, this.userId, id, fileId);
  }
  watchContainer(containerId: string, listener: ChangeListener): () => void {
    return this.world.watch({ containerId, userId: this.userId, listener });
  }
  watchSelf(listener: ChangeListener): () => void {
    return this.world.watch({ containerId: undefined, userId: this.userId, listener });
  }
  openDoc(_workspaceId: string, containerId: string, cardId: string, hears: BodyDocHears): BodyDoc {
    return openMemoryRoom(this.world, this, containerId, cardId, hears);
  }
}
