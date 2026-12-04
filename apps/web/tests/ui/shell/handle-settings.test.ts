/**
 * The @mention handle in the settings: made by the server of the address the
 * account signs in at, shown with its "@", said what it is for, and changed
 * with the name; one somebody else has is told beside the field.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import SettingsDialog from '$lib/features/shell/SettingsDialog.svelte';
import { m } from '$lib/i18n/paraglide/messages.js';

import { setup } from '../../state/support.ts';

/** Lets the dialog's `history.back()` and its `popstate` happen. */
const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 30));

beforeEach(() => {
  history.replaceState(null, '', '/w/t/boards/b/v');
});

afterEach(async () => {
  cleanup();
  await settle();
});

async function settings() {
  const made = setup();
  await made.workspace.load();
  render(SettingsDialog, { props: { open: true, workspace: made.workspace } });
  const dialog = await screen.findByTestId('settings-dialog');
  const name = dialog.querySelector<HTMLElement>('[data-setting="name"]');
  if (!name) throw new Error('the settings have no name');
  return { ...made, name, handle: within(name).getByTestId('handle-input') };
}

describe('the @mention handle in the settings', () => {
  it('shows the handle with its "@", says what it is for, and is no part of the sign-in', async () => {
    const { workspace, name, handle } = await settings();
    expect(handle).toHaveValue(workspace.me?.username);
    expect(handle).toHaveAccessibleName(m.account_handle());
    expect(handle).toHaveAccessibleDescription(m.account_handle_hint());
    expect(handle).toHaveAttribute('autocapitalize', 'none');
    expect(handle).toHaveAttribute('spellcheck', 'false');
    expect(handle.parentElement).toHaveTextContent('@');
    // Nothing to save until it changes.
    expect(
      within(name).getByRole('button', { name: m.account_display_name_save() }),
    ).toBeDisabled();
  });

  it('tells a handle somebody else has beside the field, and changes it once free', async () => {
    const { workspace, other, name, handle } = await settings();
    const theirs = (await other.me()).username;
    const save = within(name).getByRole('button', { name: m.account_display_name_save() });

    await fireEvent.input(handle, { target: { value: theirs.toUpperCase() } });
    await fireEvent.click(save);
    expect(await within(name).findByTestId('problem-username')).toHaveTextContent(
      m.account_username_taken(),
    );
    expect(handle).toHaveAttribute('aria-invalid', 'true');
    expect(workspace.me?.username).not.toBe(theirs);

    await fireEvent.input(handle, { target: { value: ' ada.l ' } });
    await fireEvent.click(save);
    await waitFor(() => {
      expect(workspace.me?.username).toBe('ada.l');
    });
    expect(within(name).queryByTestId('problem-username')).toBeNull();
    expect(handle).toHaveValue('ada.l');
    expect(handle).not.toHaveAttribute('aria-invalid');
  });

  it('follows a handle changed meanwhile in another tab, as no edit to ask about or to send', async () => {
    const { workspace, backend, name, handle } = await settings();
    const save = within(name).getByRole('button', { name: m.account_display_name_save() });
    expect(save).toBeDisabled();
    await backend.patchMe({ username: 'elsewhere' });
    await waitFor(() => {
      expect(handle).toHaveValue('elsewhere');
    });
    // Nothing of the reader's is changed: nothing to save, nothing to ask before closing.
    expect(save).toBeDisabled();
    await fireEvent.input(within(name).getByRole('textbox', { name: 'Name of your own' }), {
      target: { value: 'Ada' },
    });
    await fireEvent.click(save);
    await waitFor(() => {
      expect(workspace.me?.displayName).toBe('Ada');
    });
    expect(workspace.me?.username).toBe('elsewhere');
    expect(handle).toHaveValue('elsewhere');
    expect(save).toBeDisabled();
  });

  it('keeps a handle the reader typed when another tab changes it meanwhile, and saves theirs', async () => {
    const { workspace, backend, name, handle } = await settings();
    const save = within(name).getByRole('button', { name: m.account_display_name_save() });
    await fireEvent.input(handle, { target: { value: 'typed.here' } });
    await backend.patchMe({ username: 'elsewhere' });
    await waitFor(() => {
      expect(workspace.me?.username).toBe('elsewhere');
    });
    expect(handle).toHaveValue('typed.here');
    expect(save).toBeEnabled();
    await fireEvent.click(save);
    await waitFor(() => {
      expect(workspace.me?.username).toBe('typed.here');
    });
    expect(handle).toHaveValue('typed.here');
    expect(save).toBeDisabled();
  });

  it('says a blank handle is wanted, and sends nothing of the name with it', async () => {
    const { workspace, name, handle } = await settings();
    const before = workspace.me?.username;
    await fireEvent.input(handle, { target: { value: '  ' } });
    await fireEvent.click(
      within(name).getByRole('button', { name: m.account_display_name_save() }),
    );
    expect(await within(name).findByTestId('problem-username')).toHaveTextContent(
      m.account_field_required(),
    );
    expect(workspace.me?.username).toBe(before);
  });
});
