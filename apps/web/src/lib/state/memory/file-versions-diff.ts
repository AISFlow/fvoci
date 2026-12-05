/**
 * Lightweight in-memory plain-text extraction and line diff used by
 * `MemoryFileVersions.diff` for offline development, unit tests, and static
 * preview E2E runs. Production builds use the server's Rust extractor & diff.
 */
import type {
  FileVersionDiff,
  FileVersionDiffHunk,
  FileVersionDiffLine,
} from '../../file-viewer/versions.svelte.ts';

const MAX_MEMORY_DIFF_LINES = 500;
const MAX_MEMORY_UNPACKED_BYTES = 8 * 1024 * 1024;
const CONTEXT_LINES = 3;

interface RawEdit {
  kind: 'equal' | 'added' | 'removed';
  fromIdx?: number;
  toIdx?: number;
}

/**
 * Decompresses raw DEFLATE bytes via Web Streams (`DecompressionStream`) up to
 * `maxBytes`, aborting immediately if a ZIP bomb would exceed the cap.
 */
export async function inflateRaw(
  compressed: Uint8Array,
  maxBytes: number,
): Promise<Uint8Array | undefined> {
  if (maxBytes <= 0) return undefined;
  const inflated = await inflateRawWithin(compressed, maxBytes);
  return inflated instanceof Uint8Array ? inflated : undefined;
}

/**
 * Raw DEFLATE bytes decompressed up to `maxBytes`, or why not: `tooLarge`
 * when they unpack to more (aborted as soon as they would), `corrupt` when
 * they are no DEFLATE stream (or the platform cannot read one).
 */
export async function inflateRawWithin(
  compressed: Uint8Array,
  maxBytes: number,
): Promise<Uint8Array | 'tooLarge' | 'corrupt'> {
  if (typeof ReadableStream === 'undefined' || typeof DecompressionStream === 'undefined') {
    return 'corrupt';
  }
  const source = new ReadableStream<Uint8Array<ArrayBuffer>>({
    start(controller) {
      controller.enqueue(compressed.slice());
      controller.close();
    },
  });
  const stream = source.pipeThrough(new DecompressionStream('deflate-raw'));
  const reader = stream.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (total + value.byteLength > maxBytes) {
        await reader.cancel();
        return 'tooLarge';
      }
      chunks.push(value);
      total += value.byteLength;
    }
    const out = new Uint8Array(total);
    let offset = 0;
    for (const chunk of chunks) {
      out.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return out;
  } catch {
    await reader.cancel().catch(() => undefined);
    return 'corrupt';
  } finally {
    reader.releaseLock();
  }
}

/** Reads XML entries from a ZIP archive matching `predicate` (stored or deflated). */
async function readZipEntries(
  bytes: Uint8Array,
  predicate: (name: string) => boolean,
): Promise<{ name: string; text: string }[]> {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const decoder = new TextDecoder('utf-8', { fatal: false });
  const results: { name: string; text: string }[] = [];
  let offset = 0;
  let remainingBudget = MAX_MEMORY_UNPACKED_BYTES;

  while (offset + 30 <= bytes.length && view.getUint32(offset, true) === 0x04034b50) {
    const method = view.getUint16(offset + 8, true);
    const compressedSize = view.getUint32(offset + 18, true);
    const nameLen = view.getUint16(offset + 26, true);
    const extraLen = view.getUint16(offset + 28, true);
    const dataStart = offset + 30 + nameLen + extraLen;
    const dataEnd = dataStart + compressedSize;
    if (dataEnd > bytes.length) break;

    const name = decoder.decode(bytes.subarray(offset + 30, offset + 30 + nameLen));
    if (predicate(name) && remainingBudget > 0) {
      const slice = bytes.subarray(dataStart, dataEnd);
      const plain =
        method === 0
          ? slice.byteLength <= remainingBudget
            ? slice
            : undefined
          : method === 8
            ? await inflateRaw(slice, remainingBudget)
            : undefined;
      if (plain) {
        remainingBudget -= plain.byteLength;
        results.push({ name, text: decoder.decode(plain) });
      }
    }
    offset = dataEnd;
  }
  return results;
}

/** The elements a line ends with: a paragraph and a table row at their end, a break where it is. */
const LINE_ENDS = new Set(['w:p', 'w:tr', 'w:br', 'w:cr', 'hp:p', 'hp:tr', 'hp:linebreak']);

/** The text of an OOXML/OWPML part, a line for each line that is not blank; none for a part that is no XML. */
function xmlToLines(xml: string): string {
  const part = new DOMParser().parseFromString(xml, 'application/xml');
  if (part.querySelector('parsererror')) return '';
  let text = '';
  const read = (node: Node): void => {
    for (const child of node.childNodes) {
      if (child instanceof Element) {
        read(child);
        if (LINE_ENDS.has(child.tagName.toLowerCase())) text += '\n';
      } else if (child instanceof Text) text += child.data;
    }
  };
  read(part);
  return text
    .split(/\r\n|\r|\n/)
    .map((line) => line.replace(/\s+/g, ' ').trim())
    .filter((line) => line.length > 0)
    .join('\n');
}

/** Extracts plain text from an in-memory `.docx`/`.hwpx` ZIP or plain UTF-8 stub blob. */
export async function extractMemoryDocumentText(blob: Blob | undefined): Promise<string> {
  if (!blob || blob.size === 0) return '';
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const isZip =
    bytes.length >= 4 &&
    bytes[0] === 0x50 &&
    bytes[1] === 0x4b &&
    bytes[2] === 0x03 &&
    bytes[3] === 0x04;
  if (isZip) {
    const entries = await readZipEntries(
      bytes,
      (name) => name === 'word/document.xml' || /^Contents\/section\d+\.xml$/i.test(name),
    );
    entries.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
    return entries
      .map((entry) => xmlToLines(entry.text))
      .filter((part) => part.length > 0)
      .join('\n');
  }
  // Allow simple UTF-8 test fixtures in memory mode when bytes are not an OLE2 binary header.
  if (bytes.length >= 2 && bytes[0] === 0xd0 && bytes[1] === 0xcf) return '';
  return new TextDecoder('utf-8', { fatal: false }).decode(bytes).replaceAll('\0', '').trim();
}

