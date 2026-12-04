/**
 * The response letter in Markdown, for a file or the clipboard: a heading
 * for the letter, its particulars, a heading for each source and each
 * item, the comment quoted, the response after "Response.", the change to
 * the manuscript quoted after where it was made. Every character Markdown
 * would read as markup is escaped, so that what was written is what reads.
 */
import {
  itemHeading,
  manuscriptLine,
  paragraphsOf,
  writable,
  type Letter,
  type LetterItem,
} from './letter.ts';

/**
 * `text` with what Markdown reads as markup escaped, at the start of a line
 * too, and what no file of the letter holds left out (`writable`).
 */
export function escapeMarkdown(text: string): string {
  return Array.from(text.replace(/\r\n?/g, '\n'))
    .filter(writable)
    .join('')
    .replace(/[\\`*_[\]<>|~&]/g, (char) => `\\${char}`)
    .replace(/^(\s*)(\d+)([.)])/gm, '$1$2\\$3')
    .replace(/^(\s*)([-=+#!])/gm, '$1\\$2');
}

/** A field of one line (a heading, a place, a name): a run of spaces with a line end or a tab in it is one space. */
const oneLine = (text: string): string =>
  escapeMarkdown(text.replace(/\s+/g, (run) => (/[\r\n\t]/.test(run) ? ' ' : run)));

/**
 * A heading's text: one line, the run of # at its end with its first one
 * escaped (CommonMark reads a run after a space as the heading's close; one
 * after a character, the escaped #, is text). A run that the line's start
 * escaped already (an odd count of \\ before it) is left as it is.
 */
function headingText(text: string): string {
  const line = oneLine(text).trimEnd();
  let at = line.length;
  while (at > 0 && line[at - 1] === '#') at -= 1;
  let slashes = 0;
  while (at - slashes > 0 && line[at - slashes - 1] === '\\') slashes += 1;
  if (at === line.length || slashes % 2 === 1) return line;
  return `${line.slice(0, at)}\\${line.slice(at)}`;
}

/** A paragraph with its lines kept: a line's end a hard break. */
const paragraph = (text: string): string => escapeMarkdown(text).split('\n').join('  \n');

const quoted = (text: string): string =>
  paragraphsOf(text)
    .map((one) => paragraph(one).replace(/^/gm, '> '))
    .join('\n>\n');

function itemMarkdown(letter: Letter, item: LetterItem): string {
  const { words } = letter;
  const response = paragraphsOf(item.response);
  const out = [`### ${headingText(itemHeading(item))}`, '', quoted(item.comment), ''];
  const said =
    response.length > 0 ? response.map(paragraph) : [`*${escapeMarkdown(item.unanswered)}*`];
  out.push(
    `**${escapeMarkdown(words.response)}.** ${said[0] ?? ''}`,
    '',
    ...said.slice(1).flatMap((one) => [one, '']),
  );
  if (item.location) {
    out.push(`**${escapeMarkdown(words.location)}:** ${oneLine(item.location)}`, '');
  }
  if (item.changes.trim() !== '') {
    out.push(`**${escapeMarkdown(words.changes)}:**`, '', quoted(item.changes), '');
  }
  return out.join('\n');
}

/** The letter in Markdown. */
export function letterMarkdown(letter: Letter): string {
  const { meta, words } = letter;
  const details = [
    meta.journal.trim()
      ? `**${escapeMarkdown(words.journal)}:** ${oneLine(meta.journal.trim())}`
      : '',
    manuscriptLine(meta)
      ? `**${escapeMarkdown(words.manuscript)}:** ${oneLine(manuscriptLine(meta))}`
      : '',
    `**${escapeMarkdown(words.round)}:** ${escapeMarkdown(words.rounds[meta.round])}`,
  ].filter((line) => line !== '');
  const out = [`# ${escapeMarkdown(words.title)}`, '', details.join('  \n'), ''];
  for (const one of paragraphsOf(meta.opening)) out.push(paragraph(one), '');
  for (const group of letter.groups) {
    out.push(`## ${headingText(group.heading)}`, '');
    for (const item of group.items) out.push(itemMarkdown(letter, item));
  }
  return `${out
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trimEnd()}\n`;
}
