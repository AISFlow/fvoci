/**
 * The share dialog of a board in a shared workspace: a search that finds
 * nobody of it offers its administrator to invite somebody new, which closes
 * the share dialog and opens the people's; nobody else is offered it. Taking a
 * member off the board is asked first: "back" answers the question as
 * "Cancel" does, and the dialog, closed by whatever way, takes it away.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { overlayDepth } from '$lib/layout/back.svelte.ts';
import { firstKanban } from '$lib/state/workspace-entry.ts';
import type { Shareable } from '$lib/state/member-writes.ts';
import type { People } from '$lib/state/people-types.ts';
import { providePeople } from '$lib/state/people.ts';

import { setup } from '../../state/support.ts';
import ShareInviteHarness from './ShareInviteHarness.svelte';

/** Lets a `history.back()` and its `popstate` happen. */
const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 30));

beforeEach(() => {
  history.replaceState(null, '', '/w/t/boards/b/v');
});

afterEach(async () => {
  cleanup();
  await settle();
});

async function opened(role: 'admin' | 'member') {
  const made = setup();
  const shared = (await made.backend.workspaces()).find((one) => one.kind !== 'personal');
  if (!shared) throw new Error('no shared workspace');
  await made.workspace.load(shared.id);
  const people = {
    invitations: () => Promise.resolve([]),
    members: () => Promise.resolve([]),
  } as Partial<People> as People;
  providePeople(made.workspace, { people, inviteLink: (token: string) => token });
  if (made.workspace.info) made.workspace.info = { ...made.workspace.info, role };
  const { board } = await made.backend.createBoard(
    shared.id,
    { title: 'Garden' },
    firstKanban([], 'Board'),
  );
  const members = [
    ...(await made.backend.members(board.id)),
    { containerId: board.id, userId: 'someone-else', role: 'editor' as const, synthetic: false },
  ];
  const removeMember = vi.fn(() => Promise.resolve());
  const shareable = {
    workspace: made.workspace,
    containerId: board.id,
    container: board,
    members,
    orderedMembers: members,
    setOpen: vi.fn(),
    setMinimumRole: vi.fn(),
    addMember: vi.fn(),
    setMemberRole: vi.fn(),
    removeMember,
  } as unknown as Shareable;
  render(ShareInviteHarness, {
    props: { workspace: made.workspace, shareable, linkOf: (token: string) => token },
  });
  await screen.findByTestId('share-dialog');
  return { removeMember };
}

/** Asks to take the other member off; the question. */
async function askToRemove(): Promise<HTMLElement> {
  const list = await screen.findByTestId('share-members');
  const remove = within(list)
    .getAllByRole('button', { name: /^Remove / })
    .find((button) => !button.hasAttribute('disabled'));
  if (!remove) throw new Error('no member to take off');
  await fireEvent.click(remove);
  return screen.findByRole('alertdialog');
}

async function overlaysAre(depth: number): Promise<void> {
  await waitFor(() => {
    expect(overlayDepth(history.state)).toBe(depth);
  });
}

async function searchNobody(): Promise<void> {
  await fireEvent.input(await screen.findByTestId('share-search'), {
    target: { value: 'nobody by this name' },
  });
}

describe('the share dialog in a shared workspace', () => {
  it('offers its administrator to invite somebody new when the search finds nobody', async () => {
    await opened('admin');
    expect(screen.queryByTestId('share-invite-member')).toBeNull();
    await searchNobody();
    const invite = await screen.findByTestId('share-invite-member');
    expect(invite).toHaveTextContent('Invite a new member to the workspace');
    await fireEvent.click(invite);
    expect(screen.getByTestId('harness-share-open')).toHaveTextContent('false');
    expect(screen.getByTestId('harness-people-open')).toHaveTextContent('true');
  });

  it('offers it to nobody who does not administer the workspace', async () => {
    await opened('member');
    await searchNobody();
    await waitFor(() => {
      expect(screen.getByTestId('share-dialog')).toHaveTextContent('Nobody in');
    });
    expect(screen.queryByTestId('share-invite-member')).toBeNull();
  });

  it('asks before it takes a member off', async () => {
    const { removeMember } = await opened('admin');
    const asked = await askToRemove();
    expect(asked).toHaveTextContent(/^Remove .+ from the members\?/);
    expect(removeMember).not.toHaveBeenCalled();
    await fireEvent.click(within(asked).getByRole('button', { name: 'Remove' }));
    await waitFor(() => {
      expect(removeMember).toHaveBeenCalledExactlyOnceWith('someone-else');
    });
  });

  it('"back" on the question takes it back alone: the dialog stays, nobody is taken off', async () => {
    const { removeMember } = await opened('admin');
    await overlaysAre(1);
    await askToRemove();
    await overlaysAre(2);
    history.back();
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    await overlaysAre(1);
    expect(screen.getByTestId('harness-share-open')).toHaveTextContent('true');
    expect(screen.getByTestId('share-dialog')).toBeInTheDocument();
    expect(removeMember).not.toHaveBeenCalled();
  });

  it('closed from elsewhere, the dialog takes the question with it and leaves no entry', async () => {
    const { removeMember } = await opened('admin');
    await askToRemove();
    await overlaysAre(2);
    await fireEvent.click(screen.getByTestId('harness-close-share'));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    await overlaysAre(0);
    // Opened again, it asks nothing until asked.
    await fireEvent.click(screen.getByTestId('harness-open-share'));
    await screen.findByTestId('share-dialog');
    await overlaysAre(1);
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(removeMember).not.toHaveBeenCalled();
  });
});
