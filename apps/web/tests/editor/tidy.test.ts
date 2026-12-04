/**
 * Code block and whole-document tidying (`code-tidy-worker.ts`, `code-tidy.ts`,
 * `body-tidy.ts`), exercised directly in Node against the real `tidyrs-wasm`
 * binary and real ProseMirror schema + history:
 * - language mapping (supported aliases vs unsupported languages),
 * - formatting JSON, TypeScript, YAML, TOML, CSS, HTML, SCSS, GraphQL, XML,
 *   INI, Dockerfile, and Markdown cleanly and idempotently,
 * - preserving original source and reporting line/column on syntax errors,
 * - worker timeout termination, recovery, and lazy skipping on unsupported input,
 * - whole-document tidy (trailing spaces/tabs, collapsing 3+ empty paragraphs,
 *   multi-block code formatting with syntax-error skipping, 1-step Undo,
 *   concurrent-edit abort, and read-only refusal).
 */
import { getSchema } from '@tiptap/core';
import { history, undo } from '@tiptap/pm/history';
import { Node as DocumentNode } from '@tiptap/pm/model';
import { EditorState, type Transaction } from '@tiptap/pm/state';
import type { EditorView } from '@tiptap/pm/view';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { isTidyShortcut, tidyDocument } from '$lib/editor/body-tidy.ts';
import { tidyLanguageOf } from '$lib/editor/code-languages.ts';
import {
  createWorkerTidyFormatter,
  formatCode,
  TIDY_INPUT_LIMIT_BYTES,
  useTidyFormatter,
  type TidyFormatter,
} from '$lib/editor/code-tidy.ts';
import type { TidyRequest, TidyWorkerMessage } from '$lib/editor/code-tidy-types.ts';
import { answerTidy, formatCodeSync, isFatalFormatterError } from '$lib/editor/code-tidy-worker.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { toStoredDoc, validateDoc, type DocNode } from '$lib/editor/schema.ts';

import { bullets, code, doc, heading, item, paragraph, quote, text } from '../support/body-docs.ts';

const schema = getSchema(bodyExtensions());

function inProcessFormatter(): TidyFormatter & { calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    ready: () => Promise.resolve(true),
    format: (lang, source) => {
      calls.push(`${lang}:${source}`);
      return Promise.resolve(formatCodeSync(lang, source));
    },
    stop: () => undefined,
  };
}

/** Minimal headless ProseMirror view backed by real `EditorState` and `history()`. */
function headlessView(content: DocNode, editable = true) {
  let state = EditorState.create({
    doc: DocumentNode.fromJSON(schema, content),
    plugins: [history()],
  });
  let dispatches = 0;
  let docDispatches = 0;
  const view = {
    get state() {
      return state;
    },
    editable,
    isDestroyed: false,
    dispatch(tr: Transaction) {
      dispatches += 1;
      if (tr.docChanged) docDispatches += 1;
      state = state.apply(tr);
    },
  } as unknown as EditorView & { editable: boolean; isDestroyed: boolean };

  return {
    view,
    get dispatches() {
      return dispatches;
    },
    get docDispatches() {
      return docDispatches;
    },
    stored: (): DocNode => toStoredDoc(state.doc.toJSON() as DocNode),
    undoOnce: (): boolean =>
      undo(state, (tr) => {
        state = state.apply(tr);
      }),
  };
}

/** Fake `Worker` for testing `createWorkerTidyFormatter` lifecycle isolation. */
class FakeWorker extends EventTarget {
  terminated = false;
  posted: TidyRequest[] = [];
  throwOnPost: Error | undefined;

  postMessage(message: TidyRequest): void {
    if (this.throwOnPost) throw this.throwOnPost;
    this.posted.push(message);
  }

  terminate(): void {
    this.terminated = true;
  }

  emitMessage(data: TidyWorkerMessage): void {
    this.dispatchEvent(new MessageEvent('message', { data }));
  }

  emitError(kind: 'error' | 'messageerror' = 'error'): void {
    this.dispatchEvent(new Event(kind));
  }
}

afterEach(() => {
  vi.useRealTimers();
  useTidyFormatter(undefined);
});

