/**
 * The build's compressed files and the choice between them.
 */
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { brotliDecompressSync, constants, gunzipSync, zstdDecompressSync } from 'node:zlib';

import { afterAll, beforeAll, describe, expect, it } from 'vitest';

import {
  chunkStem,
  findChunkCycles,
  verifyChunkIsolation,
  type ChunkGraphNode,
} from '../../tools/build/chunk-isolation.ts';
import { acceptsEncoding, chooseEncoding, ENCODINGS } from '../../tools/build/encodings.ts';
import {
  compressedForms,
  MAX_ZSTD_WINDOW,
  missingAppChunkEncodings,
  outputSizes,
  precompressDirectory,
  ZSTD_LEVEL,
  zstdWindowSize,
} from '../../tools/build/output.ts';

const WEB_ROOT = path.resolve(import.meta.dirname, '../..');

/** Text that compresses: a style sheet's worth of rules that repeat. */
const sheet = Array.from(
  { length: 400 },
  (_, index) => `.rule-${index} { color: var(--tone-${index % 7}); margin: ${index % 5}px; }`,
).join('\n');

describe('the compressed forms of a build', () => {
  let root = '';
  let written: string[] = [];

  beforeAll(async () => {
    const cache = path.join(WEB_ROOT, 'node_modules/.cache');
    mkdirSync(cache, { recursive: true });
    root = mkdtempSync(path.join(cache, 'build-precompress-'));
    mkdirSync(path.join(root, 'deeper'));
    writeFileSync(path.join(root, 'sheet-0123456789abcdef.css'), sheet);
    writeFileSync(path.join(root, 'deeper/script-0123456789abcdef.js'), `// ${sheet}`);
    writeFileSync(path.join(root, 'tiny.txt'), 'a');
    writeFileSync(path.join(root, 'font-0123456789abcdef.woff2'), sheet);
    written = await precompressDirectory(root);
  });

  afterAll(() => {
    if (root !== '') rmSync(root, { recursive: true, force: true });
  });

  it('are three files next to each text file', () => {
    for (const file of ['sheet-0123456789abcdef.css', 'deeper/script-0123456789abcdef.js']) {
      for (const extension of ['.br', '.zst', '.gz']) {
        expect(existsSync(path.join(root, file + extension)), file + extension).toBe(true);
      }
    }
    expect(written).toHaveLength(6);
  });

  it('give back the file, byte for byte, when read with each decoder', () => {
    for (const file of ['sheet-0123456789abcdef.css', 'deeper/script-0123456789abcdef.js']) {
      const source = readFileSync(path.join(root, file));
      const read = (extension: string): Buffer => readFileSync(path.join(root, file + extension));
      expect(brotliDecompressSync(read('.br')).equals(source), `${file}.br`).toBe(true);
      expect(zstdDecompressSync(read('.zst')).equals(source), `${file}.zst`).toBe(true);
      expect(gunzipSync(read('.gz')).equals(source), `${file}.gz`).toBe(true);
      for (const extension of ['.br', '.zst', '.gz']) {
        expect(read(extension).length, file + extension).toBeLessThan(source.length);
      }
    }
  });

  it('are not written where they would not be smaller, nor for a format that is compressed already', () => {
    for (const extension of ['.br', '.zst', '.gz']) {
      expect(existsSync(path.join(root, `tiny.txt${extension}`))).toBe(false);
      expect(existsSync(path.join(root, `font-0123456789abcdef.woff2${extension}`))).toBe(false);
    }
  });

  it('are the same bytes when the build runs again', async () => {
    const before = written.map((file) => readFileSync(file));
    expect(await precompressDirectory(root)).toEqual(written);
    expect(written.map((file) => readFileSync(file))).toEqual(before);
  });

  it('are listed with their sizes, each file once', async () => {
    const sizes = await outputSizes(root);
    expect(sizes.map(({ file }) => file)).toEqual([
      'deeper/script-0123456789abcdef.js',
      'font-0123456789abcdef.woff2',
      'sheet-0123456789abcdef.css',
      'tiny.txt',
    ]);
    const css = sizes.find(({ file }) => file.endsWith('.css'));
    expect(css?.bytes).toBe(Buffer.byteLength(sheet));
    expect(Object.keys(css?.compressed ?? {}).sort()).toEqual(['br', 'gzip', 'zstd']);
    expect(sizes.find(({ file }) => file === 'tiny.txt')?.compressed).toEqual({});
  });
});

