/**
 * The citation tab's two ways to add references, one over the other: a paste
 * clears the refusal an earlier file left, and stands over a file still being
 * read, whose late answer neither replaces the pasted references nor brings an
 * old refusal back. So does a paste with no entry in it: what it says is that
 * none was found, and the file chosen before it is not read into the list
 * after it.
 */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';

import CitationPanel from '$lib/features/academic/CitationPanel.svelte';
import { StudioState } from '$lib/features/academic/studio.svelte.ts';

afterEach(() => {
  cleanup();
});

const ENTRY = (key: string, title: string): string =>
  `@book{${key}, author = {Kim, Chulsoo}, title = {${title}}, year = {2020}, publisher = {Press}}`;

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function panel() {
  const studio = new StudioState();
  render(CitationPanel, { props: { studio, editor: undefined, onSaid: vi.fn() } });
  return studio;
}

/** Chooses a file whose text arrives when the test says (or never reads, for one of `size`). */
async function chooseFile(read: () => Promise<string>, size = 100): Promise<void> {
  const file = new File(['x'], 'refs.bib');
  Object.defineProperty(file, 'text', { value: read });
  Object.defineProperty(file, 'size', { value: size });
  const input = await screen.findByTestId<HTMLInputElement>('academic-cite-file');
  Object.defineProperty(input, 'files', { value: [file], configurable: true });
  await fireEvent.change(input);
}

async function paste(text: string): Promise<void> {
  await fireEvent.input(screen.getByTestId('academic-cite-paste'), { target: { value: text } });
  await fireEvent.click(screen.getByRole('button', { name: 'Add references' }));
}

describe('references pasted after a file', () => {
  it('clear the refusal the file left', async () => {
    const studio = panel();
    await chooseFile(() => Promise.resolve(''), 3 * 1024 * 1024);
    expect(await screen.findByRole('alert')).toHaveTextContent('at most 2 MB');

    await paste(ENTRY('pasted', 'Pasted'));

    expect(studio.references.map((reference) => reference.key)).toEqual(['pasted']);
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('stand over a file still being read: its late text does not replace them', async () => {
    const studio = panel();
    const slow = deferred<string>();
    await chooseFile(() => slow.promise);

    await paste(ENTRY('pasted', 'Pasted'));
    slow.resolve(ENTRY('slow', 'Slow'));
    await tick();
    await Promise.resolve();
    await tick();

    expect(studio.references.map((reference) => reference.key)).toEqual(['pasted']);
  });

  it('are not met by the refusal of a file read late and unreadable', async () => {
    const studio = panel();
    const slow = deferred<string>();
    await chooseFile(() => slow.promise);

    await paste(ENTRY('pasted', 'Pasted'));
    slow.reject(new Error('unreadable'));
    await tick();
    await Promise.resolve();
    await tick();

    expect(screen.queryByRole('alert')).toBeNull();
    expect(studio.references).toHaveLength(1);
  });

  it('leave a file chosen after them to be read, as ever', async () => {
    const studio = panel();
    await paste(ENTRY('pasted', 'Pasted'));
    await chooseFile(() => Promise.resolve(ENTRY('filed', 'Filed')));
    await waitFor(() => {
      expect(studio.references.map((reference) => reference.key).sort()).toEqual([
        'filed',
        'pasted',
      ]);
    });
  });
});

describe('a paste with no entry in it, after a file', () => {
  const NOTHING = 'this is not an entry';

  it('says none was found, in place of the refusal the file left', async () => {
    const studio = panel();
    await chooseFile(() => Promise.resolve(''), 3 * 1024 * 1024);
    expect(await screen.findByRole('alert')).toHaveTextContent('at most 2 MB');

    await paste(NOTHING);

    expect(studio.citeProblem).toBe(true);
    expect(screen.getByRole('alert')).toHaveTextContent('No entries were found.');
  });

  it('stands over a file still being read: its late text is not added', async () => {
    const studio = panel();
    const slow = deferred<string>();
    await chooseFile(() => slow.promise);

    await paste(NOTHING);
    slow.resolve(ENTRY('slow', 'Slow'));
    await tick();
    await Promise.resolve();
    await tick();

    expect(studio.references).toEqual([]);
  });

  it('keeps what was typed, to be mended', async () => {
    panel();
    await paste(NOTHING);
    expect(screen.getByTestId<HTMLTextAreaElement>('academic-cite-paste').value).toBe(NOTHING);
  });
});
