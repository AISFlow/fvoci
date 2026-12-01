/**
 * The pane of a workspace with nothing in it: who can make something is led to
 * the picker of a board or a wiki by a button, and who cannot has none.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { m } from '$lib/i18n/paraglide/messages.js';
import WorkspaceStart from '$lib/features/shell/WorkspaceStart.svelte';

afterEach(cleanup);

describe('the pane of a workspace with nothing in it', () => {
  it('leads to making a board or a wiki, by a button', async () => {
    const onAddBoard = vi.fn();
    render(WorkspaceStart, { own: false, onAddBoard });
    expect(screen.getByText(m.app_no_boards())).toBeVisible();
    await fireEvent.click(screen.getByRole('button', { name: m.shell_add_board() }));
    expect(onAddBoard).toHaveBeenCalledOnce();
  });

  it('says what the reader’s own space is first, and still leads to making something', () => {
    render(WorkspaceStart, { own: true, onAddBoard: vi.fn() });
    expect(screen.getByRole('heading', { name: m.own_space_name() })).toBeVisible();
    expect(screen.getByTestId('workspace-start-add')).toBeVisible();
  });

  it('has no button where the reader makes nothing (a guest)', () => {
    render(WorkspaceStart, { own: false });
    expect(screen.getByTestId('workspace-start')).toBeVisible();
    expect(screen.queryByTestId('workspace-start-add')).not.toBeInTheDocument();
  });
});
