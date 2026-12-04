/**
 * The files of a trip (vouchers, receipts): their names, opening one in the
 * viewer, and, for one who may change the trip, uploading another. The same
 * for the reader's trip and one read by its link (no uploading there).
 */
import { viewing } from '$lib/components/file-viewer/viewing.svelte.ts';

export interface TripFileSource {
  fileBytes(containerId: string, fileId: string, signal?: AbortSignal): Promise<Blob>;
  fileDetails?(containerId: string, fileId: string): Promise<{ name: string; size: number }>;
  upload?(containerId: string, file: File): Promise<{ fileId: string }>;
}

export interface TripFiles {
  /** The file's name and size; a stand-in name where they cannot be read. */
  details(fileId: string): Promise<{ name: string; size: number }>;
  /**
   * Opens the file in the viewer once its name is read, if `back` (the voucher it was opened
   * from) is still on the page then and no other has been asked for since; closed, the focus
   * goes to `back`.
   */
  open(fileId: string, back: () => HTMLElement | null | undefined): void;
  /** Uploads a file and gives its id, for one who may change the trip. */
  attach?: ((file: File) => Promise<string>) | undefined;
}

export function tripFiles(source: TripFileSource, tripId: string, fallbackName: string): TripFiles {
  const known = new Map<string, Promise<{ name: string; size: number }>>();
  /** The voucher opened last: one asked before it, and read after, is not the one wanted. */
  let openTurn = 0;
  const details = (fileId: string): Promise<{ name: string; size: number }> => {
    let found = known.get(fileId);
    if (!found) {
      found = (
        source.fileDetails?.(tripId, fileId) ?? Promise.reject(new Error('no details'))
      ).then(
        (read) => ({ name: read.name.normalize('NFC'), size: read.size }),
        () => ({ name: fallbackName, size: 0 }),
      );
      known.set(fileId, found);
    }
    return found;
  };
  const upload = source.upload?.bind(source);
  return {
    details,
    open(fileId, back) {
      openTurn += 1;
      const mine = openTurn;
      void details(fileId).then(({ name, size }) => {
        // The viewer takes the scope of the screen it is opened on, so a voucher is opened only
        // while the screen it was asked from is there: the reader may have left this trip for
        // another (or its tab, or the page) while its name was being read, and the old trip's
        // file would otherwise be shown over the new screen. And only the last asked: another
        // voucher of the same screen pressed since is the one they want, not this.
        if (mine !== openTurn || !back()?.isConnected) return undefined;
        return viewing.open(
          {
            name,
            size,
            read: (signal) => source.fileBytes(tripId, fileId, signal).catch(() => undefined),
          },
          () => back() ?? null,
        );
      });
    },
    attach: upload
      ? async (file) => {
          const made = await upload(tripId, file);
          known.set(
            made.fileId,
            Promise.resolve({ name: file.name.normalize('NFC'), size: file.size }),
          );
          return made.fileId;
        }
      : undefined,
  };
}
