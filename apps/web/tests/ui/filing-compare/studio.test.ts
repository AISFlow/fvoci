/**
 * The filing comparison studio in a simulated page: the slash menu offers
 * it where the page does, for the words a reader types, and not in a body
 * that cannot be written; what it puts into a body is a document the app
 * stores, refused whole when the room would not take it in one change (the
 * halves of a paragraph it splits counted); its Word file draws in
 * docx-preview; and the dialog compares a sample, filters, searches and
 * opens a pair's redline, puts the summary in, saves the report, refuses a
 * file too large before reading it, and keeps what was compared for the
 * body it was opened from.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { Editor } from '@tiptap/core';
import { TextSelection } from '@tiptap/pm/state';
import { parseAsync, renderDocument } from 'docx-preview';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { slashEntries } from '$lib/editor/block-menu.ts';
import { BODY_UPDATE_BYTES } from '$lib/editor/body-insert.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { toStoredDoc, validateDoc, type DocNode } from '$lib/editor/schema.ts';
import { matching } from '$lib/editor/slash-menu.ts';
import { compareFilings, type Comparison } from '$lib/features/filing-compare/compare/compare.ts';
import { figureChanges } from '$lib/features/filing-compare/compare/figures.ts';
import FigureTable from '$lib/features/filing-compare/FigureTable.svelte';
import FilingCompareStudio from '$lib/features/filing-compare/FilingCompareStudio.svelte';
import { FilingCompareOpener } from '$lib/features/filing-compare/opener.svelte.ts';
import { MAX_FILE_BYTES } from '$lib/features/filing-compare/parse/limits.ts';
import { insertSummary } from '$lib/features/filing-compare/report/body.ts';
import { reportDocx } from '$lib/features/filing-compare/report/docx.ts';
import { buildReport, FILE_SCOPE } from '$lib/features/filing-compare/report/model.ts';
import { SAMPLES } from '$lib/features/filing-compare/samples/index.ts';
import { reportWords } from '$lib/features/filing-compare/words.ts';

import { doc, paragraph, text } from '../../support/body-docs.ts';

let editors: Editor[] = [];

/** An editor of `content` with the caret at `position`. */
function create(content: DocNode, position: number): Editor {
  const element = document.createElement('div');
  document.body.append(element);
  const editor = new Editor({ element, injectCSS: false, extensions: bodyExtensions(), content });
  editors.push(editor);
  editor.view.dispatch(
    editor.state.tr.setSelection(TextSelection.create(editor.state.doc, position)),
  );
  return editor;
}

const stored = (editor: Editor): DocNode => toStoredDoc(editor.getJSON() as DocNode);

const dart = (): Comparison =>
  compareFilings(
    { period: '제55기', source: 'a', text: SAMPLES.dart.prior.text },
    { period: '제56기', source: 'b', text: SAMPLES.dart.current.text },
  );

/** Two years of `count` notes with long Korean titles, each changed: a summary past a room's change. */
function longFilings(count: number): { prior: string; current: string } {
  const title = '특수관계자와의 거래 및 지급보증과 담보제공 자산의 내역'.repeat(2);
  const year = (value: number) =>
    Array.from(
      { length: count },
      (_, at) =>
        `주석 ${String(at + 1)}. ${title} ${String(at + 1)}호\n${String(value)}년 말 잔액은 ${String((at + 1) * value)}백만원입니다.`,
    ).join('\n');
  return { prior: year(2025), current: year(2026) };
}

