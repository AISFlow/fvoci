/**
 * The button that copies: within the press it writes the clipboard, then says
 * "Copied" by its words (or its name, as an icon), its check icon and a live
 * region, for two seconds; a refusal says nothing of its own and is the
 * caller's to tell.
 */
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import CopyButton from '$lib/components/copy-button/CopyButton.svelte';

/** A clipboard that answers by `write`, in place of the browser's. */
function clipboard(write: ((text: string) => Promise<void>) | undefined): void {
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: write ? { writeText: write } : undefined,
  });
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  Reflect.deleteProperty(navigator, 'clipboard');
});

describe('a button that copies', () => {
  it('says it was copied for two seconds, by its words, its icon and a live region', async () => {
    const written: string[] = [];
    clipboard((text) => {
      written.push(text);
      return Promise.resolve();
    });
    const onCopied = vi.fn();
    render(CopyButton, { text: 'the text', label: 'Copy the text', testId: 'copy', onCopied });
    const button = screen.getByTestId('copy');
    const status = screen.getByRole('status');
    expect(button).toHaveTextContent('Copy the text');
    expect(status.textContent).toBe('');

    await fireEvent.click(button);
    // Written within the press: no await before the clipboard is asked.
    expect(written).toEqual(['the text']);
    await vi.advanceTimersByTimeAsync(0);
    expect(button).toHaveTextContent('Copied');
    expect(button).toHaveAttribute('data-copied');
    expect(status).toHaveTextContent('Copied');
    expect(onCopied).toHaveBeenCalledOnce();

    await vi.advanceTimersByTimeAsync(1999);
    expect(button).toHaveTextContent('Copied');
    await vi.advanceTimersByTimeAsync(1);
    expect(button).toHaveTextContent('Copy the text');
    expect(button).not.toHaveAttribute('data-copied');
    expect(status.textContent).toBe('');
  });

  it('counts the two seconds again from a second press', async () => {
    clipboard(() => Promise.resolve());
    render(CopyButton, { text: 'x', label: 'Copy', testId: 'copy' });
    const button = screen.getByTestId('copy');
    await fireEvent.click(button);
    await vi.advanceTimersByTimeAsync(1500);
    await fireEvent.click(button);
    await vi.advanceTimersByTimeAsync(1500);
    expect(button).toHaveTextContent('Copied');
    await vi.advanceTimersByTimeAsync(500);
    expect(button).toHaveTextContent('Copy');
  });

  it('is named by its label as an icon, and by "Copied" once it copied', async () => {
    clipboard(() => Promise.resolve());
    render(CopyButton, { text: 'x', label: 'Copy link', iconOnly: true, testId: 'copy' });
    const button = screen.getByRole('button', { name: 'Copy link' });
    expect(button).toHaveAttribute('title', 'Copy link');
    await fireEvent.click(button);
    await vi.advanceTimersByTimeAsync(0);
    expect(button).toHaveAccessibleName('Copied');
  });

  it('leaves a refusal, or a page with no clipboard, to the caller', async () => {
    clipboard(() => Promise.reject(new Error('denied')));
    const onCopied = vi.fn();
    const onFailed = vi.fn();
    const shown = render(CopyButton, {
      text: 'x',
      label: 'Copy',
      testId: 'copy',
      onCopied,
      onFailed,
    });
    await fireEvent.click(screen.getByTestId('copy'));
    await vi.advanceTimersByTimeAsync(0);
    expect(onFailed).toHaveBeenCalledOnce();
    expect(onCopied).not.toHaveBeenCalled();
    expect(screen.getByTestId('copy')).toHaveTextContent('Copy');
    expect(screen.getByRole('status').textContent).toBe('');
    shown.unmount();

    clipboard(undefined);
    render(CopyButton, { text: 'x', label: 'Copy', testId: 'copy', onFailed });
    await fireEvent.click(screen.getByTestId('copy'));
    await vi.advanceTimersByTimeAsync(0);
    expect(onFailed).toHaveBeenCalledTimes(2);
  });
});
