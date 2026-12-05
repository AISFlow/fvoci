/**
 * A board's intake forms in its share dialog: a form naming properties and
 * options the board no longer has is turned off and saved all the same, its
 * editor sending none of them and leaving whether it takes responses to the
 * switch; the changes of a form are sent one after another; a form made while
 * the list is read is kept when it comes; consent is asked with words; what
 * the admin typed is sent as typed, and what the server refuses is named where
 * it is; and a save answered late leaves the editor of another form open.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import BoardFormsSection from '$lib/features/forms/BoardFormsSection.svelte';
import { localDay, prunedSettings, sentSettings } from '$lib/features/forms/form-settings.ts';
import type { Container, PropertyTemplate } from '$lib/logic/wire.ts';
import type { BoardForm, BoardForms, BoardFormSettings } from '$lib/state/board-form-types.ts';
import { BackendError } from '$lib/state/backend.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

afterEach(() => {
  cleanup();
});

const select = (id: string, options: string[]): PropertyTemplate => ({
  id,
  name: id.toUpperCase(),
  type: 'select',
  options: options.map((option) => ({ id: option, label: option, color: 'blue' })),
});

/** The board as it is now: the option `bug`, and the properties `source` and `gone`, went. */
const PROPERTIES: PropertyTemplate[] = [
  select('kind', ['idea']),
  { id: 'steps', name: 'Steps', type: 'text', options: [] },
  select('cohort', ['b']),
  { id: 'owner', name: 'Owner', type: 'person', options: [] },
  { id: 'mail', name: 'Mail', type: 'email', options: [] },
];

/** A form as it was stored before they went. */
const STALE: BoardForm = {
  id: 'form-1',
  boardId: 'board-1',
  token: 'token-1',
  title: 'Report',
  description: '',
  enabled: true,
  submitLabel: '',
  thankYouMessage: '',
  titleFieldLabel: '',
  fields: [
    { propertyId: 'gone', label: '', helpText: '', required: true },
    { propertyId: 'kind', label: '', helpText: '', required: true },
    {
      propertyId: 'steps',
      label: 'Steps',
      helpText: '',
      required: true,
      showWhen: { propertyId: 'kind', equalsOptionId: 'bug' },
    },
  ],
  defaultProperties: { source: 'web', owner: 'someone' },
  consentRequired: false,
  consentText: '',
  randomAssignment: { propertyId: 'cohort', optionIds: ['a', 'b'], strategy: 'balanced' },
  assignmentCounts: {},
  submissionCount: 0,
  createdBy: 'user-1',
  createdAt: 1,
  updatedAt: 1,
};

function settingsOf(form: BoardForm): BoardFormSettings {
  const { id: _id, boardId: _board, token: _token, assignmentCounts: _counts, ...rest } = form;
  const {
    submissionCount: _count,
    createdBy: _by,
    createdAt: _at,
    updatedAt: _updated,
    ...settings
  } = rest;
  return settings;
}

/** A change of the form that the server takes, the form answered as changed. */
function taken() {
  return vi.fn<BoardForms['update']>((_ws, _board, _id, patch) =>
    Promise.resolve({ ...STALE, ...patch, randomAssignment: undefined }),
  );
}

function shown(calls: Partial<BoardForms>): void {
  const forms = {
    list: () => Promise.resolve([STALE]),
    update: taken(),
    ...calls,
  } as BoardForms;
  const workspace = {
    info: { id: 'ws-1' },
    backend: { boardForms: () => Promise.resolve(forms) },
  } as unknown as Workspace;
  const board = { id: 'board-1', cardProperties: PROPERTIES } as unknown as Container;
  render(BoardFormsSection, { workspace, board, formUrl: (token: string) => `/forms/${token}` });
}

