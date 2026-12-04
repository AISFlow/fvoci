/**
 * "Back" over a guarded dialog: while the dialog holds what would be lost, it
 * stays and asks, its entry in the history put back; the question has an
 * entry of its own over it, which the next "back" closes as "Cancel" does.
 * "Close anyway" takes both entries back out. Nothing held, "back" closes the
 * dialog at once, and a dialog closed leaves no question behind.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { CloseGuard } from '$lib/components/close-guard/close-guard.svelte.ts';
import SettingsDialog from '$lib/features/shell/SettingsDialog.svelte';
import { m } from '$lib/i18n/paraglide/messages.js';
import { overlayDepth } from '$lib/layout/back.svelte.ts';

import { loadTemplates, setup } from '../../state/support.ts';

/** Lets a `history.back()` and its `popstate` happen. */
const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 30));

beforeEach(() => {
  history.replaceState(null, '', '/w/t/boards/b/v');
});

afterEach(async () => {
  cleanup();
  await settle();
});

async function settingsWithANameNotSaved(): Promise<HTMLElement> {
  const { workspace } = setup(await loadTemplates());
  await workspace.load();
  render(SettingsDialog, { props: { open: true, workspace } });
  const dialog = await screen.findByTestId('settings-dialog');
  await waitFor(() => {
    expect(overlayDepth(history.state)).toBe(1);
  });
  await fireEvent.change(within(dialog).getByTestId('name-title'), {
    target: { value: 'prof' },
  });
  return dialog;
}

const nameTitle = (): string =>
  within(screen.getByTestId('settings-dialog')).getByTestId<HTMLSelectElement>('name-title').value;

describe('the guard of a dialog, on "back"', () => {
  it('keeps the dialog and asks while something holds it, and lets it go otherwise', () => {
    const guard = new CloseGuard();
    const close = vi.fn();
    expect(guard.stays(close)).toBe(false);
    expect(guard.asking).toBe(false);

    const unsaved = guard.hold(() => 'unsaved');
    expect(guard.stays(close)).toBe(true);
    expect(guard.asking).toBe(true);
    // The dialog closed some other way: the question goes, and the closing it waited for.
    guard.dismiss();
    expect(guard.asking).toBe(false);
    guard.leave();
    expect(close).not.toHaveBeenCalled();
    unsaved();
  });
});

describe('the settings with a name not saved', () => {
  it('"back" on the question takes it back alone: the dialog stays, with the name', async () => {
    const dialog = await settingsWithANameNotSaved();
    await fireEvent.click(within(dialog).getByTestId('close-settings'));
    await screen.findByRole('alertdialog');
    await waitFor(() => {
      expect(overlayDepth(history.state)).toBe(2);
    });

    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    expect(screen.getByTestId('settings-dialog')).toBeVisible();
    expect(nameTitle()).toBe('prof');
    // The entries settle after a `popstate`, which a slow run may see late.
    await waitFor(() => {
      expect(overlayDepth(history.state)).toBe(1);
    });
  });

  it('a plain "back" asks; "Cancel" keeps the name, and "Close anyway" leaves no entry', async () => {
    await settingsWithANameNotSaved();
    history.back();
    await settle();
    const asked = await screen.findByRole('alertdialog');
    expect(screen.getByTestId('settings-dialog')).toBeVisible();
    // The dialog's entry is put back, and the question's is over it.
    await waitFor(() => {
      expect(overlayDepth(history.state)).toBe(2);
    });

    await fireEvent.click(within(asked).getByRole('button', { name: m.shared_cancel() }));
    await settle();
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    expect(nameTitle()).toBe('prof');
    await waitFor(() => {
      expect(overlayDepth(history.state)).toBe(1);
    });

    history.back();
    await settle();
    const again = await screen.findByRole('alertdialog');
    await fireEvent.click(within(again).getByRole('button', { name: m.ui_close_guard_leave() }));
    await settle();
    await settle();
    await waitFor(() => {
      expect(screen.queryByTestId('settings-dialog')).toBeNull();
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
    await waitFor(() => {
      expect(overlayDepth(history.state)).toBe(0);
    });
  });

  it('nothing held, "back" closes the dialog at once and asks nothing', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    render(SettingsDialog, { props: { open: true, workspace } });
    await screen.findByTestId('settings-dialog');
    await waitFor(() => {
      expect(overlayDepth(history.state)).toBe(1);
    });
    history.back();
    await settle();
    await waitFor(() => {
      expect(screen.queryByTestId('settings-dialog')).toBeNull();
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});
