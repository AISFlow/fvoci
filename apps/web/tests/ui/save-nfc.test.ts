/**
 * Unit tests for Unicode NFC normalization in `save.ts` (`fileName`, `saveBlob`).
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { fileName, saveBlob } from '$lib/save.ts';

const NFD_MEETING = '\u1112\u116C\u110B\u1174\u1105\u1169\u11A8';
const NFD_DRAFT = '\u110E\u1169\u110B\u1161\u11AB';

afterEach(() => {
  vi.restoreAllMocks();
});

describe('save.ts NFC normalization', () => {
  it('normalizes NFD names to NFC in fileName while keeping sanitization rules', () => {
    const built = fileName(`${NFD_MEETING}/${NFD_DRAFT}`, '.csv', 'export');
    expect(built).toBe('회의록_초안.csv');
    expect(/[\u1100-\u11FF]/.test(built)).toBe(false);
  });

  it('sets anchor download attribute to NFC in saveBlob even when given NFD input', () => {
    vi.useFakeTimers();
    const createObjectURL = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:nfc-test');
    const revokeObjectURL = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
    const downloads: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      downloads.push(this.download);
    });

    saveBlob(new Blob(['hello']), `${NFD_MEETING}_${NFD_DRAFT}.txt`);

    expect(createObjectURL).toHaveBeenCalledTimes(1);
    expect(downloads).toEqual(['회의록_초안.txt']);
    expect(/[\u1100-\u11FF]/.test(downloads[0] ?? '')).toBe(false);

    vi.advanceTimersByTime(60_000);
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:nfc-test');
    vi.useRealTimers();
  });
});
