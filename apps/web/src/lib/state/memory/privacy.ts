/**
 * In-memory implementation of data-subject PIPA compliance endpoints
 * (`GET /users/me/personal-data`, `POST /users/me/consent`, `legalPolicy`).
 */
import { legalPolicyOf, type LegalPolicy } from '../../logic/legal-links.ts';
import { emptyName } from '../../logic/person-names.ts';
import { isGone } from '../../logic/users.ts';
import {
  BackendError,
  refusedMember,
  type ConsentRecord,
  type InvalidInput,
  type PersonalDataPackage,
  type PersonalPrivacy,
  type ReconsentRequest,
  type User,
} from '../backend.ts';

import { fail } from './refuse.ts';
import { copy } from './shapes.ts';
import { organizationsOf } from './spaces.ts';
import type { World } from './world.ts';

/** Fallback shared organization ID when `world.workspace.orgId` is not explicitly seeded. */
export const MEMORY_SHARED_ORG_ID = '01930000-0000-7000-8000-00000000f001';

/** Shared organizations a user belongs to in the memory world (never personal spaces). */
export function sharedOrgsOf(
  world: World,
  userId: string,
): { id: string; name: string; role: 'admin' | 'member' }[] {
  const explicit = organizationsOf(world, userId);
  if (explicit.length > 0) return explicit;
  if (world.workspace.kind !== 'personal' && world.workspaceMembers.has(userId)) {
    const user = world.users.get(userId);
    return [
      {
        id: world.workspace.orgId ?? MEMORY_SHARED_ORG_ID,
        name: world.workspace.title || 'fvoci',
        role: user?.isAdmin ? 'admin' : 'member',
      },
    ];
  }
  return [];
}

/** Builds a PIPA Article 35 personal data metadata package (0% customer content/personal spaces). */
export function buildPersonalDataPackage(world: World, userId: string): PersonalDataPackage {
  const user = world.users.get(userId);
  if (!user || isGone(user)) fail(404, 'no such user');
  const now = world.now();
  const orgs = sharedOrgsOf(world, userId);
  const sharedOrgId = world.workspace.orgId ?? orgs[0]?.id ?? MEMORY_SHARED_ORG_ID;
  const role: 'admin' | 'member' = user.isAdmin ? 'admin' : 'member';
  const workspaces =
    world.workspace.kind !== 'personal' && world.workspaceMembers.has(userId)
      ? [
          {
            id: world.workspace.id,
            orgId: sharedOrgId,
            name: world.workspace.title || 'fvoci',
            role,
            joinedAt: user.createdAt,
          },
        ]
      : [];
  const name = user.name ?? emptyName();
  return {
    exportedAt: now,
    account: {
      ...copy(name),
      id: user.id,
      username: user.username,
      email: user.email,
      emailVerifiedAt: world.userEmailVerifiedAt.get(user.id) ?? null,
      displayName: user.displayName,
      isAdmin: user.isAdmin === true,
      createdAt: user.createdAt,
      updatedAt: user.updatedAt,
      deletedAt: user.deletedAt ?? null,
      deleteAfter: world.userDeleteAfter.get(user.id) ?? null,
      termsVersion: user.termsVersion ?? null,
      termsAcceptedAt: user.termsAcceptedAt ?? null,
      privacyVersion: user.privacyVersion ?? null,
      privacyAcceptedAt: user.privacyAcceptedAt ?? null,
      ageConfirmedAt: user.ageConfirmedAt ?? null,
      processingSuspendedAt: user.processingSuspendedAt ?? null,
    },
    identities: [],
    sessions: [
      {
        id: `session-${user.id.slice(-12)}`,
        userAgent: typeof navigator === 'undefined' ? 'memory-test' : navigator.userAgent,
        createdAt: user.createdAt,
        lastUsedAt: now,
        expiresAt: now + 30 * 24 * 60 * 60 * 1000,
      },
    ],
    apiTokens: [],
    consents: copy(world.consents.get(user.id) ?? []),
    organizations: orgs.map((org) => ({
      id: org.id,
      name: org.name,
      role: org.role,
      joinedAt: user.createdAt,
    })),
    workspaces,
    // The memory world keeps no invitation an account was made with: each signed up.
    collectionNotice: {
      sources: [{ kind: 'direct', firstAt: user.createdAt }],
      suspensionRight: {
        law: 'pipa_article_37',
        privacyUrl: world.legalUrls.privacyUrl,
        suspendedAt: user.processingSuspendedAt ?? null,
      },
    },
  };
}