describe('a zstd frame of the build', () => {
  it('says how long its content is and asks for no more memory than that', async () => {
    const source = Buffer.from(sheet);
    const { '.zst': frame } = await compressedForms(source);
    // Bit 5 of the descriptor: the content is one segment, as long as the header says.
    expect(frame.readUInt8(4) & 0x20).toBe(0x20);
    expect(zstdWindowSize(frame)).toBe(source.length);
    expect(zstdWindowSize(frame)).toBeLessThanOrEqual(MAX_ZSTD_WINDOW);
  });

  it('is written at the highest level that is not an "ultra" one', () => {
    expect(ZSTD_LEVEL).toBe(19);
    expect(constants.ZSTD_c_compressionLevel).toBeTypeOf('number');
  });

  it('has its window read from the header, with and without a window descriptor', () => {
    const magic = [0x28, 0xb5, 0x2f, 0xfd];
    // One segment, content size in one byte: 200 bytes.
    expect(zstdWindowSize(Uint8Array.from([...magic, 0x20, 200]))).toBe(200);
    // One segment, content size in two bytes, stored less 256: 1000 bytes.
    expect(zstdWindowSize(Uint8Array.from([...magic, 0x60, 0xe8, 0x02]))).toBe(1000);
    // A window descriptor: exponent 13 (8 MB), mantissa 0.
    expect(zstdWindowSize(Uint8Array.from([...magic, 0x00, 13 << 3]))).toBe(MAX_ZSTD_WINDOW);
    // Exponent 13, mantissa 1: an eighth more than 8 MB.
    expect(zstdWindowSize(Uint8Array.from([...magic, 0x00, (13 << 3) | 1]))).toBe(
      MAX_ZSTD_WINDOW * 1.125,
    );
    expect(() => zstdWindowSize(Uint8Array.from([0x1f, 0x8b, 8, 0, 0, 0]))).toThrow(/not a zstd/);
  });
});

describe('the encoding a client is sent', () => {
  const all = (): boolean => true;

  it('is one the header accepts', () => {
    expect(acceptsEncoding('gzip, deflate, br, zstd', 'zstd')).toBe(true);
    expect(acceptsEncoding('gzip, deflate', 'zstd')).toBe(false);
    expect(acceptsEncoding(undefined, 'gzip')).toBe(false);
    expect(acceptsEncoding('', 'gzip')).toBe(false);
    expect(acceptsEncoding('GZIP', 'gzip')).toBe(true);
    expect(acceptsEncoding(['gzip', 'zstd'], 'zstd')).toBe(true);
    // `br` is not a part of another name.
    expect(acceptsEncoding('brotli-x, x-br', 'br')).toBe(false);
  });

  it('is not one the header refuses with a weight of zero', () => {
    expect(acceptsEncoding('zstd;q=0, gzip', 'zstd')).toBe(false);
    expect(acceptsEncoding('zstd; q=0.0, gzip', 'zstd')).toBe(false);
    expect(acceptsEncoding('zstd;q=0.5', 'zstd')).toBe(true);
    expect(acceptsEncoding('*', 'zstd')).toBe(true);
    expect(acceptsEncoding('*;q=0', 'zstd')).toBe(false);
    expect(acceptsEncoding('*, zstd;q=0', 'zstd')).toBe(false);
    expect(acceptsEncoding('*;q=0, zstd', 'zstd')).toBe(true);
  });

  it('is zstd for a client that accepts zstd and not brotli', () => {
    expect(chooseEncoding('gzip, zstd', all)).toEqual({ name: 'zstd', extension: '.zst' });
    expect(chooseEncoding('zstd', all)?.extension).toBe('.zst');
  });

  it('is brotli before zstd, and zstd before gzip, when the client accepts several', () => {
    expect(ENCODINGS.map((encoding) => encoding.name)).toEqual(['br', 'zstd', 'gzip']);
    expect(chooseEncoding('gzip, deflate, br, zstd', all)?.name).toBe('br');
    expect(chooseEncoding('gzip, deflate, br;q=0, zstd', all)?.name).toBe('zstd');
    expect(chooseEncoding('gzip, deflate', all)?.name).toBe('gzip');
  });

  it('is only one the build wrote a file for', () => {
    const only =
      (...extensions: string[]) =>
      (extension: string): boolean =>
        extensions.includes(extension);
    expect(chooseEncoding('gzip, br, zstd', only('.zst', '.gz'))?.name).toBe('zstd');
    expect(chooseEncoding('gzip, br, zstd', only('.gz'))?.name).toBe('gzip');
    expect(chooseEncoding('gzip, br, zstd', only())).toBeUndefined();
    expect(chooseEncoding('identity', all)).toBeUndefined();
    expect(chooseEncoding(undefined, all)).toBeUndefined();
  });
});

