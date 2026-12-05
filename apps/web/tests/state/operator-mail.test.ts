/**
 * The suppression list of outgoing mail in `/admin`: the in-memory endpoints keep
 * addresses only as digests and record each audited action, and the tab's store
 * pages, looks up, suppresses and lifts, dropping answers that came too late.
 */
import { describe, expect, it } from 'vitest';

import { operatorErrorMessage } from '$lib/features/operator-admin/operator-export.ts';
import { m } from '$lib/i18n/paraglide/messages.js';
import type {
  MailSuppression,
  MailSuppressionLookup,
  MailSuppressionPage,
  OperatorAdminApi,
} from '$lib/state/compliance-types.ts';
import { ensureSeedComplianceLogs, MemoryOperatorAdmin } from '$lib/state/memory/operator.ts';
import { loadTemplates, seedWorld } from '$lib/state/memory/seed.ts';
import { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
import { BackendError } from '$lib/state/problems.ts';

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

async function setup(confirmed = true) {
  const { world, readerId } = seedWorld(await loadTemplates());
  world.passwords.set(readerId, 'operator-pass-1234');
  if (confirmed) world.passwordConfirmedAt.set(readerId, world.now());
  ensureSeedComplianceLogs(world, readerId);
  const api = new MemoryOperatorAdmin(world, readerId);
  const store = new OperatorAdminStore(api);
  await store.load();
  return { world, readerId, api, store };
}

/** The memory backend, with the methods `overrides` has answered by those instead. */
function stubbed(api: OperatorAdminApi, overrides: Partial<OperatorAdminApi>): OperatorAdminApi {
  return new Proxy(api, {
    get(target, key) {
      const override: unknown = Reflect.get(overrides, key);
      if (typeof override === 'function') return override;
      const value: unknown = Reflect.get(target, key, target);
      return typeof value === 'function' ? (value as () => unknown).bind(target) : value;
    },
  });
}

/** The audited actions on addresses: the reads of the list are recorded apart. */
function mailActions(world: Awaited<ReturnType<typeof setup>>['world']) {
  return world.operatorAuditLog
    .filter((entry) => entry.action.includes('mail') && entry.action !== 'list_mail_suppressions')
    .map((entry) => [entry.action, entry.outcome, entry.detail] as const);
}

describe('the suppression list of outgoing mail', () => {
  it('suppresses, finds and lifts an address that it keeps only as a digest', async () => {
    const { world, store } = await setup();
    expect(await store.mail.load({ reset: true })).toBe(true);
    expect(store.mail.loaded).toBe(true);
    expect(store.mail.entries).toEqual([]);

    const suppressed = await store.mail.suppress('User@Example.test', 'a complaint by phone');
    expect(suppressed?.reason).toBe('manual');
    expect(suppressed?.source).toBe('operator');
    expect(suppressed?.addressRef).toMatch(/^hmac-sha256:[0-9a-f]{64}$/);
    expect(store.mail.entries.map((entry) => entry.id)).toEqual([suppressed?.id]);
    expect(store.mail.lookup?.suppression?.id).toBe(suppressed?.id);

    const again = await store.mail.suppress(' user@example.test ', 'twice');
    expect(again?.id).toBe(suppressed?.id);
    const found = await store.mail.lookUp('USER@example.test', 'a ticket');
    expect(found?.suppression?.id).toBe(suppressed?.id);
    expect(found?.softBounces).toBe(0);

    const id = suppressed?.id ?? '';
    await store.mail.lift(id, 'the person asked');
    expect(store.mail.entries).toEqual([]);
    expect(store.mail.lookup?.suppression).toBeNull();
    await expect(store.mail.lift(id, 'again')).rejects.toMatchObject({ status: 404 });

    const actions = mailActions(world);
    expect(actions.map(([action]) => action)).toEqual([
      'suppress_mail_address',
      'suppress_mail_address',
      'lookup_mail_suppression',
      'lift_mail_suppression',
    ]);
    expect(actions.map(([, , detail]) => (detail as { added?: boolean }).added)).toEqual([
      true,
      false,
      undefined,
      undefined,
    ]);
    expect(JSON.stringify(world.operatorAuditLog).toLowerCase()).not.toContain('user@example.test');
    const reads = world.operatorAuditLog.filter(
      (entry) => entry.action === 'list_mail_suppressions',
    );
    expect(reads.length).toBeGreaterThan(0);
    expect(reads.every((entry) => entry.outcome === 'succeeded')).toBe(true);
  });

  it('needs a reason and an address, and pages the list the latest first', async () => {
    const { api } = await setup();
    await expect(api.suppressMailAddress('a@example.test', ' ')).rejects.toMatchObject({
      status: 400,
    });
    await expect(api.lookupMailSuppression('nobody', 'check')).rejects.toMatchObject({
      status: 400,
    });
    const made: MailSuppression[] = [];
    for (const address of ['a@example.test', 'b@example.test', 'c@example.test']) {
      made.push(await api.suppressMailAddress(address, 'bulk check'));
    }
    const first = await api.listMailSuppressions({ limit: 2 });
    expect(first.entries).toHaveLength(2);
    const last = first.entries[1];
    expect(first.nextBefore).toBe(`${String(last?.suppressedAt)}.${String(last?.id)}`);
    // The cursor names a place: the next page reads on after its entry is lifted.
    await api.liftMailSuppression(last?.id ?? '', 'the person asked');
    const rest = await api.listMailSuppressions({ limit: 2, before: first.nextBefore ?? '' });
    const ids = [...first.entries, ...rest.entries].map((entry) => entry.id).sort();
    expect(ids).toEqual(made.map((entry) => entry.id).sort());
    expect(rest.nextBefore).toBeUndefined();
    await expect(
      api.listMailSuppressions({ limit: 2, before: last?.id ?? '' }),
    ).rejects.toMatchObject({ status: 400 });
  });

  it('asks for the password again when the step-up has run out', async () => {
    const { world, readerId, store } = await setup();
    world.passwordConfirmedAt.delete(readerId);
    expect(await store.mail.suppress('a@example.test', 'check')).toBeUndefined();
    expect(store.stepUpModal).toBe(true);
    expect(store.status).toBe('ready');
    expect(mailActions(world)).toEqual([]);
  });

  it('keeps the answer of the latest lookup when an earlier one answers later', async () => {
    const { api } = await setup();
    const slow = deferred<MailSuppressionLookup>();
    const answers = [slow.promise];
    // The memory backend's own methods, but a first lookup that answers last.
    const stub = new Proxy(api, {
      get(target, key) {
        if (key === 'lookupMailSuppression') {
          return (address: string, reason: string) =>
            answers.shift() ?? target.lookupMailSuppression(address, reason);
        }
        const value: unknown = Reflect.get(target, key, target);
        return typeof value === 'function' ? (value as () => unknown).bind(target) : value;
      },
    }) as OperatorAdminApi;
    const store = new OperatorAdminStore(stub);
    await store.load();
    const early = store.mail.lookUp('early@example.test', 'first');
    const late = await store.mail.lookUp('late@example.test', 'second');
    slow.resolve({ addressRef: 'hmac-sha256:early', suppression: null, softBounces: 0 });
    await early;
    expect(store.mail.lookup?.addressRef).toBe(late?.addressRef);
    expect(store.mail.lookup?.addressRef).not.toBe('hmac-sha256:early');
  });

  it('drops the answer shown, and one under way, once the form names another address', async () => {
    const { api } = await setup();
    const slow = deferred<MailSuppressionLookup>();
    const slowSuppression = deferred<MailSuppression>();
    const store = new OperatorAdminStore(
      stubbed(api, {
        lookupMailSuppression: () => slow.promise,
        suppressMailAddress: () => slowSuppression.promise,
      }),
    );
    await store.load();
    const looking = store.mail.lookUp('a@example.test', 'check');
    store.mail.forgetLookup();
    slow.resolve({ addressRef: 'hmac-sha256:a', suppression: null, softBounces: 0 });
    await looking;
    expect(store.mail.lookup).toBeUndefined();

    const made = await api.suppressMailAddress('b@example.test', 'made beside');
    const suppressing = store.mail.suppress('b@example.test', 'check');
    store.mail.forgetLookup();
    slowSuppression.resolve(made);
    await suppressing;
    expect(store.mail.lookup).toBeUndefined();

    const shown = deferred<MailSuppressionLookup>();
    const answered = new OperatorAdminStore(
      stubbed(api, { lookupMailSuppression: () => shown.promise }),
    );
    await answered.load();
    const found = answered.mail.lookUp('c@example.test', 'check');
    shown.resolve({ addressRef: 'hmac-sha256:c', suppression: null, softBounces: 0 });
    await found;
    expect(answered.mail.lookup?.addressRef).toBe('hmac-sha256:c');
    answered.mail.forgetLookup();
    expect(answered.mail.lookup).toBeUndefined();
  });

  it('refreshes the overview after a read of the list, which is recorded', async () => {
    const { store } = await setup();
    const before = store.overview?.uninspectedAuditCount ?? 0;
    expect(await store.mail.load()).toBe(true);
    expect(store.overview?.uninspectedAuditCount).toBe(before + 1);
  });

  it('reads the list again when a suppression lands while its first read is under way', async () => {
    const { api } = await setup();
    const first = deferred<MailSuppressionPage>();
    let reads = 0;
    const store = new OperatorAdminStore(
      stubbed(api, {
        listMailSuppressions: (query) => {
          reads += 1;
          return reads === 1 ? first.promise : api.listMailSuppressions(query);
        },
      }),
    );
    await store.load();
    const reading = store.mail.load();
    const suppressed = await store.mail.suppress('new@example.test', 'check');
    // The first read began before the suppression, and answers after it.
    first.resolve({ entries: [] });
    expect(await reading).toBe(false);
    expect(reads).toBe(2);
    expect(store.mail.entries.map((entry) => entry.id)).toEqual([suppressed?.id]);
    expect(store.mail.loaded).toBe(true);
    expect(store.mail.loading).toBe(false);
  });

  it('keeps a failed read of the list for the tab to show, without rejecting', async () => {
    const { api } = await setup();
    const failure = new BackendError(503, { detail: 'the database is away' });
    const stub = new Proxy(api, {
      get(target, key) {
        if (key === 'listMailSuppressions') return () => Promise.reject(failure);
        const value: unknown = Reflect.get(target, key, target);
        return typeof value === 'function' ? (value as () => unknown).bind(target) : value;
      },
    }) as OperatorAdminApi;
    const store = new OperatorAdminStore(stub);
    await store.load();
    expect(await store.mail.load()).toBe(false);
    expect(store.mail.error).toBe(failure);
    expect(store.mail.loaded).toBe(false);
    expect(store.mail.loading).toBe(false);
  });

  it('says that a server without a secret key keeps no list', () => {
    const refused = new BackendError(409, {
      reason: 'secret_key_required',
      detail: 'the server has no secret_key to keep the suppression list with',
    });
    expect(operatorErrorMessage(refused)).toBe(m.operator_mail_err_no_key());
  });
});
