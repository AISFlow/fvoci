/**
 * Reading the parts of a package the studio edits, and writing the package
 * again with some of them changed.
 *
 * Only what the viewer reads is read (file-viewer/zip-directory.ts): no
 * encrypted part, no method but stored and deflated, and nothing unpacked
 * before the archive's directory says the whole is within the viewer's
 * limits (`unpacksTooLarge`); a part is unpacked to no more than it says.
 *
 * The package written again keeps every part it does not change as it was,
 * its compressed bytes copied, in the same order (an HWPX's `mimetype` first,
 * stored, as the format asks); a changed part is deflated anew.
 */
import { unpacksTooLarge } from '$lib/file-viewer/formats.ts';
import { zipEntries, type ZipEntry } from '$lib/file-viewer/zip-directory.ts';
import { crc32 } from '$lib/logic/zip-store.ts';

const LOCAL_SIGNATURE = 0x04034b50;
const LOCAL_SIZE = 30;
const STORED = 0;
const DEFLATED = 8;
/** Bit 3: sizes after the data. Written here before it, so the bit is cleared. */
const DESCRIPTOR = 0x0008;

export interface Archive {
  readonly bytes: Uint8Array;
  readonly entries: readonly ZipEntry[];
}

/** The archive the bytes are, or undefined for one the studio does not read. */
export function openArchive(bytes: Uint8Array): Archive | undefined {
  const entries = zipEntries(bytes);
  if (!entries || unpacksTooLarge(entries)) return undefined;
  if (
    entries.some(
      (entry) => entry.flags & 1 || (entry.method !== STORED && entry.method !== DEFLATED),
    )
  ) {
    return undefined;
  }
  return { bytes, entries };
}

/** Where a part's data starts, after its local header; undefined when that is not there. */
function dataStart(bytes: Uint8Array, entry: ZipEntry): number | undefined {
  const at = entry.offset;
  if (at + LOCAL_SIZE > bytes.byteLength) return undefined;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (view.getUint32(at, true) !== LOCAL_SIGNATURE) return undefined;
  const start = at + LOCAL_SIZE + view.getUint16(at + 26, true) + view.getUint16(at + 28, true);
  return start + entry.compressedSize <= bytes.byteLength ? start : undefined;
}

/** How much is given to a (de)compression stream at once: what one piece can unpack to is bounded. */
const PIECE = 16 * 1024;

/**
 * The data through `transform`, undefined past `most` bytes out. The data
 * goes in by pieces, each when the stream asks for one: a piece of 16 KiB
 * unpacks to some 16 MiB at most (deflate's 1032 to 1), so a part that
 * unpacks past what it said is stopped there, not once all of it is unpacked.
 */
async function throughStream(
  data: Uint8Array,
  transform: CompressionStream | DecompressionStream,
  most: number,
): Promise<Uint8Array | undefined> {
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
  ).pipeThrough(transform);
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
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out;
}

/** What a part holds, unpacked; undefined when it cannot be read or unpacks past what it said. */
export async function readPart(archive: Archive, name: string): Promise<Uint8Array | undefined> {
  const entry = archive.entries.find((each) => each.name === name);
  if (!entry) return undefined;
  const start = dataStart(archive.bytes, entry);
  if (start === undefined) return undefined;
  const data = archive.bytes.subarray(start, start + entry.compressedSize);
  if (entry.method === STORED) {
    return data.byteLength === entry.size && crc32(data) === entry.crc ? data : undefined;
  }
  try {
    const out = await throughStream(data, new DecompressionStream('deflate-raw'), entry.size);
    return out && crc32(out) === entry.crc ? out : undefined;
  } catch {
    return undefined;
  }
}

class Out {
  readonly parts: Uint8Array[] = [];
  length = 0;

  numbers(...values: readonly (readonly [number, 2 | 4])[]): void {
    const bytes = new Uint8Array(values.reduce((sum, [, size]) => sum + size, 0));
    const view = new DataView(bytes.buffer);
    let at = 0;
    for (const [value, size] of values) {
      if (size === 2) view.setUint16(at, value, true);
      else view.setUint32(at, value >>> 0, true);
      at += size;
    }
    this.bytes(bytes);
  }

  bytes(bytes: Uint8Array): void {
    this.parts.push(bytes);
    this.length += bytes.length;
  }
}

interface Written {
  readonly entry: ZipEntry;
  readonly method: number;
  readonly crc: number;
  readonly size: number;
  readonly data: Uint8Array;
  readonly time: number;
  readonly date: number;
}

/** The part as it is written: copied, or its new bytes deflated (stored, where nothing deflates). */
async function written(
  archive: Archive,
  entry: ZipEntry,
  changed: Uint8Array | undefined,
): Promise<Written | undefined> {
  const start = dataStart(archive.bytes, entry);
  if (start === undefined) return undefined;
  const view = new DataView(
    archive.bytes.buffer,
    archive.bytes.byteOffset,
    archive.bytes.byteLength,
  );
  const time = view.getUint16(entry.offset + 10, true);
  const date = view.getUint16(entry.offset + 12, true);
  if (!changed) {
    const data = archive.bytes.subarray(start, start + entry.compressedSize);
    return { entry, method: entry.method, crc: entry.crc, size: entry.size, data, time, date };
  }
  const crc = crc32(changed);
  const deflated =
    typeof CompressionStream === 'undefined'
      ? undefined
      : await throughStream(changed, new CompressionStream('deflate-raw'), Number.MAX_SAFE_INTEGER);
  return deflated
    ? { entry, method: DEFLATED, crc, size: changed.byteLength, data: deflated, time, date }
    : { entry, method: STORED, crc, size: changed.byteLength, data: changed, time, date };
}

/** The archive again, the parts named in `changed` holding their new bytes; undefined when it cannot be. */
export async function rewriteArchive(
  archive: Archive,
  changed: ReadonlyMap<string, Uint8Array>,
): Promise<Uint8Array<ArrayBuffer> | undefined> {
  const out = new Out();
  const directory = new Out();
  for (const entry of archive.entries) {
    const part = await written(archive, entry, changed.get(entry.name));
    if (!part) return undefined;
    const flags = entry.flags & ~DESCRIPTOR;
    const offset = out.length;
    const name = entry.rawName;
    out.numbers([LOCAL_SIGNATURE, 4], [20, 2], [flags, 2], [part.method, 2], [part.time, 2]);
    out.numbers([part.date, 2], [part.crc, 4], [part.data.byteLength, 4], [part.size, 4]);
    out.numbers([name.byteLength, 2], [0, 2]);
    out.bytes(name);
    out.bytes(part.data);
    directory.numbers([0x02014b50, 4], [20, 2], [20, 2], [flags, 2], [part.method, 2]);
    directory.numbers([part.time, 2], [part.date, 2], [part.crc, 4], [part.data.byteLength, 4]);
    directory.numbers([part.size, 4], [name.byteLength, 2], [0, 2], [0, 2], [0, 2], [0, 2]);
    directory.numbers([0, 4], [offset, 4]);
    directory.bytes(name);
  }
  const count = archive.entries.length;
  const directoryAt = out.length;
  for (const part of directory.parts) out.bytes(part);
  out.numbers([0x06054b50, 4], [0, 2], [0, 2], [count, 2], [count, 2]);
  out.numbers([directory.length, 4], [directoryAt, 4], [0, 2]);
  const bytes = new Uint8Array(out.length);
  let at = 0;
  for (const part of out.parts) {
    bytes.set(part, at);
    at += part.byteLength;
  }
  return bytes;
}
