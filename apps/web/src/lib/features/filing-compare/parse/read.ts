/**
 * A period's filing read into text, in the browser: a file chosen (`.txt`,
 * `.md`, `.html`, `.htm`, `.xml`, `.docx`, `.hwpx`) or text pasted. A file
 * larger than `MAX_FILE_BYTES` is refused before it is read; a `.docx` or a
 * `.hwpx` is unpacked within `MAX_UNPACKED_BYTES` (unzip.ts) and its markup
 * read as text (markup.ts), as HTML and XML are. Nothing is sent anywhere.
 */
import { cleanText } from './clean.ts';
import { decodeBytes } from './decode.ts';
import {
  FILE_EXTENSIONS,
  MAX_FILE_BYTES,
  MAX_PACKAGE_PARTS,
  MAX_TEXT_CHARS,
  MAX_UNPACKED_BYTES,
} from './limits.ts';
import { markupText } from './markup.ts';
import { partNames, unpackParts } from './unzip.ts';

/** Why a filing was not read. */
export type ReadProblem = 'too-large' | 'unreadable' | 'unsupported' | 'empty';

export type ReadResult = { ok: true; text: string } | { ok: false; problem: ReadProblem };

/** What is read of a file the reader chose: a `File` has it. */
export interface ChosenFile {
  readonly name: string;
  readonly size: number;
  arrayBuffer(): Promise<ArrayBuffer>;
}

/** A file's extension, with its dot, in lower case; empty when it has none. */
export function extensionOf(name: string): string {
  const dot = name.lastIndexOf('.');
  return dot === -1 ? '' : name.slice(dot).toLowerCase();
}

const refused = (problem: ReadProblem): ReadResult => ({ ok: false, problem });

/** Text pasted or read, cleaned (clean.ts) and held to `MAX_TEXT_CHARS`. */
export function textResult(raw: string): ReadResult {
  // Text far past the limit is not cleaned first: that alone would hold the page.
  if (raw.length > 2 * MAX_TEXT_CHARS) return refused('too-large');
  const text = cleanText(raw);
  if (text === '') return refused('empty');
  return text.length > MAX_TEXT_CHARS ? refused('too-large') : { ok: true, text };
}

/** The sections of a `.hwpx` (`Contents/section0.xml`, …), in their order. */
function hwpxSections(names: readonly string[]): string[] {
  return names
    .flatMap((name) => {
      const found = /^Contents\/section(\d{1,4})\.xml$/i.exec(name);
      return found ? [{ name, at: Number(found[1]) }] : [];
    })
    .sort((a, b) => a.at - b.at)
    .map((part) => part.name);
}

/** The text of a `.docx` (its document part) or a `.hwpx` (its sections). */
async function packageText(bytes: Uint8Array, extension: string): Promise<ReadResult> {
  const names =
    extension === '.docx' ? ['word/document.xml'] : hwpxSections(partNames(bytes) ?? []);
  if (names.length === 0) return refused('unreadable');
  // More sections than are read is refused whole: reading the first alone would leave the rest
  // of the filing out without a word.
  if (names.length > MAX_PACKAGE_PARTS) return refused('too-large');
  const unpacked = await unpackParts(bytes, names, MAX_UNPACKED_BYTES);
  if (!unpacked.ok) return refused(unpacked.problem);
  // A part is read as a file of its own is: UTF-16 by its mark, else UTF-8 or what it declares.
  return textResult(unpacked.parts.map((part) => markupText(decodeBytes(part))).join('\n\n'));
}

/** Whether a file of this extension is markup, read for its text. */
const isMarkup = (extension: string): boolean =>
  extension === '.html' || extension === '.htm' || extension === '.xml';

/** The text of a filing's file. */
export async function readFiling(file: ChosenFile): Promise<ReadResult> {
  const extension = extensionOf(file.name);
  if (!(FILE_EXTENSIONS as readonly string[]).includes(extension)) return refused('unsupported');
  if (file.size > MAX_FILE_BYTES) return refused('too-large');
  let bytes: Uint8Array;
  try {
    bytes = new Uint8Array(await file.arrayBuffer());
  } catch {
    return refused('unreadable');
  }
  if (bytes.byteLength > MAX_FILE_BYTES) return refused('too-large');
  if (extension === '.docx' || extension === '.hwpx') return packageText(bytes, extension);
  const text = decodeBytes(bytes);
  return textResult(isMarkup(extension) ? markupText(text) : text);
}
