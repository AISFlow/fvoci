/**
 * The academic studio in a simulated page: the slash menu offers it where
 * the page does and outside tables only; what it puts into a body is a
 * document the app stores (a table in place of the empty line, a citation
 * at the caret); its Word file draws as a table in docx-preview; the dialog
 * builds a table from the example data and a citation from pasted BibTeX;
 * and what it holds, its tab too, is kept for the body it was opened from,
 * across that body's editor made anew.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { Editor } from '@tiptap/core';
import { TextSelection } from '@tiptap/pm/state';
import { parseAsync, renderDocument } from 'docx-preview';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { slashEntries } from '$lib/editor/block-menu.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { toStoredDoc, validateDoc, type DocNode } from '$lib/editor/schema.ts';
import AcademicStudio from '$lib/features/academic/AcademicStudio.svelte';
import { AcademicStudioOpener } from '$lib/features/academic/opener.svelte.ts';
import { exampleCsv } from '$lib/features/academic/data/example.ts';
import { tablesDocx } from '$lib/features/academic/export/docx.ts';
import { tableMarkdown } from '$lib/features/academic/export/markdown.ts';
import { fitsInBody, insertMarkdown, insertText } from '$lib/features/academic/insert.ts';
import { MAX_CORRELATED, StudioState } from '$lib/features/academic/studio.svelte.ts';
import { studioNumbers, studioTable } from '$lib/features/academic/table-words.ts';
import { cell, type AcademicTable } from '$lib/features/academic/table/model.ts';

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

const TABLE: AcademicTable = {
  caption: 'Table 1. Descriptive statistics',
  head: [[cell('Variable'), cell('N'), cell('Mean')]],
  body: [
    [cell('roa'), cell('48'), cell('0.051', '***')],
    [cell('size'), cell('48'), cell('10.212')],
  ],
  align: ['left', 'center', 'center'],
  notes: ['Notes go here.'],
};

afterEach(() => {
  cleanup();
  for (const editor of editors) editor.destroy();
  editors = [];
  document.body.replaceChildren();
});

describe('the slash menu', () => {
  it('offers the studio where the page does, outside tables, and opens it for the editor', () => {
    const editor = create(doc(paragraph(text('a'))), 2);
    const open = vi.fn();
    expect(slashEntries(editor, false).map((entry) => entry.value)).not.toContain('academic');
    const entries = slashEntries(editor, false, undefined, open);
    const entry = entries.find((each) => each.value === 'academic');
    expect(entries.at(-2)?.value).toBe('academic');
    expect(entry?.run(editor)).toBe(true);
    expect(open).toHaveBeenCalledWith(editor);
    editor.commands.insertTable({ rows: 2, cols: 2 });
    expect(slashEntries(editor, false, undefined, open).map((each) => each.value)).not.toContain(
      'academic',
    );
  });
});

describe('what the studio puts into a body', () => {
  it('puts a table and its notes in place of the empty line, as one step to undo', () => {
    const editor = create(doc(paragraph(text('Before')), paragraph(), paragraph(text('After'))), 9);
    expect(insertMarkdown(editor, tableMarkdown(TABLE))).toBe('inserted');
    const body = stored(editor);
    expect(validateDoc(body)).toEqual([]);
    expect(body.content?.map((node) => node.type)).toEqual([
      'paragraph',
      'paragraph',
      'table',
      'paragraph',
      'paragraph',
    ]);
    expect(JSON.stringify(body)).toContain('0.051***');
    editor.commands.undo();
    expect(stored(editor).content).toHaveLength(3);
  });

  it('takes a table of at most 200 rows and 20 columns, the header row counted', () => {
    const rows = (count: number) => Array.from({ length: count }, () => [cell('v'), cell('1')]);
    const sized = (body: number, width: number): AcademicTable => ({
      ...TABLE,
      head: [Array.from({ length: width }, () => cell('h'))],
      body: rows(body),
      align: Array.from({ length: width }, () => 'left' as const),
    });
    expect(fitsInBody(sized(199, 2))).toBe(true);
    expect(fitsInBody(sized(200, 2))).toBe(false);
    expect(fitsInBody(sized(2, 20))).toBe(true);
    expect(fitsInBody(sized(2, 21))).toBe(false);
  });

  it('puts a citation at the caret, and nothing into a body that cannot be written in', () => {
    const editor = create(doc(paragraph(text('As shown .'))), 10);
    expect(insertText(editor, '(Kim & Lee, 2025)')).toBe('inserted');
    expect(editor.getText()).toBe('As shown (Kim & Lee, 2025).');
    editor.setEditable(false);
    expect(insertText(editor, 'x')).toBe('not-writable');
    expect(insertMarkdown(undefined, '# x')).toBe('not-writable');
  });
});

describe('the Word file', () => {
  it('draws in docx-preview as one table with its rows, cells and raised stars', async () => {
    const bytes = tablesDocx([TABLE]);
    const nodes = await renderDocument(await parseAsync(bytes.buffer, {}), {});
    const page = document.createElement('div');
    page.append(...nodes);
    const tables = page.querySelectorAll('table');
    expect(tables).toHaveLength(1);
    expect(tables[0]?.querySelectorAll('tr')).toHaveLength(3);
    expect(tables[0]?.textContent).toContain('0.051***');
    expect(tables[0]?.querySelector('sup')?.textContent).toBe('***');
    expect(page.textContent).toContain('Table 1. Descriptive statistics');
  });
});

describe('the studio', () => {
  it('builds a descriptive table and a regression table from the example data', async () => {
    render(AcademicStudio, { props: { open: true, opener: new AcademicStudioOpener() } });
    await fireEvent.click(await screen.findByRole('button', { name: 'Use example data' }));
    expect(screen.getByTestId('academic-data-summary').textContent).toContain(
      '48 rows, 8 columns (6 numeric)',
    );
    await fireEvent.click(screen.getByRole('tab', { name: 'Table' }));
    const preview = await screen.findByTestId('academic-preview');
    expect(preview.querySelector('figcaption')?.textContent).toBe(
      'Table 1. Descriptive statistics',
    );
    // The numeric columns but the year, which is no variable to describe: roa, size, lev, growth, loss.
    expect(preview.querySelectorAll('tbody tr')).toHaveLength(5);
    await fireEvent.change(screen.getByTestId('academic-kind'), {
      target: { value: 'regression' },
    });
    await waitFor(() => {
      expect(screen.getByTestId('academic-preview').querySelector('figcaption')?.textContent).toBe(
        'Table 3. Regression results',
      );
    });
    const rows = [...screen.getByTestId('academic-preview').querySelectorAll('tbody tr')].map(
      (row) => row.querySelector('td')?.textContent.trim(),
    );
    expect(rows.slice(-4)).toEqual(['N', 'R²', 'Adj. R²', 'F-stat']);
    expect(screen.getByRole('button', { name: 'Insert into body' })).toBeDisabled();
    // Each model is a group named by its legend.
    expect(screen.getByRole('group', { name: 'Model (1)' })).toBeTruthy();
    for (const model of screen.getAllByTestId('academic-model')) {
      expect(model.firstElementChild?.tagName).toBe('LEGEND');
    }
  });

  it('keeps what was loaded, and the tab, for the body it was opened from, and only for it', async () => {
    const first = create(doc(paragraph()), 1);
    const second = create(doc(paragraph()), 1);
    const opener = new AcademicStudioOpener();
    opener.adopt('page-a', first);
    opener.adopt('page-b', second);
    opener.show(first);
    const shown = render(AcademicStudio, { props: { open: true, opener } });
    await fireEvent.click(await screen.findByRole('button', { name: 'Use example data' }));
    await fireEvent.click(screen.getByRole('tab', { name: 'Citations' }));
    await shown.rerender({ open: false, opener });
    opener.show(first);
    await shown.rerender({ open: true, opener });
    expect(screen.getByRole('tab', { name: 'Citations' }).getAttribute('aria-selected')).toBe(
      'true',
    );
    await fireEvent.click(screen.getByRole('tab', { name: 'Data' }));
    expect((await screen.findByTestId('academic-data-summary')).textContent).toContain('48 rows');
    await fireEvent.click(screen.getByRole('tab', { name: 'Citations' }));
    await shown.rerender({ open: false, opener });
    // Another body starts empty, on the first tab.
    opener.show(second);
    await shown.rerender({ open: true, opener });
    expect(screen.getByRole('tab', { name: 'Data' }).getAttribute('aria-selected')).toBe('true');
    await screen.findByRole('button', { name: 'Use example data' });
    expect(screen.queryByTestId('academic-data-summary')).toBeNull();
  });

  it("follows its body to the editor made anew when the body's room is joined again", async () => {
    const before = create(doc(paragraph()), 1);
    const opener = new AcademicStudioOpener();
    opener.adopt('card-a', before);
    opener.show(before);
    render(AcademicStudio, { props: { open: true, opener } });
    await fireEvent.click(await screen.findByRole('button', { name: 'Use example data' }));
    await fireEvent.click(screen.getByRole('tab', { name: 'Table' }));
    const insert = await screen.findByRole('button', { name: 'Insert into body' });
    expect(insert).toBeEnabled();
    // The room takes the editor away: the button says so at once.
    before.destroy();
    await waitFor(() => {
      expect(insert).toBeDisabled();
    });
    // The page makes the body's editor anew; another body's editor changes nothing here.
    const after = create(doc(paragraph()), 1);
    opener.adopt('card-b', create(doc(paragraph()), 1));
    opener.adopt('card-a', after);
    await waitFor(() => {
      expect(insert).toBeEnabled();
    });
    expect(screen.getByTestId('academic-preview').querySelector('figcaption')?.textContent).toBe(
      'Table 1. Descriptive statistics',
    );
    await fireEvent.click(insert);
    expect(await screen.findByText('Put into the body.')).toBeTruthy();
    expect(stored(after).content?.map((node) => node.type)).toContain('table');
  });

  it('refuses a reference file over its limit before reading it, and says when one cannot be read', async () => {
    render(AcademicStudio, { props: { open: true, opener: new AcademicStudioOpener() } });
    await fireEvent.click(await screen.findByRole('tab', { name: 'Citations' }));
    const input = screen.getByTestId<HTMLInputElement>('academic-cite-file');
    const choose = async (file: File) => {
      Object.defineProperty(input, 'files', { value: [file], configurable: true, writable: true });
      await fireEvent.change(input);
    };
    const large = new File(['@article{x, title={y}}'], 'large.bib');
    Object.defineProperty(large, 'size', { value: 3 * 1024 * 1024 });
    const read = vi.spyOn(large, 'text');
    await choose(large);
    expect((await screen.findByRole('alert')).textContent).toBe(
      'A reference file can be at most 2 MB.',
    );
    expect(read).not.toHaveBeenCalled();
    const broken = new File(['x'], 'broken.bib');
    vi.spyOn(broken, 'text').mockRejectedValue(new Error('gone'));
    await choose(broken);
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toBe('The file could not be read.');
    });
  });

  it('refuses a data file over its limit before reading it', async () => {
    render(AcademicStudio, { props: { open: true, opener: new AcademicStudioOpener() } });
    const input = await screen.findByTestId<HTMLInputElement>('academic-data-file');
    const large = new File(['a,b\n1,2'], 'large.csv');
    Object.defineProperty(large, 'size', { value: 21 * 1024 * 1024 });
    const read = vi.spyOn(large, 'text');
    Object.defineProperty(input, 'files', { value: [large], configurable: true, writable: true });
    await fireEvent.change(input);
    expect(read).not.toHaveBeenCalled();
    expect(screen.queryByTestId('academic-data-summary')).toBeNull();
    expect(await screen.findByRole('alert')).toBeTruthy();
  });

  it('lets go of a file read that ends after cells were pasted or the example was taken', async () => {
    render(AcademicStudio, { props: { open: true, opener: new AcademicStudioOpener() } });
    const input = await screen.findByTestId<HTMLInputElement>('academic-data-file');
    const summary = () => screen.getByTestId('academic-data-summary').textContent;
    /** Chooses a file whose read ends when the returned function is called. */
    const chooseSlow = async (): Promise<() => Promise<void>> => {
      const slow = new File(['a,b\n1,2\n3,4\n5,6'], 'slow.csv');
      let finish: (text: string) => void = () => undefined;
      vi.spyOn(slow, 'text').mockReturnValue(
        new Promise<string>((resolve) => {
          finish = resolve;
        }),
      );
      Object.defineProperty(input, 'files', { value: [slow], configurable: true, writable: true });
      await fireEvent.change(input);
      return async () => {
        finish('a,b\n1,2\n3,4\n5,6');
        await new Promise((resolve) => setTimeout(resolve, 0));
      };
    };
    let finish = await chooseSlow();
    await fireEvent.input(screen.getByTestId('academic-data-paste'), {
      target: { value: 'x\ty\n1\t2\n3\t4' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Load' }));
    expect(summary()).toContain('Pasted cells: 2 rows');
    await finish();
    expect(summary()).toContain('Pasted cells: 2 rows');
    finish = await chooseSlow();
    await fireEvent.click(screen.getByRole('button', { name: 'Use example data' }));
    expect(summary()).toContain('Example firm-years: 48 rows');
    await finish();
    expect(summary()).toContain('Example firm-years: 48 rows');
    // A read nothing came after is loaded.
    finish = await chooseSlow();
    await finish();
    await waitFor(() => {
      expect(summary()).toContain('slow.csv: 3 rows');
    });
  });

  it('cites pasted BibTeX in APA and in KCI', async () => {
    render(AcademicStudio, { props: { open: true, opener: new AcademicStudioOpener() } });
    await fireEvent.click(await screen.findByRole('tab', { name: 'Citations' }));
    await fireEvent.input(screen.getByTestId('academic-cite-paste'), {
      target: {
        value:
          '@article{kl, author={김철수 and 이영희}, title={경영자 과신}, journal={회계학연구}, year={2025}}\n' +
          '@article{k, author={Kim, Chulsoo and Lee, Younghee}, title={Overconfidence}, journal={JAR}, year={2025}}',
      },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Add references' }));
    const [korean, english] = await screen.findAllByRole('checkbox');
    if (!korean || !english) throw new Error('no references to choose');
    await fireEvent.click(english);
    expect(screen.getByTestId('academic-citation').textContent.trim()).toBe('(Kim & Lee, 2025)');
    await fireEvent.change(screen.getByTestId('academic-cite-style'), { target: { value: 'kci' } });
    await fireEvent.click(korean);
    await waitFor(() => {
      expect(screen.getByTestId('academic-citation').textContent.trim()).toBe(
        'Kim and Lee(2025), 김철수·이영희(2025)',
      );
    });
    expect(screen.getByTestId('academic-bibliography').textContent).toContain(
      '김철수, 이영희(2025), "경영자 과신," 회계학연구.',
    );
  });
});

describe('the state of the studio', () => {
  it('holds a correlation matrix to its most variables, however many were chosen before', () => {
    const studio = new StudioState();
    const names = Array.from({ length: 20 }, (_, index) => `v${index + 1}`);
    const rows = [0, 1, 2, 3, 4].map((row) => names.map((_, at) => String(row * at)).join(','));
    expect(studio.load([names.join(','), ...rows].join('\n'), 'wide.csv')).toBe(true);
    for (const name of names) studio.toggleVariable(name, true);
    expect(studio.variables).toHaveLength(20);
    studio.setKind('correlation');
    expect(studio.variables).toEqual(names.slice(0, MAX_CORRELATED));
    studio.toggleVariable('v20', true);
    expect(studio.variables).toHaveLength(MAX_CORRELATED);
  });

  it('heads each model with the number the editor gives it, an empty one before it left out', () => {
    const studio = new StudioState();
    expect(studio.load(exampleCsv(), 'example.csv')).toBe(true);
    studio.setKind('regression');
    studio.addModel();
    studio.addModel();
    const [first, , third] = studio.models;
    if (!first || !third) throw new Error('no models');
    first.regressors = [];
    third.regressors = [];
    const built = studioTable(studio, studioNumbers(studio));
    expect(built?.table.head[0]?.map((each) => each.text)).toEqual(['', '(2)']);
    third.regressors = ['size'];
    const both = studioTable(studio, studioNumbers(studio));
    expect(both?.table.head[0]?.map((each) => each.text)).toEqual(['', '(2)', '(3)']);
  });
});
