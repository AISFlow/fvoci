/**
 * The report saved as a file, in the browser: Markdown (`.md`), Word
 * (`.docx`) or Hangul (`.hwpx`), named after its title. Nothing is uploaded.
 */
import { fileName, saveBlob } from '$lib/save.ts';

import { DOCX_TYPE, reportDocx } from './docx.ts';
import { HWPX_TYPE, reportHwpx } from './hwpx.ts';
import { reportMarkdown } from './markdown.ts';
import type { Report } from './model.ts';

export type ReportFile = 'md' | 'docx' | 'hwpx';

/** The bytes and type of `report` as a file of `kind`. */
export function reportFile(kind: ReportFile, report: Report): Blob {
  if (kind === 'docx') return new Blob([reportDocx(report)], { type: DOCX_TYPE });
  if (kind === 'hwpx') return new Blob([reportHwpx(report)], { type: HWPX_TYPE });
  return new Blob([reportMarkdown(report)], { type: 'text/markdown;charset=utf-8' });
}

/** Saves `report` as a file of `kind`; gives the file's name. */
export function saveReport(kind: ReportFile, report: Report): string {
  const name = fileName(report.title, `.${kind}`, 'filing-comparison');
  saveBlob(reportFile(kind, report), name);
  return name;
}
