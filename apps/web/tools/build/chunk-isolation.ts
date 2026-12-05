/**
 * Build-time chunk isolation and cycle gate (`fvoci:check-chunk-isolation`).
 *
 * Fails `vite build` if:
 *   (a) any static import cycle exists among emitted JS chunks (Tarjan SCC),
 *   (b) `index.html` `<link rel="modulepreload">` entries exceed `EXPECTED_BOOT_PRELOADS`,
 *   (c) pre-authentication entries (`App`, `SignInPage`, `InvitePage`, `AccountLeaving`, and
 *       the pages a mailed link or the sign-in form opens: `ResetPasswordApp`,
 *       `VerifyEmailApp`, `RevertEmailApp`, `ConfirmEmailApp`, and an intake form's
 *       `FormEntry`) statically reach
 *       `WorkspaceShellHost`, `BoardPage`, or `i18n-{shell,board,org,docs,file-versions}`, or
 *   (d) lazy-split UI modules leak back into `WorkspaceShellHost` or `BoardPage`'s
 *       static import closures, or
 *   (e) a lazy feature's folder (`LAZY_FEATURES`) has a module in the boot's, a
 *       pre-auth entry's or `WorkspaceShellHost`'s closure, or one other than
 *       what opens it in `BoardPage`'s, `WikiPage`'s or `FileViewer`'s.
 */
import { readFile } from 'node:fs/promises';
import path from 'node:path';

import type { Plugin } from 'vite';

export interface ChunkGraphNode {
  /** Output path relative to `outDir`, e.g. `static/App-0123456789abcdef.js`. */
  fileName: string;
  /** Direct static chunk imports (`OutputChunk.imports`). */
  imports: readonly string[];
  /** Bundled source/node_modules module IDs (`OutputChunk.moduleIds`). */
  moduleIds: readonly string[];
}

/** Exact set of chunk stems allowed in `index.html` `<link rel="modulepreload">`. */
export const EXPECTED_BOOT_PRELOADS: ReadonlySet<string> = new Set([
  'preload-helper',
  'clsx',
  'svelte',
  'urls',
  'chunk-reload.svelte',
  'display',
  'code-lines',
  'language',
  'runtime',
  'fragment-token',
  // What the device keeps (lib/device-storage.ts), shared by display, code-lines and fragment-token.
  'device-storage',
  'back.svelte',
  'dates',
  'wire',
]);

/** Boot entry and pre-authentication chunk stems that must stay isolated from the workspace shell. */
export const PREAUTH_ENTRIES = [
  'index',
  'App',
  'SignInPage',
  'InvitePage',
  'AccountLeaving',
  'ResetPasswordApp',
  'VerifyEmailApp',
  'RevertEmailApp',
  'ConfirmEmailApp',
  'FormEntry',
] as const;

/** Chunk stems forbidden inside any pre-authentication entry's static import closure. */
export const FORBIDDEN_IN_PREAUTH: ReadonlySet<string> = new Set([
  'WorkspaceShellHost',
  'BoardPage',
  'OperatorAdminHost',
  'i18n-shell',
  'i18n-board',
  'i18n-org',
  'i18n-docs',
  'i18n-file-versions',
  'i18n-rnr',
]);

/** Source module suffixes forbidden inside any pre-authentication entry's static import closure. */
const FORBIDDEN_PREAUTH_MODULES = [
  'src/app/WorkspaceShellHost.svelte',
  'src/app/BoardPage.svelte',
  'src/app/OperatorAdminHost.svelte',
  'src/lib/features/operator-admin/OperatorAdminPage.svelte',
  'src/lib/features/operator-admin/operator-export.ts',
  'src/lib/state/operator-admin.svelte.ts',
  'src/lib/api/operator.ts',
  'src/lib/state/memory/organizations.ts',
  'src/lib/state/memory/operator.ts',
  'src/lib/state/memory/operator-mail.ts',
  'src/lib/state/memory/operator-shared.ts',
  'src/lib/state/operator-mail.svelte.ts',
  'src/lib/features/operator-admin/MailSuppressionsTab.svelte',
  'src/lib/components/file-viewer/FileVersionDiffDialog.svelte',
  'src/lib/features/wiki/ImportDocumentDialog.svelte',
  'src/lib/features/board-import/ImportSpreadsheetDialog.svelte',
  'src/lib/features/board-import/spreadsheet-mapping.ts',
] as const;

