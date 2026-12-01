/**
 * Focus restoration for `open`-bound dialogs (`lib/focus.ts`,
 * `lib/layout/dialog-focus.svelte.ts`) and persistent `role="status"` live
 * regions (`PickList.svelte`, `InviteEmail.svelte`).
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import PickList from '$lib/components/pick-list/PickList.svelte';
import InviteEmail from '$lib/features/shell/InviteEmail.svelte';
import {
  bindDialogSurfaceOpener,
  claimDialogOpener,
  resolveDialogRestoreTarget,
  snapshotDialogOpener,
} from '$lib/focus.ts';

import DialogFocusHarness from './DialogFocusHarness.svelte';

afterEach(() => {
  cleanup();
});

const itemRow = createRawSnippet<[{ id: string }]>((item) => ({
  render: () => `<span>${item().id}</span>`,
}));

describe('focus restoration when open-bound dialogs close', () => {
  it('starts pointer-opener tracking eagerly on a fresh module before any dialog mounts or claimDialogOpener() runs', async () => {
    const safariBtn = document.createElement('button');
    document.body.append(safariBtn);
    try {
      expect(document.activeElement).toBe(document.body);
      await fireEvent.pointerDown(safariBtn);
      expect(claimDialogOpener().trigger).toBe(safariBtn);
    } finally {
      safariBtn.remove();
    }
  });

  it('returns focus on a fresh page when the very first dialog opens via Safari pointerdown without focusing its button, and also for focused triggers', async () => {
    render(DialogFocusHarness);
    const trigger = screen.getByTestId('direct-trigger');

    // First-ever open via pointerdown + click while activeElement is still body.
    expect(document.activeElement).toBe(document.body);
    await fireEvent.pointerDown(trigger);
    await fireEvent.click(trigger);
    const firstOpened = await screen.findByTestId('name-dialog');
    await fireEvent.click(within(firstOpened).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByTestId('name-dialog')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });

    // Keyboard / focused button activation.
    trigger.focus();
    await fireEvent.click(trigger);
    const dialog = await screen.findByTestId('name-dialog');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByTestId('name-dialog')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });
  });

  it('returns focus to the "…" ActionMenu trigger when a menu item opens a dialog via run or afterClose', async () => {
    render(DialogFocusHarness);
    const menuTrigger = screen.getByTestId('menu-trigger');

    // Menu item using `run`.
    menuTrigger.focus();
    await fireEvent.click(menuTrigger);
    const menu1 = await screen.findByRole('menu');
    await fireEvent.click(within(menu1).getByText('Open via run'));
    const confirmDialog = await screen.findByRole('alertdialog');
    await waitFor(() => {
      expect(confirmDialog.contains(document.activeElement)).toBe(true);
    });
    await fireEvent.click(within(confirmDialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
      expect(document.activeElement).toBe(menuTrigger);
    });

    // Menu item using `afterClose`.
    menuTrigger.focus();
    await fireEvent.click(menuTrigger);
    const menu2 = await screen.findByRole('menu');
    await fireEvent.click(within(menu2).getByText('Open via afterClose'));
    const nameDialog = await screen.findByTestId('name-dialog');
    await fireEvent.click(within(nameDialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByTestId('name-dialog')).toBeNull();
      expect(document.activeElement).toBe(menuTrigger);
    });

    // 390px compact mobile BottomSheet ActionMenu (`presentation="sheet"`).
    const sheetMenuTrigger = screen.getByTestId('sheet-menu-trigger');
    sheetMenuTrigger.focus();
    await fireEvent.click(sheetMenuTrigger);
    const sheetMenu = await screen.findByTestId('bottom-sheet');
    await fireEvent.click(within(sheetMenu).getByText('Open via run'));
    const mobileConfirm = await screen.findByRole('alertdialog');
    await waitFor(() => {
      expect(mobileConfirm.contains(document.activeElement)).toBe(true);
    });
    await fireEvent.click(within(mobileConfirm).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
      expect(document.activeElement).toBe(sheetMenuTrigger);
    });

    // Standalone 390px compact BottomSheet without explicit `returnFocus`.
    const mobileSheetTrigger = screen.getByTestId('mobile-sheet-trigger');
    mobileSheetTrigger.focus();
    await fireEvent.click(mobileSheetTrigger);
    const standaloneSheet = await screen.findByTestId('bottom-sheet');
    await fireEvent.click(within(standaloneSheet).getByRole('button', { name: 'Done' }));
    await waitFor(() => {
      expect(screen.queryByTestId('bottom-sheet')).toBeNull();
      expect(document.activeElement).toBe(mobileSheetTrigger);
    });
  });

  it('returns focus across asynchronous LazyDialog loading and across chained dialogs', async () => {
    render(DialogFocusHarness);

    // LazyDialog chunk loading asynchronously.
    const lazyTrigger = screen.getByTestId('lazy-trigger');
    lazyTrigger.focus();
    await fireEvent.click(lazyTrigger);
    const lazyDialog = await screen.findByTestId('name-dialog');
    await fireEvent.click(within(lazyDialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByTestId('name-dialog')).toBeNull();
      expect(document.activeElement).toBe(lazyTrigger);
    });

    // Chained dialogs (e.g. SettingsDialog closing to open AuditDialog).
    const chainTrigger = screen.getByTestId('chain-trigger');
    chainTrigger.focus();
    await fireEvent.click(chainTrigger);
    await screen.findByTestId('chain-first-dialog');
    await fireEvent.click(screen.getByTestId('open-second-dialog'));
    await screen.findByTestId('chain-second-dialog');
    await fireEvent.click(screen.getByTestId('close-second-dialog'));
    await waitFor(() => {
      expect(screen.queryByTestId('chain-second-dialog')).toBeNull();
      expect(document.activeElement).toBe(chainTrigger);
    });

    // ConfirmDialog opened from an ActionMenu inside a parent Dialog closing BOTH in the same tick.
    const parentTrigger = screen.getByTestId('parent-confirm-trigger');
    parentTrigger.focus();
    await fireEvent.click(parentTrigger);
    await screen.findByTestId('parent-with-confirm-dialog');
    const parentMenuTrigger = screen.getByTestId('parent-menu-trigger');
    parentMenuTrigger.focus();
    await fireEvent.click(parentMenuTrigger);
    const parentMenu = await screen.findByRole('menu');
    await fireEvent.click(within(parentMenu).getByText('Delete from parent'));
    const nestedConfirm = await screen.findByRole('alertdialog');
    await waitFor(() => {
      expect(nestedConfirm.contains(document.activeElement)).toBe(true);
    });
    await fireEvent.click(within(nestedConfirm).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
      expect(screen.queryByTestId('parent-with-confirm-dialog')).toBeNull();
      expect(document.activeElement).toBe(parentTrigger);
    });
  });

  it('falls back to the nearest connected focusable ancestor or <main> when the trigger unmounts, disables, or hides', async () => {
    render(DialogFocusHarness);

    // Nearest live focusable ancestor (`tabindex="0"`).
    const ancestor = screen.getByTestId('focusable-ancestor');
    const triggerWithAncestor = screen.getByTestId('vanishing-with-ancestor');
    triggerWithAncestor.focus();
    await fireEvent.click(triggerWithAncestor);
    await screen.findByTestId('unmounting-dialog');
    await fireEvent.click(screen.getByTestId('remove-ancestor-trigger-and-close'));
    await waitFor(() => {
      expect(screen.queryByTestId('unmounting-dialog')).toBeNull();
      expect(document.activeElement).toBe(ancestor);
    });

    // Fallback to `<main tabindex="-1">` when no focusable ancestor remains.
    const main = screen.getByTestId('harness-main');
    const triggerMainOnly = screen.getByTestId('vanishing-to-main');
    triggerMainOnly.focus();
    await fireEvent.click(triggerMainOnly);
    await screen.findByTestId('main-fallback-dialog');
    await fireEvent.click(screen.getByTestId('remove-main-trigger-and-close'));
    await waitFor(() => {
      expect(screen.queryByTestId('main-fallback-dialog')).toBeNull();
      expect(document.activeElement).toBe(main);
    });

    // Skips a `disabled` trigger and falls back to `<main>`.
    const disablingTrigger = screen.getByTestId('disabling-trigger');
    disablingTrigger.focus();
    await fireEvent.click(disablingTrigger);
    const disabledDialog = await screen.findByTestId('disabled-fallback-dialog');
    await waitFor(() => {
      expect(disabledDialog.contains(document.activeElement)).toBe(true);
    });
    await fireEvent.click(screen.getByTestId('disable-trigger-and-close'));
    await waitFor(() => {
      expect(screen.queryByTestId('disabled-fallback-dialog')).toBeNull();
      expect(document.activeElement).toBe(main);
    });

    // Skips an `aria-hidden="true"` trigger and falls back to `<main>`.
    const hidingTrigger = screen.getByTestId('hiding-trigger');
    hidingTrigger.focus();
    await fireEvent.click(hidingTrigger);
    const hiddenDialog = await screen.findByTestId('hidden-fallback-dialog');
    await waitFor(() => {
      expect(hiddenDialog.contains(document.activeElement)).toBe(true);
    });
    await fireEvent.click(screen.getByTestId('hide-trigger-and-close'));
    await waitFor(() => {
      expect(screen.queryByTestId('hidden-fallback-dialog')).toBeNull();
      expect(document.activeElement).toBe(main);
    });

    // Skips a trigger inside a parent dialog that is still connected with `data-state="closed"`.
    const outerBtn = document.createElement('button');
    const parentDialog = document.createElement('div');
    parentDialog.setAttribute('data-slot', 'dialog-content');
    parentDialog.setAttribute('data-state', 'closed');
    const innerBtn = document.createElement('button');
    parentDialog.append(innerBtn);
    document.body.append(outerBtn, parentDialog);
    bindDialogSurfaceOpener(parentDialog, snapshotDialogOpener(outerBtn));
    const innerOpener = snapshotDialogOpener(innerBtn);
    expect(resolveDialogRestoreTarget(innerOpener)).toBe(outerBtn);
    outerBtn.remove();
    parentDialog.remove();

    // Terminates cleanly on a mutual-opener cycle (`dialogA <-> dialogB` both closing) and falls back to `<main>`.
    const dialogA = document.createElement('div');
    dialogA.setAttribute('data-slot', 'dialog-content');
    dialogA.setAttribute('data-state', 'closed');
    const btnA = document.createElement('button');
    dialogA.append(btnA);
    const dialogB = document.createElement('div');
    dialogB.setAttribute('data-slot', 'dialog-content');
    dialogB.setAttribute('data-state', 'closed');
    const btnB = document.createElement('button');
    dialogB.append(btnB);
    document.body.append(dialogA, dialogB);
    try {
      const openerFromA = snapshotDialogOpener(btnA);
      const openerFromB = snapshotDialogOpener(btnB);
      bindDialogSurfaceOpener(dialogA, openerFromB);
      bindDialogSurfaceOpener(dialogB, openerFromA);
      expect(resolveDialogRestoreTarget(openerFromA)).toBe(main);
    } finally {
      dialogA.remove();
      dialogB.remove();
    }
  });
});

describe('persistent role="status" containers in PickList and InviteEmail', () => {
  it('keeps PickList status node mounted and updates only its text as matches appear and disappear', async () => {
    const textOf = (item: { id: string }): string => item.id;
    render(PickList, {
      props: {
        items: [{ id: 'Alpha' }, { id: 'Beta' }],
        textOf,
        selected: [],
        label: 'Pick card',
        emptyText: 'No matches',
        row: itemRow,
        onPick: vi.fn(),
      },
    });

    const status = screen.getByRole('status');
    expect(status).toHaveTextContent(/^$/);
    expect(status).toHaveClass('sr-only');

    const combobox = screen.getByRole('combobox', { name: 'Pick card' });
    await fireEvent.input(combobox, { target: { value: 'Zeta' } });
    expect(screen.getByRole('status')).toBe(status);
    expect(status).toHaveTextContent('No matches');
    expect(status).not.toHaveClass('sr-only');

    await fireEvent.input(combobox, { target: { value: '' } });
    expect(screen.getByRole('status')).toBe(status);
    expect(status).toHaveTextContent(/^$/);
    expect(status).toHaveClass('sr-only');
  });

  it('keeps InviteEmail status node mounted before and after sending invitation mail', async () => {
    const send = vi.fn(() => Promise.resolve());
    render(InviteEmail, {
      props: {
        mail: { available: () => Promise.resolve(true), send },
        workspaceId: 'w1',
        token: 'tok',
        language: 'en',
        hint: 'Each recipient gets their own link.',
      },
    });

    const field = await screen.findByLabelText('Email invitation to');
    const status = screen.getByRole('status');
    expect(status).toHaveTextContent(/^$/);
    expect(status).toHaveClass('sr-only');

    await fireEvent.input(field, { target: { value: 'ada@example.test' } });
    await fireEvent.submit(screen.getByTestId('invite-email-form'));
    await waitFor(() => {
      expect(status).toHaveTextContent('Invitation mail queued');
    });
    expect(screen.getByRole('status')).toBe(status);
    expect(status).not.toHaveClass('sr-only');
  });
});
