/**
 * A report (model.ts) as Markdown: the file saved as `.md`, and what the
 * body's summary is read from (body.ts). Every text from a filing has its
 * control characters taken out and every character Markdown would read as
 * markup escaped, on one line: a filing's text is text, never markup. A
 * key change is a callout (a GitHub alert: a warning when it carries
 * signals), its sentences taken out struck through and those written anew
 * in bold.
 */
import { plainText } from '../parse/clean.ts';

import type { Callout, Report, ReportTable } from './model.ts';

/** `text` on one line: each line trimmed, empty ones dropped, the rest joined by a space. */
const oneLine = (text: string): string =>
  text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .join(' ');

/**
 * `text` with Markdown's markup characters escaped, on one line. What GitHub's Markdown (and
 * the body's reading of it) would make a link of is broken by an escape too: a scheme's `://`,
 * a site's `www.`, a mail address's `@`. An escaped character reads as itself.
 */
export function escapeMarkdown(text: string): string {
  return oneLine(plainText(text))
    .replace(/[\\`*_[\]|<>~#!&@]/g, (char) => `\\${char}`)
    .replace(/:\/\//g, '\\://')
    .replace(/www\./gi, (site) => `${site.slice(0, -1)}\\.`);
}

const row = (cells: readonly string[]): string =>
  `| ${cells.map((cell) => escapeMarkdown(cell) || ' ').join(' | ')} |`;

function tableMarkdown(table: ReportTable): string {
  return [
    row(table.head),
    `|${table.head.map(() => ' --- ').join('|')}|`,
    ...table.rows.map(row),
  ].join('\n');
}

function calloutMarkdown(callout: Callout, marks: Report['marks']): string {
  const tone = callout.signals ? 'WARNING' : 'NOTE';
  const head = `**${escapeMarkdown(callout.title)}**${callout.signals ? ` · ${escapeMarkdown(callout.signals)}` : ''}`;
  const renamed = callout.renamed
    ? [
        `${escapeMarkdown(marks.renamed)}: ~~${escapeMarkdown(callout.renamed.from)}~~ → **${escapeMarkdown(callout.renamed.to)}**`,
      ]
    : [];
  const lines = [
    ...renamed,
    ...callout.removed.map(
      (sentence) => `${escapeMarkdown(marks.removed)}: ~~${escapeMarkdown(sentence)}~~`,
    ),
    ...callout.added.map(
      (sentence) => `${escapeMarkdown(marks.added)}: **${escapeMarkdown(sentence)}**`,
    ),
  ];
  return [`> [!${tone}]`, `> ${head}`, ...lines.map((line) => `>\n> ${line}`)].join('\n');
}

/** The Markdown of `report`, its headings `depth` deep and its parts' one deeper. */
export function reportMarkdown(report: Report, depth: 1 | 2 = 1): string {
  const title = '#'.repeat(depth);
  const part = '#'.repeat(depth + 1);
  const blocks = [`${title} ${escapeMarkdown(report.title)}`, ...report.lines.map(escapeMarkdown)];
  if (report.matrix.rows.length > 0) {
    blocks.push(`${part} ${escapeMarkdown(report.headings.matrix)}`, tableMarkdown(report.matrix));
  }
  blocks.push(...report.matrixNotes.map(escapeMarkdown));
  if (report.callouts.length > 0) {
    blocks.push(
      `${part} ${escapeMarkdown(report.headings.callouts)}`,
      ...report.callouts.map((callout) => calloutMarkdown(callout, report.marks)),
    );
  }
  if (report.figures) {
    blocks.push(
      `${part} ${escapeMarkdown(report.headings.figures)}`,
      tableMarkdown(report.figures),
    );
    blocks.push(...report.figureNotes.map(escapeMarkdown));
  }
  return `${blocks.join('\n\n')}\n`;
}
