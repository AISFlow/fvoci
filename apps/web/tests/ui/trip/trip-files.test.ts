/**
 * A voucher is opened in the viewer only where it was asked for. Its name and
 * size are read first, and the reader may leave the trip meanwhile (another
 * trip, the trip's tabs, the screen closed): the viewer would then take the
 * scope of the screen they are on now and show the old trip's file over it.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';

import { viewing } from '$lib/components/file-viewer/viewing.svelte.ts';
import { tripFiles, type TripFileSource } from '$lib/features/trip/trip-files.ts';

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

/** A trip's files whose details are read when the test says. */
function source() {
  const details = deferred<{ name: string; size: number }>();
  const fileBytes = vi.fn(() => Promise.resolve(new Blob(['pdf'])));
  const fileDetails = vi.fn(() => details.promise);
  const files: TripFileSource = { fileBytes, fileDetails };
  return { files, details, fileBytes, fileDetails };
}

/** The voucher's button, on the page. */
function voucherButton(): HTMLButtonElement {
  const button = document.createElement('button');
  document.body.append(button);
  return button;
}

describe('opening a voucher', () => {
  it('opens it in the viewer once its details are read, while the screen is there', async () => {
    const open = vi.spyOn(viewing, 'open').mockResolvedValue(true);
    const read = source();
    const button = voucherButton();

    tripFiles(read.files, 'trip-1', 'Voucher').open('file-1', () => button);
    read.details.resolve({ name: 'ticket.pdf', size: 3 });
    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledTimes(1);
    });

    expect(open.mock.calls[0]?.[0]).toMatchObject({ name: 'ticket.pdf', size: 3 });
    expect(read.fileDetails).toHaveBeenCalledWith('trip-1', 'file-1');
  });

  it('does not open it once the screen it was asked from is gone', async () => {
    const open = vi.spyOn(viewing, 'open').mockResolvedValue(true);
    const read = source();
    const button = voucherButton();

    tripFiles(read.files, 'trip-1', 'Voucher').open('file-1', () => button);
    // The reader goes to another trip while the details are being read.
    button.remove();
    read.details.resolve({ name: 'ticket.pdf', size: 3 });
    await Promise.resolve();
    await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(open).not.toHaveBeenCalled();
    expect(read.fileBytes).not.toHaveBeenCalled();
  });

  it('opens a file whose details are known at once, as before', async () => {
    const open = vi.spyOn(viewing, 'open').mockResolvedValue(true);
    const read = source();
    read.details.resolve({ name: 'ticket.pdf', size: 3 });
    const files = tripFiles(read.files, 'trip-1', 'Voucher');
    await files.details('file-1');
    const button = voucherButton();

    files.open('file-1', () => button);
    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledTimes(1);
    });
  });
});

describe('opening one voucher after another', () => {
  /** Two vouchers of one trip, whose details are read when the test says. */
  function twoVouchers() {
    const reads = {
      slow: deferred<{ name: string; size: number }>(),
      quick: deferred<{ name: string; size: number }>(),
    };
    const fileDetails = vi.fn(
      (_trip: string, fileId: string) => reads[fileId as 'slow' | 'quick'].promise,
    );
    const files: TripFileSource = {
      fileBytes: vi.fn(() => Promise.resolve(new Blob(['pdf']))),
      fileDetails,
    };
    return { files, reads };
  }
  const settle = async (): Promise<void> => {
    await Promise.resolve();
    await Promise.resolve();
    await new Promise((resolve) => setTimeout(resolve, 0));
  };

  it('opens only the last asked, though the one asked before it is read after it, on the same screen', async () => {
    const open = vi.spyOn(viewing, 'open').mockResolvedValue(true);
    const { files, reads } = twoVouchers();
    const list = tripFiles(files, 'trip-1', 'Voucher');
    // Both buttons are on the page, as the vouchers of one booking are.
    const slowButton = voucherButton();
    const quickButton = voucherButton();

    list.open('slow', () => slowButton);
    list.open('quick', () => quickButton);
    reads.quick.resolve({ name: 'quick.pdf', size: 1 });
    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledTimes(1);
    });
    reads.slow.resolve({ name: 'slow.pdf', size: 2 });
    await settle();

    expect(open).toHaveBeenCalledTimes(1);
    expect(open.mock.calls[0]?.[0]).toMatchObject({ name: 'quick.pdf' });
  });

  it('opens each in turn when each is read before the next is asked', async () => {
    const open = vi.spyOn(viewing, 'open').mockResolvedValue(true);
    const { files, reads } = twoVouchers();
    const list = tripFiles(files, 'trip-1', 'Voucher');
    const button = voucherButton();

    list.open('slow', () => button);
    reads.slow.resolve({ name: 'slow.pdf', size: 2 });
    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledTimes(1);
    });
    list.open('quick', () => button);
    reads.quick.resolve({ name: 'quick.pdf', size: 1 });
    await vi.waitFor(() => {
      expect(open).toHaveBeenCalledTimes(2);
    });
    expect(open.mock.calls.map(([file]) => file.name)).toEqual(['slow.pdf', 'quick.pdf']);
  });

  it('opens the same voucher once when it is pressed twice while its details are read', async () => {
    const open = vi.spyOn(viewing, 'open').mockResolvedValue(true);
    const { files, reads } = twoVouchers();
    const list = tripFiles(files, 'trip-1', 'Voucher');
    const button = voucherButton();

    list.open('slow', () => button);
    list.open('slow', () => button);
    reads.slow.resolve({ name: 'slow.pdf', size: 2 });
    await settle();

    expect(open).toHaveBeenCalledTimes(1);
  });
});
