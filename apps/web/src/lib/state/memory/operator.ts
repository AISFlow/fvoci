/**
 * In-memory SaaS operator compliance implementation (`/api/v1/operator/*`).
 * Mirrors server step-up auth (`password_confirmation_required`), mandatory
 * reasons, immutable audit/privilege/destruction logs, and cursor pagination.
 */
import { isGone } from '../../logic/users.ts';
import {
  BackendError,
  refusedMember,
  type AdminPrivilegePage,
  type OperatorAdminApi,
  type OperatorAuditEntry,
  type OperatorAuditInspectResult,
  type OperatorAuditPage,
  type OperatorAuditQuery,
  type OperatorOverview,
  type OperatorPolicies,
  type OperatorPoliciesRequest,
  type OperatorRegisterQuery,
  type OperatorSuspensionResult,
  type OperatorUserSearchResponse,
  type OperatorUserSummary,
  type PersonalDataPackage,
  type PrivacyDestructionPage,
  type User,
} from '../backend.ts';

import { buildPersonalDataPackage, sharedOrgsOf } from './privacy.ts';
import { fail } from './refuse.ts';
import { copy } from './shapes.ts';
import { eraseUser as eraseMemoryUser } from './users.ts';
import type { World } from './world.ts';

const STEP_UP_WINDOW_MS = 15 * 60 * 1000;
const DEFAULT_LIMIT = 50;
const MAX_LIMIT = 200;
const REASON_MAX_CHARS = 500;
const POLICY_MAX_CHARS = 64;
const QUERY_MAX_CHARS = 254;
function hasControlChar(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return true;
  }
  return false;
}

function checkTextField(field: string, raw: string, maxChars: number, required: boolean): string {
  const trimmed = raw.trim();
  if (required && trimmed === '') {
    throw new BackendError(400, {
      detail: `${field} is required`,
      errors: [refusedMember(field, `${field} is required`, 'required')],
    });
  }
  if (Array.from(trimmed).length > maxChars) {
    throw new BackendError(400, {
      detail: `${field} is too long`,
      errors: [refusedMember(field, `${field} must be at most ${maxChars} characters`, 'too_long')],
    });
  }
  if (hasControlChar(trimmed)) {
    throw new BackendError(400, {
      detail: `${field} has control characters`,
      errors: [refusedMember(field, `${field} contains control characters`, 'invalid_characters')],
    });
  }
  return trimmed;
}

/** Deterministic non-PII hex digest matching the `sha256:<64-hex>` wire shape for memory tests. */
async function digestRef(seed: string): Promise<string> {
  const data = new TextEncoder().encode(`fvoci:subject:${seed}`);
  const subtle = (globalThis.crypto as { subtle?: SubtleCrypto } | undefined)?.subtle;
  if (subtle) {
    const hash = await subtle.digest('SHA-256', data);
    const hex = [...new Uint8Array(hash)]
      .map((byte) => byte.toString(16).padStart(2, '0'))
      .join('');
    return `sha256:${hex}`;
  }
  let acc = 0x811c9dc5;
  for (const byte of data) acc = Math.imul(acc ^ byte, 0x01000193) >>> 0;
  return `sha256:${acc.toString(16).padStart(64, '0')}`;
}

function paginateByCursor<T extends { id: string; createdAt: number }>(
  items: readonly T[],
  query: OperatorRegisterQuery,
): { entries: T[]; nextBefore?: string } {
  const limit = Math.min(Math.max(query.limit ?? DEFAULT_LIMIT, 1), MAX_LIMIT);
  const sorted = [...items].sort(
    (a, b) => b.createdAt - a.createdAt || (b.id > a.id ? 1 : b.id < a.id ? -1 : 0),
  );
  let filtered = sorted;
  if (query.before) {
    const cursor = sorted.find((entry) => entry.id === query.before);
    if (!cursor) return { entries: [] };
    filtered = sorted.filter(
      (entry) =>
        entry.createdAt < cursor.createdAt ||
        (entry.createdAt === cursor.createdAt && entry.id < cursor.id),
    );
  }
  const hasMore = filtered.length > limit;
  const page = filtered.slice(0, limit).map(copy);
  const last = page[page.length - 1];
  return hasMore && last ? { entries: page, nextBefore: last.id } : { entries: page };
}

