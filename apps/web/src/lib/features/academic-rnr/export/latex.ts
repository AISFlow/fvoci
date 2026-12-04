/**
 * The response letter as a standalone LaTeX document that `pdflatex` and
 * `xelatex` both compile: the engine is told apart by `iftex` (the input
 * encoding and T1 fonts for one, `fontspec` for the other), Hangul brings
 * `kotex` (which serves both), and the look is made of the kernel's own
 * `quote` and of a few macros defined in the preamble: no `xcolor`, no
 * `tcolorbox`, nothing outside a basic TeX distribution's packages.
 *
 * Every character TeX reserves is written as text, a paragraph at a time
 * (its lines kept with `\\`); what a `.tex` file cannot hold (a control
 * character) is dropped; typographic quotes and dashes become TeX's own,
 * and the few symbols a reviewer types that T1 lacks (≤, ≥, ±, ×, Greek
 * letters) are set as mathematics, which both engines draw. Any CJK in the
 * letter (Hanja alone, ①, 「」 too) brings `kotex`, and a character pdflatex
 * cannot set otherwise goes through `\rnrchar` (tex-chars.ts).
 */
import {
  itemHeading,
  manuscriptLine,
  paragraphsOf,
  writable,
  type Letter,
  type LetterItem,
} from './letter.ts';
import { CJK, otherChar, settable } from './tex-chars.ts';

const RESERVED: Record<string, string> = {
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
  '<': '\\textless{}',
  '>': '\\textgreater{}',
  '|': '\\textbar{}',
};

/** Characters typed as text that TeX writes its own way. */
const TYPOGRAPHIC: Record<string, string> = {
  '“': '``',
  '”': "''",
  '‘': '`',
  '’': "'",
  '–': '--',
  '—': '---',
  '…': '\\ldots{}',
  '§': '\\S{}',
  '¶': '\\P{}',
  '°': '\\textdegree{}',
  '€': '\\texteuro{}',
  '•': '\\textbullet{}',
};

const MATH: Record<string, string> = {
  '≤': '\\leq',
  '≥': '\\geq',
  '≠': '\\neq',
  '±': '\\pm',
  '×': '\\times',
  '÷': '\\div',
  '−': '-',
  '→': '\\rightarrow',
  '←': '\\leftarrow',
  '≈': '\\approx',
  '∞': '\\infty',
  α: '\\alpha',
  β: '\\beta',
  γ: '\\gamma',
  δ: '\\delta',
  ε: '\\varepsilon',
  θ: '\\theta',
  λ: '\\lambda',
  μ: '\\mu',
  π: '\\pi',
  ρ: '\\rho',
  σ: '\\sigma',
  τ: '\\tau',
  φ: '\\phi',
  χ: '\\chi',
  ψ: '\\psi',
  ω: '\\omega',
  Δ: '\\Delta',
  Σ: '\\Sigma',
  Ω: '\\Omega',
};

/**
 * One line of text as TeX writes it. Two hyphens or commas typed stay two
 * (TeX would join them into a dash or a low quote), and a backquote stays
 * one (TeX would make it an opening quote).
 */
export function escapeTex(text: string): string {
  // Composed first: a letter and its accent typed apart (as macOS writes them) are one character.
  // A tab and a line's end are a space here; what no file of the letter holds is left out.
  const chars = Array.from(text.normalize('NFC').replace(/[\t\n\r]/g, ' ')).filter(writable);
  let out = '';
  chars.forEach((char, at) => {
    const math = MATH[char];
    if ((char === '-' || char === ',') && chars[at + 1] === char) out += `${char}{}`;
    else if (char === '`') out += '\\textasciigrave{}';
    else if (math) out += `\\ensuremath{${math}}`;
    else out += RESERVED[char] ?? TYPOGRAPHIC[char] ?? (settable(char) ? char : otherChar(char));
  });
  return out;
}

