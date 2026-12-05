/**
 * Reactive state store for the `/admin` SaaS operator compliance console.
 * Only the operator console imports it, so non-admin users download zero bytes of it.
 */
import {
  isAdminRequired,
  isPasswordConfirmationRequired,
  isSignedOut,
  type AdminPrivilegeEntry,
  type OperatorAdminApi,
  type OperatorAuditEntry,
  type OperatorAuditInspectResult,
  type OperatorOverview,
  type OperatorPolicies,
  type OperatorSuspensionResult,
  type OperatorUserSummary,
  type PersonalDataPackage,
  type PrivacyDestructionEntry,
} from './backend.ts';
import { OperatorMailStore } from './operator-mail.svelte.ts';

export type OperatorAdminStatus = 'loading' | 'stepUp' | 'ready' | 'forbidden' | 'failed';

export interface OperatorAdminShell {
  report(action: 'load', error: unknown): void;
  onPoliciesUpdated?(): void;
}

interface RecentSubjectMutation {
  seq: number;
  erased?: true;
  suspensionSeq?: number;
  processingSuspendedAt?: number | null;
  processingSuspendedReason?: string | null;
  emailVerifiedSeq?: number;
  emailVerifiedAt?: number;
}

const REGISTER_PAGE_SIZE = 50;

export class OperatorAdminStore {
  readonly #api: OperatorAdminApi;
  readonly #shell: OperatorAdminShell | undefined;

  status = $state<OperatorAdminStatus>('loading');
  stepUpModal = $state(false);
  stepUpRevision = $state(0);
  overview = $state.raw<OperatorOverview | undefined>(undefined);
  latestUninspectedId = $state<string | undefined>(undefined);

  searchResults = $state.raw<OperatorUserSummary[]>([]);
  searchQueried = $state(false);
  selectedUserId = $state<string | undefined>(undefined);

  auditEntries = $state.raw<OperatorAuditEntry[]>([]);
  auditNextBefore = $state<string | undefined>(undefined);
  auditUninspectedOnly = $state(false);
  auditLoading = $state(false);
  auditError = $state.raw<unknown>(undefined);
  auditLoaded = false;

  privilegeEntries = $state.raw<AdminPrivilegeEntry[]>([]);
  privilegeNextBefore = $state<string | undefined>(undefined);
  privilegeLoading = $state(false);
  privilegeError = $state.raw<unknown>(undefined);
  privilegesLoaded = false;

  destructionEntries = $state.raw<PrivacyDestructionEntry[]>([]);
  destructionNextBefore = $state<string | undefined>(undefined);
  destructionLoading = $state(false);
  destructionError = $state.raw<unknown>(undefined);
  destructionsLoaded = false;

  /** The tab of the suppression list of outgoing mail. */
  readonly mail: OperatorMailStore;

  readonly selectedUser = $derived<OperatorUserSummary | undefined>(
    this.searchResults.find((user) => user.id === this.selectedUserId),
  );

  #loadGen = 0;
  #overviewGen = 0;
  #searchGen = 0;
  #mutationSeq = 0;
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- internal reconciliation map, not rendered
  readonly #recentMutations = new Map<string, RecentSubjectMutation>();
  #auditGen = 0;
  #privilegeGen = 0;
  #destructionGen = 0;

  constructor(api: OperatorAdminApi, shell?: OperatorAdminShell) {
    this.#api = api;
    this.#shell = shell;
    this.mail = new OperatorMailStore(api, {
      intercept: (error) => this.#intercept(error),
      changed: () => this.refreshOverview(),
    });
  }

