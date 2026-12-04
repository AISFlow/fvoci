/**
 * The parts of a Word or Hangul package, read for their text only: an
 * archive whose directory says it unpacks past the viewer's limits, or
 * holds an encrypted part or one packed otherwise than stored or deflated,
 * is not read, and a part is unpacked to no more than it says it holds
 * (the stream is stopped there), its checksum checked.
 */
import { unpacksTooLarge } from '$lib/file-viewer/formats.ts';
import { zipEntries, type ZipEntry } from '$lib/file-viewer/zip-directory.ts';
import { crc32 } from '$lib/logic/zip-store.ts';

const LOCAL_SIGNATURE = 0x04034b50;
const LOCAL_SIZE = 30;
const STORED = 0;
const DEFLATED = 8;
/** How much is given to the inflater at once, so that a lying part is stopped early. */
const PIECE = 16 * 1024;

export interface Package {
  readonly bytes: Uint8Array;
  readonly entries: readonly ZipEntry[];
}

/**
 * The package the bytes are, or undefined for one this does not read. Two
 * parts of one name are refused: the directory's sizes count each once,
 * while a reader by name would unpack the first of them for each.
 */
export function openPackage(bytes: Uint8Array): Package | undefined {
  const entries = zipEntries(bytes);
  if (!entries || unpacksTooLarge(entries)) return undefined;
  if (new Set(entries.map((entry) => entry.name)).size !== entries.length) return undefined;
  const readable = entries.every(
    (entry) => (entry.flags & 1) === 0 && (entry.method === STORED || entry.method === DEFLATED),
  );
  return readable ? { bytes, entries } : undefined;
}

function dataStart(bytes: Uint8Array, entry: ZipEntry): number | undefined {
  if (entry.offset + LOCAL_SIZE > bytes.byteLength) return undefined;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (view.getUint32(entry.offset, true) !== LOCAL_SIGNATURE) return undefined;
  const names = view.getUint16(entry.offset + 26, true) + view.getUint16(entry.offset + 28, true);
  const start = entry.offset + LOCAL_SIZE + names;
  return start + entry.compressedSize <= bytes.byteLength ? start : undefined;
}

/** `data` inflated, or undefined past `most` bytes or where it is no deflate stream. */
async function inflate(data: Uint8Array, most: number): Promise<Uint8Array | undefined> {
  let given = 0;
  const source = new ReadableStream<Uint8Array<ArrayBuffer>>(
    {
      pull(controller) {
        if (given >= data.byteLength) {
          controller.close();
          return;
        }
        controller.enqueue(data.slice(given, given + PIECE));
        given += PIECE;
      },
    },
    { highWaterMark: 0 },
  ).pipeThrough(new DecompressionStream('deflate-raw'));
  const reader = source.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > most) {
      await reader.cancel();
      return undefined;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.byteLength;
  }
  return out;
}

/** A part's text (UTF-8), or undefined when it is not there or cannot be read. */
export async function partText(pkg: Package, name: string): Promise<string | undefined> {
  const entry = pkg.entries.find((each) => each.name === name);
  if (!entry) return undefined;
  const start = dataStart(pkg.bytes, entry);
  if (start === undefined) return undefined;
  const data = pkg.bytes.subarray(start, start + entry.compressedSize);
  let bytes: Uint8Array | undefined;
  try {
    bytes = entry.method === STORED ? data : await inflate(data, entry.size);
  } catch {
    return undefined;
  }
  if (bytes?.byteLength !== entry.size || crc32(bytes) !== entry.crc) return undefined;
  return new TextDecoder('utf-8').decode(bytes);
}

/** The names of the parts. */
export const partNames = (pkg: Package): string[] => pkg.entries.map((entry) => entry.name);