describe('tidyLanguageOf mapping', () => {
  it.each([
    ['javascript', 'js'],
    ['js', 'js'],
    ['JS', 'js'],
    ['jsx', 'jsx'],
    ['JSX', 'jsx'],
    ['mjs', 'js'],
    ['cjs', 'js'],
    ['typescript', 'ts'],
    ['ts', 'ts'],
    ['tsx', 'tsx'],
    ['mts', 'ts'],
    ['cts', 'ts'],
    ['html', 'html'],
    ['htm', 'html'],
    ['xhtml', 'html'],
    ['vue', 'vue'],
    ['VUE', 'vue'],
    ['css', 'css'],
    ['scss', 'scss'],
    ['graphql', 'graphql'],
    ['gql', 'graphql'],
    ['json', 'json'],
    ['jsonc', 'jsonc'],
    ['json5', 'json5'],
    ['yaml', 'yaml'],
    ['yml', 'yaml'],
    ['xml', 'xml'],
    ['svg', 'xml'],
    ['plist', 'xml'],
    ['xsd', 'xml'],
    ['xsl', 'xml'],
    ['rss', 'xml'],
    ['atom', 'xml'],
    ['toml', 'toml'],
    ['ini', 'ini'],
    ['cfg', 'ini'],
    ['conf', 'ini'],
    ['dockerfile', 'dockerfile'],
    ['docker', 'dockerfile'],
    ['markdown', 'md'],
    ['md', 'md'],
    ['mkd', 'md'],
  ] as const)('maps %s to %s', (stored, expected) => {
    expect(tidyLanguageOf(stored)).toBe(expected);
  });

  it('returns undefined for unsupported, highlight-only, unknown, diagram, and non-string values', () => {
    for (const unsupported of [
      'svelte',
      'SVELTE',
      'rust',
      'rs',
      'python',
      'py',
      'sql',
      'c',
      'cpp',
      'c++',
      'bash',
      'sh',
      'diff',
      'go',
      'java',
      'mermaid',
      '',
      'constructor',
      '__proto__',
      null,
      undefined,
      42,
    ]) {
      expect(tidyLanguageOf(unsupported), String(unsupported)).toBeUndefined();
    }
  });
});

