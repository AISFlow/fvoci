/**
 * The studio's writer on archives it did not write: deflated, as Word and
 * Hangul write them, some with their sizes after the data (a data
 * descriptor). What it saves is read back with Node's own inflate and CRC,
 * not the studio's reader, and each part it changed must parse as XML.
 */
import { crc32, deflateRawSync, inflateRawSync } from 'node:zlib';

import { describe, expect, it } from 'vitest';

import { openPackage, savePackage } from '$lib/features/document-studio/studio-package.ts';

import { DOCX_TEXT, koreanDocx } from '../../support/viewer-files.ts';

interface Entry {
  name: string;
  flags: number;
  method: number;
  data: Uint8Array;
}

/**
 * Every entry of an archive, inflated by Node. For one the studio wrote
 * (`written`), each local header must say what the directory says.
 */
function entriesOf(bytes: Uint8Array, written = true): Entry[] {
  const buffer = Buffer.from(bytes);
  const end = buffer.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const count = buffer.readUInt16LE(end + 10);
  let at = buffer.readUInt32LE(end + 16);
  const entries: Entry[] = [];
  for (let index = 0; index < count; index += 1) {
    expect(buffer.readUInt32LE(at)).toBe(0x02014b50);
    const flags = buffer.readUInt16LE(at + 8);
    const method = buffer.readUInt16LE(at + 10);
    const sum = buffer.readUInt32LE(at + 16);
    const packed = buffer.readUInt32LE(at + 20);
    const size = buffer.readUInt32LE(at + 24);
    const nameLength = buffer.readUInt16LE(at + 28);
    const skip = nameLength + buffer.readUInt16LE(at + 30) + buffer.readUInt16LE(at + 32);
    const name = buffer.toString('utf8', at + 46, at + 46 + nameLength);
    const local = buffer.readUInt32LE(at + 42);
    at += 46 + skip;
    expect(buffer.readUInt32LE(local), name).toBe(0x04034b50);
    if (written) {
      // No sizes left for after the data: they are in the local header, as in the directory.
      expect(buffer.readUInt16LE(local + 6) & 8, name).toBe(0);
      expect(buffer.readUInt32LE(local + 14), name).toBe(sum);
      expect(buffer.readUInt32LE(local + 18), name).toBe(packed);
      expect(buffer.readUInt32LE(local + 22), name).toBe(size);
    }
    const start = local + 30 + buffer.readUInt16LE(local + 26) + buffer.readUInt16LE(local + 28);
    const raw = buffer.subarray(start, start + packed);
    const data = method === 8 ? inflateRawSync(raw) : raw;
    expect(data.length, name).toBe(size);
    expect(crc32(data), name).toBe(sum);
    entries.push({ name, flags, method, data });
  }
  return entries;
}

/** The archive again, deflated, each entry's sizes and CRC after its data as streaming writers do. */
function withDescriptors(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
  const locals: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const { name, data } of entriesOf(bytes)) {
    const packed = deflateRawSync(data);
    const fileName = Buffer.from(name, 'utf8');
    const sum = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0808, 6);
    local.writeUInt16LE(8, 8);
    local.writeUInt16LE(fileName.length, 26);
    const descriptor = Buffer.alloc(16);
    descriptor.writeUInt32LE(0x08074b50, 0);
    descriptor.writeUInt32LE(sum, 4);
    descriptor.writeUInt32LE(packed.length, 8);
    descriptor.writeUInt32LE(data.length, 12);
    const entry = Buffer.alloc(46);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(20, 4);
    entry.writeUInt16LE(20, 6);
    entry.writeUInt16LE(0x0808, 8);
    entry.writeUInt16LE(8, 10);
    entry.writeUInt32LE(sum, 16);
    entry.writeUInt32LE(packed.length, 20);
    entry.writeUInt32LE(data.length, 24);
    entry.writeUInt16LE(fileName.length, 28);
    entry.writeUInt32LE(offset, 42);
    locals.push(local, fileName, packed, descriptor);
    directory.push(entry, fileName);
    offset += 30 + fileName.length + packed.length + 16;
  }
  const directoryBytes = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(directory.length / 2, 8);
  end.writeUInt16LE(directory.length / 2, 10);
  end.writeUInt32LE(directoryBytes.length, 12);
  end.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...locals, directoryBytes, end]));
}

/** The text of each XML part changed, parsed by the browser's parser: no error in any. */
function expectWellFormed(before: Entry[], after: Entry[]): string[] {
  const changed: string[] = [];
  for (const entry of after) {
    const was = before.find((one) => one.name === entry.name);
    expect(was, entry.name).toBeDefined();
    if (Buffer.compare(Buffer.from(was?.data ?? []), Buffer.from(entry.data)) === 0) continue;
    changed.push(entry.name);
    const xml = new TextDecoder().decode(entry.data);
    const parsed = new DOMParser().parseFromString(xml, 'application/xml');
    expect(parsed.getElementsByTagName('parsererror'), entry.name).toHaveLength(0);
  }
  return changed;
}

describe('the studio writes a document Word wrote', () => {
  for (const [label, source] of [
    ['deflated', () => new Uint8Array(koreanDocx())],
    ['deflated, with data descriptors', () => withDescriptors(koreanDocx())],
  ] as const) {
    it(`edits one ${label}, changing its body alone, every entry readable by Node`, async () => {
      const bytes = source();
      const document = await openPackage(bytes);
      if (!document) throw new Error('not opened');
      const index = document.blocks.findIndex((block) => block.text === DOCX_TEXT.body);
      expect(index).toBeGreaterThanOrEqual(0);
      // A control character and a line break, pasted in, with markup to escape.
      const edits = new Map([[index, `고친 본문\u000B <표> & "끝"\n다음`]]);
      const saved = await savePackage(document, edits);
      if (!saved) throw new Error('not saved');

      const before = entriesOf(bytes, false);
      const after = entriesOf(saved);
      expect(after.map((entry) => entry.name)).toEqual(before.map((entry) => entry.name));
      expect(expectWellFormed(before, after)).toEqual(['word/document.xml']);
      const xml = new TextDecoder().decode(
        after.find((entry) => entry.name === 'word/document.xml')?.data,
      );
      expect(xml).toContain('고친 본문 &lt;표&gt; &amp; &quot;끝&quot; 다음');
      expect(xml).not.toContain('\u000B');

      const again = await openPackage(saved);
      expect(again?.blocks[index]?.text).toBe('고친 본문 <표> & "끝" 다음');
      expect(again?.blocks.map((block) => block.text)).toContain(DOCX_TEXT.second);
    });
  }
});