/** Seeds realistic initial compliance register rows on a memory `World` once if empty. */
export function ensureSeedComplianceLogs(world: World, adminId: string): void {
  if (world.adminPrivilegeLog.length === 0) {
    world.adminPrivilegeLog.push({
      id: world.newId(),
      actorUserId: null,
      actorChannel: 'bootstrap',
      targetUserId: adminId,
      granted: true,
      reason: 'initial instance bootstrap administrator',
      clientIp: '127.0.0.1',
      createdAt: world.users.get(adminId)?.createdAt ?? world.now(),
    });
  }
  if (world.operatorAuditLog.length === 0) {
    world.operatorAuditLog.push({
      id: world.newId(),
      actorUserId: adminId,
      actorChannel: 'web_admin',
      clientIp: '127.0.0.1',
      userAgent: 'fvoci-memory',
      action: 'update_policies',
      subjectUserId: null,
      targetOrgId: null,
      reason: 'initial baseline policy verification',
      outcome: 'succeeded',
      detail: {
        termsVersion: world.policies.termsVersion,
        privacyVersion: world.policies.privacyVersion,
      },
      createdAt: world.now(),
      inspectedAt: null,
      inspectedBy: null,
    });
  }
}

export class MemoryOperatorAdmin implements OperatorAdminApi {
  readonly #world: World;
  readonly #userId: string;

  constructor(world: World, userId: string) {
    this.#world = world;
    this.#userId = userId;
  }