describe('real tidyrs-wasm formatting', () => {
  it('formats JSON, TypeScript, YAML, TOML, CSS, and HTML cleanly and idempotently', () => {
    const samples = [
      [
        'json',
        '{"a":1,"b":[2,3],"c":{"nested":true}}',
        '{ "a": 1, "b": [2, 3], "c": { "nested": true } }',
      ],
      [
        'json',
        '{"alpha":1,"beta":2,"gamma":3,"delta":4,"epsilon":5,"zeta":6,"eta":7,"theta":8}',
        '{\n  "alpha": 1,\n  "beta": 2,\n  "gamma": 3,\n  "delta": 4,\n  "epsilon": 5,\n  "zeta": 6,\n  "eta": 7,\n  "theta": 8\n}',
      ],
      [
        'ts',
        'const   greet=(name:string):string=>{return`hi ${name}`}',
        'const greet = (name: string): string => {\n  return `hi ${name}`;\n};',
      ],
      [
        'yaml',
        'name:   fvoci\nitems:\n  -   one\n  -   two',
        'name: fvoci\nitems:\n  - one\n  - two',
      ],
      ['toml', 'title="fvoci"\n[db]\nport =   5432', 'title = "fvoci"\n[db]\nport = 5432'],
      ['css', '.btn{color:red;padding:4px 8px}', '.btn {\n  color: red;\n  padding: 4px 8px;\n}'],
      ['html', '<div   class="a"><p>hello</p></div>', '<div class="a"><p>hello</p></div>'],
    ] as const;

    for (const [lang, raw, expected] of samples) {
      const first = formatCodeSync(lang, raw);
      expect(first, lang).toEqual({ ok: true, text: expected });
      // Formatting a second time produces the exact same string (no trailing blank line drift).
      const second = formatCodeSync(lang, expected);
      expect(second, `${lang} idempotent`).toEqual({ ok: true, text: expected });
    }
  });

  it('formats remaining mapped languages via answerTidy', () => {
    for (const [lang, raw] of [
      ['jsx', 'const A=()=><span  id="1"/>'],
      ['tsx', 'const A:FC=()=><span  id="1"/>'],
      ['vue', '<template><div   class="a">{{ msg }}</div></template>'],
      ['scss', '$x:1px;.a{margin:$x}'],
      ['graphql', 'query{me{id name}}'],
      ['jsonc', '{/*comment*/"a":1,}'],
      ['json5', '{a:1,}'],
      ['xml', '<svg><circle  cx="5" cy="5"/></svg>'],
      ['ini', '[sec]\na=1'],
      ['dockerfile', 'FROM   node:22\nRUN   echo ok'],
      ['md', '#   Heading\n\n-  one'],
    ] as const) {
      const answer = answerTidy({ id: 7, lang, text: raw });
      expect(answer.kind).toBe('answer');
      if (answer.kind === 'answer') {
        expect(answer.id).toBe(7);
        expect(answer.ok, lang).toBe(true);
      }
    }
  });

  it('reports line and column on syntax errors without throwing', () => {
    const badJson = formatCodeSync('json', '{\n  "a": \n}');
    expect(badJson.ok).toBe(false);
    if (!badJson.ok) {
      expect(badJson.reason).toBe('syntax');
      expect(badJson.error.length).toBeGreaterThan(0);
      expect(badJson.line).toBeGreaterThanOrEqual(1);
      expect(badJson.column).toBeGreaterThanOrEqual(1);
    }

    const badTs = formatCodeSync('ts', 'const broken = {{{;');
    expect(badTs.ok).toBe(false);
    if (!badTs.ok) {
      expect(badTs.reason).toBe('syntax');
      expect(badTs.line).toBe(1);
      expect(badTs.column).toBeGreaterThanOrEqual(1);
    }
  });

  it('preserves YAML trailing newline when input ends with newline and strips it otherwise', () => {
    const withTrailing = 'message: |\n  hello\n';
    const kept = formatCodeSync('yaml', withTrailing);
    expect(kept).toEqual({ ok: true, text: 'message: |\n  hello\n' });
    expect(formatCodeSync('yaml', kept.ok ? kept.text : '')).toEqual(kept);

    const withoutTrailing = 'message: |\n  hello';
    const trimmed = formatCodeSync('yaml', withoutTrailing);
    expect(trimmed).toEqual({ ok: true, text: 'message: |\n  hello' });
    expect(formatCodeSync('yaml', trimmed.ok ? trimmed.text : '')).toEqual(trimmed);
  });

  it('classifies WASM traps, runtime errors, and Rust panic messages as fatal unavailable errors', () => {
    expect(isFatalFormatterError(new WebAssembly.RuntimeError('unreachable'), 'unreachable')).toBe(
      true,
    );
    expect(isFatalFormatterError(new RangeError('Maximum call stack'), 'Maximum call stack')).toBe(
      true,
    );
    expect(isFatalFormatterError(new TypeError('bad ptr'), 'bad ptr')).toBe(true);
    expect(
      isFatalFormatterError(new Error('panicked at src/lib.rs'), 'panicked at src/lib.rs'),
    ).toBe(true);
    expect(isFatalFormatterError(new Error('out of memory'), 'out of memory')).toBe(true);
    expect(isFatalFormatterError(new Error('Unexpected token at 1:10'), 'Unexpected token')).toBe(
      false,
    );
  });
});