describe('missingAppChunkEncodings', () => {
  const outDir = '/repo/apps/web/dist';
  const srcDir = '/repo/apps/web/src';

  it('flags a src/ JS chunk missing .gz while ignoring vendor, pruned CSS, virtual, and query-shim chunks', () => {
    const emitted = new Set([
      `${outDir}/static/App-0123456789abcdef.js`,
      `${outDir}/static/tiny-leaf-0123456789abcdef.js`,
      `${outDir}/static/vendor-stub-0123456789abcdef.js`,
      `${outDir}/static/virtual-helper-0123456789abcdef.js`,
      `${outDir}/static/diff-worker-0123456789abcdef.js`,
    ]);
    const written = new Set([
      `${outDir}/static/App-0123456789abcdef.js.br`,
      `${outDir}/static/App-0123456789abcdef.js.zst`,
      `${outDir}/static/App-0123456789abcdef.js.gz`,
      `${outDir}/static/tiny-leaf-0123456789abcdef.js.br`,
      `${outDir}/static/tiny-leaf-0123456789abcdef.js.zst`,
      `${outDir}/static/vendor-stub-0123456789abcdef.js.br`,
      `${outDir}/static/virtual-helper-0123456789abcdef.js.br`,
      `${outDir}/static/diff-worker-0123456789abcdef.js.br`,
    ]);
    const chunks = [
      {
        fileName: 'static/App-0123456789abcdef.js',
        moduleIds: [`${srcDir}/app/App.svelte`],
      },
      {
        fileName: 'static/tiny-leaf-0123456789abcdef.js',
        moduleIds: [`${srcDir}/lib/state/course-types.ts`],
      },
      {
        fileName: 'static/katex-0123456789abcdef.js',
        moduleIds: [`${srcDir}/styles/katex.css`],
      },
      {
        fileName: 'static/vendor-stub-0123456789abcdef.js',
        moduleIds: ['/repo/node_modules/mermaid/dist/diagram.js'],
      },
      {
        // `\0` virtual module with no `?` query suffix.
        fileName: 'static/virtual-helper-0123456789abcdef.js',
        moduleIds: [`\0${srcDir}/lib/virtual-helper.ts`],
      },
      {
        // `?worker_file` query shim with no leading `\0`.
        fileName: 'static/diff-worker-0123456789abcdef.js',
        moduleIds: [`${srcDir}/lib/editor/diff-worker.ts?worker_file&type=module`],
      },
    ];
    expect(missingAppChunkEncodings(chunks, srcDir, outDir, emitted, written)).toEqual([
      'static/tiny-leaf-0123456789abcdef.js (missing .gz)',
    ]);
  });

  it('normalizes Windows backslashes in srcDirectory and moduleIds', () => {
    const winSrc = 'C:\\repo\\apps\\web\\src';
    const emitted = new Set([
      `${outDir}/static/backslash-id-0123456789abcdef.js`,
      `${outDir}/static/posix-id-0123456789abcdef.js`,
    ]);
    const written = new Set([
      `${outDir}/static/backslash-id-0123456789abcdef.js.br`,
      `${outDir}/static/backslash-id-0123456789abcdef.js.zst`,
      `${outDir}/static/posix-id-0123456789abcdef.js.br`,
      `${outDir}/static/posix-id-0123456789abcdef.js.zst`,
    ]);
    const chunks = [
      {
        fileName: 'static/backslash-id-0123456789abcdef.js',
        moduleIds: ['C:\\repo\\apps\\web\\src\\lib\\state\\course-types.ts'],
      },
      {
        fileName: 'static/posix-id-0123456789abcdef.js',
        moduleIds: ['C:/repo/apps/web/src/lib/state/file-versions.ts'],
      },
    ];
    expect(missingAppChunkEncodings(chunks, winSrc, outDir, emitted, written)).toEqual([
      'static/backslash-id-0123456789abcdef.js (missing .gz)',
      'static/posix-id-0123456789abcdef.js (missing .gz)',
    ]);
    expect(missingAppChunkEncodings(chunks, `${winSrc}\\`, outDir, emitted, written)).toEqual([
      'static/backslash-id-0123456789abcdef.js (missing .gz)',
      'static/posix-id-0123456789abcdef.js (missing .gz)',
    ]);
  });
});