/** Lazy-split module suffixes forbidden inside `WorkspaceShellHost`, `BoardPage`, `WikiPage`, and `FileViewer` static closures. */
export const LAZY_SPLIT_MODULES = [
  'src/lib/features/search/SearchDialogBody.svelte',
  'src/lib/features/notifications/NotificationBellPanel.svelte',
  'src/lib/features/view-header/FilterEditor.svelte',
  'src/lib/features/view-header/SortEditor.svelte',
  'src/lib/features/view-header/PropertiesPanel.svelte',
  'src/lib/features/view-header/view-csv.ts',
  'src/lib/features/view-header/view-ics.ts',
  'src/lib/features/shell/NewOrganizationDialog.svelte',
  'src/lib/features/shell/ShortcutsDialogBody.svelte',
  'src/lib/components/file-viewer/FileVersionDiffDialog.svelte',
  'src/lib/features/wiki/ImportDocumentDialog.svelte',
  'src/lib/features/board-import/ImportSpreadsheetDialog.svelte',
  'src/lib/features/board-import/spreadsheet-mapping.ts',
  'src/app/TimeHost.svelte',
  'src/app/PasswordNoticeHost.svelte',
  'src/app/OperatorAdminHost.svelte',
  'src/lib/features/operator-admin/OperatorAdminPage.svelte',
  'src/lib/features/operator-admin/operator-export.ts',
  'src/lib/state/operator-admin.svelte.ts',
  'src/lib/api/operator.ts',
  'src/lib/state/memory/organizations.ts',
  'src/lib/state/memory/operator.ts',
  'src/lib/state/memory/operator-mail.ts',
  'src/lib/state/memory/operator-shared.ts',
  'src/lib/state/operator-mail.svelte.ts',
  'src/lib/features/operator-admin/MailSuppressionsTab.svelte',
  'src/lib/features/academic/AcademicStudio.svelte',
  'src/lib/features/academic/stats/ols.ts',
  'src/lib/features/academic/export/docx.ts',
  'src/lib/features/academic/export/hwpx.ts',
  'src/lib/features/academic/cite/format.ts',
  'src/app/TripPage.svelte',
  'src/lib/features/forms/BoardFormsSection.svelte',
  'src/lib/features/forms/FormEditorSheet.svelte',
  'src/app/SharedTripPage.svelte',
  'src/lib/features/trip/TripScreen.svelte',
  'src/lib/features/trip/TripRouteMap.svelte',
  'src/lib/state/trip.svelte.ts',
  'src/lib/state/trip-create.ts',
  'src/lib/api/trips.ts',
  'src/lib/api/shared-trip.ts',
  'src/lib/state/memory/trips.ts',
  'src/lib/features/academic-rnr/AcademicRnrStudio.svelte',
  'src/lib/features/academic-rnr/studio.svelte.ts',
  'src/lib/features/academic-rnr/coverage.ts',
  'src/lib/features/academic-rnr/parse/decision-letter.ts',
  'src/lib/features/academic-rnr/parse/package-text.ts',
  'src/lib/features/academic-rnr/export/latex.ts',
  'src/lib/features/academic-rnr/export/docx.ts',
  'src/lib/features/academic-rnr/export/hwpx.ts',
  'src/lib/features/academic-rnr/export/markdown.ts',
  'src/lib/state/rnr-board.ts',
  'src/app/DocumentStudioPage.svelte',
  'src/lib/features/document-studio/DocumentStudio.svelte',
  'src/lib/features/document-studio/studio-package.ts',
] as const;

/** Strips `static/` and `-[hash].js` from an emitted chunk path (`static/App-0123456789abcdef.js` -> `App`). */
export function chunkStem(fileName: string): string {
  const base = path.posix.basename(fileName.replaceAll('\\', '/'));
  return base.replace(/-[0-9a-fA-F]{8,}\.js$/, '').replace(/\.js$/, '');
}

/**
 * Finds every strongly connected component in the static chunk import graph
 * that forms a cycle (`scc.length > 1` or a self-import), via Tarjan's SCC.
 */
