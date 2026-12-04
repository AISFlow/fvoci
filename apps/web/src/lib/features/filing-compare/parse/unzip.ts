/**
 * The parts of a `.docx` or a `.hwpx`, unpacked with every bound known
 * before anything is: the archive's directory read without inflating
 * (`zipEntries`), an archive refused when it names a part asked for twice,
 * a part refused when it is encrypted or packed by any
 * method but stored and deflated, the parts asked for refused together when
 * they say they unpack past what the caller allows, and each unpacked by
 * pieces to no more than it says, its checksum held against what it says.
 * A part that unpacks past its size is stopped there, not once it is whole.
 */
import { zipEntries, type ZipEntry } from '$lib/file-viewer/zip-directory.ts';
import { crc32 } from '$lib/logic/zip-store.ts';

const LOCAL_SIGNATURE = 0x04034b50;
const LOCAL_SIZE = 30;
const STORED = 0;
const DEFLATED = 8;
/** How much is given to the inflating stream at once: what one piece unpacks to is bounded. */
const PIECE = 16 * 1024;

/** What came of asking for parts: their bytes, in the order asked, or why there are none. */
export type Unpacked =
  { ok: true; parts: Uint8Array[] } | { ok: false; problem: 'too-large' | 'unreadable' };

/** Where a part's data starts, after its local header; undefined when that is not there. */
function dataStart(bytes: Uint8Array, entry: ZipEntry): number | undefined {
  const at = entry.offset;
  if (at + LOCAL_SIZE > bytes.byteLength) return undefined;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (view.getUint32(at, true) !== LOCAL_SIGNATURE) return undefined;
  const start = at + LOCAL_SIZE + view.getUint16(at + 26, true) + view.getUint16(at + 28, true);
  return start + entry.compressedSize <= bytes.byteLength ? start : undefined;
}

/** `data` inflated (raw deflate), undefined past `most` bytes out or when it is no deflate. */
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
  try {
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
  } catch {
    return undefined;
  }
  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out;
}

/** One part, unpacked to no more than it says and checked; undefined when it cannot be. */
async function unpack(bytes: Uint8Array, entry: ZipEntry): Promise<Uint8Array | undefined> {
  const start = dataStart(bytes, entry);
  if (start === undefined) return undefined;
  const data = bytes.subarray(start, start + entry.compressedSize);
  const out =
    entry.method === STORED
      ? data.byteLength === entry.size
        ? data
        : undefined
      : await inflate(data, entry.size);
  return out?.byteLength === entry.size && crc32(out) === entry.crc ? out : undefined;
}

/**
 * Whether a part asked for is named twice in the archive's directory, in any case of its
 * letters: readers differ on which of the two they take (the first, the last, or the one
 * a file system keeps), so such an archive is read by none.
 */
function namedTwice(entries: readonly ZipEntry[], names: readonly string[]): boolean {
  const counts = new Map<string, number>();
  for (const entry of entries) {
    const key = entry.name.toLowerCase();
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return names.some((name) => (counts.get(name.toLowerCase()) ?? 0) > 1);
}

/** The names of the parts an archive holds; undefined when the bytes are no archive read here. */
export function partNames(bytes: Uint8Array): string[] | undefined {
  return zipEntries(bytes)?.map((entry) => entry.name);
}

/**
 * The parts named `names` of the archive `bytes`, unpacked: refused whole
 * when one is missing, encrypted or packed otherwise, or when together they
 * say they unpack past `most` bytes.
 */
export async function unpackParts(
  bytes: Uint8Array,
  names: readonly string[],
  most: number,
): Promise<Unpacked> {
  const entries = zipEntries(bytes);
  if (!entries || namedTwice(entries, names)) return { ok: false, problem: 'unreadable' };
  const chosen = names.map((name) => entries.find((entry) => entry.name === name));
  const found = chosen.filter((entry): entry is ZipEntry => entry !== undefined);
  if (found.length === 0 || found.length < names.length)
    return { ok: false, problem: 'unreadable' };
  const readable = (entry: ZipEntry): boolean =>
    (entry.flags & 1) === 0 && (entry.method === STORED || entry.method === DEFLATED);
  if (!found.every(readable)) return { ok: false, problem: 'unreadable' };
  const total = found.reduce((sum, entry) => sum + entry.size, 0);
  if (total > most) return { ok: false, problem: 'too-large' };
  const parts: Uint8Array[] = [];
  for (const entry of found) {
    const part = await unpack(bytes, entry);
    if (!part) return { ok: false, problem: 'unreadable' };
    parts.push(part);
  }
  return { ok: true, parts };
}
