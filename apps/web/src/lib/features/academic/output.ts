/**
 * The studio's exports leaving the page: LaTeX copied to the clipboard, and
 * `.tex`, `.docx` and `.hwpx` files saved under the table's caption. They
 * are made on demand, in the browser; nothing is uploaded.
 */
import { fileName, saveBlob } from '$lib/save.ts';

import { DOCX_TYPE, tablesDocx } from './export/docx.ts';
import { HWPX_TYPE, tablesHwpx } from './export/hwpx.ts';
import { tablesLatex } from './export/latex.ts';
import type { AcademicTable } from './table/model.ts';

export type FileKind = 'tex' | 'docx' | 'hwpx';

export { tablesLatex };

/** Copies `text`; false when the browser refuses. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** The bytes and type of the tables as a file of `kind`. */
export function fileOf(kind: FileKind, tables: readonly AcademicTable[]): Blob {
  if (kind === 'docx') return new Blob([tablesDocx(tables)], { type: DOCX_TYPE });
  if (kind === 'hwpx') return new Blob([tablesHwpx(tables)], { type: HWPX_TYPE });
  return new Blob([tablesLatex(tables)], { type: 'application/x-tex' });
}

/** Saves the tables as a file of `kind`, named after the first caption; gives the name. */
export function saveTables(kind: FileKind, tables: readonly AcademicTable[]): string {
  const name = fileName(tables[0]?.caption ?? '', `.${kind}`, 'table');
  saveBlob(fileOf(kind, tables), name);
  return name;
}
