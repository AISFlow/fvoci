/**
 * A dialog that holds what would be lost asks before it closes by `Esc`, a
 * press outside or its close button: the settings while the name has edits
 * not saved, the people while the link of an invitation made there is neither
 * copied nor mailed. Nothing held, it closes at once.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { CloseGuard } from '$lib/components/close-guard/close-guard.svelte.ts';
import PeopleDialog from '$lib/features/shell/PeopleDialog.svelte';
import SettingsDialog from '$lib/features/shell/SettingsDialog.svelte';
import type { Invitation, People } from '$lib/state/people-types.ts';

import { loadTemplates, setup } from '../../state/support.ts';

afterEach(() => {
  cleanup();
  Reflect.deleteProperty(navigator, 'clipboard');
});

/** Presses `Esc` where the focus is, as the dialog hears it. */
async function escape(): Promise<void> {
  await fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
}

describe('the guard of a dialog', () => {
  it('names a secret first, as it cannot be had again, and lets go of what is gone', () => {
    const guard = new CloseGuard();
    const close = vi.fn();
    const unsaved = guard.hold(() => 'unsaved');
    const secret = guard.hold(() => 'secret');
    expect(guard.held()).toBe('secret');
    guard.close(close);
    expect(close).not.toHaveBeenCalled();
    expect(guard.asking).toBe(true);
    expect(guard.asked).toBe('secret');
    guard.leave();
    expect(close).toHaveBeenCalledOnce();

    secret();
    expect(guard.held()).toBe('unsaved');
    unsaved();
    guard.close(close);
    expect(close).toHaveBeenCalledTimes(2);
  });
});

describe('the settings', () => {
  it('ask before closing on a name not saved, and close at once without one', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    render(SettingsDialog, { props: { open: true, workspace } });
    const dialog = await screen.findByTestId('settings-dialog');
    await fireEvent.change(within(dialog).getByTestId('name-title'), {
      target: { value: 'prof' },
    });

    await escape();
    const asked = await screen.findByRole('alertdialog');
    expect(asked).toHaveTextContent('Close without keeping it?');
    expect(asked).toHaveTextContent('What you changed is not saved yet.');
    await fireEvent.click(within(asked).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    expect(screen.getByTestId('settings-dialog')).toBeInTheDocument();

    // The close button asks the same.
    await fireEvent.click(screen.getByTestId('close-settings'));
    await fireEvent.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Close anyway' }),
    );
    await waitFor(() => {
      expect(screen.queryByTestId('settings-dialog')).toBeNull();
    });
  });

  it('close at once with nothing changed', async () => {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    render(SettingsDialog, { props: { open: true, workspace } });
    await screen.findByTestId('settings-dialog');
    await fireEvent.click(screen.getByTestId('close-settings'));
    await waitFor(() => {
      expect(screen.queryByTestId('settings-dialog')).toBeNull();
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});

describe('the people of a workspace', () => {
  const made: Invitation = {
    id: 'l1',
    role: 'member',
    createdBy: 'u1',
    createdAt: 0,
    expiresAt: 7 * 86_400_000,
    uses: 0,
  };

  async function opened() {
    const { workspace } = setup(await loadTemplates());
    await workspace.load();
    if (workspace.info) workspace.info = { ...workspace.info, role: 'admin' };
    const people = {
      members: () => Promise.resolve([]),
      invitations: () => Promise.resolve([made]),
      inviteMembers: () => Promise.resolve({ ...made, token: 'the-token' }),
      guestInvitations: () => Promise.resolve(true),
    } as Partial<People> as People;
    render(PeopleDialog, {
      props: {
        open: true,
        workspace,
        people,
        inviteLink: (token: string) => `https://here/${token}`,
      },
    });
    await fireEvent.click(await screen.findByTestId('people-make-link'));
    await screen.findByTestId('people-link');
  }

  it('ask before closing on a link made and not copied: it is not shown again', async () => {
    await opened();
    await escape();
    const asked = await screen.findByRole('alertdialog');
    expect(asked).toHaveTextContent('This is shown only once and you have not copied it.');
    await fireEvent.click(within(asked).getByRole('button', { name: 'Close anyway' }));
    await waitFor(() => {
      expect(screen.queryByTestId('people-dialog')).toBeNull();
    });
  });

  it('close at once once the link was copied', async () => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: () => Promise.resolve() },
    });
    await opened();
    await fireEvent.click(screen.getByTestId('people-link-copy'));
    await waitFor(() => {
      expect(screen.getByTestId('people-link-copy')).toHaveAccessibleName('Copied');
    });
    await escape();
    await waitFor(() => {
      expect(screen.queryByTestId('people-dialog')).toBeNull();
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});
