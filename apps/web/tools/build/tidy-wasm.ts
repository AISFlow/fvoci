/**
 * tidyrs-wasm's WebAssembly, the code formatter engine run inside the lazy
 * editor worker (`src/lib/editor/code-tidy-worker.ts`).
 *
 * The build puts the memory-capped bytes of `tidyrs-wasm`'s `tidy_bg.wasm`
 * among its hashed static assets (`static/tidy-wasm-<hash>.wasm`), and the
 * virtual module `virtual:tidy-wasm` resolves to that asset URL (or to a dev
 * middleware endpoint under `vite dev`). The worker fetches and initializes
 * it on demand the first time the user formats code — never on initial page
 * load.
 *
 * Its linear memory is capped at `TIDY_MEMORY_LIMIT_BYTES` (256 MiB) via
 * `withMemoryLimit`, so pathological input traps inside the worker rather
 * than growing tab memory without bound.
 *
 * `tidy.js` has a fallback `new URL('tidy_bg.wasm', import.meta.url)` when
 * `init()` is called with no argument; that static URL reference would cause
 * Vite to copy the uncapped `tidy_bg.wasm` into `dist/`. Because the worker
 * always passes the capped bytes explicitly, that fallback is replaced with a
 * throw, failing the build if upstream `tidy.js` changes shape.
 */
import { readFileSync, realpathSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';

import type { Plugin } from 'vite';

import { withMemoryLimit } from './wasm-memory.ts';

const ID = 'virtual:tidy-wasm';
const RESOLVED = `\0${ID}`;
/** The file's name in the output, before its hash, and its dev-server route. */
export const ASSET_NAME = 'tidy-wasm.wasm';
const SERVED = '/@fvoci/tidy-wasm.wasm';

/** The loader's fallback to an address beside it, in `tidy.js`. */
const DEFAULT_ADDRESS = "module_or_path = new URL('tidy_bg.wasm', import.meta.url);";

/** Maximum WebAssembly linear memory tidy may allocate, in bytes (256 MiB). */
export const TIDY_MEMORY_LIMIT_BYTES = 256 * 1024 * 1024;

/** The installed `tidyrs-wasm` package directory. */
export function tidyDirectory(): string {
  const require = createRequire(import.meta.url);
  return realpathSync(path.dirname(require.resolve('tidyrs-wasm/package.json')));
}

/** The raw `tidy_bg.wasm` shipped by `tidyrs-wasm`. */
export const tidyWasmFile = (): string => path.join(tidyDirectory(), 'tidy_bg.wasm');

/** `tidy_bg.wasm` with its WebAssembly linear memory capped to `limit` bytes. */
export function tidyWasmBytes(limit = TIDY_MEMORY_LIMIT_BYTES): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(withMemoryLimit(readFileSync(tidyWasmFile()), limit));
}

export function tidyWasm(): Plugin {
  /** Whether the output is written (`vite build`) or served (`vite dev`, Vitest). */
  let building = false;
  return {
    name: 'fvoci:tidy-wasm',
    configResolved(config) {
      building = config.command === 'build';
    },
    configureServer(server) {
      server.middlewares.use(SERVED, (_request, response) => {
        response.setHeader('Content-Type', 'application/wasm');
        response.end(tidyWasmBytes());
      });
    },
    resolveId(id) {
      return id === ID ? RESOLVED : undefined;
    },
    load(id) {
      if (id !== RESOLVED) return undefined;
      this.addWatchFile(tidyWasmFile());
      if (!building) return { code: `export default ${JSON.stringify(SERVED)};` };
      const file = this.emitFile({ type: 'asset', name: ASSET_NAME, source: tidyWasmBytes() });
      return {
        code: `export default import.meta.ROLLUP_FILE_URL_${file};`,
        moduleSideEffects: false,
      };
    },
    transform(code, id) {
      if (path.basename(id.split('?')[0] ?? '') !== 'tidy.js' || !id.includes('tidyrs-wasm')) {
        return undefined;
      }
      if (!code.includes(DEFAULT_ADDRESS)) {
        this.error(
          `tidyrs-wasm: tidy.js no longer reads "${DEFAULT_ADDRESS}"; see ${import.meta.filename}`,
        );
      }
      const replaced = code.replace(
        DEFAULT_ADDRESS,
        "throw new Error('tidyrs-wasm: the WebAssembly is given to init, never fetched');",
      );
      return { code: replaced, map: null };
    },
  };
}
