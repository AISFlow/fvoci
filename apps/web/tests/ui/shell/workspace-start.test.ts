/**
 * The pane of a workspace with nothing in it: headed by its name, it says what
 * can be made there; who can make something is led to the picker of a board
 * or a wiki by a button, and who cannot has none. Its administrator is offered
 * to invite members; the diary is said to be in the reader's own space.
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
    expect(screen.queryByTestId('workspace-start-kinds')).not.toBeInTheDocument();
    expect(screen.queryByTestId('workspace-start-invite')).not.toBeInTheDocument();
  });

  it('is headed by the workspace’s name and says what can be made in it, the diary elsewhere', () => {
    render(WorkspaceStart, {
      own: false,
      name: 'Garden club',
      kinds: ['board', 'wiki', 'course'],
      diary: true,
      onAddBoard: vi.fn(),
    });
    expect(screen.getByRole('heading', { level: 1, name: 'Garden club' })).toBeVisible();
    const kinds = screen.getByRole('list', { name: m.workspace_start_kinds() });
    expect(
      Array.from(kinds.querySelectorAll('li'), (item) =>
        item.textContent.replace(/\s+/g, ' ').trim(),
      ),
    ).toEqual([
      `${m.new_kind_board()} · ${m.new_kind_board_hint()}`,
      `${m.new_kind_wiki()} · ${m.new_kind_wiki_hint()}`,
      `${m.new_kind_course()} · ${m.new_kind_course_hint()}`,
    ]);
    expect(screen.getByTestId('workspace-start-diary')).toHaveTextContent(
      m.workspace_start_diary(),
    );
    expect(screen.queryByTestId('workspace-start-invite')).not.toBeInTheDocument();
  });

  it('offers its administrator to invite members', async () => {
    const onInvite = vi.fn();
    render(WorkspaceStart, { own: false, name: 'Garden club', onAddBoard: vi.fn(), onInvite });
    const invite = screen.getByRole('button', { name: m.workspace_start_invite() });
    expect(invite).toHaveAttribute('aria-haspopup', 'dialog');
    await fireEvent.click(invite);
    expect(onInvite).toHaveBeenCalledOnce();
  });
});