export function findChunkCycles(chunks: readonly ChunkGraphNode[]): string[][] {
  const byFile = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
  const indexByFile = new Map<string, number>();
  const lowlink = new Map<string, number>();
  const onStack = new Set<string>();
  const stack: string[] = [];
  const cycles: string[][] = [];
  let index = 0;

  const strongConnect = (file: string): void => {
    indexByFile.set(file, index);
    lowlink.set(file, index);
    index += 1;
    stack.push(file);
    onStack.add(file);

    const node = byFile.get(file);
    for (const target of node?.imports ?? []) {
      if (!byFile.has(target)) continue;
      if (!indexByFile.has(target)) {
        strongConnect(target);
        lowlink.set(file, Math.min(lowlink.get(file) ?? 0, lowlink.get(target) ?? 0));
      } else if (onStack.has(target)) {
        lowlink.set(file, Math.min(lowlink.get(file) ?? 0, indexByFile.get(target) ?? 0));
      }
    }

    if (lowlink.get(file) === indexByFile.get(file)) {
      const scc: string[] = [];
      let member: string | undefined;
      do {
        member = stack.pop();
        if (member !== undefined) {
          onStack.delete(member);
          scc.push(member);
        }
      } while (member !== undefined && member !== file);

      if (scc.length > 1 || (scc.length === 1 && node?.imports.includes(file))) {
        cycles.push(scc.reverse());
      }
    }
  };

  for (const chunk of chunks) {
    if (!indexByFile.has(chunk.fileName)) strongConnect(chunk.fileName);
  }
  return cycles;
}

function staticClosure(
  roots: readonly ChunkGraphNode[],
  byFile: ReadonlyMap<string, ChunkGraphNode>,
): ChunkGraphNode[] {
  const seen = new Set<string>();
  const queue = roots.map((root) => root.fileName);
  const visited: ChunkGraphNode[] = [];
  while (queue.length > 0) {
    const file = queue.shift();
    if (!file || seen.has(file)) continue;
    const node = byFile.get(file);
    if (!node) continue;
    seen.add(file);
    visited.push(node);
    for (const dep of node.imports) queue.push(dep);
  }
  return visited;
}