describe('bundle codeSplitting and lazy-chunk isolation invariants', () => {
  it('pins the exact ordered codeSplitting groups with includeDependenciesRecursively: false and minShareCount >= 2', async () => {
    const { default: configFactory } = await import('../../vite.config.ts');
    const resolved =
      typeof configFactory === 'function'
        ? configFactory({ command: 'build', mode: 'production' })
        : configFactory;
    const output = resolved.build?.rolldownOptions?.output;
    const singleOutput = Array.isArray(output) ? output[0] : output;
    const splitting = singleOutput?.codeSplitting;
    const groups = typeof splitting === 'object' ? (splitting.groups ?? []) : [];
    expect(groups.map((group) => group.name)).toEqual([
      'svelte',
      'leaf-constants',
      'i18n-boot',
      'i18n-auth',
      'i18n-shell',
      'i18n-org',
      'i18n-docs',
      'i18n-board',
    ]);
    for (const group of groups) {
      const groupLabel = typeof group.name === 'string' ? group.name : 'dynamic-group';
      expect(group.includeDependenciesRecursively, groupLabel).toBe(false);
      expect(group.minShareCount ?? 0, groupLabel).toBeGreaterThanOrEqual(2);
    }
  });

  it('keeps heavy shell, header, search, notification, and org subtrees behind LazyChunk or dynamic import()', () => {
    const checkLazy = (relFile: string, forbiddenStatic: readonly string[]): void => {
      const source = readFileSync(path.join(WEB_ROOT, relFile), 'utf8');
      for (const spec of forbiddenStatic) {
        expect(source, `${relFile} must not statically import ${spec}`).not.toMatch(
          new RegExp(`^\\s*import\\s+[^;]*from\\s+['"]${spec.replaceAll('.', '\\.')}['"]`, 'm'),
        );
      }
      expect(source, `${relFile} must use dynamic import() or LazyDialog/LazyView`).toMatch(
        /\bimport\s*\(|\bLazy(?:Dialog|View|Surface|Chunk)\b/,
      );
    };

    checkLazy('src/app/App.svelte', ['./OrgHost.svelte', './WorkspaceShellHost.svelte']);
    checkLazy('src/app/WorkspaceShellHost.svelte', ['./PasswordNoticeHost.svelte']);
    checkLazy('src/app/TopBarTools.svelte', ['./TimeHost.svelte']);
    checkLazy('src/lib/features/view-header/ViewHeader.svelte', [
      './PropertiesPanel.svelte',
      './FilterEditor.svelte',
      './SortEditor.svelte',
      './view-csv.ts',
      './view-ics.ts',
    ]);
    checkLazy('src/lib/features/view-header/view-export.ts', ['./view-csv.ts', './view-ics.ts']);
    checkLazy('src/lib/features/search/SearchDialog.svelte', ['./SearchDialogBody.svelte']);
    checkLazy('src/lib/features/notifications/NotificationBell.svelte', [
      './NotificationBellPanel.svelte',
    ]);
    checkLazy('src/lib/features/shell/WorkspaceSwitcher.svelte', [
      './NewOrganizationDialog.svelte',
    ]);
    expect(
      readFileSync(path.join(WEB_ROOT, 'src/lib/features/shell/dialog-chunks.ts'), 'utf8'),
    ).toContain("import('./NewOrganizationDialog.svelte')");
  });

  it('detects Tarjan SCC cycles, unexpected index.html preloads, pre-auth leaks, and lazy-module leaks', () => {
    expect(chunkStem('static/chunk-reload.svelte-481f36c3a2b16276.js')).toBe('chunk-reload.svelte');

    const cleanGraph: ChunkGraphNode[] = [
      {
        fileName: 'static/index-0000000000000001.js',
        imports: ['static/svelte-0000000000000002.js'],
        moduleIds: ['/repo/apps/web/src/app/main.ts'],
      },
      {
        fileName: 'static/svelte-0000000000000002.js',
        imports: [],
        moduleIds: ['/repo/node_modules/svelte/src/index-client.js'],
      },
      {
        fileName: 'static/App-0000000000000003.js',
        imports: ['static/i18n-auth-0000000000000004.js'],
        moduleIds: ['/repo/apps/web/src/app/App.svelte'],
      },
      {
        fileName: 'static/SignInPage-0000000000000008.js',
        imports: ['static/i18n-auth-0000000000000004.js'],
        moduleIds: ['/repo/apps/web/src/app/SignInPage.svelte'],
      },
      {
        fileName: 'static/InvitePage-0000000000000009.js',
        imports: ['static/i18n-auth-0000000000000004.js'],
        moduleIds: ['/repo/apps/web/src/app/InvitePage.svelte'],
      },
      {
        fileName: 'static/AccountLeaving-000000000000000a.js',
        imports: ['static/i18n-auth-0000000000000004.js'],
        moduleIds: ['/repo/apps/web/src/app/AccountLeaving.svelte'],
      },
      {
        fileName: 'static/i18n-auth-0000000000000004.js',
        imports: [],
        moduleIds: ['/repo/apps/web/src/lib/i18n/paraglide/messages/login_title.js'],
      },
      {
        fileName: 'static/WorkspaceShellHost-0000000000000005.js',
        imports: ['static/i18n-shell-0000000000000006.js'],
        moduleIds: ['/repo/apps/web/src/app/WorkspaceShellHost.svelte'],
      },
      {
        fileName: 'static/i18n-shell-0000000000000006.js',
        imports: [],
        moduleIds: ['/repo/apps/web/src/lib/i18n/paraglide/messages/shell_search.js'],
      },
      {
        fileName: 'static/BoardPage-0000000000000007.js',
        imports: [],
        moduleIds: ['/repo/apps/web/src/app/BoardPage.svelte'],
      },
    ];
    const validHtml =
      '<link rel="modulepreload" crossorigin href="{{.BaseURL}}/static/svelte-0000000000000002.js">';
    expect(verifyChunkIsolation(cleanGraph, validHtml)).toEqual([]);

    // (a) Tarjan SCC cycle & self-loop
    expect(
      findChunkCycles([
        {
          fileName: 'static/a-1111111111111111.js',
          imports: ['static/b-2222222222222222.js'],
          moduleIds: [],
        },
        {
          fileName: 'static/b-2222222222222222.js',
          imports: ['static/a-1111111111111111.js'],
          moduleIds: [],
        },
      ]),
    ).toHaveLength(1);
    expect(
      findChunkCycles([
        {
          fileName: 'static/self-1111111111111111.js',
          imports: ['static/self-1111111111111111.js'],
          moduleIds: [],
        },
      ]),
    ).toHaveLength(1);

    // (b) Unexpected preload in index.html
    const badPreloadHtml =
      '<link rel="modulepreload" href="{{.BaseURL}}/static/WorkspaceShellHost-0000000000000005.js">';
    expect(verifyChunkIsolation(cleanGraph, badPreloadHtml)[0]).toContain(
      'unexpected modulepreload',
    );

    // (c) Pre-auth static closure (`index` or `App`) reaching i18n-shell or WorkspaceShellHost
    const indexLeak = cleanGraph.map((node) =>
      node.fileName.startsWith('static/index-')
        ? { ...node, imports: [...node.imports, 'static/i18n-shell-0000000000000006.js'] }
        : node,
    );
    expect(verifyChunkIsolation(indexLeak)[0]).toContain('pre-auth chunk "index"');

    const preAuthLeak = cleanGraph.map((node) =>
      node.fileName.startsWith('static/App-')
        ? { ...node, imports: [...node.imports, 'static/i18n-shell-0000000000000006.js'] }
        : node,
    );
    expect(verifyChunkIsolation(preAuthLeak)[0]).toContain('pre-auth chunk "App"');

    // (e) Missing required pre-auth or host stems fail closed
    expect(
      verifyChunkIsolation(
        cleanGraph.filter((node) => !node.fileName.startsWith('static/SignInPage-')),
      )[0],
    ).toContain('missing expected pre-auth chunk stem "SignInPage"');
    expect(
      verifyChunkIsolation(
        cleanGraph.filter((node) => !node.fileName.startsWith('static/BoardPage-')),
      )[0],
    ).toContain('missing expected host chunk stem "BoardPage"');

    // (d) Lazy-split module leaking into BoardPage static closure
    const lazyLeak = cleanGraph.map((node) =>
      node.fileName.startsWith('static/BoardPage-')
        ? {
            ...node,
            moduleIds: [
              ...node.moduleIds,
              '/repo/apps/web/src/lib/features/view-header/FilterEditor.svelte',
            ],
          }
        : node,
    );
    expect(verifyChunkIsolation(lazyLeak)[0]).toContain('FilterEditor.svelte');
  });
});