function lcsEdits(fromLines: readonly string[], toLines: readonly string[]): RawEdit[] {
  const n = fromLines.length;
  const m = toLines.length;
  const cols = m + 1;
  const dp = new Int32Array((n + 1) * cols);

  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      dp[i * cols + j] =
        fromLines[i] === toLines[j]
          ? (dp[(i + 1) * cols + (j + 1)] ?? 0) + 1
          : Math.max(dp[(i + 1) * cols + j] ?? 0, dp[i * cols + (j + 1)] ?? 0);
    }
  }

  const edits: RawEdit[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (fromLines[i] === toLines[j]) {
      edits.push({ kind: 'equal', fromIdx: i, toIdx: j });
      i += 1;
      j += 1;
    } else if ((dp[(i + 1) * cols + j] ?? 0) >= (dp[i * cols + (j + 1)] ?? 0)) {
      edits.push({ kind: 'removed', fromIdx: i });
      i += 1;
    } else {
      edits.push({ kind: 'added', toIdx: j });
      j += 1;
    }
  }
  while (i < n) {
    edits.push({ kind: 'removed', fromIdx: i });
    i += 1;
  }
  while (j < m) {
    edits.push({ kind: 'added', toIdx: j });
    j += 1;
  }
  return edits;
}

function buildMemoryHunks(
  edits: readonly RawEdit[],
  fromLines: readonly string[],
  toLines: readonly string[],
): { hunks: FileVersionDiffHunk[]; addedLines: number; removedLines: number } {
  const ranges: [number, number][] = [];
  for (let idx = 0; idx < edits.length;) {
    if (edits[idx]?.kind === 'equal') {
      idx += 1;
      continue;
    }
    const start = idx;
    while (idx < edits.length && edits[idx]?.kind !== 'equal') idx += 1;
    const winStart = Math.max(0, start - CONTEXT_LINES);
    const winEnd = Math.min(edits.length, idx + CONTEXT_LINES);
    const last = ranges.at(-1);
    if (last && winStart <= last[1]) last[1] = Math.max(last[1], winEnd);
    else ranges.push([winStart, winEnd]);
  }

  let addedLines = 0;
  let removedLines = 0;
  const hunks: FileVersionDiffHunk[] = [];

  for (const [start, end] of ranges) {
    const lines: FileVersionDiffLine[] = [];
    let fromStart = 0;
    let toStart = 0;
    let fromCount = 0;
    let toCount = 0;
    for (let k = start; k < end; k += 1) {
      const edit = edits[k];
      if (!edit) continue;
      if (edit.kind === 'equal' && edit.fromIdx !== undefined && edit.toIdx !== undefined) {
        if (fromStart === 0) fromStart = edit.fromIdx + 1;
        if (toStart === 0) toStart = edit.toIdx + 1;
        fromCount += 1;
        toCount += 1;
        lines.push({
          kind: 'equal',
          fromLine: edit.fromIdx + 1,
          toLine: edit.toIdx + 1,
          text: fromLines[edit.fromIdx] ?? '',
        });
      } else if (edit.kind === 'removed' && edit.fromIdx !== undefined) {
        if (fromStart === 0) fromStart = edit.fromIdx + 1;
        fromCount += 1;
        removedLines += 1;
        lines.push({
          kind: 'removed',
          fromLine: edit.fromIdx + 1,
          toLine: null,
          text: fromLines[edit.fromIdx] ?? '',
        });
      } else if (edit.kind === 'added' && edit.toIdx !== undefined) {
        if (toStart === 0) toStart = edit.toIdx + 1;
        toCount += 1;
        addedLines += 1;
        lines.push({
          kind: 'added',
          fromLine: null,
          toLine: edit.toIdx + 1,
          text: toLines[edit.toIdx] ?? '',
        });
      }
    }
    hunks.push({ fromStart, fromCount, toStart, toCount, lines });
  }
  return { hunks, addedLines, removedLines };
}

/** Computes a bounded in-memory `FileVersionDiff` between two plain-text strings. */
export function diffMemoryTexts(
  fromVersion: number,
  toVersion: number,
  fromText: string,
  toText: string,
): FileVersionDiff {
  const rawFrom = fromText ? fromText.split(/\r\n|\r|\n/) : [];
  const rawTo = toText ? toText.split(/\r\n|\r|\n/) : [];
  const truncated = rawFrom.length > MAX_MEMORY_DIFF_LINES || rawTo.length > MAX_MEMORY_DIFF_LINES;
  const fromLines = rawFrom.slice(0, MAX_MEMORY_DIFF_LINES);
  const toLines = rawTo.slice(0, MAX_MEMORY_DIFF_LINES);

  if (fromVersion === toVersion || (fromLines.length === 0 && toLines.length === 0)) {
    return {
      fromVersion,
      toVersion,
      supported: true,
      truncated,
      addedLines: 0,
      removedLines: 0,
      hunks: [],
    };
  }
  const edits = lcsEdits(fromLines, toLines);
  const { hunks, addedLines, removedLines } = buildMemoryHunks(edits, fromLines, toLines);
  return { fromVersion, toVersion, supported: true, truncated, addedLines, removedLines, hunks };
}
