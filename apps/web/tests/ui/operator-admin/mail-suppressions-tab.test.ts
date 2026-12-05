/**
 * The `/admin` tab of the suppression list of outgoing mail: it loads when opened,
 * suppresses and looks up an address without showing it back, and lifts a
 * suppression only with a reason.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';

import OperatorAdminPage from '$lib/features/operator-admin/OperatorAdminPage.svelte';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import { releaseOverlayEntries } from '$lib/layout/back.svelte.ts';
import type { MailSuppressionLookup, OperatorAdminApi } from '$lib/state/compliance-types.ts';
import { ensureSeedComplianceLogs, MemoryOperatorAdmin } from '$lib/state/memory/operator.ts';
import { loadTemplates, seedWorld } from '$lib/state/memory/seed.ts';
import { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';
import { BackendError } from '$lib/state/problems.ts';

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 25));

afterEach(async () => {
  cleanup();
  await settle();
  releaseOverlayEntries();
  void setLocale('en', { reload: false });
});

/** Opens the tab on the memory backend, or on what `wrap` makes of it. */
async function openTab(wrap: (api: OperatorAdminApi) => OperatorAdminApi = (api) => api) {
  const { world, readerId } = seedWorld(await loadTemplates());
  world.passwords.set(readerId, 'operator-pass-1234');
  world.passwordConfirmedAt.set(readerId, world.now());
  ensureSeedComplianceLogs(world, readerId);
  const store = new OperatorAdminStore(wrap(new MemoryOperatorAdmin(world, readerId)));
  await store.load();
  render(OperatorAdminPage, {
    props: {
      store,
      username: 'hana',
      hasPassword: true,
      locale: 'en',
      timeZone: 'UTC',
      homeHref: '/',
      onGoHome: () => undefined,
      onConfirmPassword: () => Promise.resolve(),
    },
  });
  await fireEvent.click(screen.getByTestId('operator-tab-mail'));
  await waitFor(() => {
    expect(store.mail.loaded).toBe(true);
  });
  return { world, store };
}

describe('MailSuppressionsTab', () => {
  it('suppresses an address, shows only its digest, and lifts it with a reason', async () => {
    const { world, store } = await openTab();
    expect(screen.getByTestId('operator-mail-rows')).toHaveTextContent('No records found.');

    await fireEvent.input(screen.getByTestId('operator-mail-address'), {
      target: { value: 'bounced@example.test' },
    });
    await fireEvent.click(screen.getByTestId('operator-mail-suppress'));
    expect(screen.getByTestId('operator-mail-problem')).toHaveTextContent('Enter a reason');
    expect(document.activeElement).toBe(screen.getByTestId('operator-mail-reason'));

    await fireEvent.input(screen.getByTestId('operator-mail-reason'), {
      target: { value: 'ticket 42' },
    });
    await fireEvent.click(screen.getByTestId('operator-mail-suppress'));
    await waitFor(() => {
      expect(screen.getAllByTestId('operator-mail-row')).toHaveLength(1);
    });
    // The list is read again before the overview: the form works until both are.
    await waitFor(() => {
      expect(screen.getByTestId('operator-mail-suppress')).toBeEnabled();
    });
    const result = screen.getByTestId('operator-mail-lookup-result');
    expect(result).toHaveTextContent('On the suppression list since');
    const row = screen.getByTestId('operator-mail-row');
    expect(row).toHaveTextContent('Operator');
    expect(row).toHaveTextContent('hmac-sha256:');
    expect(screen.getByTestId('operator-mail-tab')).not.toHaveTextContent('Enter a reason');
    expect(within(row).queryByText('bounced@example.test')).toBeNull();

    await fireEvent.input(screen.getByTestId('operator-mail-reason'), { target: { value: ' ' } });
    await fireEvent.click(within(row).getByTestId('operator-mail-lift'));
    expect(screen.getByTestId('operator-mail-problem')).toHaveTextContent('Enter a reason');
    expect(store.mail.entries).toHaveLength(1);

    await fireEvent.input(screen.getByTestId('operator-mail-reason'), {
      target: { value: 'the person asked' },
    });
    await fireEvent.click(within(row).getByTestId('operator-mail-lift'));
    await waitFor(() => {
      expect(screen.queryAllByTestId('operator-mail-row')).toHaveLength(0);
    });
    expect(screen.getByTestId('operator-mail-lookup-result')).toHaveTextContent(
      'Not on the suppression list.',
    );
    const actions = world.operatorAuditLog
      .filter((entry) => entry.action.includes('mail') && entry.action !== 'list_mail_suppressions')
      .map((entry) => entry.action);
    expect(actions).toEqual(['suppress_mail_address', 'lift_mail_suppression']);
  });

  it('hides the answer of a lookup once the address is edited', async () => {
    await openTab();
    await fireEvent.input(screen.getByTestId('operator-mail-address'), {
      target: { value: 'a@example.test' },
    });
    await fireEvent.input(screen.getByTestId('operator-mail-reason'), {
      target: { value: 'check' },
    });
    await fireEvent.click(screen.getByTestId('operator-mail-lookup'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-mail-lookup-result')).toHaveTextContent(
        'Not on the suppression list.',
      );
    });
    await fireEvent.input(screen.getByTestId('operator-mail-address'), {
      target: { value: 'b@example.test' },
    });
    expect(screen.queryByTestId('operator-mail-lookup-result')).toBeNull();
  });

  it('shows no refusal of the address the form named before an edit', async () => {
    let refuse!: (error: unknown) => void;
    const refused = new Promise<MailSuppressionLookup>((_, reject) => {
      refuse = reject;
    });
    await openTab(
      (api) =>
        new Proxy(api, {
          get(target, key) {
            if (key === 'lookupMailSuppression') return () => refused;
            const value: unknown = Reflect.get(target, key, target);
            return typeof value === 'function' ? (value as () => unknown).bind(target) : value;
          },
        }),
    );
    await fireEvent.input(screen.getByTestId('operator-mail-address'), {
      target: { value: 'a@example' },
    });
    await fireEvent.input(screen.getByTestId('operator-mail-reason'), {
      target: { value: 'check' },
    });
    await fireEvent.click(screen.getByTestId('operator-mail-lookup'));
    await fireEvent.input(screen.getByTestId('operator-mail-address'), {
      target: { value: 'a@example.test' },
    });
    refuse(new BackendError(400, { detail: 'address must be an email address' }));
    await waitFor(() => {
      expect(screen.getByTestId('operator-mail-lookup')).toBeEnabled();
    });
    expect(screen.queryByTestId('operator-mail-problem')).toBeNull();
  });

  it('says what is wrong with an address the server refuses', async () => {
    await openTab();
    // Longer than any mailbox: the browser's check of the field lets it through.
    await fireEvent.input(screen.getByTestId('operator-mail-address'), {
      target: { value: `${'a'.repeat(250)}@example.test` },
    });
    await fireEvent.input(screen.getByTestId('operator-mail-reason'), {
      target: { value: 'check' },
    });
    await fireEvent.click(screen.getByTestId('operator-mail-lookup'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-mail-problem')).toHaveTextContent(
        'Check the entered fields',
      );
    });
    expect(screen.queryByTestId('operator-mail-lookup-result')).toBeNull();
  });
});
