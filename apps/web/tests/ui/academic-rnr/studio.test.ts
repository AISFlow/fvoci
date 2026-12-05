/**
 * The R&R studio of a board in a simulated page: the sample letter read
 * into items to correct (a source changed, one left out, two merged, one
 * split), added to the board as cards in one step; the coverage of the
 * board's items by reviewer, read from their cards and bodies, and its
 * filters; the response letter saved in each form and copied; and what the
 * studio holds kept for its board when it is closed and opened again.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { parseAsync, renderDocument } from 'docx-preview';
import { afterEach, describe, expect, it, vi } from 'vitest';

import AcademicRnrStudio from '$lib/features/academic-rnr/AcademicRnrStudio.svelte';
import { escapeMarkdown } from '$lib/features/academic-rnr/export/markdown.ts';
import { studioFor } from '$lib/features/academic-rnr/studio.svelte.ts';
import { newRnrBoard, RNR_READ_LIMIT } from '$lib/state/rnr-board.ts';
import { saveBlob } from '$lib/save.ts';
import type * as Save from '$lib/save.ts';

import { openFirstBoard, boardOpened } from '../../state/support.ts';

vi.mock('$lib/save.ts', async (original) => ({
  ...(await original<typeof Save>()),
  saveBlob: vi.fn(),
}));

afterEach(() => {
  cleanup();
  vi.mocked(saveBlob).mockClear();
  document.body.replaceChildren();
});

const codes = (): string[] =>
  screen.getAllByTestId('rnr-item-code').map((one) => one.textContent.trim());

async function sampleRead() {
  const made = await openFirstBoard();
  const shown = render(AcademicRnrStudio, { props: { open: true, board: made.board } });
  await fireEvent.click(await screen.findByRole('button', { name: 'Try a sample letter' }));
  return { ...made, shown };
}

describe('importing a letter', () => {
  it('reads the sample into coded items to correct', async () => {
    await sampleRead();
    expect(codes()).toEqual([
      'AE.1',
      'AE.2',
      'R1.1',
      'R1.2',
      'R1.3',
      'R1.4',
      'R1.5',
      'R2.1',
      'R2.2',
      'R2.3',
      'R2.4',
    ]);
    expect(screen.getByTestId('rnr-import-summary').textContent).toContain('Comments found: 11');
    // Moved to the third reviewer, the item is numbered among its comments.
    await fireEvent.change(screen.getByRole('combobox', { name: 'Source of R2.4' }), {
      target: { value: 'reviewer3' },
    });
    expect(codes().at(-1)).toBe('R3.1');
    await fireEvent.click(screen.getByRole('button', { name: 'Leave out R3.1' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Merge AE.2 into the item above' }));
    expect(codes().slice(0, 2)).toEqual(['AE.1', 'R1.1']);
    await fireEvent.click(screen.getByRole('button', { name: 'Split AE.1 in two' }));
    expect(codes().slice(0, 3)).toEqual(['AE.1', 'AE.2', 'R1.1']);
    expect(codes()).toHaveLength(10);
  });

  it('adds the items to the board as cards, coded after those it has', async () => {
    const { board } = await sampleRead();
    const before = board.cards.length;
    await fireEvent.click(screen.getByTestId('rnr-materialize'));
    await waitFor(() => {
      expect(screen.getByTestId('rnr-status').textContent).toContain('Cards added: 11');
    });
    expect(board.cards).toHaveLength(before + 11);
    expect(screen.queryByTestId('rnr-items')).toBeNull();
    // A second letter goes on from the codes the board has.
    await fireEvent.click(screen.getByRole('button', { name: 'Try a sample letter' }));
    expect(codes()[0]).toBe('AE.3');
    expect(codes()).toContain('R1.6');
  });

  it('keeps the items not added when the board refuses one, coded after those it took', async () => {
    const { backend } = await sampleRead();
    const create = backend.createCard.bind(backend);
    let calls = 0;
    const refused = vi.spyOn(backend, 'createCard').mockImplementation((boardId, draft) => {
      calls += 1;
      return calls === 2 ? Promise.reject(new Error('refused')) : create(boardId, draft);
    });
    await fireEvent.click(screen.getByTestId('rnr-materialize'));
    await waitFor(() => {
      expect(screen.getByTestId('rnr-status').textContent).toContain(
        'Cards added: 1. Not added: 10',
      );
    });
    expect(codes()).toHaveLength(10);
    expect(codes()[0]).toBe('AE.2');
    refused.mockRestore();
  });

  it('says a letter gave nothing, and refuses a file of another kind', async () => {
    const { shown } = await sampleRead();
    await fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    await fireEvent.input(screen.getByTestId('rnr-paste'), {
      target: { value: 'Thank you for your submission.' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Read letter' }));
    expect(screen.getByRole('alert').textContent).toContain('No reviewer comments were found');
    const input = shown.container.ownerDocument.querySelector<HTMLInputElement>(
      '[data-testid="rnr-file"]',
    );
    if (!input) throw new Error('no file field');
    const file = new File(['x'], 'letter.pdf');
    Object.defineProperty(input, 'files', { value: [file], configurable: true });
    await fireEvent.change(input);
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain(
        'Choose a .txt, .md, .docx or .hwpx file.',
      );
    });
    expect(input.value).toBe('');
  });
});

describe('coverage and the letter', () => {
  async function added() {
    const made = await sampleRead();
    await fireEvent.click(screen.getByTestId('rnr-materialize'));
    await waitFor(() => {
      expect(screen.getByTestId('rnr-status').textContent).toContain('Cards added');
    });
    return made;
  }

  it('shows each reviewer’s progress and the items without a response', async () => {
    const { board } = await added();
    await fireEvent.click(screen.getByRole('tab', { name: 'Coverage' }));
    const progress = await screen.findByTestId('rnr-progress');
    expect(within(progress).getByTestId('rnr-progress-reviewer1').textContent).toMatch(
      /Reviewer 1\s*0\/5/,
    );
    expect(within(progress).getByTestId('rnr-progress-associate').textContent).toMatch(/0\/2/);
    await waitFor(() => {
      expect(screen.getAllByTestId('rnr-entry-no-response')).toHaveLength(11);
    });
    const order = screen.getAllByTestId('rnr-entry').map((one) => one.dataset.code);
    expect(order.slice(0, 3)).toEqual(['AE.1', 'AE.2', 'R1.1']);
    await fireEvent.click(screen.getByTestId('rnr-filter-empty'));
    expect(screen.getAllByTestId('rnr-entry')).toHaveLength(11);
    expect(studioFor(board).bodies.size).toBe(11);
  });

  it('writes whom a response mentions and what it refers to by name', async () => {
    const { board, backend, world } = await added();
    const [target] = board.realCards;
    const otherId = [...world.users.keys()].find((id) => id !== board.workspace.me?.id);
    if (!target || !otherId) throw new Error('the seed has no card or no other person');
    const read = backend.card.bind(backend);
    vi.spyOn(backend, 'card').mockImplementation(async (boardId, cardId) => ({
      ...(await read(boardId, cardId)),
      body: {
        type: 'doc',
        content: [
          { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Response' }] },
          {
            type: 'paragraph',
            content: [
              { type: 'text', text: 'See ' },
              { type: 'reference', attrs: { id: target.id } },
              { type: 'text', text: ', thanks to ' },
              { type: 'mention', attrs: { userId: otherId } },
              { type: 'text', text: '.' },
            ],
          },
        ],
      },
    }));
    const writeText = vi.fn((_text: string) => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await fireEvent.click(screen.getByRole('tab', { name: 'Response letter' }));
    await waitFor(() => {
      expect(board.workspace.userName(otherId)).toBeTruthy();
      expect(screen.getByTestId('rnr-letter-summary').textContent).toContain('11');
    });
    await waitFor(async () => {
      writeText.mockClear();
      await fireEvent.click(screen.getByTestId('rnr-copy-md'));
      const name = board.workspace.userName(otherId) ?? '';
      expect(writeText.mock.calls[0]?.[0]).toContain(
        `See ${escapeMarkdown(target.title)}, thanks to @${escapeMarkdown(name)}.`,
      );
    });
  });

  it('saves the letter in each form, named by the manuscript, and copies its Markdown', async () => {
    await added();
    const writeText = vi.fn((_text: string) => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    await fireEvent.click(screen.getByRole('tab', { name: 'Response letter' }));
    await fireEvent.input(screen.getByTestId('rnr-meta-id'), {
      target: { value: 'JAAI-2026-0142' },
    });
    await fireEvent.input(screen.getByTestId('rnr-meta-journal'), {
      target: { value: 'J. A & B' },
    });
    await waitFor(() => {
      expect(screen.getByTestId('rnr-letter-summary').textContent).toContain('11');
    });
    for (const kind of ['tex', 'docx', 'hwpx', 'md']) {
      await fireEvent.click(screen.getByTestId(`rnr-save-${kind}`));
    }
    const names = vi.mocked(saveBlob).mock.calls.map((call) => call[1]);
    expect(names).toEqual([
      'response-letter-JAAI-2026-0142.tex',
      'response-letter-JAAI-2026-0142.docx',
      'response-letter-JAAI-2026-0142.hwpx',
      'response-letter-JAAI-2026-0142.md',
    ]);
    const saved = vi.mocked(saveBlob).mock.calls[0]?.[0];
    if (!saved) throw new Error('nothing saved');
    const tex = await saved.text();
    expect(tex).toContain('J. A \\& B');
    expect(tex).toContain('\\rnritem{R1.1');
    // Word's file draws in docx-preview: each comment in its own style, each response labelled.
    const word = vi.mocked(saveBlob).mock.calls[1]?.[0];
    if (!word) throw new Error('no Word file');
    const page = document.createElement('div');
    page.append(...(await renderDocument(await parseAsync(await word.arrayBuffer(), {}), {})));
    expect(page.textContent).toContain('J. A & B');
    expect(page.querySelectorAll('p.docx_refereecomment').length).toBeGreaterThanOrEqual(11);
    expect(page.textContent.match(/Response\. /g)).toHaveLength(11);
    await fireEvent.click(screen.getByTestId('rnr-copy-md'));
    await waitFor(() => {
      expect(screen.getByTestId('rnr-status').textContent).toBe('Markdown copied');
    });
    expect(writeText.mock.calls[0]?.[0]).toContain('### AE.1');
  });
});

describe('the import while the items are added', () => {
  const paste = (): HTMLTextAreaElement => screen.getByTestId<HTMLTextAreaElement>('rnr-paste');

  it('keeps the letter in the paste field by board, and Clear empties it', async () => {
    const { shown, board, workspace } = await sampleRead();
    expect(paste().value).not.toBe('');
    expect(paste().value).toBe(studioFor(board).text);
    const other = await newRnrBoard(workspace, { title: 'B', visibility: 'open' }, workspace.info);
    if (!other) throw new Error('no second board');
    const second = await boardOpened(workspace, other.id);
    await shown.rerender({ open: true, board: second });
    expect(paste().value).toBe('');
    await shown.rerender({ open: true, board });
    expect(paste().value).toBe(studioFor(board).text);
    await fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect(paste().value).toBe('');
  });

  it('changes nothing of the import while adding, and keeps a letter read meanwhile', async () => {
    const { board, backend } = await sampleRead();
    let release = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const create = backend.createCard.bind(backend);
    const held = vi.spyOn(backend, 'createCard').mockImplementation(async (boardId, draft) => {
      await gate;
      return create(boardId, draft);
    });
    await fireEvent.click(screen.getByTestId('rnr-materialize'));
    await waitFor(() => {
      expect(paste().disabled).toBe(true);
    });
    const file = screen.getByTestId<HTMLInputElement>('rnr-file');
    const sample = screen.getByRole<HTMLButtonElement>('button', { name: 'Try a sample letter' });
    const drop = screen.getByRole<HTMLButtonElement>('button', { name: 'Leave out R1.1' });
    expect([file.disabled, sample.disabled, drop.disabled]).toEqual([true, true, true]);
    // A letter read while the cards are made (not by these controls) is not wiped by the add's end.
    studioFor(board).read('Reviewer 2\n1. A point of a newer letter.');
    release();
    await waitFor(() => {
      expect(screen.getByTestId('rnr-status').textContent).toContain('Cards added: 11');
    });
    held.mockRestore();
    expect(codes()).toEqual(['R2.5']);
    expect(paste().disabled).toBe(false);
  });
});

describe('the bodies of a board of many items (Codex)', () => {
  it('reads every body, past one reading’s 400', async () => {
    const { board, backend } = await openFirstBoard();
    const ids: string[] = [];
    for (let at = 0; at < RNR_READ_LIMIT + 5; at += 1) {
      ids.push((await backend.createCard(board.boardId, { title: `Item ${String(at)}` })).id);
    }
    const studio = studioFor(board);
    await studio.readBodies(board, ids);
    expect(studio.bodies.size).toBe(ids.length);
    expect(ids.every((id) => studio.bodies.has(id))).toBe(true);
  });
});

describe('a letter typed while a file is read (CodeRabbit)', () => {
  it('keeps what was typed: the file read after it is let go', async () => {
    const { board } = await openFirstBoard();
    const studio = studioFor(board);
    const file = new File(['Reviewer 1\n1. From the file.'], 'letter.txt', { type: 'text/plain' });
    const reading = studio.readFile(file);
    studio.text = 'Reviewer 2\n1. Typed meanwhile.';
    await reading;
    expect(studio.text).toBe('Reviewer 2\n1. Typed meanwhile.');
    expect(studio.items).toEqual([]);
  });
});

describe('the studio of a board', () => {
  it('keeps its items and its tab when closed and opened again', async () => {
    const { shown, board } = await sampleRead();
    await fireEvent.click(screen.getByRole('tab', { name: 'Response letter' }));
    await shown.rerender({ open: false, board });
    await shown.rerender({ open: true, board });
    expect(screen.getByRole('tab', { name: 'Response letter' }).getAttribute('aria-selected')).toBe(
      'true',
    );
    await fireEvent.click(screen.getByRole('tab', { name: 'Import letter' }));
    expect(codes()).toHaveLength(11);
  });
});