describe('formatCode queue, worker lifecycle, input limit, and AbortSignal', () => {
  it('returns unsupported without booting the formatter', async () => {
    const ready = vi.fn(() => Promise.resolve(true));
    useTidyFormatter({
      ready,
      format: () => Promise.reject(new Error('must not be called')),
      stop: () => undefined,
    });
    expect(await formatCode('rust', 'fn main() {}')).toEqual({
      ok: false,
      reason: 'unsupported',
      error: 'Unsupported language',
    });
    expect(ready).not.toHaveBeenCalled();
  });

  it('rejects oversized inputs exceeding TIDY_INPUT_LIMIT_BYTES before booting the worker', async () => {
    const ready = vi.fn(() => Promise.resolve(true));
    useTidyFormatter({
      ready,
      format: () => Promise.reject(new Error('must not be called')),
      stop: () => undefined,
    });
    // ASCII over 512 KiB.
    const hugeAscii = 'a'.repeat(TIDY_INPUT_LIMIT_BYTES + 1);
    expect(await formatCode('json', hugeAscii)).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'Code block exceeds formatter size limit',
    });
    // Multi-byte UTF-8 (3 bytes per Korean char) exceeding 512 KiB even though UTF-16 length is smaller.
    const hugeUtf8 = '가'.repeat(Math.floor(TIDY_INPUT_LIMIT_BYTES / 3) + 1);
    expect(hugeUtf8.length).toBeLessThan(TIDY_INPUT_LIMIT_BYTES);
    expect(await formatCode('json', hugeUtf8)).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'Code block exceeds formatter size limit',
    });
    expect(ready).not.toHaveBeenCalled();
  });

  it('drops pre-aborted and queued unstarted jobs on AbortSignal without stopping a healthy worker', async () => {
    let releaseFirst!: () => void;
    const seen: string[] = [];
    const stop = vi.fn();
    useTidyFormatter({
      ready: () => Promise.resolve(true),
      format: (lang, source) => {
        seen.push(source);
        if (seen.length === 1) {
          return new Promise((resolve) => {
            releaseFirst = () => {
              resolve(formatCodeSync(lang, source));
            };
          });
        }
        return Promise.resolve(formatCodeSync(lang, source));
      },
      stop,
    });

    const preAborted = new AbortController();
    preAborted.abort();
    expect(await formatCode('json', '{"pre":1}', { signal: preAborted.signal })).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'Formatting cancelled',
    });
    expect(seen).toEqual([]);

    const first = formatCode('json', '{"a":1}');
    await vi.waitFor(() => {
      expect(releaseFirst).toBeDefined();
    });
    const cancelSecond = new AbortController();
    const second = formatCode('json', '{"b":2}', { signal: cancelSecond.signal });
    const third = formatCode('json', '{"c":3}');

    cancelSecond.abort();
    // Cancelled queued job settles immediately while first job is still in flight.
    expect(await second).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'Formatting cancelled',
    });

    releaseFirst();
    expect(await first).toEqual({ ok: true, text: '{ "a": 1 }' });
    expect(await third).toEqual({ ok: true, text: '{ "c": 3 }' });
    expect(seen).toEqual(['{"a":1}', '{"c":3}']);
    expect(stop).not.toHaveBeenCalled();
  });

  it('drains subsequent queued jobs even when a formatter rejects unexpectedly', async () => {
    let calls = 0;
    const stop = vi.fn();
    useTidyFormatter({
      ready: () => Promise.resolve(true),
      format: (lang, source) => {
        calls += 1;
        if (calls === 1) return Promise.reject(new Error('worker exploded'));
        return Promise.resolve(formatCodeSync(lang, source));
      },
      stop,
    });

    const first = formatCode('json', '{"bad":1}');
    const second = formatCode('json', '{"ok":2}');

    expect(await first).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'worker exploded',
    });
    expect(await second).toEqual({ ok: true, text: '{ "ok": 2 }' });
    expect(stop).toHaveBeenCalledTimes(1);
  });

  it('enforces initTimeoutMs before dynamic import settles and ignores late import resolution', async () => {
    vi.useFakeTimers();
    let resolveLateImport!: (ctor: new () => Worker) => void;
    let constructed = 0;
    const created: FakeWorker[] = [];
    class TrackedWorker extends FakeWorker {
      constructor() {
        super();
        constructed += 1;
        created.push(this);
      }
    }
    let attempt = 0;
    const formatter = createWorkerTidyFormatter({
      initTimeoutMs: 100,
      loadWorker: () => {
        attempt += 1;
        if (attempt === 1) {
          return new Promise<new () => Worker>((resolve) => {
            resolveLateImport = resolve;
          });
        }
        return Promise.resolve(TrackedWorker as unknown as new () => Worker);
      },
    });
    useTidyFormatter(formatter);

    const stalled = formatCode('json', '{"a":1}');
    await vi.advanceTimersByTimeAsync(100);
    expect(await stalled).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'Formatter worker unavailable',
    });
    expect(constructed).toBe(0);

    // Late resolution of the timed-out import must never instantiate a worker.
    resolveLateImport(TrackedWorker as unknown as new () => Worker);
    await Promise.resolve();
    expect(constructed).toBe(0);

    // Next request boots a fresh worker cleanly.
    const next = formatCode('json', '{"a":1}');
    await vi.advanceTimersByTimeAsync(0);
    expect(created).toHaveLength(1);
    const worker = created[0];
    if (!worker) throw new Error('missing worker');
    worker.emitMessage({ kind: 'ready' });
    await vi.advanceTimersByTimeAsync(0);
    expect(worker.posted).toHaveLength(1);
    const req = worker.posted[0];
    if (!req) throw new Error('missing request');
    worker.emitMessage({ kind: 'answer', id: req.id, ok: true, text: '{ "a": 1 }' });
    expect(await next).toEqual({ ok: true, text: '{ "a": 1 }' });
  });

  it('immediately resolves ready(false) when stop() runs during boot and isolates replacement workers', async () => {
    vi.useFakeTimers();
    const workers: FakeWorker[] = [];
    class SequencedWorker extends FakeWorker {
      constructor() {
        super();
        workers.push(this);
      }
    }
    const formatter = createWorkerTidyFormatter({
      initTimeoutMs: 500,
      loadWorker: () => Promise.resolve(SequencedWorker as unknown as new () => Worker),
    });

    const firstReady = formatter.ready();
    await vi.advanceTimersByTimeAsync(0);
    expect(workers).toHaveLength(1);
    const evicted = workers[0];
    if (!evicted) throw new Error('missing evicted worker');

    // Stopping during boot resolves ready() immediately without waiting 500ms.
    formatter.stop();
    expect(await firstReady).toBe(false);
    expect(evicted.terminated).toBe(true);

    // Start replacement worker and send a real request.
    const secondFormat = formatter.format('json', '{"a":1}');
    await vi.advanceTimersByTimeAsync(0);
    expect(workers).toHaveLength(2);
    const replacement = workers[1];
    if (!replacement) throw new Error('missing replacement worker');
    replacement.emitMessage({ kind: 'ready' });
    await vi.advanceTimersByTimeAsync(0);
    expect(replacement.posted).toHaveLength(1);

    // Late events and old init timeout from evicted worker must not disrupt replacement.
    evicted.emitMessage({ kind: 'init-error', error: 'stale init error' });
    evicted.emitError('error');
    evicted.emitError('messageerror');
    await vi.advanceTimersByTimeAsync(600);
    expect(replacement.terminated).toBe(false);

    const req = replacement.posted[0];
    if (!req) throw new Error('missing replacement request');
    replacement.emitMessage({ kind: 'answer', id: req.id, ok: true, text: '{ "a": 1 }' });
    expect(await secondFormat).toEqual({ ok: true, text: '{ "a": 1 }' });

    // `messageerror` on active worker terminates it and fails pending calls cleanly.
    const doomed = formatter.format('json', '{"b":2}');
    await vi.advanceTimersByTimeAsync(0);
    expect(replacement.posted).toHaveLength(2);
    replacement.emitError('messageerror');
    expect(await doomed).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'Formatter stopped',
    });
    expect(replacement.terminated).toBe(true);

    // Throwing postMessage cleans up pending entry and resolves unavailable.
    const broken = formatter.format('json', '{"c":3}');
    await vi.advanceTimersByTimeAsync(0);
    expect(workers).toHaveLength(3);
    const third = workers[2];
    if (!third) throw new Error('missing third worker');
    third.throwOnPost = new Error('DataCloneError');
    third.emitMessage({ kind: 'ready' });
    expect(await broken).toEqual({
      ok: false,
      reason: 'unavailable',
      error: 'DataCloneError',
    });
    formatter.stop();
  });

  it('terminates a hung formatter on timeout and recovers on the next request', async () => {
    vi.useFakeTimers();
    let hung = true;
    const stop = vi.fn(() => {
      hung = false;
    });
    useTidyFormatter({
      ready: () => Promise.resolve(true),
      format: (lang, source) => {
        if (hung) return new Promise(() => undefined);
        return Promise.resolve(formatCodeSync(lang, source));
      },
      stop,
    });

    const first = formatCode('json', '{"a":1}', 200);
    await vi.advanceTimersByTimeAsync(200);
    expect(await first).toEqual({
      ok: false,
      reason: 'timeout',
      error: 'Formatting timed out',
    });
    expect(stop).toHaveBeenCalledTimes(1);

    // Subsequent call succeeds cleanly after the worker was recycled.
    const second = await formatCode('json', '{"a":1}', 200);
    expect(second).toEqual({ ok: true, text: '{ "a": 1 }' });
  });
});