  #requireStepUp(): User {
    const user = this.#world.users.get(this.#userId);
    if (!user || isGone(user)) fail(401, 'no session');
    if (user.processingSuspendedAt !== undefined) {
      throw new BackendError(403, {
        reason: 'processing_suspended',
        detail: 'processing is suspended for this account',
      });
    }
    if (user.isAdmin !== true) {
      throw new BackendError(403, {
        reason: 'admin_required',
        detail: 'only an administrator of the instance may do this',
      });
    }
    const confirmedAt = this.#world.passwordConfirmedAt.get(this.#userId);
    if (confirmedAt === undefined || this.#world.now() - confirmedAt > STEP_UP_WINDOW_MS) {
      throw new BackendError(403, {
        reason: 'password_confirmation_required',
        detail: 'recent password confirmation is required for operator endpoints',
      });
    }
    return user;
  }

  #recordAudit(
    action: string,
    reason: string,
    options: {
      subjectUserId?: string;
      targetOrgId?: string;
      outcome?: OperatorAuditEntry['outcome'];
      detail?: unknown;
    } = {},
  ): OperatorAuditEntry {
    const entry: OperatorAuditEntry = {
      id: this.#world.newId(),
      actorUserId: this.#userId,
      actorChannel: 'web_admin',
      clientIp: '127.0.0.1',
      userAgent: typeof navigator === 'undefined' ? 'memory-test' : navigator.userAgent,
      action,
      subjectUserId: options.subjectUserId ?? null,
      targetOrgId: options.targetOrgId ?? null,
      reason,
      outcome: options.outcome ?? 'succeeded',
      detail: options.detail ?? {},
      createdAt: this.#world.now(),
      inspectedAt: null,
      inspectedBy: null,
    };
    this.#world.operatorAuditLog.push(entry);
    return entry;
  }

  #summaryOf(user: User): OperatorUserSummary {
    return {
      id: user.id,
      username: user.username,
      email: user.email,
      displayName: user.displayName,
      isAdmin: user.isAdmin === true,
      emailVerifiedAt: this.#world.userEmailVerifiedAt.get(user.id) ?? null,
      createdAt: user.createdAt,
      deletedAt: user.deletedAt ?? null,
      deleteAfter: this.#world.userDeleteAfter.get(user.id) ?? null,
      processingSuspendedAt: user.processingSuspendedAt ?? null,
      processingSuspendedReason: this.#world.userSuspensionReason.get(user.id) ?? null,
      termsVersion: user.termsVersion ?? null,
      privacyVersion: user.privacyVersion ?? null,
      sharedOrganizations: sharedOrgsOf(this.#world, user.id).map((org) => ({
        orgId: org.id,
        name: org.name,
        role: org.role,
      })),
    };
  }

  async overview(): Promise<OperatorOverview> {
    this.#requireStepUp();
    const liveUsers = [...this.#world.users.values()].filter((user) => !isGone(user));
    const activeUserCount = liveUsers.filter((user) => user.deletedAt === undefined).length;
    const suspendedUserCount = liveUsers.filter(
      (user) => user.deletedAt === undefined && user.processingSuspendedAt !== undefined,
    ).length;
    const pendingDeletionUserCount = liveUsers.filter(
      (user) => user.deletedAt !== undefined,
    ).length;
    const sharedOrgIds = new Set<string>();
    for (const user of liveUsers) {
      for (const org of sharedOrgsOf(this.#world, user.id)) sharedOrgIds.add(org.id);
    }
    const uninspectedAuditCount = this.#world.operatorAuditLog.filter(
      (entry) => entry.inspectedAt === null || entry.inspectedAt === undefined,
    ).length;
    let lastAuditInspectedAt: number | null = null;
    for (const entry of this.#world.operatorAuditLog) {
      if (
        typeof entry.inspectedAt === 'number' &&
        (lastAuditInspectedAt === null || entry.inspectedAt > lastAuditInspectedAt)
      ) {
        lastAuditInspectedAt = entry.inspectedAt;
      }
    }
    return Promise.resolve({
      activeUserCount,
      suspendedUserCount,
      pendingDeletionUserCount,
      sharedOrganizationCount: sharedOrgIds.size,
      uninspectedAuditCount,
      lastAuditInspectedAt,
      termsVersion: this.#world.policies.termsVersion,
      privacyVersion: this.#world.policies.privacyVersion,
      policyUpdatedAt: this.#world.policies.policyUpdatedAt ?? null,
    });
  }

  async updatePolicies(request: OperatorPoliciesRequest): Promise<OperatorPolicies> {
    this.#requireStepUp();
    const reason = checkTextField('reason', request.reason, REASON_MAX_CHARS, true);
    const termsVersion = checkTextField(
      'termsVersion',
      request.termsVersion,
      POLICY_MAX_CHARS,
      false,
    );
    const privacyVersion = checkTextField(
      'privacyVersion',
      request.privacyVersion,
      POLICY_MAX_CHARS,
      false,
    );
    const now = this.#world.now();
    this.#world.policies = { termsVersion, privacyVersion, policyUpdatedAt: now };
    this.#recordAudit('update_policies', reason, { detail: { termsVersion, privacyVersion } });
    return Promise.resolve(copy(this.#world.policies));
  }

  async searchUsers(query: string, reason: string): Promise<OperatorUserSearchResponse> {
    this.#requireStepUp();
    const validReason = checkTextField('reason', reason, REASON_MAX_CHARS, true);
    const needle = checkTextField('query', query, QUERY_MAX_CHARS, true).toLowerCase();
    const matches = [...this.#world.users.values()]
      .filter(
        (user) =>
          !isGone(user) &&
          (user.id.toLowerCase().includes(needle) ||
            user.username.toLowerCase().includes(needle) ||
            user.email.toLowerCase().includes(needle) ||
            user.displayName.toLowerCase().includes(needle)),
      )
      .slice(0, 50)
      .map((user) => this.#summaryOf(user));
    this.#recordAudit('search_users', validReason, { detail: { resultCount: matches.length } });
    return Promise.resolve({ users: copy(matches) });
  }

  async personalDataPackage(userId: string, reason: string): Promise<PersonalDataPackage> {
    this.#requireStepUp();
    const validReason = checkTextField('reason', reason, REASON_MAX_CHARS, true);
    const pkg = buildPersonalDataPackage(this.#world, userId);
    this.#recordAudit('export_personal_data_package', validReason, { subjectUserId: userId });
    return Promise.resolve(copy(pkg));
  }

  #otherActiveAdminCount(excludeUserId: string): number {
    return [...this.#world.users.values()].filter(
      (u) =>
        u.id !== excludeUserId &&
        !isGone(u) &&
        u.deletedAt === undefined &&
        u.processingSuspendedAt === undefined &&
        u.isAdmin === true,
    ).length;
  }

  #checkErasable(userId: string): User {
    const target = this.#world.users.get(userId);
    if (!target || isGone(target)) fail(404, 'no such user');
    if (target.isAdmin === true && this.#otherActiveAdminCount(userId) === 0) {
      throw new BackendError(409, {
        reason: 'last_admin',
        detail: 'cannot erase the last active instance administrator',
      });
    }
    return target;
  }

  async setSuspension(
    userId: string,
    suspended: boolean,
    reason: string,
  ): Promise<OperatorSuspensionResult> {
    this.#requireStepUp();
    const validReason = checkTextField('reason', reason, REASON_MAX_CHARS, true);
    const target = this.#world.users.get(userId);
    if (!target || isGone(target)) fail(404, 'no such user');
    if (suspended && target.isAdmin === true && this.#otherActiveAdminCount(userId) === 0) {
      throw new BackendError(409, {
        reason: 'last_admin',
        detail: 'the instance must keep an active administrator',
      });
    }
    if (suspended) {
      const now = this.#world.now();
      target.processingSuspendedAt = now;
      this.#world.userSuspensionReason.set(userId, validReason);
    } else {
      target.processingSuspendedAt = undefined;
      this.#world.userSuspensionReason.delete(userId);
    }
    this.#recordAudit(
      suspended ? 'suspend_user_processing' : 'resume_user_processing',
      validReason,
      {
        subjectUserId: userId,
      },
    );
    return Promise.resolve({
      userId,
      processingSuspendedAt: target.processingSuspendedAt ?? null,
      processingSuspendedReason: this.#world.userSuspensionReason.get(userId) ?? null,
    });
  }

  async verifyEmail(userId: string, reason: string): Promise<void> {
    this.#requireStepUp();
    const validReason = checkTextField('reason', reason, REASON_MAX_CHARS, true);
    const target = this.#world.users.get(userId);
    if (!target || isGone(target)) fail(404, 'no such user');
    this.#world.userEmailVerifiedAt.set(userId, this.#world.now());
    this.#recordAudit('verify_user_email', validReason, { subjectUserId: userId });
    return Promise.resolve();
  }

  async eraseUser(userId: string, reason: string): Promise<void> {
    this.#requireStepUp();
    const validReason = checkTextField('reason', reason, REASON_MAX_CHARS, true);
    this.#checkErasable(userId);
    const subjectRef = await digestRef(userId);
    const target = this.#checkErasable(userId);
    const wasAdmin = target.isAdmin === true;
    const now = this.#world.now();
    eraseMemoryUser(this.#world, userId);
    this.#world.userEmailVerifiedAt.delete(userId);
    this.#world.userSuspensionReason.delete(userId);
    this.#world.userDeleteAfter.delete(userId);
    if (wasAdmin) {
      this.#world.adminPrivilegeLog.push({
        id: this.#world.newId(),
        actorUserId: this.#userId,
        actorChannel: 'erasure',
        targetUserId: userId,
        granted: false,
        reason: validReason,
        clientIp: '127.0.0.1',
        createdAt: now,
      });
    }
    this.#world.privacyDestructionLog.push({
      id: this.#world.newId(),
      subjectRef,
      kind: 'account_erased_operator',
      actorChannel: 'web_admin',
      actorUserId: this.#userId,
      reason: validReason,
      destroyedItems: { account: 1, sessions: 1, personalSpace: 1 },
      createdAt: now,
    });
    this.#recordAudit('erase_user', validReason, {
      subjectUserId: userId,
      detail: { subjectRef },
    });
  }

  async releaseOrgSso(orgId: string, reason: string): Promise<void> {
    this.#requireStepUp();
    const validReason = checkTextField('reason', reason, REASON_MAX_CHARS, true);
    const knownShared = new Set<string>();
    for (const user of this.#world.users.values()) {
      for (const org of sharedOrgsOf(this.#world, user.id)) knownShared.add(org.id);
    }
    if (!knownShared.has(orgId.trim())) fail(404, 'no such shared organization');
    this.#world.orgSsoRequired.set(orgId.trim(), false);
    this.#recordAudit('release_org_sso', validReason, { targetOrgId: orgId.trim() });
    return Promise.resolve();
  }

  async listAudit(query: OperatorAuditQuery = {}): Promise<OperatorAuditPage> {
    this.#requireStepUp();
    const source = query.uninspectedOnly
      ? this.#world.operatorAuditLog.filter(
          (entry) => entry.inspectedAt === null || entry.inspectedAt === undefined,
        )
      : this.#world.operatorAuditLog;
    return Promise.resolve(paginateByCursor(source, query));
  }

  async inspectAudit(upToId: string, note: string): Promise<OperatorAuditInspectResult> {
    this.#requireStepUp();
    const trimmedId = upToId.trim();
    const cursor = this.#world.operatorAuditLog.find((entry) => entry.id === trimmedId);
    if (!cursor) fail(404, 'operator audit entry not found');
    const validNote = checkTextField('note', note, REASON_MAX_CHARS, false);
    const now = this.#world.now();
    let inspectedCount = 0;
    for (const entry of this.#world.operatorAuditLog) {
      const eligible =
        (entry.inspectedAt === null || entry.inspectedAt === undefined) &&
        (entry.createdAt < cursor.createdAt ||
          (entry.createdAt === cursor.createdAt && entry.id <= cursor.id));
      if (eligible) {
        entry.inspectedAt = now;
        entry.inspectedBy = this.#userId;
        inspectedCount += 1;
      }
    }
    this.#recordAudit(
      'inspect_audit_log',
      validNote || 'monthly operator audit log inspection sign-off',
      { detail: { upToId: trimmedId, inspectedCount } },
    );
    return Promise.resolve({ inspectedCount, inspectedAt: now });
  }

  async listPrivileges(query: OperatorRegisterQuery = {}): Promise<AdminPrivilegePage> {
    this.#requireStepUp();
    const page = paginateByCursor(this.#world.adminPrivilegeLog, query);
    this.#recordAudit('list_privilege_register', 'list admin privilege register', {
      detail: { entryCount: page.entries.length },
    });
    return Promise.resolve(page);
  }

  async listDestructions(query: OperatorRegisterQuery = {}): Promise<PrivacyDestructionPage> {
    this.#requireStepUp();
    return Promise.resolve(paginateByCursor(this.#world.privacyDestructionLog, query));
  }
}
