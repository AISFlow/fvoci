/**
 * A table as LaTeX with `booktabs`: `\toprule` over the header, `\midrule`
 * under it, `\bottomrule` under the body, no vertical rules; the caption
 * above, the notes in a footnote-sized block below. Stars are raised
 * (`$^{***}$`), every character TeX reserves is escaped, what a `.tex` file
 * cannot hold (control characters) is dropped, and a table with Hangul says
 * that it needs `kotex`.
 *
 * A line that starts with `*` or `[` after `\\` (or a rule) would be read as
 * its starred form or its optional argument: the first star of a legend
 * `***, **, *` lost, `[t-1] size` a length. Such a line starts with `{}`.
 */
import { widthOf, type AcademicTable, type Align, type TableCell } from '../table/model.ts';

const TEX_ESCAPES: Record<string, string> = {
  '\\': '\\textbackslash{}',
  '&': '\\&',
  '%': '\\%',
  $: '\\$',
  '#': '\\#',
  _: '\\_',
  '{': '\\{',
  '}': '\\}',
  '~': '\\textasciitilde{}',
  '^': '\\textasciicircum{}',
};

/** Whether a `.tex` file may hold `char`: not a control character (TeX's "invalid character"), a tab aside. */
function printable(char: string): boolean {
  const code = char.charCodeAt(0);
  return code === 0x9 || (code >= 0x20 && code !== 0x7f);
}

/** `text` with every character TeX reserves written as text, on one line, and nothing a `.tex` file cannot hold. */
export function escapeTex(text: string): string {
  const oneLine = text.replace(/\s*(?:\r\n?|\n)\s*/g, ' ');
  return Array.from(oneLine)
    .filter(printable)
    .join('')
    .replace(/[\\&%$#_{}~^]/g, (char) => TEX_ESCAPES[char] ?? char);
}

/** A line of TeX that `\\` or a rule before it would read into: `{}` first when it starts with `*` or `[`. */
const lineStart = (tex: string): string => (/^\s*[*[]/.test(tex) ? `{}${tex}` : tex);

const HANGUL = /[\u1100-\u11ff\u3130-\u318f\uac00-\ud7af]/;

const texCell = (value: TableCell | undefined): string => {
  if (!value) return '';
  const stars = value.stars ? `$^{${value.stars}}$` : '';
  return `${escapeTex(value.text)}${stars}`;
};

const COLUMN: Record<Align, string> = { left: 'l', center: 'c', right: 'r' };

/** FNV-1a's 32-bit hash of `text`, in base 36. */
function fingerprint(text: string): string {
  let hash = 0x811c9dc5;
  for (let at = 0; at < text.length; at += 1) {
    hash = Math.imul(hash ^ text.charCodeAt(at), 0x01000193) >>> 0;
  }
  return hash.toString(36);
}

/**
 * A label for `\label`, from the caption: its ASCII letters and digits,
 * hyphens between, and where it has letters past ASCII (a Korean caption),
 * a fingerprint of the whole caption, so two such captions are two labels.
 */
export function texLabel(caption: string): string {
  const decomposed = caption.normalize('NFKD');
  const words = decomposed
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
  const foreign = Array.from(decomposed).some(
    (char) => char > '\u007f' && /[\p{L}\p{N}]/u.test(char),
  );
  const mark = foreign ? `-${fingerprint(caption.normalize('NFC').trim())}` : '';
  return `tab:${words || 'table'}${mark}`;
}

/** "Table 3. ", "표 1. ", "Table A2: ": the number a caption starts with. */
const NUMBERED = /^\s*(?:table|tab\.|표|<표>|〈표〉)\s*[a-z]?\d+(?:[.-]\d+)*(?:\s*[.:]\s*|\s+)/iu;

/** The caption as `\caption` takes it: without the number it starts with, since `\caption` prints its own. */
export function captionText(caption: string): string {
  return caption.replace(NUMBERED, '').trim() || caption.trim();
}

export function tableLatex(table: AcademicTable, label: string = texLabel(table.caption)): string {
  const width = widthOf(table);
  const row = (cells: readonly TableCell[]): string =>
    `${lineStart(Array.from({ length: width }, (_, column) => texCell(cells[column])).join(' & '))} \\\\`;
  const everything = [
    table.caption,
    ...table.notes,
    ...[...table.head, ...table.body].flat().map((c) => c.text),
  ];
  const korean = everything.some((text) => HANGUL.test(text));
  return [
    '% \\usepackage{booktabs}',
    ...(korean ? ['% \\usepackage{kotex}'] : []),
    '\\begin{table}[htbp]',
    '\\centering',
    `\\caption{${escapeTex(captionText(table.caption))}}`,
    `\\label{${label}}`,
    `\\begin{tabular}{${table.align.map((align) => COLUMN[align]).join('')}}`,
    '\\toprule',
    ...table.head.map(row),
    '\\midrule',
    ...table.body.map(row),
    '\\bottomrule',
    '\\end{tabular}',
    ...(table.notes.length > 0
      ? [
          '\\par\\medskip',
          '\\begin{minipage}{0.95\\linewidth}\\footnotesize',
          table.notes.map((note) => lineStart(escapeTex(note))).join(' \\\\\n'),
          '\\end{minipage}',
        ]
      : []),
    '\\end{table}',
    '',
  ].join('\n');
}

/** The LaTeX of the tables, one after another, each with a label of its own. */
export function tablesLatex(tables: readonly AcademicTable[]): string {
  const taken = new Set<string>();
  return tables
    .map((table) => {
      const base = texLabel(table.caption);
      let label = base;
      for (let copy = 2; taken.has(label); copy += 1) label = `${base}-${copy}`;
      taken.add(label);
      return tableLatex(table, label);
    })
    .join('\n');
}