/** A promise and what settles it. */
function deferred<T>() {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

describe('the settings of a form as the editor has them', () => {
  it('leave out what names what the board no longer has', () => {
    const pruned = prunedSettings(settingsOf(STALE), PROPERTIES);
    expect(pruned.fields).toEqual([
      { propertyId: 'kind', label: '', helpText: '', required: true },
      { propertyId: 'steps', label: 'Steps', helpText: '', required: true, showWhen: undefined },
    ]);
    expect(pruned.defaultProperties).toEqual({});
    expect(pruned.randomAssignment).toEqual({
      propertyId: 'cohort',
      optionIds: ['b'],
      strategy: 'balanced',
    });
    const narrower = PROPERTIES.map((property) =>
      property.id === 'cohort' ? { ...property, options: [] } : property,
    );
    expect(prunedSettings(settingsOf(STALE), narrower).randomAssignment).toBeUndefined();
  });

  it('leave out a text set unasked that the kind its property has now does not take', () => {
    const typed = (type: PropertyTemplate['type']): PropertyTemplate[] => [
      { id: 'source', name: 'Source', type, options: [] },
    ];
    const set = (value: string) => ({ ...settingsOf(STALE), defaultProperties: { source: value } });
    expect(prunedSettings(set('web'), typed('number')).defaultProperties).toEqual({});
    expect(prunedSettings(set('12 kg'), typed('number')).defaultProperties).toEqual({
      source: '12 kg',
    });
    expect(prunedSettings(set('web'), typed('email')).defaultProperties).toEqual({});
    expect(prunedSettings(set('a b'), typed('url')).defaultProperties).toEqual({});
    expect(prunedSettings(set('web'), typed('phone')).defaultProperties).toEqual({
      source: 'web',
    });
    // Sent, what the admin typed goes as it is, for the server to say where it is wrong.
    expect(sentSettings(set('web'), typed('number')).defaultProperties).toEqual({
      source: 'web',
    });
    expect(sentSettings(settingsOf(STALE), PROPERTIES)).toEqual(
      prunedSettings(settingsOf(STALE), PROPERTIES),
    );
  });

  it('start a date on the day where the admin is', () => {
    expect(localDay(new Date(2026, 0, 2, 23, 30))).toBe('2026-01-02');
    expect(localDay(new Date(2026, 11, 31, 0, 5))).toBe('2026-12-31');
  });
});

describe("a board's intake forms", () => {
  it('turns a stale form off by whether it takes responses alone', async () => {
    const update = taken();
    shown({ update });
    await fireEvent.click(await screen.findByTestId('board-form-enabled'));
    await waitFor(() => {
      expect(update).toHaveBeenCalledWith('ws-1', 'board-1', 'form-1', { enabled: false });
    });
  });

  it('saves a stale form without what is gone, and leaves its switch alone', async () => {
    const update = taken();
    shown({ update });
    await fireEvent.click(await screen.findByTestId('board-form-edit'));
    await fireEvent.click(await screen.findByTestId('form-editor-save'));
    await waitFor(() => {
      expect(update).toHaveBeenCalledTimes(1);
    });
    const patch = update.mock.calls[0]?.[3];
    expect(patch).not.toHaveProperty('enabled');
    expect(patch?.fields?.map((field) => field.propertyId)).toEqual(['kind', 'steps']);
    expect(patch?.fields?.[1]?.showWhen).toBeUndefined();
    expect(patch?.defaultProperties).toEqual({});
    expect(patch?.randomAssignment).toEqual({
      propertyId: 'cohort',
      optionIds: ['b'],
      strategy: 'balanced',
    });
    await waitFor(() => {
      expect(screen.queryByTestId('form-editor')).toBeNull();
    });
  });

  it('sends the changes of a form one after another', async () => {
    const first = deferred<BoardForm>();
    const update = vi
      .fn<BoardForms['update']>()
      .mockReturnValueOnce(first.promise)
      .mockResolvedValue({ ...STALE, enabled: true });
    shown({ update });
    const toggle = await screen.findByTestId('board-form-enabled');
    await fireEvent.click(toggle);
    await fireEvent.click(toggle);
    await waitFor(() => {
      expect(update).toHaveBeenCalledTimes(1);
    });
    first.resolve({ ...STALE, enabled: false });
    await waitFor(() => {
      expect(update).toHaveBeenCalledTimes(2);
    });
  });

  it('keeps a form made while the list is read', async () => {
    const listed = deferred<BoardForm[]>();
    const made = { ...STALE, id: 'form-2', title: 'Made here', fields: [] };
    shown({
      list: () => listed.promise,
      create: vi.fn(() => Promise.resolve(made)),
    });
    await fireEvent.click(screen.getByTestId('board-forms-new'));
    await fireEvent.input(await screen.findByTestId('form-editor-title'), {
      target: { value: 'Made here' },
    });
    await fireEvent.click(screen.getByTestId('form-editor-save'));
    expect(await screen.findByText('Made here')).toBeInTheDocument();
    listed.resolve([STALE]);
    await waitFor(() => {
      expect(screen.getAllByTestId('board-form')).toHaveLength(2);
    });
    expect(screen.getByText('Made here')).toBeInTheDocument();
  });

  it('sends a default as the admin typed it, and names it where the server refuses it', async () => {
    const update = vi.fn<BoardForms['update']>(() =>
      Promise.reject(
        new BackendError(400, {
          errors: [{ pointer: '/defaultProperties/mail', detail: 'no address', reason: 'invalid' }],
        }),
      ),
    );
    const mailed = { ...STALE, defaultProperties: { mail: 'someone@example.com' } };
    shown({ list: () => Promise.resolve([mailed]), update });
    await fireEvent.click(await screen.findByTestId('board-form-edit'));
    const mail = screen.getByRole('textbox', { name: 'Mail' });
    await fireEvent.input(mail, { target: { value: 'not an address' } });
    await fireEvent.click(screen.getByTestId('form-editor-save'));
    expect(await screen.findByText('The change was not saved. Check: Mail')).toBeInTheDocument();
    expect(update.mock.calls[0]?.[3].defaultProperties).toEqual({ mail: 'not an address' });
    expect(screen.getByTestId('form-editor')).toBeInTheDocument();
  });

  it('leaves the editor of another form open when a save is answered after it opened', async () => {
    const first = deferred<BoardForm>();
    const update = vi.fn<BoardForms['update']>(() => first.promise);
    const second = { ...STALE, id: 'form-2', title: 'Second' };
    shown({ list: () => Promise.resolve([STALE, second]), update });
    const [edit] = await screen.findAllByTestId('board-form-edit');
    if (!edit) throw new Error('no form to edit');
    await fireEvent.click(edit);
    await fireEvent.click(await screen.findByTestId('form-editor-save'));
    expect(update).toHaveBeenCalledTimes(1);
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(screen.queryByTestId('form-editor')).toBeNull();
    });
    const edits = screen.getAllByTestId('board-form-edit');
    await fireEvent.click(edits[edits.length - 1] ?? edit);
    expect(await screen.findByTestId('form-editor-title')).toHaveValue('Second');
    first.resolve({ ...STALE, title: 'Saved late' });
    expect(await screen.findByText('Saved late')).toBeInTheDocument();
    await new Promise((resolve) => setTimeout(resolve, 0));
    // Closing is drawn before the sheet goes: it is said at once.
    expect(screen.getByTestId('form-editor')).toHaveAttribute('data-state', 'open');
    expect(screen.getByTestId('form-editor-title')).toHaveValue('Second');
  });

  it('asks for consent with words, and names where the server refused', async () => {
    const update = vi.fn<BoardForms['update']>(() =>
      Promise.reject(
        new BackendError(400, {
          errors: [{ pointer: '/fields/0/propertyId', detail: 'gone', reason: 'invalid' }],
        }),
      ),
    );
    shown({ update });
    await fireEvent.click(await screen.findByTestId('board-form-edit'));
    await fireEvent.click(await screen.findByTestId('form-editor-consent'));
    const words = screen.getByTestId('form-editor-consent-text');
    expect(words).toHaveValue('I agree to send this information.');
    await fireEvent.input(words, { target: { value: ' ' } });
    expect(screen.getByTestId('form-editor-save')).toBeDisabled();
    expect(screen.getByText('Write what respondents agree to.')).toBeInTheDocument();
    await fireEvent.input(words, { target: { value: 'Yes' } });
    await fireEvent.click(screen.getByTestId('form-editor-save'));
    expect(await screen.findByText('The change was not saved. Check: KIND')).toBeInTheDocument();
  });
});
