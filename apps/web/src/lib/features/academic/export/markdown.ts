/**
 * A table as Markdown, to put into a page or a card body: the caption in
 * bold, a GitHub table (its header rows joined into the one row Markdown
 * has), and the notes as paragraphs. Every character Markdown would read as
 * markup (the stars of significance among them) is escaped.
 */
import { widthOf, type AcademicTable, type TableCell } from '../table/model.ts';

/** `text` with Markdown's markup characters escaped, on one line. */
export function escapeMarkdown(text: string): string {
  return text.replace(/[\\`*_[\]|<>~#]/g, (char) => `\\${char}`).replace(/\s*\n\s*/g, ' ');
}

const cellText = (value: TableCell): string => escapeMarkdown(`${value.text}${value.stars ?? ''}`);

/** The header rows as one: the texts of each column joined by a space. */
function headerRow(table: AcademicTable): string[] {
  return Array.from({ length: widthOf(table) }, (_, column) =>
    table.head
      .map((row) => (row[column] ? cellText(row[column]) : ''))
      .filter(Boolean)
      .join(' '),
  );
}

const line = (cells: readonly string[]): string => `| ${cells.join(' | ')} |`;

export function tableMarkdown(table: AcademicTable): string {
  const width = widthOf(table);
  const parts = [
    `**${escapeMarkdown(table.caption)}**`,
    [
      line(headerRow(table)),
      line(Array.from({ length: width }, () => '---')),
      ...table.body.map((row) =>
        line(
          Array.from({ length: width }, (_, column) => (row[column] ? cellText(row[column]) : '')),
        ),
      ),
    ].join('\n'),
    ...table.notes.map(escapeMarkdown),
  ];
  return parts.join('\n\n');
}
