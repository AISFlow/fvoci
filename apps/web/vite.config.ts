import path from 'node:path';

import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';
import { svelteTesting } from '@testing-library/svelte/vite';
import { defineConfig } from 'vitest/config';

import { checkChunkIsolation } from './tools/build/chunk-isolation.ts';
import { cspHashes } from './tools/build/inline-scripts.ts';
import { checkHashedNames, precompress } from './tools/build/output.ts';
import { pdfjsData } from './tools/build/pdfjs-data.ts';
import { rhwpWasm } from './tools/build/rhwp-wasm.ts';
import { studioVersion } from './tools/build/rhwp-studio.ts';
import { pptxRenderer } from './tools/build/pptx-renderer.ts';
import { tidyWasm } from './tools/build/tidy-wasm.ts';
import { thirdPartyNotices } from './tools/licenses/notices.ts';
import { workerPackages } from './tools/licenses/worker-packages.ts';
import { vitestWorkers } from './tools/test-cpus.ts';

/**
 * The server serves `index.html` for every page of the app and everything
 * else from `static/`. It also decides the path the app lives under, at run
 * time: it replaces this placeholder in `index.html` with that path (empty for
 * the root). So the build must not fix a base path: `index.html` refers to its
 * files through the placeholder, and scripts and style sheets refer to each
 * other relatively.
 */
const BASE_URL_PLACEHOLDER = '{{.BaseURL}}';

/**
 * The document the file viewer draws in (src/viewer-frame/), a page of its
 * own. It is built under `static/`, the one folder the server serves as
 * files, and is served as it is: it refers to its files relatively, as it
 * lies beside them.
 */
const VIEWER_FRAME = 'static/viewer-frame.html';

/**
 * The document the HWP editor runs in (src/editor-frame/), a page of its own
 * as the viewer's is. The editor is rhwp-studio, brought into the repository
 * as the package `@fvoci/rhwp-studio` and built from its source here: the
 * names below are what the frame's program loads of it, and what the editor's
 * source asks of a build of its own.
 */