describe('whole-document tidyDocument', () => {
  it('strips trailing whitespace, collapses 3+ empty paragraphs, formats multiple code blocks, skips broken/unsupported ones, and undoes in 1 step', async () => {
    useTidyFormatter(inProcessFormatter());

    const original = doc(
      heading(1, text('Title   ')),
      paragraph(text('Line one  '), { type: 'hardBreak' }, text('Line two\t ')),
      paragraph(text('Inline '), text('code ', { type: 'code' })),
      paragraph(),
      paragraph(text('   ')),
      paragraph(),
      paragraph(),
      paragraph(text('Two blanks stay below')),
      paragraph(),
      paragraph(),
      bullets(item(paragraph(text('Bullet item  \t')))),
      quote(paragraph(text('Quoted   '))),
      code('json', '{"z":1,"a":[1,2,3]}'),
      code('ts', 'const   x:number=1'),
      code('json', '{"broken": }'),
      code('rust', 'fn main() {   let x = 1;   }'),
      code('mermaid', 'graph TD\n  A --> B   '),
    );

    const harness = headlessView(original);
    const before = harness.stored();
    const report = await tidyDocument(harness.view);

    expect(report).toEqual({
      outcome: 'tidied',
      changed: true,
      skippedCodeBlocks: 1,
    });
    // Everything applied in exactly ONE doc-changing ProseMirror transaction.
    expect(harness.docDispatches).toBe(1);

    const after = harness.stored();
    expect(validateDoc(after)).toEqual([]);
    expect(after).toEqual(
      doc(
        heading(1, text('Title')),
        paragraph(text('Line one'), { type: 'hardBreak' }, text('Line two')),
        // Trailing space inside inline code mark is preserved.
        paragraph(text('Inline '), text('code ', { type: 'code' })),
        // 4 consecutive empty/whitespace paragraphs collapsed to 1.
        paragraph(),
        paragraph(text('Two blanks stay below')),
        // 2 consecutive empty paragraphs stay intact.
        paragraph(),
        paragraph(),
        bullets(item(paragraph(text('Bullet item')))),
        quote(paragraph(text('Quoted'))),
        code('json', '{ "z": 1, "a": [1, 2, 3] }'),
        code('ts', 'const x: number = 1;'),
        // Broken JSON block untouched.
        code('json', '{"broken": }'),
        // Unsupported language & mermaid diagram untouched.
        code('rust', 'fn main() {   let x = 1;   }'),
        code('mermaid', 'graph TD\n  A --> B   '),
      ),
    );

    // One single Cmd+Z / undo restores the entire original document.
    expect(harness.undoOnce()).toBe(true);
    expect(harness.stored()).toEqual(before);

    // Running again after tidying reports unchanged with 0 dispatches.
    const secondRun = headlessView(after);
    const secondReport = await tidyDocument(secondRun.view);
    expect(secondReport).toEqual({
      outcome: 'unchanged',
      changed: false,
      skippedCodeBlocks: 1,
    });
    expect(secondRun.dispatches).toBe(0);
  });

  it('aborts safely without overwriting when the document changes during async code formatting', async () => {
    let release!: () => void;
    useTidyFormatter({
      ready: () => Promise.resolve(true),
      format: (lang, source) =>
        new Promise((resolve) => {
          release = () => {
            resolve(formatCodeSync(lang, source));
          };
        }),
      stop: () => undefined,
    });

    const harness = headlessView(doc(paragraph(text('hello   ')), code('json', '{"a":1}')));
    const pending = tidyDocument(harness.view);

    await vi.waitFor(() => {
      expect(release).toBeDefined();
    });

    // User edits the document while async formatting is in flight.
    harness.view.dispatch(harness.view.state.tr.insertText('!', 6));
    const afterUserEdit = harness.stored();
    release();

    const report = await pending;
    expect(report).toEqual({ outcome: 'changed', changed: false, skippedCodeBlocks: 0 });
    expect(harness.stored()).toEqual(afterUserEdit);
  });

  it('refuses to run on a read-only editor', async () => {
    const formatter = inProcessFormatter();
    useTidyFormatter(formatter);
    const harness = headlessView(doc(paragraph(text('hello   ')), code('json', '{"a":1}')), false);
    const before = harness.stored();
    const report = await tidyDocument(harness.view);
    expect(report).toEqual({ outcome: 'readonly', changed: false, skippedCodeBlocks: 0 });
    expect(harness.dispatches).toBe(0);
    expect(harness.stored()).toEqual(before);
    expect(formatter.calls).toEqual([]);
  });

  it('leaves Svelte 5 code blocks completely untouched without invoking the formatter', async () => {
    const formatter = inProcessFormatter();
    useTidyFormatter(formatter);
    const svelteSource = [
      '<button onclick={() => { if (a > b) count += 1; }}>Go</button>',
      '<input bind:value={x} />',
      '<button {onclick} disabled={!ok}>Save</button>',
    ].join('\n');
    const harness = headlessView(doc(paragraph(text('Svelte')), code('svelte', svelteSource)));
    const report = await tidyDocument(harness.view);
    expect(report).toEqual({ outcome: 'unchanged', changed: false, skippedCodeBlocks: 0 });
    expect(formatter.calls).toEqual([]);
    expect(harness.stored()).toEqual(doc(paragraph(text('Svelte')), code('svelte', svelteSource)));
  });

  it('isolates tidyDocument in its own ProseMirror undo group from immediate typing before and after', async () => {
    useTidyFormatter(inProcessFormatter());
    const harness = headlessView(doc(paragraph(text('hi')), code('json', '{"a":1}')));

    // Immediate typing before tidy (within 500ms newGroupDelay).
    harness.view.dispatch(harness.view.state.tr.insertText('!', 3));
    expect(harness.stored()).toEqual(doc(paragraph(text('hi!')), code('json', '{"a":1}')));

    // Tidy immediately afterwards.
    const report = await tidyDocument(harness.view);
    expect(report).toEqual({ outcome: 'tidied', changed: true, skippedCodeBlocks: 0 });
    expect(harness.stored()).toEqual(doc(paragraph(text('hi!')), code('json', '{ "a": 1 }')));

    // Immediate typing after tidy (still within 500ms newGroupDelay).
    harness.view.dispatch(harness.view.state.tr.insertText('?', 4));
    expect(harness.stored()).toEqual(doc(paragraph(text('hi!?')), code('json', '{ "a": 1 }')));

    // 1st undo reverts only post-tidy typing ('?').
    expect(harness.undoOnce()).toBe(true);
    expect(harness.stored()).toEqual(doc(paragraph(text('hi!')), code('json', '{ "a": 1 }')));

    // 2nd undo reverts only the tidy step, preserving pre-tidy typing ('!').
    expect(harness.undoOnce()).toBe(true);
    expect(harness.stored()).toEqual(doc(paragraph(text('hi!')), code('json', '{"a":1}')));

    // 3rd undo reverts pre-tidy typing ('!').
    expect(harness.undoOnce()).toBe(true);
    expect(harness.stored()).toEqual(doc(paragraph(text('hi')), code('json', '{"a":1}')));
  });

  it('recognizes Mod-Alt-F across platforms and Korean layouts while ignoring Shift, AltGr, and IME', () => {
    const key = (init: Partial<KeyboardEvent>): KeyboardEvent =>
      ({
        key: 'f',
        code: 'KeyF',
        ctrlKey: false,
        metaKey: false,
        altKey: true,
        shiftKey: false,
        isComposing: false,
        getModifierState: () => false,
        ...init,
      }) as KeyboardEvent;

    expect(isTidyShortcut(key({ ctrlKey: true }), 'Linux')).toBe(true);
    expect(isTidyShortcut(key({ metaKey: true }), 'MacIntel')).toBe(true);
    // Korean keyboard layout reports `ㄹ` with `KeyF`.
    expect(isTidyShortcut(key({ ctrlKey: true, key: 'ㄹ', code: 'KeyF' }), 'Linux')).toBe(true);
    expect(isTidyShortcut(key({ ctrlKey: true, shiftKey: true }), 'Linux')).toBe(false);
    expect(isTidyShortcut(key({ ctrlKey: true, isComposing: true }), 'Linux')).toBe(false);
    expect(
      isTidyShortcut(
        key({ ctrlKey: true, getModifierState: (name) => name === 'AltGraph' }),
        'Linux',
      ),
    ).toBe(false);
  });
});
