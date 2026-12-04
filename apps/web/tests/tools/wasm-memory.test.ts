import { describe, expect, it } from 'vitest';

import { rhwpWasmBytes, RHWP_MEMORY_LIMIT_BYTES } from '../../tools/build/rhwp-wasm.ts';
import { tidyWasmBytes, TIDY_MEMORY_LIMIT_BYTES } from '../../tools/build/tidy-wasm.ts';
import { WASM_PAGE, withMemoryLimit } from '../../tools/build/wasm-memory.ts';

/** A module of one memory of `pages` pages at least, exported as `memory`. */
const moduleOf = (pages: number): Uint8Array =>
  Uint8Array.from([
    ...[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
    ...[0x05, 0x03, 0x01, 0x00, pages],
    ...[0x07, 0x0a, 0x01, 0x06, ...Buffer.from('memory'), 0x02, 0x00],
  ]);

const memoryOf = async (module: Uint8Array): Promise<WebAssembly.Memory> => {
  const { instance } = await WebAssembly.instantiate(Uint8Array.from(module));
  return instance.exports.memory as WebAssembly.Memory;
};

interface DecodedMemorySection {
  sectionHex: string;
  count: number;
  flags: number;
  minimum: number;
  maximum: number | undefined;
}

function readLeb128(bytes: Uint8Array, start: number): { value: number; next: number } {
  let value = 0;
  let scale = 1;
  let next = start;
  for (;;) {
    const byte = bytes[next];
    if (byte === undefined || scale > 2 ** 35) throw new Error('truncated LEB128');
    next += 1;
    value += (byte & 0x7f) * scale;
    scale *= 128;
    if ((byte & 0x80) === 0) return { value, next };
  }
}

/** Parses WASM section ID 5 (Memory section) so tests verify the real header instead of a substring. */
function readMemorySection(module: Uint8Array): DecodedMemorySection {
  let at = 8;
  while (at < module.length) {
    const sectionId = module[at];
    const size = readLeb128(module, at + 1);
    const end = size.next + size.value;
    if (sectionId === 5) {
      const count = readLeb128(module, size.next);
      const flags = module[count.next];
      if (flags === undefined) throw new Error('missing memory flags');
      const minimum = readLeb128(module, count.next + 1);
      const maximum = flags === 0x01 ? readLeb128(module, minimum.next) : undefined;
      expect(maximum ? maximum.next : minimum.next).toBe(end);
      return {
        sectionHex: Buffer.from(module.subarray(at, end)).toString('hex'),
        count: count.value,
        flags,
        minimum: minimum.value,
        maximum: maximum?.value,
      };
    }
    at = end;
  }
  throw new Error('WASM module has no Memory section (ID 5)');
}

describe("a WebAssembly module's memory given a maximum", () => {
  it('grows up to it and no further', async () => {
    const memory = await memoryOf(withMemoryLimit(moduleOf(2), 4 * WASM_PAGE));
    expect(memory.buffer.byteLength).toBe(2 * WASM_PAGE);
    memory.grow(2);
    expect(() => memory.grow(1)).toThrow(RangeError);
    const free = await memoryOf(moduleOf(2));
    expect(() => free.grow(3)).not.toThrow();
  });

  it('refuses a module it cannot hold: a maximum already there, or a limit under the minimum', () => {
    const held = withMemoryLimit(moduleOf(2), 4 * WASM_PAGE);
    expect(() => withMemoryLimit(held, 8 * WASM_PAGE)).toThrow(/minimum alone/);
    expect(() => withMemoryLimit(moduleOf(8), 4 * WASM_PAGE)).toThrow(/under what the module/);
    expect(() => withMemoryLimit(Uint8Array.from([1, 2, 3]), WASM_PAGE)).toThrow(/version 1/);
  });

  it("rhwp's, as the build hands it to the frame, may take 1 GiB", () => {
    const pages = RHWP_MEMORY_LIMIT_BYTES / WASM_PAGE;
    expect(pages).toBe(16_384);
    // The memory section: one memory, a minimum (79 pages in rhwp 0.9.0) and 16384 at most.
    expect(Buffer.from(rhwpWasmBytes()).toString('hex')).toContain('050601014f808001');
  });

  it("tidyrs-wasm's, as the build emits it for the worker, is capped at 256 MiB", () => {
    const pages = TIDY_MEMORY_LIMIT_BYTES / WASM_PAGE;
    expect(pages).toBe(4_096);
    const bytes = tidyWasmBytes();
    // Valid WebAssembly module that fails re-limiting because its maximum is already set.
    expect(WebAssembly.validate(bytes)).toBe(true);
    expect(() => withMemoryLimit(bytes, 512 * 1024 * 1024)).toThrow(/minimum alone/);
    // Decode section ID 5 directly: 1 memory, flags=0x01 (has max), min=27 pages (0x1b), max=4096 (0x80 0x20).
    const memory = readMemorySection(bytes);
    expect(memory).toEqual({
      sectionHex: '050501011b8020',
      count: 1,
      flags: 0x01,
      minimum: 27,
      maximum: 4_096,
    });
    // Sanity check: a 1 GiB cap decodes as 16,384 pages and would never pass the 4,096-page check.
    expect(readMemorySection(tidyWasmBytes(1024 * 1024 * 1024)).maximum).toBe(16_384);
  });
});
