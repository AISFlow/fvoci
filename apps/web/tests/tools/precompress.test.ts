/**
 * The build's gate on stylesheets: every `.css` under `static/` has its
 * `.br`, `.zst` and `.gz`, or `pnpm run build` fails.
 */
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { afterAll, beforeAll, describe, expect, it } from 'vitest';

import { missingStylesheetEncodings, precompressDirectory } from '../../tools/build/output.ts';

const WEB_ROOT = path.resolve(import.meta.dirname, '../..');

describe('missingStylesheetEncodings', () => {
  const outDir = '/repo/apps/web/dist';
  const at = (name: string): string => `${outDir}/static/${name}`;

  it('names each stylesheet missing a form, and passes scripts, other files and the forms themselves', () => {
    const emitted = [
      at('index-0123456789abcdef.css'),
      at('properties-0123456789abcdef.css'),
      at('SharedTripPage-0123456789abcdef.css'),
      at('deeper/katex-0123456789abcdef.css'),
      at('tiny-leaf-0123456789abcdef.js'),
      at('favicon.svg'),
      at('index-0123456789abcdef.css.br'),
    ];
    const written = new Set([
      ...['.br', '.zst', '.gz'].map((extension) => at(`index-0123456789abcdef.css${extension}`)),
      at('properties-0123456789abcdef.css.br'),
      at('properties-0123456789abcdef.css.zst'),
      at('deeper/katex-0123456789abcdef.css.br'),
      at('deeper/katex-0123456789abcdef.css.gz'),
    ]);
    expect(missingStylesheetEncodings(outDir, emitted, written)).toEqual([
      'static/SharedTripPage-0123456789abcdef.css (missing .br, .zst, .gz)',
      'static/deeper/katex-0123456789abcdef.css (missing .zst)',
      'static/properties-0123456789abcdef.css (missing .gz)',
    ]);
  });

  it('is empty when every stylesheet has all three forms', () => {
    const sheet = at('index-0123456789abcdef.css');
    const written = new Set(['.br', '.zst', '.gz'].map((extension) => sheet + extension));
    expect(missingStylesheetEncodings(outDir, [sheet], written)).toEqual([]);
  });
});

describe('a lone scoped <style> of a component', () => {
  let root = '';
  let written: ReadonlySet<string> = new Set();

  beforeAll(async () => {
    const cache = path.join(WEB_ROOT, 'node_modules/.cache');
    mkdirSync(cache, { recursive: true });
    root = mkdtempSync(path.join(cache, 'build-stylesheets-'));
    mkdirSync(path.join(root, 'static'));
    // What Svelte wrote for one rule of SharedTripPage, and for RelationLinkItem's one query.
    writeFileSync(
      path.join(root, 'static/SharedTripPage-0123456789abcdef.css'),
      '.shared-trip.svelte-1n4v2rp{height:100%;min-height:0}\n',
    );
    writeFileSync(
      path.join(root, 'static/properties-0123456789abcdef.css'),
      '@media (pointer:fine) and (width>=48rem){.relation-field.svelte-1q2w3e4{font-size:var(--text-xs);line-height:var(--line-ui)}}\n',
    );
    writeFileSync(
      path.join(root, 'static/index-0123456789abcdef.css'),
      Array.from(
        { length: 40 },
        (_, at) => `.pl-${at}{padding-left:calc(var(--spacing) * ${at})}`,
      ).join(''),
    );
    written = new Set(await precompressDirectory(path.join(root, 'static')));
  });

  afterAll(() => {
    if (root !== '') rmSync(root, { recursive: true, force: true });
  });

  it('comes out of gzip no smaller and fails the build, while a real sheet passes', () => {
    const emitted = [
      'SharedTripPage-0123456789abcdef.css',
      'properties-0123456789abcdef.css',
      'index-0123456789abcdef.css',
    ].map((name) => path.join(root, 'static', name));
    const bare = missingStylesheetEncodings(root, emitted, written);
    expect(bare).toContain('static/properties-0123456789abcdef.css (missing .gz)');
    expect(bare.some((line) => line.startsWith('static/SharedTripPage-0123456789abcdef.css'))).toBe(
      true,
    );
    expect(bare.some((line) => line.startsWith('static/index-'))).toBe(false);
  });
});
