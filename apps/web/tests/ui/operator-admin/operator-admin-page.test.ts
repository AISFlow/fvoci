/**
 * Component tests for `/admin` (`OperatorAdminPage`):
 * - statutory metadata-only notice banner (Korean & English)
 * - step-up password confirmation gate
 * - 4 operational tabs, monthly inspection, policy version update,
 *   mandatory-reason search, and username-confirmed immediate erasure.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import OperatorAdminPage from '$lib/features/operator-admin/OperatorAdminPage.svelte';
import OperatorStepUpGate from '$lib/features/operator-admin/OperatorStepUpGate.svelte';
import { setLocale } from '$lib/i18n/paraglide/runtime.js';
import { releaseOverlayEntries } from '$lib/layout/back.svelte.ts';
import { BackendError, type PersonalDataPackage } from '$lib/state/backend.ts';
import { MemoryBackend } from '$lib/state/memory/backend.ts';
import { ensureSeedComplianceLogs, MemoryOperatorAdmin } from '$lib/state/memory/operator.ts';
import { loadTemplates, seedWorld } from '$lib/state/memory/seed.ts';
import { OperatorAdminStore } from '$lib/state/operator-admin.svelte.ts';

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 25));

afterEach(async () => {
  cleanup();
  await settle();
  releaseOverlayEntries();
  vi.restoreAllMocks();
  void setLocale('en', { reload: false });
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function setupOperatorPage(preConfirmed = false) {
  const { world, readerId } = seedWorld(await loadTemplates());
  world.passwords.set(readerId, 'operator-pass-1234');
  if (preConfirmed) world.passwordConfirmedAt.set(readerId, world.now());
  ensureSeedComplianceLogs(world, readerId);
  const backend = new MemoryBackend(world, readerId);
  const api = new MemoryOperatorAdmin(world, readerId);
  const store = new OperatorAdminStore(api);
  await store.load();
  const otherId = [...world.users.keys()].find((id) => id !== readerId);
  const otherUsername = otherId ? world.users.get(otherId)?.username : undefined;
  if (!otherUsername) throw new Error('expected second user');
  return { world, readerId, backend, api, store, otherUsername };
}

describe('OperatorAdminPage', () => {
  it('shows the Korean statutory scope notice, unlocks via step-up password, and runs overview & subject flows', async () => {
    void setLocale('ko', { reload: false });
    const { backend, store, otherUsername } = await setupOperatorPage();
    expect(store.status).toBe('stepUp');

    const onGoHome = vi.fn();
    render(OperatorAdminPage, {
      props: {
        store,
        username: 'hana',
        locale: 'ko',
        timeZone: 'Asia/Seoul',
        homeHref: '/',
        onGoHome,
        onConfirmPassword: async (password: string) => {
          await backend.confirmPassword(password);
          await store.afterStepUpConfirmed();
        },
      },
    });

    expect(screen.getByTestId('operator-scope-notice')).toHaveTextContent(
      '이 콘솔은 법정 운영 메타데이터만 다루며, 고객 보드·위키·학습·개인 공간·일기 본문은 기술적으로 열람할 수 없습니다.',
    );

    // Wrong password shows error inline.
    await fireEvent.input(screen.getByTestId('operator-step-up-password'), {
      target: { value: 'wrong-pass' },
    });
    await fireEvent.submit(screen.getByTestId('operator-step-up-form'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-problem')).toHaveTextContent(
        '비밀번호가 일치하지 않습니다.',
      );
    });

    // Valid password unlocks the 4-tab console.
    await fireEvent.input(screen.getByTestId('operator-step-up-password'), {
      target: { value: 'operator-pass-1234' },
    });
    await fireEvent.submit(screen.getByTestId('operator-step-up-form'));

    await waitFor(() => {
      expect(screen.getByTestId('operator-overview-tab')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-uninspected-badge')).toBeInTheDocument();

    // Sign off monthly inspection.
    await fireEvent.input(screen.getByTestId('operator-inspect-note'), {
      target: { value: '4월 정기 점검 완료' },
    });
    await fireEvent.click(screen.getByTestId('operator-inspect-submit'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-inspect-status')).toBeInTheDocument();
    });

    // Switch to Tab 2 (Data Subject Rights) and search with mandatory reason.
    await fireEvent.click(screen.getByTestId('operator-tab-subjects'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-subjects-tab')).toBeInTheDocument();
    });
    await fireEvent.input(screen.getByTestId('operator-search-query'), {
      target: { value: otherUsername },
    });
    await fireEvent.input(screen.getByTestId('operator-search-reason'), {
      target: { value: '정보주체 파기 요청 #9' },
    });
    await fireEvent.click(screen.getByTestId('operator-search-submit'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-subject-card')).toBeInTheDocument();
    });

    // Immediate erase requires typing the exact username.
    await fireEvent.input(screen.getByTestId('operator-action-reason'), {
      target: { value: '즉시 파기 처리 #9' },
    });
    await fireEvent.click(screen.getByTestId('operator-action-erase'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-dialog')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-erase-confirm')).toBeDisabled();
    await fireEvent.input(screen.getByTestId('operator-erase-username-input'), {
      target: { value: otherUsername },
    });
    expect(screen.getByTestId('operator-erase-confirm')).toBeEnabled();
    await fireEvent.click(screen.getByTestId('operator-erase-confirm'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-status')).toBeInTheDocument();
    });
  });

  it('keeps stepUpModal closed with zero re-fetch loop on dismiss for Tab 3 & Tab 4 and reloads cleanly on confirm', async () => {
    const { world, readerId, backend, api, store } = await setupOperatorPage(true);
    expect(store.status).toBe('ready');

    render(OperatorAdminPage, {
      props: {
        store,
        username: 'hana',
        locale: 'en',
        timeZone: 'UTC',
        homeHref: '/',
        onGoHome: vi.fn(),
        onConfirmPassword: async (password: string) => {
          await backend.confirmPassword(password);
          await store.afterStepUpConfirmed();
        },
      },
    });

    const listAuditSpy = vi.spyOn(api, 'listAudit');
    const listPrivilegesSpy = vi.spyOn(api, 'listPrivileges');
    const listDestructionsSpy = vi.spyOn(api, 'listDestructions');

    // Expire step-up mid-session before opening Tab 3.
    world.passwordConfirmedAt.delete(readerId);
    await fireEvent.click(screen.getByTestId('operator-tab-registers'));

    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-dialog')).toBeInTheDocument();
    });
    const auditCallsBeforeDismiss = listAuditSpy.mock.calls.length;
    const privilegeCallsBeforeDismiss = listPrivilegesSpy.mock.calls.length;
    expect(auditCallsBeforeDismiss).toBe(1);
    expect(privilegeCallsBeforeDismiss).toBe(1);

    // Dismissing the modal must keep it closed with zero re-fetch loop.
    history.back();
    await waitFor(() => {
      expect(screen.queryByTestId('operator-step-up-dialog')).toBeNull();
    });
    await tick();
    await settle();
    expect(store.stepUpModal).toBe(false);
    expect(screen.queryByTestId('operator-step-up-dialog')).toBeNull();
    expect(listAuditSpy).toHaveBeenCalledTimes(auditCallsBeforeDismiss);
    expect(listPrivilegesSpy).toHaveBeenCalledTimes(privilegeCallsBeforeDismiss);

    // Re-trigger via Refresh and confirm password: Tab 3 reloads cleanly.
    await fireEvent.click(screen.getByTestId('operator-audit-refresh'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-dialog')).toBeInTheDocument();
    });
    await fireEvent.input(screen.getByTestId('operator-step-up-password'), {
      target: { value: 'operator-pass-1234' },
    });
    await fireEvent.submit(screen.getByTestId('operator-step-up-form'));
    await waitFor(() => {
      expect(screen.queryByTestId('operator-step-up-dialog')).toBeNull();
      expect(store.auditLoaded).toBe(true);
      expect(store.privilegesLoaded).toBe(true);
    });
    await settle();
    expect(store.auditEntries.length).toBeGreaterThan(0);
    expect(store.privilegeEntries.length).toBeGreaterThan(0);

    // Expire step-up mid-session again before opening Tab 4.
    world.passwordConfirmedAt.delete(readerId);
    await fireEvent.click(screen.getByTestId('operator-tab-destructions'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-dialog')).toBeInTheDocument();
    });
    expect(listDestructionsSpy).toHaveBeenCalledTimes(1);

    // Dismissing via the Close button (onOpenChange) also keeps modal closed with zero loop.
    const closeBtn = screen
      .getByTestId('operator-step-up-dialog')
      .querySelector<HTMLButtonElement>('[data-dialog-close]');
    if (!closeBtn) throw new Error('expected dialog close button');
    await fireEvent.click(closeBtn);
    await waitFor(() => {
      expect(screen.queryByTestId('operator-step-up-dialog')).toBeNull();
    });
    await tick();
    await settle();
    expect(store.stepUpModal).toBe(false);
    expect(listDestructionsSpy).toHaveBeenCalledTimes(1);

    // Confirming reloads Tab 4 cleanly.
    await fireEvent.click(screen.getByTestId('operator-destruction-refresh'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-dialog')).toBeInTheDocument();
    });
    await fireEvent.input(screen.getByTestId('operator-step-up-password'), {
      target: { value: 'operator-pass-1234' },
    });
    await fireEvent.submit(screen.getByTestId('operator-step-up-form'));
    await waitFor(() => {
      expect(screen.queryByTestId('operator-step-up-dialog')).toBeNull();
      expect(store.destructionsLoaded).toBe(true);
    });
  });

  it('surfaces initial Tab 3 & Tab 4 load errors instead of empty state and retries cleanly', async () => {
    const { backend, api, store } = await setupOperatorPage(true);

    render(OperatorAdminPage, {
      props: {
        store,
        username: 'hana',
        locale: 'en',
        timeZone: 'UTC',
        homeHref: '/',
        onGoHome: vi.fn(),
        onConfirmPassword: async (password: string) => {
          await backend.confirmPassword(password);
          await store.afterStepUpConfirmed();
        },
      },
    });

    vi.spyOn(api, 'listAudit').mockRejectedValueOnce(new BackendError(500));
    vi.spyOn(api, 'listDestructions').mockRejectedValueOnce(new BackendError(500));

    await fireEvent.click(screen.getByTestId('operator-tab-registers'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-audit-problem')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-audit-rows')).not.toHaveTextContent('No records found.');

    await fireEvent.click(screen.getByTestId('operator-audit-retry'));
    await waitFor(() => {
      expect(screen.queryByTestId('operator-audit-problem')).toBeNull();
      expect(store.auditEntries.length).toBeGreaterThan(0);
    });

    await fireEvent.click(screen.getByTestId('operator-tab-destructions'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-destruction-problem')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-destruction-rows')).not.toHaveTextContent(
      'No records found.',
    );

    // Switching away and revisiting retries cleanly because destructionsLoaded was reset.
    await fireEvent.click(screen.getByTestId('operator-tab-overview'));
    await fireEvent.click(screen.getByTestId('operator-tab-destructions'));
    await waitFor(() => {
      expect(screen.queryByTestId('operator-destruction-problem')).toBeNull();
      expect(store.destructionsLoaded).toBe(true);
    });
  });

  it('keeps Subject A filename on in-flight export after switching to Subject B and resets EraseUserDialog on Cancel & Back', async () => {
    const { backend, api, store } = await setupOperatorPage(true);
    const downloadedNames: string[] = [];
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:subject-export');
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      downloadedNames.push(this.download);
    });

    render(OperatorAdminPage, {
      props: {
        store,
        username: 'hana',
        locale: 'en',
        timeZone: 'UTC',
        homeHref: '/',
        onGoHome: vi.fn(),
        onConfirmPassword: async (password: string) => {
          await backend.confirmPassword(password);
          await store.afterStepUpConfirmed();
        },
      },
    });

    await fireEvent.click(screen.getByTestId('operator-tab-subjects'));
    await fireEvent.input(screen.getByTestId('operator-search-query'), {
      target: { value: 'example.com' },
    });
    await fireEvent.input(screen.getByTestId('operator-search-reason'), {
      target: { value: 'PIPA multi-subject check' },
    });
    await fireEvent.click(screen.getByTestId('operator-search-submit'));
    await waitFor(() => {
      expect(screen.getAllByTestId('operator-search-result').length).toBeGreaterThanOrEqual(3);
    });

    const minjunBtn = screen
      .getAllByTestId('operator-search-result')
      .find((el) => el.getAttribute('data-username') === 'minjun');
    const seoyeonBtn = screen
      .getAllByTestId('operator-search-result')
      .find((el) => el.getAttribute('data-username') === 'seoyeon');
    if (!minjunBtn || !seoyeonBtn) throw new Error('expected minjun and seoyeon search results');

    // Select Subject A (minjun) and start a deferred export.
    await fireEvent.click(minjunBtn);
    await waitFor(() => {
      expect(screen.getByTestId('operator-subject-card')).toHaveTextContent('@minjun');
    });
    const origExport = api.personalDataPackage.bind(api);
    const pendingExport = deferred<PersonalDataPackage>();
    let capturedPkgPromise: Promise<PersonalDataPackage> | undefined;
    vi.spyOn(api, 'personalDataPackage').mockImplementationOnce((userId, reason) => {
      capturedPkgPromise = origExport(userId, reason);
      return pendingExport.promise;
    });

    await fireEvent.input(screen.getByTestId('operator-action-reason'), {
      target: { value: 'PIPA Art. 35 request for minjun' },
    });
    await fireEvent.click(screen.getByTestId('operator-action-export'));

    // Switch to Subject B (seoyeon) while Subject A's export is still in flight.
    await fireEvent.click(seoyeonBtn);
    await waitFor(() => {
      expect(screen.getByTestId('operator-subject-card')).toHaveTextContent('@seoyeon');
    });
    // Subject B starts with a clean reason field (keyed by user.id).
    expect(screen.getByTestId('operator-action-reason')).toHaveValue('');

    // Resolve Subject A's export: filename must be minjun's and Subject B must show no misattributed status.
    if (!capturedPkgPromise) throw new Error('expected export to have started');
    pendingExport.resolve(await capturedPkgPromise);
    await waitFor(() => {
      expect(downloadedNames).toHaveLength(1);
    });
    expect(downloadedNames[0]).toMatch(/^fvoci-subject-data-minjun-\d{4}-\d{2}-\d{2}\.json$/);
    expect(downloadedNames[0]).not.toContain('seoyeon');
    expect(screen.queryByTestId('operator-action-status')).toBeNull();

    // EraseUserDialog resets typed username on Cancel AND on Back (closeOnBack).
    await fireEvent.input(screen.getByTestId('operator-action-reason'), {
      target: { value: 'PIPA Art. 36 erasure test' },
    });
    await fireEvent.click(screen.getByTestId('operator-action-erase'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-dialog')).toBeInTheDocument();
    });
    await fireEvent.input(screen.getByTestId('operator-erase-username-input'), {
      target: { value: 'seoyeon' },
    });
    expect(screen.getByTestId('operator-erase-confirm')).toBeEnabled();

    // Cancel and reopen -> must start empty and disabled.
    await fireEvent.click(screen.getByTestId('operator-erase-cancel'));
    await waitFor(() => {
      expect(screen.queryByTestId('operator-erase-dialog')).toBeNull();
    });
    await settle();
    await fireEvent.click(screen.getByTestId('operator-action-erase'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-dialog')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-erase-username-input')).toHaveValue('');
    expect(screen.getByTestId('operator-erase-confirm')).toBeDisabled();

    // Type again, dismiss via Back (closeOnBack), reopen -> must start empty and disabled.
    await fireEvent.input(screen.getByTestId('operator-erase-username-input'), {
      target: { value: 'seoyeon' },
    });
    expect(screen.getByTestId('operator-erase-confirm')).toBeEnabled();
    history.back();
    await waitFor(() => {
      expect(screen.queryByTestId('operator-erase-dialog')).toBeNull();
    });
    await settle();
    await fireEvent.click(screen.getByTestId('operator-action-erase'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-dialog')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-erase-username-input')).toHaveValue('');
    expect(screen.getByTestId('operator-erase-confirm')).toBeDisabled();
  });

  it('clears password on modal Back/close while preserving in-flight confirming lock in OperatorStepUpGate', async () => {
    const pending = deferred<undefined>();
    const onConfirm = vi.fn(async () => {
      await pending.promise;
    });

    const view = render(OperatorStepUpGate, {
      props: {
        mode: 'modal',
        open: true,
        username: 'hana',
        onConfirm,
      },
    });

    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-dialog')).toBeInTheDocument();
    });
    await fireEvent.input(screen.getByTestId('operator-step-up-password'), {
      target: { value: 'operator-pass-1234' },
    });
    await fireEvent.submit(screen.getByTestId('operator-step-up-form'));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('operator-step-up-submit')).toBeDisabled();

    // Close modal via Back while request is in flight, then reopen: password cleared, lock preserved.
    history.back();
    await waitFor(() => {
      expect(screen.queryByTestId('operator-step-up-dialog')).toBeNull();
    });
    await settle();
    await view.rerender({ mode: 'modal', open: true, username: 'hana', onConfirm });
    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-dialog')).toBeInTheDocument();
    });
    expect(screen.getByTestId('operator-step-up-password')).toHaveValue('');
    expect(screen.getByTestId('operator-step-up-submit')).toBeDisabled();

    // Attempt second submit while first is still pending: blocked by confirming lock.
    await fireEvent.submit(screen.getByTestId('operator-step-up-form'));
    expect(onConfirm).toHaveBeenCalledTimes(1);

    pending.resolve(undefined);
    await waitFor(() => {
      expect(screen.getByTestId('operator-step-up-submit')).toBeEnabled();
    });
  });

  it('keeps EraseUserDialog open and surfaces API errors inline on erase failure, then succeeds on retry', async () => {
    const { backend, api, store, otherUsername } = await setupOperatorPage(true);

    render(OperatorAdminPage, {
      props: {
        store,
        username: 'hana',
        locale: 'en',
        timeZone: 'UTC',
        homeHref: '/',
        onGoHome: vi.fn(),
        onConfirmPassword: async (password: string) => {
          await backend.confirmPassword(password);
          await store.afterStepUpConfirmed();
        },
      },
    });

    await fireEvent.click(screen.getByTestId('operator-tab-subjects'));
    await fireEvent.input(screen.getByTestId('operator-search-query'), {
      target: { value: otherUsername },
    });
    await fireEvent.input(screen.getByTestId('operator-search-reason'), {
      target: { value: 'PIPA Art. 36 erasure error test' },
    });
    await fireEvent.click(screen.getByTestId('operator-search-submit'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-subject-card')).toBeInTheDocument();
    });

    vi.spyOn(api, 'eraseUser').mockRejectedValueOnce(
      new BackendError(409, { reason: 'last_admin' }),
    );

    await fireEvent.input(screen.getByTestId('operator-action-reason'), {
      target: { value: 'Immediate erasure attempt' },
    });
    await fireEvent.click(screen.getByTestId('operator-action-erase'));
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-dialog')).toBeInTheDocument();
    });
    await fireEvent.input(screen.getByTestId('operator-erase-username-input'), {
      target: { value: otherUsername },
    });
    await fireEvent.click(screen.getByTestId('operator-erase-confirm'));

    // Dialog stays open and surfaces the localized problem message inside the dialog.
    await waitFor(() => {
      expect(screen.getByTestId('operator-erase-dialog')).toBeInTheDocument();
      expect(screen.getByTestId('operator-erase-problem')).toHaveAttribute('role', 'alert');
      expect(screen.getByTestId('operator-erase-problem').textContent.trim()).not.toBe('');
      expect(screen.getByTestId('operator-erase-confirm')).toBeEnabled();
    });

    // Retrying inside the open dialog succeeds and closes it cleanly.
    await fireEvent.click(screen.getByTestId('operator-erase-confirm'));
    await waitFor(() => {
      expect(screen.queryByTestId('operator-erase-dialog')).toBeNull();
      expect(screen.getByTestId('operator-erase-status')).toBeInTheDocument();
    });
  });
});