afterEach(() => {
  cleanup();
  for (const editor of editors) editor.destroy();
  editors = [];
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

describe('the slash menu', () => {
  it('offers the studio where the page does, after the academic one, for the words a reader types', () => {
    const editor = create(doc(paragraph(text('a'))), 2);
    const open = vi.fn();
    expect(slashEntries(editor, false).map((entry) => entry.value)).not.toContain('filing');
    const entries = slashEntries(editor, false, undefined, vi.fn(), open);
    expect(entries.slice(-3).map((entry) => entry.value)).toEqual(['academic', 'filing', 'tidy']);
    for (const typed of ['공시', '주석', '감사', 'filing', 'dart', '10-k', 'kam', 'cam', 'ㄱㅅ']) {
      expect(matching(entries, typed).map((entry) => entry.value)).toContain('filing');
    }
    for (const typed of ['table', 'file', 'academic', 'tidy', 'callout', '인용', '수식']) {
      expect(matching(entries, typed).map((entry) => entry.value)).not.toContain('filing');
    }
    const entry = entries.find((each) => each.value === 'filing');
    expect(entry?.run(editor)).toBe(true);
    expect(open).toHaveBeenCalledWith(editor);
    editor.setEditable(false);
    expect(
      slashEntries(editor, false, undefined, vi.fn(), open).map((each) => each.value),
    ).not.toContain('filing');
  });
});

describe('what the studio puts into a body', () => {
  it('puts the summary in place of the empty line, as a document the app stores, one step to undo', () => {
    const editor = create(doc(paragraph(text('Before')), paragraph(), paragraph(text('After'))), 9);
    expect(insertSummary(editor, dart(), reportWords())).toBe('inserted');
    const body = stored(editor);
    expect(validateDoc(body)).toEqual([]);
    const types = body.content?.map((node) => node.type) ?? [];
    expect(types.slice(0, 2)).toEqual(['paragraph', 'heading']);
    expect(types).toContain('table');
    expect(types).toContain('callout');
    expect(types.at(-1)).toBe('paragraph');
    editor.commands.undo();
    expect(stored(editor).content).toHaveLength(3);
  });

  it(`refuses, putting nothing in, a summary past ${String(BODY_UPDATE_BYTES)} bytes of the room's change`, () => {
    const { prior, current } = longFilings(260);
    const large = compareFilings(
      { period: 'a', source: 'a', text: prior },
      { period: 'b', source: 'b', text: current },
    );
    const editor = create(doc(paragraph()), 1);
    const before = stored(editor);
    expect(insertSummary(editor, large, reportWords())).toBe('too-large');
    expect(stored(editor)).toEqual(before);
  });

  it('counts the halves of the paragraph it splits', () => {
    const long = 'x'.repeat(60 * 1024);
    const middle = create(doc(paragraph(text(long))), 1 + 30 * 1024);
    expect(insertSummary(middle, dart(), reportWords())).toBe('too-large');
    // At the paragraph's end nothing is split, and the summary goes in after it.
    const end = create(doc(paragraph(text(long))), 1 + long.length);
    expect(insertSummary(end, dart(), reportWords())).toBe('inserted');
    expect(insertSummary(undefined, dart(), reportWords())).toBe('not-writable');
  });
});

describe('the Word file', () => {
  it('draws in docx-preview with its tables and its text', async () => {
    const bytes = reportDocx(buildReport(dart(), reportWords(), FILE_SCOPE));
    const nodes = await renderDocument(await parseAsync(bytes.buffer, {}), {});
    const page = document.createElement('div');
    page.append(...nodes);
    const tables = page.querySelectorAll('table');
    expect(tables.length).toBeGreaterThanOrEqual(1);
    expect(tables[0]?.querySelectorAll('tr')).toHaveLength(18);
    expect(page.textContent).toContain('Filing comparison: 제55기 → 제56기');
    expect(page.textContent).toContain('주석 14 → 15');
  });
});

describe('the studio', () => {
  /** The studio, open, for a body of its own. */
  const open = async () => {
    const opener = new FilingCompareOpener();
    const editor = create(doc(paragraph()), 1);
    opener.adopt('card-a', editor);
    opener.show(editor);
    const shown = render(FilingCompareStudio, { props: { open: true, opener } });
    await screen.findByTestId('filing-studio');
    return { opener, editor, shown };
  };

  const pairs = () => within(screen.getByTestId('filing-pairs')).getAllByTestId('filing-pair');

  it('compares a sample, shows the changes first, filters, searches and opens a redline', async () => {
    await open();
    await fireEvent.click(screen.getByTestId('filing-sample-dart'));
    expect(
      (await screen.findByRole('tab', { name: 'Comparison' })).getAttribute('aria-selected'),
    ).toBe('true');
    expect(screen.getByTestId('filing-summary').textContent).toBe(
      '제55기 → 제56기: 17 sections compared',
    );
    const radar = screen.getByTestId('filing-radar');
    expect(radar.textContent).toContain('Going concern');
    expect(radar.textContent).toContain('KAM or CAM change');
    expect(screen.getByRole('button', { name: 'Changes (11)' }).getAttribute('aria-pressed')).toBe(
      'true',
    );
    expect(pairs()).toHaveLength(11);
    await fireEvent.click(screen.getByRole('button', { name: 'All (17)' }));
    expect(pairs()).toHaveLength(17);
    await fireEvent.click(screen.getByRole('button', { name: 'Added (3)' }));
    expect(pairs().map((pair) => pair.dataset.status)).toEqual(['added', 'added', 'added']);
    await fireEvent.click(screen.getByRole('button', { name: 'All (17)' }));
    await fireEvent.input(screen.getByTestId('filing-search'), { target: { value: '특수관계자' } });
    const related = pairs().find((pair) => pair.textContent.includes('15. 특수관계자 거래'));
    if (!related) throw new Error('no related-party note');
    expect(within(related).getByTestId('filing-shift').textContent).toBe('주석 14 → 15');
    await fireEvent.click(within(related).getByRole('button', { name: /15\. 특수관계자 거래/ }));
    const prior = await screen.findByTestId('filing-redline-prior');
    const current = screen.getByTestId('filing-redline-current');
    expect(prior.querySelectorAll('del').length).toBeGreaterThan(0);
    expect(current.querySelectorAll('ins').length).toBeGreaterThan(0);
    expect(prior.querySelector('ins')).toBeNull();
    expect(
      screen.getByTestId('filing-figures').querySelectorAll('tbody tr').length,
    ).toBeGreaterThan(0);
    await fireEvent.click(screen.getByRole('button', { name: 'Unified' }));
    const unified = screen.getByTestId('filing-redline-unified');
    expect(unified.querySelectorAll('del').length).toBeGreaterThan(0);
    expect(unified.querySelectorAll('ins').length).toBeGreaterThan(0);
    await fireEvent.click(screen.getByRole('button', { name: 'Sentences' }));
    expect(screen.getByRole('button', { name: 'Sentences' }).getAttribute('aria-pressed')).toBe(
      'true',
    );
    await fireEvent.input(screen.getByTestId('filing-search'), {
      target: { value: 'no such words' },
    });
    expect(screen.getByText('No sections match.')).toBeTruthy();
  });

  it('puts the summary into the body, and saves the report as each kind of file', async () => {
    const { editor } = await open();
    await fireEvent.click(screen.getByTestId('filing-sample-sec'));
    await fireEvent.click(await screen.findByTestId('filing-insert'));
    expect((await screen.findByTestId('filing-status')).textContent.trim()).toBe(
      'Put into the body.',
    );
    expect(stored(editor).content?.map((node) => node.type)).toContain('table');
    const created = vi.fn(() => 'blob:report');
    Object.assign(URL, { createObjectURL: created, revokeObjectURL: vi.fn() });
    const clicked = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => undefined);
    for (const [kind, type] of [
      ['md', 'text/markdown;charset=utf-8'],
      ['docx', 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'],
      ['hwpx', 'application/hwp+zip'],
    ] as const) {
      await fireEvent.click(screen.getByTestId(`filing-download-${kind}`));
      expect(screen.getByTestId('filing-status').textContent.trim()).toBe(
        `Saved Filing comparison_ FY 2025 → FY 2026.${kind}.`,
      );
      expect((created.mock.calls.at(-1) as unknown as [Blob])[0].type).toBe(type);
    }
    expect(clicked).toHaveBeenCalledTimes(3);
  });

  it('says so, and puts nothing in, when the summary is too large for the body', async () => {
    const { editor } = await open();
    const { prior, current } = longFilings(260);
    await fireEvent.input(screen.getByTestId('filing-prior-paste'), { target: { value: prior } });
    await fireEvent.input(screen.getByTestId('filing-current-paste'), {
      target: { value: current },
    });
    await fireEvent.click(screen.getByTestId('filing-compare'));
    await fireEvent.click(await screen.findByTestId('filing-insert'));
    expect(screen.getByTestId('filing-status').textContent.trim()).toBe(
      'The summary is too large to put into a shared body at once (64 KB). Download it as a file instead.',
    );
    expect(stored(editor).content).toEqual([{ type: 'paragraph' }]);
  });

  it('asks for both years, refuses a file too large before reading it, and says when a year changed', async () => {
    await open();
    await fireEvent.click(screen.getByTestId('filing-compare'));
    expect(screen.getByRole('alert').textContent).toBe("Add both years' filings first.");
    const input = screen.getByTestId<HTMLInputElement>('filing-prior-file');
    const large = new File(['x'], 'large.txt');
    Object.defineProperty(large, 'size', { value: MAX_FILE_BYTES + 1 });
    const read = vi.spyOn(large, 'arrayBuffer');
    Object.defineProperty(input, 'files', { value: [large], configurable: true, writable: true });
    await fireEvent.change(input);
    await waitFor(() => {
      expect(screen.getAllByRole('alert').map((alert) => alert.textContent)).toContain(
        'The file or text is too large (16 MB at most).',
      );
    });
    expect(read).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByTestId('filing-sample-dart'));
    await fireEvent.click(screen.getByRole('tab', { name: 'Filings' }));
    await fireEvent.input(screen.getByTestId('filing-current-paste'), {
      target: { value: 'changed' },
    });
    await fireEvent.click(screen.getByRole('tab', { name: 'Comparison' }));
    expect(screen.getByTestId('filing-stale')).toBeTruthy();
  });

  it('reads a chosen file, named for its year, and keeps what was compared for its body alone', async () => {
    const { opener, editor, shown } = await open();
    const input = screen.getByTestId<HTMLInputElement>('filing-prior-file');
    const chosen = new File([SAMPLES.sec.prior.text], 'example-10k-FY2025.txt');
    Object.defineProperty(input, 'files', { value: [chosen], configurable: true, writable: true });
    await fireEvent.change(input);
    await waitFor(() => {
      expect(screen.getByTestId('filing-prior-read').textContent).toContain(
        'example-10k-FY2025.txt',
      );
    });
    expect(screen.getByTestId<HTMLInputElement>('filing-prior-period').value).toBe('FY2025');
    await fireEvent.click(screen.getByTestId('filing-sample-dart'));
    await shown.rerender({ open: false, opener });
    opener.show(editor);
    await shown.rerender({ open: true, opener });
    expect((await screen.findByTestId('filing-summary')).textContent).toContain('제55기 → 제56기');
    await shown.rerender({ open: false, opener });
    const other = create(doc(paragraph()), 1);
    opener.adopt('card-b', other);
    opener.show(other);
    await shown.rerender({ open: true, opener });
    expect(screen.getByRole('tab', { name: 'Filings' }).getAttribute('aria-selected')).toBe('true');
    expect(screen.queryByTestId('filing-prior-read')).toBeNull();
  });
});

describe('what the first round of review found', () => {
  const opened = async () => {
    const opener = new FilingCompareOpener();
    const editor = create(doc(paragraph()), 1);
    opener.adopt('card-r1', editor);
    opener.show(editor);
    render(FilingCompareStudio, { props: { open: true, opener } });
    await screen.findByTestId('filing-studio');
    return { editor };
  };

  /** The marks of every text of a stored document. */
  const marksOf = (node: DocNode): string[] => [
    ...(node.marks ?? []).map((mark) => mark.type),
    ...(node.content ?? []).flatMap(marksOf),
  ];

  it('follows a body made read-only and writable again without an update, as a room does', async () => {
    const { editor } = await opened();
    await fireEvent.click(screen.getByTestId('filing-sample-sec'));
    const insert = await screen.findByTestId<HTMLButtonElement>('filing-insert');
    expect(insert.disabled).toBe(false);
    editor.setEditable(false, false);
    await waitFor(() => {
      expect(insert.disabled).toBe(true);
    });
    editor.setEditable(true, false);
    await waitFor(() => {
      expect(insert.disabled).toBe(false);
    });
  });

  it("lets go of a year's problem once both are compared, and of what was said once compared anew", async () => {
    await opened();
    await fireEvent.click(screen.getByTestId('filing-sample-dart'));
    await fireEvent.click(await screen.findByTestId('filing-insert'));
    expect(screen.getByTestId('filing-status').textContent.trim()).toBe('Put into the body.');
    await fireEvent.click(screen.getByRole('tab', { name: 'Filings' }));
    const input = screen.getByTestId<HTMLInputElement>('filing-prior-file');
    const wrong = new File(['%PDF'], 'notes.pdf');
    Object.defineProperty(input, 'files', { value: [wrong], configurable: true, writable: true });
    await fireEvent.change(input);
    await waitFor(() => {
      expect(screen.getAllByRole('alert').map((alert) => alert.textContent)).toContain(
        'This kind of file is not read here.',
      );
    });
    await fireEvent.click(screen.getByTestId('filing-compare'));
    expect(screen.getByTestId('filing-summary').textContent).toContain('17 sections compared');
    expect(screen.getByTestId('filing-status').textContent.trim()).toBe('');
    await fireEvent.click(screen.getByRole('tab', { name: 'Filings' }));
    expect(screen.queryAllByRole('alert').map((alert) => alert.textContent)).not.toContain(
      'This kind of file is not read here.',
    );
  });

  it("shows a note's new heading in its open pair, though its text is the same", async () => {
    await opened();
    const body = 'We recognize revenue when control of the goods passes to the customer.';
    const leases = 'Note 4 — Leases\nWe lease our offices and warehouses for ten years.';
    await fireEvent.input(screen.getByTestId('filing-prior-paste'), {
      target: { value: `Note 3 — Revenue\n${body}\n${leases}` },
    });
    await fireEvent.input(screen.getByTestId('filing-current-paste'), {
      target: { value: `Note 3 — Revenue from contracts with customers\n${body}\n${leases}` },
    });
    await fireEvent.click(screen.getByTestId('filing-compare'));
    const [pair] = within(await screen.findByTestId('filing-pairs')).getAllByTestId('filing-pair');
    const [opens] = pair ? within(pair).getAllByRole('button') : [];
    if (!opens) throw new Error('no pair');
    await fireEvent.click(opens);
    const renamed = await screen.findByTestId('filing-renamed');
    expect(renamed.querySelector('del')?.textContent).toBe('Note 3 — Revenue');
    expect(renamed.querySelector('ins')?.textContent).toBe(
      'Note 3 — Revenue from contracts with customers',
    );
    expect(renamed.textContent).toContain('Heading changed');
  });

  it("shows each figure's unit beside it when a section's tables differ, and one line when they share it", () => {
    const mixed = figureChanges(
      '(단위: 천원)\n매출액\t120,000\n(단위: 원)\n주당배당금\t500',
      '(단위: 백만원)\n매출액\t150\n(단위: 원)\n주당배당금\t600',
    );
    const { unmount } = render(FigureTable, {
      props: { figures: mixed, prior: 'FY 2025', current: 'FY 2026' },
    });
    expect(screen.queryByTestId('filing-figures-unit')).toBeNull();
    const rows = within(screen.getByTestId('filing-figures')).getAllByRole('rowheader');
    expect(rows.map((row) => row.textContent.replace(/\s+/g, ' ').trim())).toEqual([
      '매출액 천원 → 백만원',
      '주당배당금 원',
    ]);
    unmount();
    const shared = figureChanges('(단위: 천원)\n매출액\t120,000', '(단위: 백만원)\n매출액\t150');
    render(FigureTable, { props: { figures: shared, prior: 'FY 2025', current: 'FY 2026' } });
    expect(screen.getByTestId('filing-figures-unit').textContent).toBe(
      "Amounts: prior year 천원, current year 백만원. A change, where the units convert, is in the current year's.",
    );
  });

  it('puts an address a filing writes into the body as text, never as a link', () => {
    const editor = create(doc(paragraph()), 1);
    const comparison = compareFilings(
      {
        period: 'a',
        source: 'a',
        text: 'Note 1 — Contacts\nWrite to us.\nNote 2 — Leases\nOffices.',
      },
      {
        period: 'b',
        source: 'b',
        text: 'Note 1 — Contacts\nWrite to ir@example.com or see https://example.com/ir and www.example.com today.\nNote 2 — Leases\nOffices.',
      },
    );
    expect(insertSummary(editor, comparison, reportWords())).toBe('inserted');
    const body = stored(editor);
    expect(JSON.stringify(body)).toContain(
      'ir@example.com or see https://example.com/ir and www.example.com',
    );
    expect(marksOf(body)).not.toContain('link');
  });
});
