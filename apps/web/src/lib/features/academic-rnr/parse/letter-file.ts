/**
 * A decision letter chosen as a file, read in the browser: plain text or
 * Markdown (UTF-8, or the Korean legacy encoding EUC-KR where it is no
 * UTF-8), a Word document or a Hangul one. Nothing is sent anywhere, and a
 * file larger than 8 MiB is not read.
 */
import { packageText } from './package-text.ts';

/** The largest letter file read. */
export const MAX_LETTER_BYTES = 8 * 1024 * 1024;

/** What the file field offers. */
export const LETTER_ACCEPT =
  '.txt,.md,.markdown,.docx,.hwpx,text/plain,text/markdown,application/vnd.openxmlformats-officedocument.wordprocessingml.document,application/hwp+zip';

export type LetterFileProblem = 'too-large' | 'unknown-kind' | 'unreadable';

export type ReadLetterFile = { ok: true; text: string } | { ok: false; problem: LetterFileProblem };

type Kind = 'text' | 'docx' | 'hwpx';

/** What a file is, by its name's ending. */
export function letterKind(name: string): Kind | undefined {
  const ending = /\.([a-z0-9]+)$/i.exec(name)?.[1]?.toLowerCase();
  if (ending === 'txt' || ending === 'md' || ending === 'markdown') return 'text';
  if (ending === 'docx' || ending === 'hwpx') return ending;
  return undefined;
}

/** Plain text of `bytes`: UTF-8 (its mark taken off), or EUC-KR where the bytes are no UTF-8. */
export function plainText(bytes: Uint8Array): string {
  try {
    return new TextDecoder('utf-8', { fatal: true, ignoreBOM: false }).decode(bytes);
  } catch {
    return new TextDecoder('euc-kr').decode(bytes);
  }
}

/** The text of a letter given as bytes named `name`. */
export async function letterText(bytes: Uint8Array, name: string): Promise<ReadLetterFile> {
  if (bytes.byteLength > MAX_LETTER_BYTES) return { ok: false, problem: 'too-large' };
  const kind = letterKind(name);
  if (!kind) return { ok: false, problem: 'unknown-kind' };
  if (kind === 'text') return { ok: true, text: plainText(bytes) };
  const text = await packageText(bytes, kind);
  return text === undefined || text.trim() === ''
    ? { ok: false, problem: 'unreadable' }
    : { ok: true, text };
}

/** The text of a letter chosen as a file. */
export async function readLetterFile(file: File): Promise<ReadLetterFile> {
  if (file.size > MAX_LETTER_BYTES) return { ok: false, problem: 'too-large' };
  if (!letterKind(file.name)) return { ok: false, problem: 'unknown-kind' };
  try {
    return await letterText(new Uint8Array(await file.arrayBuffer()), file.name);
  } catch {
    return { ok: false, problem: 'unreadable' };
  }
}