/** Extracts `<link rel="modulepreload" ... href="...">` paths from `index.html`. */
export function parseModulePreloads(indexHtml: string): string[] {
  const hrefs: string[] = [];
  for (const tag of indexHtml.matchAll(/<link\b[^>]*>/gi)) {
    const text = tag[0];
    if (!/\brel=["']modulepreload["']/i.test(text)) continue;
    const href = /\bhref=["']([^"']+)["']/i.exec(text)?.[1];
    if (href) hrefs.push(href);
  }
  return hrefs;
}

/**
 * Features fetched only when they are opened (a body's `/`, a board's
 * insights), kept out by folder: no module of one is in the static closure
 * of the boot or a pre-auth entry (`PREAUTH_ENTRIES`) or of
 * `WorkspaceShellHost`; the pages that open one (`BoardPage`, `WikiPage`,
 * `FileViewer`) hold only the modules that open it (`opens`, a host and its
 * opener), never the feature itself. The board's insights have no opener of
 * their own: `BoardPage` imports their dialog on demand.
 */
export const LAZY_FEATURES: readonly { directory: string; opens: readonly string[] }[] = [
  {
    directory: 'src/lib/features/filing-compare/',
    opens: ['FilingCompareHost.svelte', 'opener.svelte.ts'],
  },
  { directory: 'src/lib/features/board-insights/', opens: [] },
];

/** The chunk stems whose closures hold no module of a lazy feature. */
const WITHOUT_LAZY_FEATURES = [...PREAUTH_ENTRIES, 'WorkspaceShellHost'] as const;
/** The chunk stems whose closures hold only what opens a lazy feature. */
const OPENING_LAZY_FEATURES = ['BoardPage', 'WikiPage', 'FileViewer'] as const;

/** Where a lazy feature's modules are in a closure they must stay out of (`LAZY_FEATURES`). */
export function lazyFeatureLeaks(chunks: readonly ChunkGraphNode[]): string[] {
  const problems: string[] = [];
  const byFile = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
  const stems = [...WITHOUT_LAZY_FEATURES, ...OPENING_LAZY_FEATURES];
  for (const stem of stems) {
    const roots = chunks.filter((chunk) => chunkStem(chunk.fileName) === stem);
    const opening = (OPENING_LAZY_FEATURES as readonly string[]).includes(stem);
    for (const reached of staticClosure(roots, byFile)) {
      for (const rawId of reached.moduleIds) {
        const norm = rawId.replaceAll('\\', '/').split('?')[0] ?? '';
        for (const { directory, opens } of LAZY_FEATURES) {
          const at = norm.indexOf(directory);
          if (at < 0) continue;
          const inside = norm.slice(at + directory.length);
          if (opening && opens.includes(inside)) continue;
          problems.push(
            `"${stem}" static closure leaks lazy feature module "${directory}${inside}" via "${reached.fileName}"`,
          );
        }
      }
    }
  }
  return problems;
}

/** Verifies chunk cycles, `index.html` preloads, pre-auth closures, and lazy-split boundaries. */
export function verifyChunkIsolation(
  chunks: readonly ChunkGraphNode[],
  indexHtml?: string,
): string[] {
  const problems: string[] = [];
  const byFile = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
  const byStem = new Map<string, ChunkGraphNode[]>();
  for (const chunk of chunks) {
    const stem = chunkStem(chunk.fileName);
    const list = byStem.get(stem) ?? [];
    list.push(chunk);
    byStem.set(stem, list);
  }

  for (const scc of findChunkCycles(chunks)) {
    problems.push(`static chunk import cycle: ${scc.join(' <-> ')}`);
  }

  if (indexHtml !== undefined) {
    for (const href of parseModulePreloads(indexHtml)) {
      const stem = chunkStem(href);
      if (!EXPECTED_BOOT_PRELOADS.has(stem)) {
        problems.push(`unexpected modulepreload in index.html: ${href} (stem "${stem}")`);
      }
    }
  }

  for (const entryStem of PREAUTH_ENTRIES) {
    const roots = byStem.get(entryStem) ?? [];
    if (roots.length === 0) {
      problems.push(`missing expected pre-auth chunk stem "${entryStem}"`);
      continue;
    }
    for (const reached of staticClosure(roots, byFile)) {
      const stem = chunkStem(reached.fileName);
      if (FORBIDDEN_IN_PREAUTH.has(stem)) {
        problems.push(
          `pre-auth chunk "${entryStem}" statically imports forbidden chunk "${reached.fileName}"`,
        );
      }
      for (const rawId of reached.moduleIds) {
        const norm = rawId.replaceAll('\\', '/').split('?')[0] ?? '';
        if (FORBIDDEN_PREAUTH_MODULES.some((suffix) => norm.endsWith(suffix))) {
          problems.push(
            `pre-auth chunk "${entryStem}" statically bundles "${norm}" via "${reached.fileName}"`,
          );
        }
      }
    }
  }

  problems.push(...lazyFeatureLeaks(chunks));

  for (const hostStem of ['WorkspaceShellHost', 'BoardPage', 'WikiPage', 'FileViewer'] as const) {
    const roots = byStem.get(hostStem) ?? [];
    if (roots.length === 0) {
      problems.push(`missing expected host chunk stem "${hostStem}"`);
      continue;
    }
    for (const reached of staticClosure(roots, byFile)) {
      for (const rawId of reached.moduleIds) {
        const norm = rawId.replaceAll('\\', '/').split('?')[0] ?? '';
        for (const lazySuffix of LAZY_SPLIT_MODULES) {
          if (norm.endsWith(lazySuffix)) {
            problems.push(
              `"${hostStem}" static closure leaks lazy module "${lazySuffix}" via "${reached.fileName}"`,
            );
          }
        }
      }
    }
  }

  return problems;
}

/** Vite build plugin enforcing Tarjan SCC cycle-freeness, boot preload bounds, and lazy-chunk isolation. */
export function checkChunkIsolation(): Plugin {
  const chunks: ChunkGraphNode[] = [];
  return {
    name: 'fvoci:check-chunk-isolation',
    apply: 'build',
    generateBundle(_options, bundle) {
      chunks.length = 0;
      for (const item of Object.values(bundle)) {
        if (item.type === 'chunk') {
          chunks.push({
            fileName: item.fileName,
            imports: item.imports,
            moduleIds: item.moduleIds,
          });
        }
      }
      const problems = verifyChunkIsolation(chunks);
      if (problems.length > 0) {
        chunks.length = 0;
        this.error(`chunk isolation check failed:\n  ${problems.join('\n  ')}`);
      }
    },
    async closeBundle(error?: Error) {
      if (error || chunks.length === 0) return;
      const { root, build } = this.environment.config;
      const htmlPath = path.join(path.resolve(root, build.outDir), 'index.html');
      let indexHtml: string;
      try {
        indexHtml = await readFile(htmlPath, 'utf8');
      } catch (readError) {
        const message = readError instanceof Error ? readError.message : String(readError);
        this.error(
          `chunk isolation check failed: could not read ${htmlPath} to verify modulepreload entries (${message})`,
        );
      }
      const problems = verifyChunkIsolation(chunks, indexHtml);
      if (problems.length > 0) {
        this.error(`chunk isolation check failed:\n  ${problems.join('\n  ')}`);
      }
    },
  };
}