/** A line that `\\` before it would read into (`*` its starred form, `[` its argument): `{}` first. */
const lineStart = (tex: string): string => (/^[*[]/.test(tex) ? `{}${tex}` : tex);

/**
 * A paragraph: its lines escaped, apart by `\\`. A line that escapes to
 * nothing (control characters alone) is left out: `\\` with no line before
 * it is an error ("There's no line here to end").
 */
function paragraphTex(text: string): string {
  return text
    .split('\n')
    .map(escapeTex)
    .filter((line) => line.trim() !== '')
    .map(lineStart)
    .join('\\\\\n');
}

/** The paragraphs of a text as TeX writes them, those that escape to nothing left out. */
const texParagraphs = (text: string): string[] =>
  paragraphsOf(text)
    .map(paragraphTex)
    .filter((one) => one !== '');

const paragraphs = (text: string): string => texParagraphs(text).join('\n\n');

/** The preamble: the engines told apart, `kotex` where there is CJK, the letter's macros. */
function preamble(cjk: boolean): string[] {
  return [
    '\\documentclass[11pt,a4paper]{article}',
    '\\usepackage{iftex}',
    '\\ifPDFTeX',
    '  \\usepackage[utf8]{inputenc}',
    '  \\usepackage[T1]{fontenc}',
    '  \\usepackage{textcomp}',
    '  \\DeclareRobustCommand{\\rnrchar}[2]{#2}',
    '\\else',
    '  \\usepackage{fontspec}',
    // xelatex prints a character of the text font's (class 0) where that font has it, else
    // what pdflatex prints. The font is asked after \selectfont, in a group: after Hangul,
    // kotex's font is the current one. A character kotex sets (★, jamo) is printed as it is.
    '  \\ifXeTeX',
    '    \\DeclareRobustCommand{\\rnrchar}[2]{\\ifnum\\XeTeXcharclass`#1=0 \\begingroup\\selectfont\\iffontchar\\font`#1 \\endgroup#1\\else\\endgroup#2\\fi\\else#1\\fi}',
    '  \\else',
    '    \\DeclareRobustCommand{\\rnrchar}[2]{#1}',
    '  \\fi',
    '\\fi',
    ...(cjk ? ['\\usepackage{kotex}'] : []),
    '\\usepackage[margin=25mm]{geometry}',
    '\\usepackage{parskip}',
    '\\newcommand{\\rnrsource}[1]{\\section*{#1}}',
    '\\newcommand{\\rnritem}[1]{\\subsection*{#1}}',
    '\\newenvironment{rnrcomment}{\\begin{quote}\\small\\itshape}{\\end{quote}}',
    '\\newcommand{\\rnrlabel}[1]{\\textbf{#1}\\enspace}',
    '\\newenvironment{rnrchange}{\\begin{quote}\\small}{\\end{quote}}',
  ];
}

function itemTex(letter: Letter, item: LetterItem): string[] {
  const { words } = letter;
  const response = texParagraphs(item.response);
  const said =
    response.length > 0 ? response.join('\n\n') : `\\textit{${escapeTex(item.unanswered)}}`;
  const out = [
    `\\rnritem{${escapeTex(itemHeading(item))}}`,
    '\\begin{rnrcomment}',
    paragraphs(item.comment),
    '\\end{rnrcomment}',
    `\\rnrlabel{${escapeTex(`${words.response}.`)}}${said}`,
    '',
  ];
  if (item.location) {
    out.push(`\\rnrlabel{${escapeTex(`${words.location}:`)}}${escapeTex(item.location)}`, '');
  }
  if (item.changes.trim() !== '') {
    out.push(`\\rnrlabel{${escapeTex(`${words.changes}:`)}}`, '\\begin{rnrchange}');
    out.push(paragraphs(item.changes), '\\end{rnrchange}', '');
  }
  return out;
}

/** The letter as a `.tex` document. */
export function letterLatex(letter: Letter): string {
  const { meta, words } = letter;
  const details = [
    meta.journal.trim()
      ? `\\textbf{${escapeTex(words.journal)}:} ${escapeTex(meta.journal.trim())}`
      : '',
    manuscriptLine(meta)
      ? `\\textbf{${escapeTex(words.manuscript)}:} ${escapeTex(manuscriptLine(meta))}`
      : '',
    `\\textbf{${escapeTex(words.round)}:} ${escapeTex(words.rounds[meta.round])}`,
  ].filter((line) => line !== '');
  const body = [
    '\\begin{document}',
    `\\begin{center}{\\Large\\bfseries ${escapeTex(words.title)}\\par}\\end{center}`,
    details.join('\\\\\n'),
    '',
    ...texParagraphs(meta.opening).flatMap((one) => [one, '']),
    ...letter.groups.flatMap((group) => [
      `\\rnrsource{${escapeTex(group.heading)}}`,
      '',
      ...group.items.flatMap((item) => itemTex(letter, item)),
    ]),
    '\\end{document}',
    '',
  ];
  // Read from what is written: no text of the letter is left out of the question.
  return [...preamble(body.some((line) => CJK.test(line))), '', ...body].join('\n');
}