  #intercept(error: unknown, initialLoad = false): boolean {
    if (isPasswordConfirmationRequired(error)) {
      if (initialLoad || this.status !== 'ready') this.status = 'stepUp';
      else this.stepUpModal = true;
      return true;
    }
    if (isAdminRequired(error)) {
      this.status = 'forbidden';
      return true;
    }
    if (isSignedOut(error)) {
      this.#shell?.report('load', error);
      return true;
    }
    return false;
  }

  #isStatus(expected: OperatorAdminStatus): boolean {
    return this.status === expected;
  }

  #canAdvanceStepUp(): boolean {
    return this.status === 'ready' && !this.stepUpModal;
  }

  async load(): Promise<void> {
    const loadGen = ++this.#loadGen;
    const overviewGen = ++this.#overviewGen;
    this.status = 'loading';
    try {
      const overview = await this.#api.overview();
      if (loadGen !== this.#loadGen) return;
      const latest = await this.#readLatestUninspected(overview);
      if (loadGen !== this.#loadGen) return;
      if (overviewGen === this.#overviewGen || this.overview === undefined) {
        this.overview = overview;
        this.latestUninspectedId = latest;
      }
      if (this.#isStatus('loading')) this.status = 'ready';
    } catch (error) {
      if (loadGen !== this.#loadGen) return;
      if (!this.#intercept(error, true)) this.status = 'failed';
    }
  }

  async refreshOverview(): Promise<void> {
    const gen = ++this.#overviewGen;
    try {
      const overview = await this.#api.overview();
      if (gen !== this.#overviewGen) return;
      const latest = await this.#readLatestUninspected(overview);
      if (gen !== this.#overviewGen) return;
      this.overview = overview;
      this.latestUninspectedId = latest;
    } catch (error) {
      if (gen === this.#overviewGen) this.#intercept(error);
    }
  }

  async #readLatestUninspected(overview: OperatorOverview): Promise<string | undefined> {
    if (overview.uninspectedAuditCount <= 0) return undefined;
    const page = await this.#api.listAudit({ limit: 1, uninspectedOnly: true });
    return page.entries[0]?.id;
  }

  async afterStepUpConfirmed(): Promise<void> {
    this.stepUpModal = false;
    if (this.status !== 'ready') await this.load();
    else await this.refreshOverview();
    if (this.#canAdvanceStepUp()) {
      this.stepUpRevision += 1;
    }
  }

  async inspectAudit(note: string): Promise<OperatorAuditInspectResult | undefined> {
    const upToId = this.latestUninspectedId;
    if (!upToId) return undefined;
    let result: OperatorAuditInspectResult;
    try {
      result = await this.#api.inspectAudit(upToId, note);
    } catch (error) {
      if (this.#intercept(error)) return undefined;
      throw error;
    }
    await this.refreshOverview();
    if (this.auditLoaded) await this.loadAudit({ reset: true }).catch(() => undefined);
    return result;
  }

  async updatePolicies(
    termsVersion: string,
    privacyVersion: string,
    reason: string,
  ): Promise<OperatorPolicies | undefined> {
    try {
      const updated = await this.#api.updatePolicies({ termsVersion, privacyVersion, reason });
      this.#shell?.onPoliciesUpdated?.();
      await this.refreshOverview();
      return updated;
    } catch (error) {
      if (this.#intercept(error)) return undefined;
      throw error;
    }
  }

  #reconcileSearchResults(
    users: readonly OperatorUserSummary[],
    startMutationSeq: number,
  ): OperatorUserSummary[] {
    if (this.#mutationSeq === startMutationSeq) return [...users];
    const reconciled: OperatorUserSummary[] = [];
    for (const user of users) {
      const mut = this.#recentMutations.get(user.id);
      if (!mut || mut.seq <= startMutationSeq) {
        reconciled.push(user);
        continue;
      }
      if (mut.erased) continue;
      const next: OperatorUserSummary = { ...user };
      if (mut.suspensionSeq !== undefined && mut.suspensionSeq > startMutationSeq) {
        next.processingSuspendedAt = mut.processingSuspendedAt ?? null;
        next.processingSuspendedReason = mut.processingSuspendedReason ?? null;
      }
      if (mut.emailVerifiedSeq !== undefined && mut.emailVerifiedSeq > startMutationSeq) {
        next.emailVerifiedAt = user.emailVerifiedAt ?? mut.emailVerifiedAt ?? null;
      }
      reconciled.push(next);
    }
    return reconciled;
  }

  async searchUsers(query: string, reason: string): Promise<OperatorUserSummary[] | undefined> {
    const gen = ++this.#searchGen;
    const startMutationSeq = this.#mutationSeq;
    try {
      const response = await this.#api.searchUsers(query, reason);
      if (gen !== this.#searchGen) return undefined;
      const reconciled = this.#reconcileSearchResults(response.users, startMutationSeq);
      this.searchResults = reconciled;
      this.searchQueried = true;
      if (!reconciled.some((user) => user.id === this.selectedUserId)) {
        this.selectedUserId = reconciled[0]?.id;
      }
      await this.refreshOverview();
      return reconciled;
    } catch (error) {
      if (gen !== this.#searchGen) return undefined;
      if (this.#intercept(error)) return undefined;
      throw error;
    }
  }

  async exportPersonalDataPackage(
    userId: string,
    reason: string,
  ): Promise<PersonalDataPackage | undefined> {
    try {
      const pkg = await this.#api.personalDataPackage(userId, reason);
      await this.refreshOverview();
      return pkg;
    } catch (error) {
      if (this.#intercept(error)) return undefined;
      throw error;
    }
  }

  async setSuspension(
    userId: string,
    suspended: boolean,
    reason: string,
  ): Promise<OperatorSuspensionResult | undefined> {
    try {
      const result = await this.#api.setSuspension(userId, suspended, reason);
      const seq = ++this.#mutationSeq;
      const prev = this.#recentMutations.get(userId);
      const processingSuspendedAt = result.processingSuspendedAt ?? null;
      const processingSuspendedReason = result.processingSuspendedReason ?? null;
      this.#recentMutations.set(userId, {
        ...prev,
        seq,
        suspensionSeq: seq,
        processingSuspendedAt,
        processingSuspendedReason,
      });
      this.searchResults = this.searchResults.map((user) =>
        user.id === userId ? { ...user, processingSuspendedAt, processingSuspendedReason } : user,
      );
      await this.refreshOverview();
      return result;
    } catch (error) {
      if (this.#intercept(error)) return undefined;
      throw error;
    }
  }

  async verifyEmail(userId: string, reason: string): Promise<boolean> {
    try {
      await this.#api.verifyEmail(userId, reason);
      const now = Date.now();
      const seq = ++this.#mutationSeq;
      const prev = this.#recentMutations.get(userId);
      this.#recentMutations.set(userId, {
        ...prev,
        seq,
        emailVerifiedSeq: seq,
        emailVerifiedAt: now,
      });
      this.searchResults = this.searchResults.map((user) =>
        user.id === userId ? { ...user, emailVerifiedAt: user.emailVerifiedAt ?? now } : user,
      );
      await this.refreshOverview();
      return true;
    } catch (error) {
      if (this.#intercept(error)) return false;
      throw error;
    }
  }

  async eraseUser(userId: string, reason: string): Promise<boolean> {
    try {
      await this.#api.eraseUser(userId, reason);
    } catch (error) {
      if (this.#intercept(error)) return false;
      throw error;
    }
    const seq = ++this.#mutationSeq;
    const prev = this.#recentMutations.get(userId);
    this.#recentMutations.set(userId, { ...prev, seq, erased: true });
    this.searchResults = this.searchResults.filter((user) => user.id !== userId);
    if (this.selectedUserId === userId) this.selectedUserId = this.searchResults[0]?.id;
    await this.refreshOverview();
    if (this.destructionsLoaded) {
      await this.loadDestructions({ reset: true }).catch(() => undefined);
    }
    return true;
  }

  async releaseOrgSso(orgId: string, reason: string): Promise<boolean> {
    try {
      await this.#api.releaseOrgSso(orgId, reason);
      await this.refreshOverview();
      return true;
    } catch (error) {
      if (this.#intercept(error)) return false;
      throw error;
    }
  }

  async loadAudit(options: { reset?: boolean; uninspectedOnly?: boolean } = {}): Promise<void> {
    const gen = ++this.#auditGen;
    const reset = options.reset ?? true;
    const nextUninspectedOnly = options.uninspectedOnly ?? this.auditUninspectedOnly;
    const before = reset ? undefined : this.auditNextBefore;
    this.auditLoading = true;
    this.auditError = undefined;
    try {
      const page = await this.#api.listAudit({
        limit: REGISTER_PAGE_SIZE,
        before,
        uninspectedOnly: nextUninspectedOnly,
      });
      if (gen !== this.#auditGen) return;
      this.auditUninspectedOnly = nextUninspectedOnly;
      this.auditEntries = reset ? page.entries : [...this.auditEntries, ...page.entries];
      this.auditNextBefore = page.nextBefore ?? undefined;
      this.auditLoaded = true;
    } catch (error) {
      if (gen === this.#auditGen) {
        if (reset) this.auditLoaded = false;
        if (!this.#intercept(error)) {
          this.auditError = error;
          throw error;
        }
      }
    } finally {
      if (gen === this.#auditGen) this.auditLoading = false;
    }
  }

  async loadPrivileges(options: { reset?: boolean } = {}): Promise<void> {
    const gen = ++this.#privilegeGen;
    const reset = options.reset ?? true;
    const before = reset ? undefined : this.privilegeNextBefore;
    this.privilegeLoading = true;
    this.privilegeError = undefined;
    try {
      const page = await this.#api.listPrivileges({ limit: REGISTER_PAGE_SIZE, before });
      if (gen !== this.#privilegeGen) return;
      this.privilegeEntries = reset ? page.entries : [...this.privilegeEntries, ...page.entries];
      this.privilegeNextBefore = page.nextBefore ?? undefined;
      this.privilegesLoaded = true;
      await this.refreshOverview();
    } catch (error) {
      if (gen === this.#privilegeGen) {
        if (reset) this.privilegesLoaded = false;
        if (!this.#intercept(error)) {
          this.privilegeError = error;
          throw error;
        }
      }
    } finally {
      if (gen === this.#privilegeGen) this.privilegeLoading = false;
    }
  }

  async loadDestructions(options: { reset?: boolean } = {}): Promise<void> {
    const gen = ++this.#destructionGen;
    const reset = options.reset ?? true;
    const before = reset ? undefined : this.destructionNextBefore;
    this.destructionLoading = true;
    this.destructionError = undefined;
    try {
      const page = await this.#api.listDestructions({ limit: REGISTER_PAGE_SIZE, before });
      if (gen !== this.#destructionGen) return;
      this.destructionEntries = reset
        ? page.entries
        : [...this.destructionEntries, ...page.entries];
      this.destructionNextBefore = page.nextBefore ?? undefined;
      this.destructionsLoaded = true;
    } catch (error) {
      if (gen === this.#destructionGen) {
        if (reset) this.destructionsLoaded = false;
        if (!this.#intercept(error)) {
          this.destructionError = error;
          throw error;
        }
      }
    } finally {
      if (gen === this.#destructionGen) this.destructionLoading = false;
    }
  }
}