const EDITOR_FRAME = 'static/editor-frame.html';
const FRAMES = [VIEWER_FRAME, EDITOR_FRAME];
const STUDIO = path.resolve(
  import.meta.dirname,
  'node_modules/@fvoci/rhwp-studio/upstream/rhwp-studio',
);
const EDITOR_SOURCE = path.resolve(import.meta.dirname, 'src/editor-frame');
const STUDIO_ALIASES = [
  { find: 'rhwp-studio:page', replacement: `${STUDIO}/index.html?raw` },
  { find: 'rhwp-studio:style', replacement: `${STUDIO}/src/style.css` },
  { find: 'rhwp-studio:theme-init', replacement: `${STUDIO}/public/theme-init.js` },
  { find: 'rhwp-studio:locale-init', replacement: `${STUDIO}/public/locale-init.js` },
  { find: 'rhwp-studio:main', replacement: `${STUDIO}/src/main.ts` },
  // The engine: `@rhwp/core` from npm, given its bytes and without the PDF import (rhwp.ts).
  { find: '@wasm/rhwp.js', replacement: `${EDITOR_SOURCE}/rhwp.ts` },
  // The editor's other renderer, CanvasKit, is left out (no-canvaskit.ts), and so are the
  // two plugins its build can do without: neither is in the repository.
  { find: '@/view/canvaskit-renderer', replacement: `${EDITOR_SOURCE}/no-canvaskit.ts` },
  { find: /^@\//, replacement: `${STUDIO}/src/` },
];
/** What the editor's source reads of its build: its version, and what is left out of it. */
const STUDIO_CONSTANTS = {
  __APP_VERSION__: JSON.stringify(studioVersion()),
  __RHWP_DISABLE_EXTERNAL_WEBFONTS__: 'true',
  __RHWP_HWPCTRL__: 'false',
  __RHWP_AI__: 'false',
};

/** Names of the output files: hexadecimal hashes, which the server recognises (see `build`). */
const OUTPUT_NAMES = {
  hashCharacters: 'hex',
  entryFileNames: 'static/[name]-[hash:16].js',
  chunkFileNames: 'static/[name]-[hash:16].js',
  assetFileNames: 'static/[name]-[hash:16][extname]',
} as const;

export default defineConfig(({ command }) => ({
  define: STUDIO_CONSTANTS,
  plugins: [
    tailwindcss(),
    svelte(),
    svelteTesting(),
    pdfjsData(),
    rhwpWasm(),
    tidyWasm(),
    pptxRenderer(),
    thirdPartyNotices(),
    checkChunkIsolation(),
    checkHashedNames(),
    precompress(),
    cspHashes(),
  ],
  resolve: {
    alias: [
      { find: '$lib', replacement: path.resolve(import.meta.dirname, 'src/lib') },
      // The diagram library's ELK layout engine is under a licence the project
      // does not allow, so it is left out of the build: this stub takes its
      // place (see the file). The notices step fails the build if the real
      // package is ever bundled.
      {
        find: /^elkjs(\/.*)?$/,
        replacement: path.resolve(import.meta.dirname, 'src/lib/editor/no-elk.ts'),
      },
      // The file viewer's PowerPoint renderer draws charts with echarts; the
      // viewer shows a box in their place, and this stub takes the library's
      // (see the file and tools/build/pptx-renderer.ts).
      {
        find: /^echarts(\/.*)?$/,
        replacement: path.resolve(import.meta.dirname, 'src/viewer-frame/no-echarts.ts'),
      },
      ...STUDIO_ALIASES,
    ],
  },
  experimental:
    command === 'build'
      ? {
          renderBuiltUrl(fileName, { hostId, hostType }) {
            if (hostType !== 'html') return { relative: true };
            if (FRAMES.includes(hostId)) {
              return `./${path.posix.relative(path.posix.dirname(hostId), fileName)}`;
            }
            return `${BASE_URL_PLACEHOLDER}/${fileName}`;
          },
        }
      : {},
  build: {
    outDir: 'dist',
    assetsDir: 'static',
    // Every asset is a file of its own. Vite would otherwise write a small
    // one (the smallest formula font) into the style sheet as a `data:`
    // address, which the page's content security policy does not allow.
    assetsInlineLimit: 0,
    // Raw data for tools/licenses: which packages ended up in the bundle.
    license: { fileName: '.vite/license.json' },
    rolldownOptions: {
      input: {
        index: path.resolve(import.meta.dirname, 'index.html'),
        'viewer-frame': path.resolve(import.meta.dirname, VIEWER_FRAME),
        'editor-frame': path.resolve(import.meta.dirname, EDITOR_FRAME),
      },
      // Hexadecimal, because that is what the server recognises as a
      // content hash. Sixteen digits: a hash of letters a-f only, which the
      // server would not recognise, has a chance of 1 in 6.6 million.
      output: {
        ...OUTPUT_NAMES,
        codeSplitting: {
          // Every group sets `includeDependenciesRecursively: false` (Rolldown defaults to
          // `true`): pulling transitive dependencies into a shared group would attach UI and
          // state code back onto `index.html`'s `<link rel="modulepreload">` list.
          groups: [
            {
              // Keep Svelte's client runtime and its legacy-mode flag (`bits-ui`) in one chunk
              // so no circular edge forms between the runtime and flag modules.
              name: 'svelte',
              test: /[\\/]node_modules[\\/]svelte[\\/]/,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Merge tiny zero-import leaf modules (<150 B minified) so their combined chunk
              // shrinks under gzip as well as brotli/zstd (`fvoci:precompress` checks all three).
              name: 'leaf-constants',
              test: /src[\\/](?:lib[\\/](?:state[\\/](?:file-versions|diary-types|course-types|presence)|editor[\\/]body-editor)|viewer-frame[\\/]yield-thread)\.ts$/,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Boot, error, and generic UI strings needed before sign-in or shell mount.
              name: 'i18n-boot',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:(?:app|error|problem|ui|shared|centerpanel)_|boardpage_newversion|people_deleted_user|shell_workspace_unnamed)/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Pre-authentication, account, invitation, password-reset, legal, and lock-gate strings.
              name: 'i18n-auth',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:account|auth|login|sign_in|register|reset|invite|verify|password|email|oidc|sso|own_space|terms|legal)_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Signed-in workspace shell, sidebar, search, notifications, people, and trash strings.
              name: 'i18n-shell',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:(?:shell|sidebar|deleteboarddialog|undoredohotkeys|workspace|favorites|search|notifications|people|trash|copy)_|(?:time|today_hub|today_reviews|learning_today)_title|(?:wiki|course|diary)_untitled)/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Organization administration, team, guest, and audit strings.
              name: 'i18n-org',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:org|audit|team|guest)_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // A file's versions (list, upload, compare, go back): shared by the viewer, the
              // editor and the document studio, all fetched when first opened, so kept out of
              // `i18n-docs`, which the board's own chunks import.
              name: 'i18n-file-versions',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/]file_versions?_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Course, wiki, diary, personal time, Today hub, and file viewer/editor strings.
              name: 'i18n-docs',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:course|unit|exam|learning|today|wiki|page|diary|entry|time|viewer|editor|hangul|file)_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // The public link's own strings (`SharePublicLink`), shared by the share dialog
              // and the trip page: kept out of the board's group, which the first board loads.
              name: 'i18n-public-link',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:share_public_|shareboard_(?:publishdescription|regenerate|confirmregeneratetoken)\d*\.)/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Trip strings, shared by the trip page, its map, and the page of a shared trip:
              // kept out of the board's group, which the first board loads.
              name: 'i18n-trip',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/]trip_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // The journal R&R studio's strings, shared by the studio and the module that
              // makes an R&R board: kept out of the board's group, which the first board loads.
              name: 'i18n-rnr',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/]rnr_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // The strings of intake forms, shared by a form's public page and the editor
              // of a board's forms: kept out of the board's group, which a pre-auth page
              // must not load.
              name: 'i18n-forms',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/](?:intake|boardform)_/i,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
            {
              // Remaining shared board, card, view-header, and property strings.
              name: 'i18n-board',
              test: /src[\\/]lib[\\/]i18n[\\/]paraglide[\\/]messages[\\/]/,
              minShareCount: 2,
              includeDependenciesRecursively: false,
            },
          ],
        },
      },
    },
  },
  // pdf.js's and rhwp's workers, which the viewer's frame starts from their
  // own text (src/viewer-frame/pdf-worker.ts, hwp-worker.ts): classic
  // scripts, as a `blob:` worker of an opaque origin cannot load modules.
  worker: {
    format: 'iife',
    // What each worker bundles, for the notices (their step does not see inside a worker).
    plugins: () => [rhwpWasm(), tidyWasm(), workerPackages()],
    rolldownOptions: { output: OUTPUT_NAMES },
  },
  test: {
    // FVOCI_TEST_CPUS, when it is set (tools/test-cpus.ts); read under Vitest only, so
    // that a wrong value stops no build.
    maxWorkers: process.env.VITEST ? vitestWorkers() : undefined,
    projects: [
      {
        extends: true,
        test: {
          name: 'logic',
          environment: 'node',
          include: [
            'tests/logic/**/*.test.ts',
            'tests/editor/**/*.test.ts',
            'tests/tokens/**/*.test.ts',
            'tests/tools/**/*.test.ts',
          ],
        },
      },
      {
        extends: true,
        test: {
          name: 'ui',
          environment: 'jsdom',
          include: ['tests/ui/**/*.test.ts', 'tests/state/**/*.test.ts'],
          setupFiles: ['tests/ui/setup.ts'],
        },
      },
    ],
  },
}));
