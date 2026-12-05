/**
 * State & in-memory backend tests for PIPA compliance:
 * - Data-subject personal data export, explicit re-consent, and processing suspension
 * - Operator console step-up password gate, mandatory reasons, 5 statutory actions,
 *   monthly inspection sign-off, policy updates, and immutable registers.
 */
import { describe, expect, it, vi } from 'vitest';

import { isGone } from '$lib/logic/users.ts';
import { confirmPassword, recordReconsent } from '$lib/state/account.ts';
import {
  BackendError,
  isBackendError,
  type OperatorAuditPage,
  type OperatorOverview,
  type OperatorUserSearchResponse,
} from '$lib/state/backend.ts';
import { Workspace } from '$lib/state/workspace.svelte.ts';
import { MemoryBackend } from '$lib/state/memory/backend.ts';
import { ensureSeedComplianceLogs, MemoryOperatorAdmin } from '$lib/state/memory/operator.ts';
import { buildPersonalDataPackage } from '$lib/state/memory/privacy.ts';
import { loadTemplates, seedWorld } from '$lib/state/memory/seed.ts';
import { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function setupComplianceWorld() {
  const { world, readerId } = seedWorld(await loadTemplates());
  world.passwords.set(readerId, 'operator-pass-1234');
  world.legalUrls = { termsUrl: '/terms', privacyUrl: '/privacy' };
  world.policies = {
    termsVersion: '2026-04-01',
    privacyVersion: '2026-04-01',
    policyUpdatedAt: world.now(),
  };
  const reader = world.users.get(readerId);
  if (!reader) throw new Error('expected reader user');
  reader.termsVersion = '2026-01-01';
  reader.privacyVersion = '2026-01-01';
  ensureSeedComplianceLogs(world, readerId);
  const backend = new MemoryBackend(world, readerId);
  const operatorApi = new MemoryOperatorAdmin(world, readerId);
  const otherId = [...world.users.keys()].find((id) => id !== readerId);
  if (!otherId) throw new Error('expected second user');
  return { world, readerId, otherId, backend, operatorApi };
}

describe('PIPA data-subject privacy and operator compliance state', () => {
  it('exports personal data without leaking private diary/board bodies and records re-consent', async () => {
    const { backend } = await setupComplianceWorld();
    const workspace = new Workspace({ backend, locale: () => 'en' });
    await workspace.load();
    expect(workspace.status).toBe('ready');

    const pkg = await backend.privacy.personalData();
    expect(pkg.account.id).toBe(workspace.me?.id);
    expect(pkg.account.username).toBe('hana');
    expect(pkg.organizations.length).toBeGreaterThanOrEqual(1);
    const sharedOrgIds = new Set(pkg.organizations.map((org) => org.id));
    expect(pkg.workspaces.every((ws) => sharedOrgIds.has(ws.orgId))).toBe(true);

    const updated = await recordReconsent(workspace, (req) => backend.privacy.reconsent(req), {
      acceptedTerms: true,
      acceptedPrivacy: true,
      confirmedAge: true,
    });
    expect(updated.termsVersion).toBe('2026-04-01');
    expect(updated.privacyVersion).toBe('2026-04-01');
    expect(workspace.me?.termsVersion).toBe('2026-04-01');
    expect(workspace.me?.privacyVersion).toBe('2026-04-01');
    expect(workspace.me?.ageConfirmedAt).toBeDefined();

    const pkgAfter = await backend.privacy.personalData();
    expect(pkgAfter.consents.some((c) => c.source === 'reconsent')).toBe(true);
    workspace.close();
  });

  it('keeps a processing-suspended account in ready status with empty workspaces so export/deletion remains reachable', async () => {
    const { world, readerId, backend } = await setupComplianceWorld();
    const reader = world.users.get(readerId);
    if (!reader) throw new Error('expected reader user');
    reader.processingSuspendedAt = world.now();

    const workspace = new Workspace({ backend, locale: () => 'en' });
    await workspace.load();
    expect(workspace.status).toBe('ready');
    expect(workspace.me?.processingSuspendedAt).toBeDefined();
    expect(workspace.workspaces).toEqual([]);

    // Data-subject export still succeeds while suspended.
    const pkg = await backend.privacy.personalData();
    expect(pkg.account.processingSuspendedAt).toBeDefined();

    // `boards()` in MemoryBackend also enforces `processing_suspended` (403) like the real server.
    await expect(backend.boards(world.workspace.id)).rejects.toMatchObject({
      status: 403,
      reason: 'processing_suspended',
    });
    workspace.close();
  });

  it('retries blocked session bootstrap reads when processing_suspended is lifted before me() resumes', async () => {
    const { world, readerId, backend } = await setupComplianceWorld();
    const reader = world.users.get(readerId);
    if (!reader) throw new Error('expected reader user');

    const origWorkspaces = backend.workspaces.bind(backend);
    const origSettings = backend.settings.bind(backend);
    const origRetention = backend.trashRetentionDays.bind(backend);
    let wsCalls = 0;
    let settingsCalls = 0;
    let retentionCalls = 0;

    // First attempt hits 403 `processing_suspended`; suspension is lifted before `me()` re-check runs.
    vi.spyOn(backend, 'workspaces').mockImplementation(async () => {
      wsCalls += 1;
      if (wsCalls === 1) throw new BackendError(403, { reason: 'processing_suspended' });
      return origWorkspaces();
    });
    vi.spyOn(backend, 'settings').mockImplementation(async () => {
      settingsCalls += 1;
      if (settingsCalls === 1) throw new BackendError(403, { reason: 'processing_suspended' });
      return origSettings();
    });
    vi.spyOn(backend, 'trashRetentionDays').mockImplementation(async () => {
      retentionCalls += 1;
      if (retentionCalls === 1) throw new BackendError(403, { reason: 'processing_suspended' });
      return origRetention();
    });

    const workspace = new Workspace({ backend, locale: () => 'en' });
    await workspace.load();

    expect(wsCalls).toBe(2);
    expect(settingsCalls).toBe(2);
    expect(retentionCalls).toBe(2);
    expect(workspace.status).toBe('ready');
    expect(workspace.me?.processingSuspendedAt).toBeUndefined();
    expect(workspace.workspaces.length).toBeGreaterThan(0);
    expect(workspace.entered).toBe('ready');
    workspace.close();
  });

  it('clears workspaces when re-suspended during retry and never fabricates processingSuspendedAt when rechecked is active', async () => {
    // (a) Re-suspended during retry (`workspaces` succeeded on retry, `settings` hit 403, `rechecked` confirms suspension):
    //     final return invariant clears `workspaces` to `[]`.
    {
      const { world, readerId, backend } = await setupComplianceWorld();
      const reader = world.users.get(readerId);
      if (!reader) throw new Error('expected reader user');

      const origMe = backend.me.bind(backend);
      const origWorkspaces = backend.workspaces.bind(backend);
      let meCalls = 0;
      let wsCalls = 0;
      vi.spyOn(backend, 'me').mockImplementation(async () => {
        meCalls += 1;
        const base = await origMe();
        if (meCalls <= 2) return { ...base, processingSuspendedAt: undefined };
        return { ...base, processingSuspendedAt: 1770000000000 };
      });
      vi.spyOn(backend, 'workspaces').mockImplementation(async () => {
        wsCalls += 1;
        if (wsCalls === 1) throw new BackendError(403, { reason: 'processing_suspended' });
        return origWorkspaces();
      });
      vi.spyOn(backend, 'settings').mockRejectedValue(
        new BackendError(403, { reason: 'processing_suspended' }),
      );

      const workspace = new Workspace({ backend, locale: () => 'en' });
      await workspace.load();
      expect(meCalls).toBe(3);
      expect(workspace.status).toBe('ready');
      expect(workspace.me?.processingSuspendedAt).toBe(1770000000000);
      expect(workspace.workspaces).toEqual([]);
      workspace.close();
    }

    // (b) Active `rechecked` after transient retry 403: re-fetches directly without fabricating `processingSuspendedAt`,
    //     and propagates genuine errors into `load()`'s error state if still failing.
    {
      const { backend } = await setupComplianceWorld();
      const origWorkspaces = backend.workspaces.bind(backend);
      const origSettings = backend.settings.bind(backend);
      let wsCalls = 0;
      let settingsCalls = 0;

      vi.spyOn(backend, 'workspaces').mockImplementation(async () => {
        wsCalls += 1;
        if (wsCalls <= 2) throw new BackendError(403, { reason: 'processing_suspended' });
        return origWorkspaces();
      });
      vi.spyOn(backend, 'settings').mockImplementation(async () => {
        settingsCalls += 1;
        if (settingsCalls <= 2) throw new BackendError(403, { reason: 'processing_suspended' });
        return origSettings();
      });

      const workspace = new Workspace({ backend, locale: () => 'en' });
      await workspace.load();
      expect(wsCalls).toBe(3);
      expect(settingsCalls).toBe(3);
      expect(workspace.status).toBe('ready');
      expect(workspace.me?.processingSuspendedAt).toBeUndefined();
      expect(workspace.workspaces.length).toBeGreaterThan(0);
      workspace.close();
    }

    // (b2) Transient `me()` failure propagates into `load()` failure instead of fabricating `processingSuspendedAt`.
    {
      const { backend } = await setupComplianceWorld();
      const origMe = backend.me.bind(backend);
      let meCalls = 0;
      vi.spyOn(backend, 'me').mockImplementation(async () => {
        meCalls += 1;
        if (meCalls === 1) return origMe();
        throw new BackendError(503);
      });
      vi.spyOn(backend, 'workspaces').mockRejectedValue(
        new BackendError(403, { reason: 'processing_suspended' }),
      );

      const workspace = new Workspace({ backend, locale: () => 'en' });
      await workspace.load();
      expect(workspace.status).toBe('failed');
      expect(workspace.me?.processingSuspendedAt).toBeUndefined();
      expect(workspace.problems.some((p) => p.action === 'load')).toBe(true);
      workspace.close();
    }
  });

  it('enforces admin_required and step-up password confirmation before unlocking OperatorAdminStore', async () => {
    const { world, readerId, otherId, backend, operatorApi } = await setupComplianceWorld();
    const nonAdminApi = new MemoryOperatorAdmin(world, otherId);
    const nonAdminStore = new OperatorAdminStore(nonAdminApi);
    await nonAdminStore.load();
    expect(nonAdminStore.status).toBe('forbidden');

    const onPoliciesUpdated = vi.fn();
    const workspace = new Workspace({ backend, locale: () => 'en' });
    await workspace.load();
    const store = new OperatorAdminStore(operatorApi, {
      report: (action, error) => {
        workspace.report(action, error);
      },
      onPoliciesUpdated,
    });
    await store.load();
    expect(store.status).toBe('stepUp');

    // Wrong password rejects cleanly.
    await expect(confirmPassword(workspace, 'wrong-password')).rejects.toMatchObject({
      status: 400,
      reason: 'invalid_credentials',
    });

    // Correct password unlocks the console.
    await confirmPassword(workspace, 'operator-pass-1234');
    await store.afterStepUpConfirmed();
    expect(store.status).toBe('ready');
    expect(store.overview?.activeUserCount).toBeGreaterThanOrEqual(2);
    expect(store.overview?.uninspectedAuditCount).toBeGreaterThan(0);

    // Monthly inspection signs off prior rows and records the inspection audit event itself.
    const inspected = await store.inspectAudit('Monthly review completed');
    expect(inspected?.inspectedCount).toBeGreaterThan(0);
    expect(store.overview?.lastAuditInspectedAt).toBeTruthy();

    // Policy version update fires callback and logs an audit row.
    const policies = await store.updatePolicies('2026-05-01', '2026-05-01', 'PIPA revision');
    expect(policies?.termsVersion).toBe('2026-05-01');
    expect(onPoliciesUpdated).toHaveBeenCalledOnce();
    expect(store.overview?.uninspectedAuditCount).toBeGreaterThan(0);

    // Mandatory reason is enforced on search.
    await expect(store.searchUsers('minjun', '   ')).rejects.toSatisfy(
      (err: unknown) => isBackendError(err) && err.status === 400,
    );

    // Search, export, suspend/resume, verify email, SSO release, and immediate erasure.
    const other = world.users.get(otherId);
    if (!other) throw new Error('expected second user');
    const otherEmail = other.email;
    world.userEmailVerifiedAt.delete(otherId);
    const found = await store.searchUsers(other.username, 'Ticket #101');
    expect(found?.map((u) => u.id)).toContain(otherId);
    store.selectedUserId = otherId;
    expect(store.selectedUser?.id).toBe(otherId);

    const exported = await store.exportPersonalDataPackage(otherId, 'PIPA Art. 35 disclosure');
    expect(exported?.account.id).toBe(otherId);

    const suspended = await store.setSuspension(otherId, true, 'PIPA Art. 37 request');
    expect(suspended?.processingSuspendedAt).toBeTruthy();
    expect(store.selectedUser?.processingSuspendedAt).toBeTruthy();

    const resumed = await store.setSuspension(otherId, false, 'Request withdrawn');
    expect(resumed?.processingSuspendedAt).toBeNull();

    expect(await store.verifyEmail(otherId, 'Delivery bounce override')).toBe(true);
    expect(store.selectedUser?.emailVerifiedAt).toBeTruthy();

    const sharedOrgId = exported?.organizations[0]?.id;
    if (!sharedOrgId) throw new Error('expected shared organization');
    expect(await store.releaseOrgSso(sharedOrgId, 'IdP outage #42')).toBe(true);
    await expect(
      store.releaseOrgSso('00000000-0000-7000-8000-000000000000', 'bad'),
    ).rejects.toMatchObject({
      status: 404,
    });

    // Cannot erase the last instance admin.
    await expect(store.eraseUser(readerId, 'self erase attempt')).rejects.toMatchObject({
      status: 409,
      reason: 'last_admin',
    });

    // Immediate erasure scrubs PII from the user and records a de-identified SHA-256 destruction row.
    expect(await store.eraseUser(otherId, 'PIPA Art. 36 erasure')).toBe(true);
    const erased = world.users.get(otherId);
    expect(erased !== undefined && isGone(erased)).toBe(true);
    expect(erased?.email).toBe('');

    await store.loadDestructions({ reset: true });
    expect(store.destructionEntries[0]?.kind).toBe('account_erased_operator');
    expect(store.destructionEntries[0]?.subjectRef).toMatch(/^sha256:[0-9a-f]{64}$/);
    expect(JSON.stringify(store.destructionEntries[0])).not.toContain(otherEmail);

    await store.loadAudit({ reset: true });
    expect(store.auditEntries.length).toBeGreaterThan(5);
    await store.loadPrivileges({ reset: true });
    expect(store.privilegeEntries.length).toBeGreaterThanOrEqual(1);

    workspace.close();
  });

  it('preserves newer latestUninspectedId across overlapping refreshOverview calls and never wedges load()', async () => {
    const { world, readerId, operatorApi } = await setupComplianceWorld();
    world.passwordConfirmedAt.set(readerId, world.now());

    const baseOverview = await operatorApi.overview();
    const overview1 = deferred<OperatorOverview>();
    const overview2 = deferred<OperatorOverview>();
    const audit1 = deferred<OperatorAuditPage>();
    const audit2 = deferred<OperatorAuditPage>();

    const overviewSpy = vi
      .spyOn(operatorApi, 'overview')
      .mockReturnValueOnce(overview1.promise)
      .mockReturnValueOnce(overview2.promise);
    vi.spyOn(operatorApi, 'listAudit')
      .mockReturnValueOnce(audit1.promise)
      .mockReturnValueOnce(audit2.promise);

    const store = new OperatorAdminStore(operatorApi);
    const loadPromise = store.load();
    const refreshPromise = store.refreshOverview();

    overview1.resolve({ ...baseOverview, uninspectedAuditCount: 1 });
    await Promise.resolve();
    overview2.resolve({ ...baseOverview, uninspectedAuditCount: 2 });
    await Promise.resolve();

    const newerEntry = {
      id: 'audit-newer-cursor',
      actorUserId: readerId,
      actorChannel: 'web_admin' as const,
      clientIp: '127.0.0.1',
      userAgent: 'test',
      action: 'search_users',
      subjectUserId: null,
      targetOrgId: null,
      reason: 'newer',
      outcome: 'succeeded' as const,
      detail: {},
      createdAt: world.now(),
      inspectedAt: null,
      inspectedBy: null,
    };
    audit2.resolve({ entries: [newerEntry] });
    await refreshPromise;
    expect(store.latestUninspectedId).toBe('audit-newer-cursor');

    // Stale first load finishes late: must NOT clobber latestUninspectedId and must finish ready.
    audit1.resolve({ entries: [] });
    await loadPromise;
    expect(store.status).toBe('ready');
    expect(store.latestUninspectedId).toBe('audit-newer-cursor');
    expect(store.overview?.uninspectedAuditCount).toBe(2);

    // Two overlapping refreshOverview calls: stale #1 resolving late must preserve #2's cursor.
    const rOverview1 = deferred<OperatorOverview>();
    const rOverview2 = deferred<OperatorOverview>();
    const rAudit1 = deferred<OperatorAuditPage>();
    const rAudit2 = deferred<OperatorAuditPage>();
    const audit1Called = deferred<undefined>();
    overviewSpy.mockReturnValueOnce(rOverview1.promise).mockReturnValueOnce(rOverview2.promise);
    vi.spyOn(operatorApi, 'listAudit')
      .mockImplementationOnce(() => {
        audit1Called.resolve(undefined);
        return rAudit1.promise;
      })
      .mockReturnValueOnce(rAudit2.promise);

    const p1 = store.refreshOverview();
    rOverview1.resolve({ ...baseOverview, uninspectedAuditCount: 3 });
    await audit1Called.promise;

    const p2 = store.refreshOverview();
    rOverview2.resolve({ ...baseOverview, uninspectedAuditCount: 4 });
    await Promise.resolve();
    rAudit2.resolve({ entries: [{ ...newerEntry, id: 'audit-latest-4' }] });
    await p2;
    expect(store.latestUninspectedId).toBe('audit-latest-4');

    rAudit1.resolve({ entries: [{ ...newerEntry, id: 'audit-stale-3' }] });
    await p1;
    expect(store.latestUninspectedId).toBe('audit-latest-4');
    expect(store.overview?.uninspectedAuditCount).toBe(4);
  });

  it('keeps auditUninspectedOnly synced on error, refreshes empty destructions on erase, and isolates post-erasure refresh failures', async () => {
    const { world, readerId, otherId, operatorApi } = await setupComplianceWorld();
    world.passwordConfirmedAt.set(readerId, world.now());

    const store = new OperatorAdminStore(operatorApi);
    await store.load();
    await store.loadAudit({ reset: true });
    expect(store.auditUninspectedOnly).toBe(false);

    // Failing toggle must NOT commit auditUninspectedOnly = true.
    vi.spyOn(operatorApi, 'listAudit').mockRejectedValueOnce(new BackendError(500));
    await expect(store.loadAudit({ reset: true, uninspectedOnly: true })).rejects.toMatchObject({
      status: 500,
    });
    expect(store.auditUninspectedOnly).toBe(false);
    expect(store.auditError).toBeInstanceOf(BackendError);

    // Tab 4 loaded while empty (0 entries): erasing a user still refreshes Tab 4.
    await store.loadDestructions({ reset: true });
    expect(store.destructionsLoaded).toBe(true);
    expect(store.destructionEntries).toHaveLength(0);

    expect(await store.eraseUser(otherId, 'PIPA Art. 36 erasure')).toBe(true);
    expect(store.destructionEntries).toHaveLength(1);
    expect(store.destructionEntries[0]?.kind).toBe('account_erased_operator');

    // If post-erasure destruction refresh fails, eraseUser still reports true and surfaces destructionError.
    const thirdId = [...world.users.keys()].find((id) => id !== readerId && id !== otherId);
    if (!thirdId) throw new Error('expected third user');
    vi.spyOn(operatorApi, 'listDestructions').mockRejectedValueOnce(new BackendError(503));
    expect(await store.eraseUser(thirdId, 'PIPA Art. 36 second erasure')).toBe(true);
    expect(store.destructionError).toBeInstanceOf(BackendError);
    expect(store.destructionsLoaded).toBe(false);
  });

  it('re-checks active unsuspended admin count after await in MemoryOperatorAdmin.eraseUser and prefers workspace.orgId in buildPersonalDataPackage', async () => {
    const { world, readerId, otherId, operatorApi } = await setupComplianceWorld();
    world.passwordConfirmedAt.set(readerId, world.now());

    // Sole active admin cannot be suspended.
    await expect(
      operatorApi.setSuspension(readerId, true, 'suspend sole admin'),
    ).rejects.toMatchObject({
      status: 409,
      reason: 'last_admin',
    });

    // Two active admins: concurrent eraseUser must reject the second with 409 last_admin.
    const secondAdmin = world.users.get(otherId);
    if (!secondAdmin) throw new Error('expected second user');
    secondAdmin.isAdmin = true;

    const results = await Promise.allSettled([
      operatorApi.eraseUser(otherId, 'concurrent admin erase A'),
      operatorApi.eraseUser(readerId, 'concurrent admin erase B'),
    ]);
    const fulfilled = results.filter((r) => r.status === 'fulfilled');
    const rejected = results.filter((r): r is PromiseRejectedResult => r.status === 'rejected');
    expect(fulfilled).toHaveLength(1);
    expect(rejected).toHaveLength(1);
    expect(rejected[0]?.reason).toMatchObject({
      status: 409,
      reason: 'last_admin',
    });

    // Build package prefers world.workspace.orgId over orgs[0]?.id.
    const fresh = await setupComplianceWorld();
    const orgA = '01930000-0000-7000-8000-00000000aaaa';
    const orgB = '01930000-0000-7000-8000-00000000bbbb';
    fresh.world.workspace.orgId = orgB;
    fresh.world.organizations.set(fresh.readerId, [
      { id: orgA, name: 'Org A', role: 'admin' },
      { id: orgB, name: 'Org B', role: 'admin' },
    ]);
    const pkg = buildPersonalDataPackage(fresh.world, fresh.readerId);
    expect(pkg.workspaces[0]?.orgId).toBe(orgB);
  });

  it('re-fetches me() when workspaces() returns 403 processing_suspended after me() returned unsuspended', async () => {
    const { world, readerId, backend } = await setupComplianceWorld();
    const reader = world.users.get(readerId);
    if (!reader) throw new Error('expected reader user');

    const origMe = backend.me.bind(backend);
    let meCalls = 0;
    vi.spyOn(backend, 'me').mockImplementation(async () => {
      meCalls += 1;
      if (meCalls === 1) {
        const unsuspended = await origMe();
        return { ...unsuspended, processingSuspendedAt: undefined };
      }
      return { ...(await origMe()), processingSuspendedAt: world.now() };
    });
    vi.spyOn(backend, 'workspaces').mockRejectedValue(
      new BackendError(403, { reason: 'processing_suspended' }),
    );
    vi.spyOn(backend, 'settings').mockRejectedValue(
      new BackendError(403, { reason: 'processing_suspended' }),
    );

    const workspace = new Workspace({ backend, locale: () => 'en' });
    await workspace.load();
    expect(meCalls).toBe(2);
    expect(workspace.status).toBe('ready');
    expect(workspace.me?.processingSuspendedAt).toBeDefined();
    expect(workspace.workspaces).toEqual([]);
    workspace.close();
  });

  it('reconciles overlapping searchUsers against concurrent setSuspension/verifyEmail/eraseUser and suppresses superseded failed searches', async () => {
    const { world, readerId, otherId, operatorApi } = await setupComplianceWorld();
    world.passwordConfirmedAt.set(readerId, world.now());

    const thirdId = [...world.users.keys()].find((id) => id !== readerId && id !== otherId);
    if (!thirdId) throw new Error('expected third user');
    world.userEmailVerifiedAt.delete(otherId);

    const store = new OperatorAdminStore(operatorApi);
    await store.load();

    // Capture a pre-mutation search snapshot (otherId unsuspended & unverified, thirdId still present).
    const snapshot = await operatorApi.searchUsers('example.com', 'baseline snapshot');
    const pendingSearch = deferred<OperatorUserSearchResponse>();
    const searchSpy = vi
      .spyOn(operatorApi, 'searchUsers')
      .mockReturnValueOnce(pendingSearch.promise);

    // Start searchUsers BEFORE mutations; select the user about to be erased.
    store.selectedUserId = thirdId;
    const staleSearch = store.searchUsers('example.com', 'older in-flight search');

    // Run concurrent mutations while older searchUsers is still in flight.
    await store.setSuspension(otherId, true, 'PIPA Art. 37 suspension');
    await store.verifyEmail(otherId, 'Manual verification');
    await store.eraseUser(thirdId, 'PIPA Art. 36 erasure');

    // Now the older search resolves with pre-mutation rows.
    pendingSearch.resolve(snapshot);
    const reconciled = await staleSearch;
    expect(reconciled?.map((u) => u.id)).not.toContain(thirdId);
    expect(store.searchResults.map((u) => u.id)).not.toContain(thirdId);
    expect(store.selectedUserId).not.toBe(thirdId);

    const reconciledOther = store.searchResults.find((u) => u.id === otherId);
    expect(reconciledOther?.processingSuspendedAt).toBeTruthy();
    expect(reconciledOther?.processingSuspendedReason).toBe('PIPA Art. 37 suspension');
    expect(reconciledOther?.emailVerifiedAt).toBeTruthy();

    // Superseded failed search must return undefined without rethrowing.
    const failedOlder = deferred<OperatorUserSearchResponse>();
    const newerSuccess = deferred<OperatorUserSearchResponse>();
    searchSpy.mockReturnValueOnce(failedOlder.promise).mockReturnValueOnce(newerSuccess.promise);

    const pOlder = store.searchUsers('a', 'older failing');
    const pNewer = store.searchUsers('b', 'newer succeeding');
    failedOlder.reject(new BackendError(500));
    await expect(pOlder).resolves.toBeUndefined();

    newerSuccess.resolve({ users: reconciled ?? [] });
    await expect(pNewer).resolves.toBeDefined();
  });
});
