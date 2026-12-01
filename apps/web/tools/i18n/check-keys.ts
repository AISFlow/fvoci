/**
 * Compares the keys, the placeholders and the use of every locale's messages
 * with those of the base locale.
 *
 *   node tools/i18n/check-keys.ts [--verbose]
 *
 * Prints the number of missing and of extra keys per locale and names them;
 * more than a few missing keys are named only with `--verbose`.
 *
 * Fails when
 *
 *   - a locale has a key the base locale lacks, or a locale that has to be
 *     complete (Korean) lacks one;
 *   - a text has a brace paraglide cannot read as a placeholder (an escaped
 *     `\{`, one that is not closed, one that closes nothing), or has a key
 *     both locales have but with different placeholders, which leaves a value
 *     out or asks for one there is no value for;
 *   - a key of the base locale is not referred to by any file of `src/`
 *     (paraglide's generated directory aside), as `m.key` or `m['id']`:
 *     nothing can show it.
 *
 * The locales and the files are those of `project.inlang/settings.json`.
 */
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';

import {
  COMPLETE_LOCALES,
  compareKeys,
  type KeyDifference,
  keyErrors,
  messageReferences,
  messagesByKey,
  placeholderErrors,
  unusedKeys,
} from './keys.ts';

const WEB_ROOT = path.resolve(import.meta.dirname, '../..');
const SOURCE_ROOT = path.join(WEB_ROOT, 'src');
/** Paraglide compiles the messages here; they are output, not references. */
const GENERATED_ROOT = path.join(SOURCE_ROOT, 'lib/i18n/paraglide');
const SOURCE_FILE = /\.(?:ts|svelte|js)$/;

interface Settings {
  baseLocale: string;
  locales: string[];
  'plugin.inlang.messageFormat': { pathPattern: string | string[] };
}

const NAMED_WITHOUT_VERBOSE = 10;
const verbose = process.argv.includes('--verbose');

const settings = JSON.parse(
  readFileSync(path.join(WEB_ROOT, 'project.inlang/settings.json'), 'utf8'),
) as Settings;
const patterns = [settings['plugin.inlang.messageFormat'].pathPattern].flat();

function messagesOf(locale: string): Map<string, unknown> {
  const messages = new Map<string, unknown>();
  for (const pattern of patterns) {
    const file = path.join(WEB_ROOT, pattern.replace('{locale}', locale));
    for (const [key, message] of messagesByKey(JSON.parse(readFileSync(file, 'utf8')))) {
      messages.set(key, message);
    }
  }
  return messages;
}

function keysOf(locale: string): string[] {
  return [...messagesOf(locale).keys()];
}

/** The source files under a directory, paraglide's output left out, sorted. */
function sourceFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true })
    .flatMap((entry) => {
      const file = path.join(directory, entry.name);
      if (entry.isDirectory()) return file === GENERATED_ROOT ? [] : sourceFiles(file);
      return SOURCE_FILE.test(entry.name) ? [file] : [];
    })
    .sort();
}

const base = keysOf(settings.baseLocale);
const differences = new Map<string, KeyDifference>();
for (const locale of settings.locales) {
  if (locale !== settings.baseLocale) differences.set(locale, compareKeys(base, keysOf(locale)));
}

const allMessages = new Map(
  [settings.baseLocale, ...differences.keys()].map(
    (locale) => [locale, messagesOf(locale)] as const,
  ),
);

const referenced = new Set(
  sourceFiles(SOURCE_ROOT).flatMap((file) => messageReferences(readFileSync(file, 'utf8'))),
);
const unused = unusedKeys(base, referenced);
const placeholderDifferences = placeholderErrors(allMessages, settings.baseLocale);

console.log(`${settings.baseLocale.padEnd(8)} ${String(base.length).padStart(4)} keys`);
for (const [locale, { missing, extra }] of differences) {
  console.log(
    `${locale.padEnd(8)} ${String(missing.length).padStart(4)} missing ${String(extra.length).padStart(4)} extra`,
  );
  for (const key of extra) console.log(`           extra: ${key}`);
  if (verbose || missing.length <= NAMED_WITHOUT_VERBOSE) {
    for (const key of missing) console.log(`           missing: ${key}`);
  }
}
if (!verbose && [...differences.values()].some((d) => d.missing.length > NAMED_WITHOUT_VERBOSE)) {
  console.log('\n--verbose names every missing key');
}

console.log(`\n${base.length - unused.length} of ${base.length} keys referred to from src`);
for (const key of unused) console.log(`           unused: ${key}`);

for (const line of placeholderDifferences) console.log(`           ${line}`);

const errors = [
  ...keyErrors(differences, COMPLETE_LOCALES),
  ...placeholderDifferences,
  ...unused.map((key) => `unused: ${key}`),
];
if (errors.length > 0) {
  console.error(`\nmessage keys:\n  ${errors.join('\n  ')}`);
  process.exit(1);
}
console.log('\nmessage keys: ok');