export class MemoryPrivacy implements PersonalPrivacy {
  readonly #world: World;
  readonly #userId: string;
  readonly #gate: () => Promise<void>;

  constructor(world: World, userId: string, gate: () => Promise<void>) {
    this.#world = world;
    this.#userId = userId;
    this.#gate = gate;
  }

  async legalPolicy(): Promise<LegalPolicy> {
    await this.#gate();
    return legalPolicyOf({
      termsUrl: this.#world.legalUrls.termsUrl,
      privacyUrl: this.#world.legalUrls.privacyUrl,
      termsVersion: this.#world.policies.termsVersion,
      privacyVersion: this.#world.policies.privacyVersion,
    });
  }

  async personalData(): Promise<PersonalDataPackage> {
    await this.#gate();
    return copy(buildPersonalDataPackage(this.#world, this.#userId));
  }

  async reconsent(request: ReconsentRequest): Promise<User> {
    await this.#gate();
    const user = this.#world.users.get(this.#userId);
    if (!user || isGone(user)) fail(404, 'no such user');
    const policies = this.#world.policies;
    const termsRequired =
      this.#world.legalUrls.termsUrl !== null || policies.termsVersion.trim() !== '';
    const privacyRequired =
      this.#world.legalUrls.privacyUrl !== null || policies.privacyVersion.trim() !== '';
    const ageRequired = termsRequired || privacyRequired;
    const errors: InvalidInput[] = [];
    if (termsRequired && !request.acceptedTerms) {
      errors.push(refusedMember('acceptedTerms', 'terms agreement is required', 'required'));
    }
    if (privacyRequired && !request.acceptedPrivacy) {
      errors.push(refusedMember('acceptedPrivacy', 'privacy agreement is required', 'required'));
    }
    if (ageRequired && !request.confirmedAge) {
      errors.push(refusedMember('confirmedAge', 'age 14+ confirmation is required', 'required'));
    }
    if (
      !termsRequired &&
      !privacyRequired &&
      !request.acceptedTerms &&
      !request.acceptedPrivacy &&
      !request.confirmedAge
    ) {
      errors.push(
        refusedMember('acceptedTerms', 'at least one consent confirmation is required', 'required'),
      );
    }
    if (errors.length > 0) {
      throw new BackendError(400, { detail: 'consent confirmation incomplete', errors });
    }
    const now = this.#world.now();
    if (request.acceptedTerms) {
      user.termsVersion = policies.termsVersion;
      user.termsAcceptedAt = now;
    }
    if (request.acceptedPrivacy) {
      user.privacyVersion = policies.privacyVersion;
      user.privacyAcceptedAt = now;
    }
    if (request.confirmedAge) {
      user.ageConfirmedAt = now;
    }
    user.updatedAt = now;
    const record: ConsentRecord = {
      id: this.#world.newId(),
      termsVersion: request.acceptedTerms ? policies.termsVersion : '',
      privacyVersion: request.acceptedPrivacy ? policies.privacyVersion : '',
      ageConfirmed: request.confirmedAge,
      source: 'reconsent',
      createdAt: now,
    };
    const existing = this.#world.consents.get(user.id) ?? [];
    this.#world.consents.set(user.id, [record, ...existing]);
    return copy(user);
  }
}
