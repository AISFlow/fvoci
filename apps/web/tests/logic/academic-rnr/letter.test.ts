/**
 * The response letter in its four forms: LaTeX (every character TeX
 * reserves escaped, braces and environments balanced, the engines told
 * apart, Hangul given kotex), Word (well-formed parts, the comment's
 * paragraph shaded and bordered in the order Word reads its properties),
 * Hangul (opened by rhwp: the cover, the three-column table, its header
 * repeated) and Markdown (read back as what was written).
 */
import { HwpDocument } from '@rhwp/core';
import { SaxesParser } from 'saxes';
import { describe, expect, it } from 'vitest';

import { readMarkdown } from '../../../src/lib/editor/markdown-paste.ts';
import type { RnrEntry } from '../../../src/lib/features/academic-rnr/coverage.ts';
import { letterDocx } from '../../../src/lib/features/academic-rnr/export/docx.ts';
import { letterHwpx, sectionXml } from '../../../src/lib/features/academic-rnr/export/hwpx.ts';
import { escapeTex, letterLatex } from '../../../src/lib/features/academic-rnr/export/latex.ts';
import {
  letterFileStem,
  letterOf,
  type LetterMeta,
} from '../../../src/lib/features/academic-rnr/export/letter.ts';
import {
  escapeMarkdown,
  letterMarkdown,
} from '../../../src/lib/features/academic-rnr/export/markdown.ts';
import { letterFile } from '../../../src/lib/features/academic-rnr/output.ts';
import { listZipMembers, readZipMember } from '../../../tools/zip.ts';
import { startRhwp } from '../../support/hwp-files.ts';

const RESERVED = '\\ { } % $ # _ & ^ ~';

const entry = (code: string, patch: Partial<RnrEntry> = {}): RnrEntry => ({
  cardId: code,
  code,
  title: `Title of ${code}`,
  source: 'reviewer1',
  severity: 'major',
  stage: 'todo',
  location: '',
  owner: undefined,
  sections: { comment: `Comment of ${code}.`, response: '', changes: '' },
  read: true,
  ...patch,
});

const ENTRIES: RnrEntry[] = [
  entry('AE.1', {
    source: 'associate',
    sections: { comment: 'Clarify the contribution.', response: 'We rewrote §1.', changes: '' },
    stage: 'answered',
  }),
  entry('R1.1', {
    title: 'Endogeneity & 100% of firms',
    sections: {
      comment: `Use ${RESERVED} and “quotes” — 5–10 cases, β ≥ 0.\n\nSecond paragraph.`,
      response: 'We now control for lagged returns_{t-1}.\nLine two of it.\n\n[1] A new paragraph.',
      changes: 'Table 5: β ≥ 0 -- see p.~3 (p < 0.05).',
    },
    location: 'p. 14, §3.2',
  }),
  entry('R1.2', { severity: 'minor' }),
  entry('R2.1', {
    source: 'reviewer2',
    severity: 'editorial',
    sections: { comment: '', response: '', changes: '' },
  }),
];

const META: LetterMeta = {
  journal: 'J. Applied Accounting & Finance',
  manuscriptId: 'JAAI-2026-0142',
  manuscriptTitle: 'CEO Overconfidence',
  round: 2,
  opening: 'Dear Editor,\n\nWe thank you.',
  language: 'en',
};

const english = letterOf(ENTRIES, META);
const korean = letterOf(ENTRIES, { ...META, language: 'ko' });

describe('the letter', () => {
  it('groups the items by source, takes the title where a comment is missing', () => {
    expect(
      english.groups.map((group) => [group.heading, group.items.map((one) => one.code)]),
    ).toEqual([
      ['Associate Editor', ['AE.1']],
      ['Reviewer 1', ['R1.1', 'R1.2']],
      ['Reviewer 2', ['R2.1']],
    ]);
    expect(english.groups[2]?.items[0]?.comment).toBe('Title of R2.1');
    expect(korean.groups[1]?.heading).toBe('심사위원 1');
  });

  it('is named by the manuscript', () => {
    expect(letterFileStem(META)).toBe('response-letter-JAAI-2026-0142');
    expect(letterFileStem({ ...META, manuscriptId: ' ' })).toBe('response-letter');
  });
});

describe('LaTeX', () => {
  it('escapes every character TeX reserves', () => {
    expect(escapeTex(RESERVED)).toBe(
      '\\textbackslash{} \\{ \\} \\% \\$ \\# \\_ \\& \\textasciicircum{} \\textasciitilde{}',
    );
  });

  it('keeps typed hyphens, commas and backquotes as typed, and drops control characters', () => {
    expect(escapeTex('a--b,,c`d')).toBe('a-{}-b,{},c\\textasciigrave{}d');
    expect(escapeTex('a\u0000b\u0007c\u009fd')).toBe('abcd');
    expect(escapeTex('“x” ‘y’ – — …')).toBe("``x'' `y' -- --- \\ldots{}");
    expect(escapeTex('β ≥ 0 × 2')).toBe(
      '\\ensuremath{\\beta} \\ensuremath{\\geq} 0 \\ensuremath{\\times} 2',
    );
  });

  const tex = letterLatex(english);

  it('balances its braces and its environments', () => {
    const unescaped = tex.replace(/\\[{}]/g, '');
    expect(unescaped.split('{').length).toBe(unescaped.split('}').length);
    const begins = [...tex.matchAll(/\\begin\{(\w+)\}/g)].map((match) => match[1]);
    const ends = [...tex.matchAll(/\\end\{(\w+)\}/g)].map((match) => match[1]);
    expect(begins.sort()).toEqual(ends.sort());
    expect(tex.trimEnd().endsWith('\\end{document}')).toBe(true);
  });

  it('tells the engines apart, and brings kotex only for Hangul', () => {
    expect(tex).toContain('\\ifPDFTeX');
    expect(tex).toContain('\\usepackage{fontspec}');
    expect(tex).not.toContain('kotex');
    expect(letterLatex(korean)).toContain('\\usepackage{kotex}');
    expect(tex).not.toMatch(/xcolor|tcolorbox|mdframed/);
  });

  it('writes what pdflatex cannot set through \\rnrchar, and composes what was typed apart', () => {
    expect(escapeTex('Nguy\u1ec5n')).toBe('Nguy\\rnrchar{\u1ec5}{\\~{\\^{e}}}n');
    expect(escapeTex('ok \u{1f600}')).toBe('ok \\rnrchar{\u{1f600}}{\\textsf{[U+1F600]}}');
    expect(escapeTex('\u041f')).toBe('\\rnrchar{\u041f}{\\textsf{[U+041F]}}');
    // As macOS writes them: a letter and its accent, the jamo of a syllable.
    expect(escapeTex('Cafe\u0301 M\u00fcller')).toBe('Caf\u00e9 M\u00fcller');
    expect(escapeTex('\u1112\u1161\u11ab')).toBe('\ud55c');
    expect(tex).toContain('  \\DeclareRobustCommand{\\rnrchar}[2]{#2}\n\\else');
    expect(tex).toContain('  \\ifXeTeX\n    \\DeclareRobustCommand{\\rnrchar}[2]{\\ifnum');
    expect(tex).toContain('  \\else\n    \\DeclareRobustCommand{\\rnrchar}[2]{#1}\n  \\fi\n\\fi');
  });

  it('brings kotex for any CJK: Hanja alone, a circled number, corner brackets', () => {
    for (const comment of ['\u7814\u7a76', 'Note \u2460.', '\u300cquoted\u300d', '\u321c Acme']) {
      const sections = { comment, response: '', changes: '' };
      expect(letterLatex(letterOf([entry('R1.1', { sections })], META))).toContain(
        '\\usepackage{kotex}',
      );
    }
  });

  it('writes each item: its heading, the comment quoted, the response, the location', () => {
    expect(tex).toContain('\\rnritem{R1.1 --- Endogeneity \\& 100\\% of firms [Major]}');
    expect(tex).toContain(
      '\\rnrlabel{Response.}We now control for lagged returns\\_\\{t-1\\}.\\\\\nLine two of it.',
    );
    expect(tex).toContain('{}[1] A new paragraph.');
    expect(tex).toContain('\\rnrlabel{Location in the manuscript:}p. 14, \\S{}3.2');
    expect(tex).toContain('\\rnrlabel{Response.}\\textit{(Response to be written.)}');
    expect(tex).toContain('\\textbf{Journal:} J. Applied Accounting \\& Finance');
  });
});

/** Parses `xml`, failing on anything not well-formed; gives the names of its elements. */
function elements(xml: string): string[] {
  const names: string[] = [];
  const parser = new SaxesParser({ xmlns: false });
  parser.on('opentag', (tag) => names.push(tag.name));
  parser.on('error', (error) => {
    throw error;
  });
  parser.write(xml).close();
  return names;
}

describe('Word', () => {
  const docx = Buffer.from(letterDocx(english));

  it('is a package of well-formed parts', () => {
    const members = listZipMembers(docx);
    expect(members).toEqual(
      expect.arrayContaining([
        '[Content_Types].xml',
        '_rels/.rels',
        'word/document.xml',
        'word/styles.xml',
      ]),
    );
    for (const name of members) elements(readZipMember(docx, name).toString('utf8'));
  });

  it('holds the text escaped, the response bold-labelled and the location', () => {
    const xml = readZipMember(docx, 'word/document.xml').toString('utf8');
    expect(xml).toContain('Endogeneity &amp; 100% of firms');
    expect(xml).toContain('&lt;');
    expect(xml).toMatch(/<w:b\/><w:bCs\/><\/w:rPr><w:t xml:space="preserve">Response\. <\/w:t>/);
    expect(xml).toContain('p. 14, §3.2');
    expect(xml).toContain('<w:pStyle w:val="RefereeComment"/>');
  });

  it('shades and borders the comment, its properties in the order Word reads them', () => {
    const styles = readZipMember(docx, 'word/styles.xml').toString('utf8');
    const comment =
      /<w:style [^>]*w:styleId="RefereeComment"[\s\S]*?<\/w:style>/.exec(styles)?.[0] ?? '';
    const paragraph = /<w:pPr>([\s\S]*?)<\/w:pPr>/.exec(comment)?.[1] ?? '';
    const order = [...paragraph.matchAll(/<w:(\w+)/g)].map((match) => match[1]);
    const known = ['pStyle', 'keepNext', 'pBdr', 'shd', 'spacing', 'ind', 'jc', 'outlineLvl'];
    const seen = order.filter((name) => known.includes(name ?? ''));
    expect(seen).toEqual([...seen].sort((a, b) => known.indexOf(a ?? '') - known.indexOf(b ?? '')));
    expect(seen).toEqual(expect.arrayContaining(['pBdr', 'shd']));
  });
});

describe('Hangul', () => {
  const hwpx = Buffer.from(letterHwpx(korean));

  it('starts with its mimetype, stored, and holds well-formed parts', () => {
    const members = listZipMembers(hwpx);
    expect(members[0]).toBe('mimetype');
    expect(readZipMember(hwpx, 'mimetype').toString('utf8')).toBe('application/hwp+zip');
    for (const name of members.filter((one) => one.endsWith('.xml') || one.endsWith('.hpf'))) {
      elements(readZipMember(hwpx, name).toString('utf8'));
    }
    const section = readZipMember(hwpx, 'Contents/section0.xml').toString('utf8');
    expect(section).toContain('repeatHeader="1"');
    expect(section.match(/<hp:tc /g)).toHaveLength(3 * (1 + ENTRIES.length));
  });

  it('opens in rhwp with its cover, its three columns and every item', () => {
    startRhwp();
    const document = new HwpDocument(hwpx);
    try {
      expect(document.pageCount()).toBeGreaterThanOrEqual(1);
      const text = Array.from({ length: document.pageCount() }, (_, page) =>
        document.renderPageSvg(page),
      )
        .join('')
        .replace(/<[^>]+>/g, '');
      for (const word of [
        '심사의견에',
        '항목·심사자',
        '수정',
        '원고',
        'AE.1',
        'R1.1',
        'R2.1',
        '(답변',
      ]) {
        expect(text.replace(/\s/g, '')).toContain(word.replace(/\s/g, ''));
      }
      expect(document.getTextInCell(0, 7, 0, 1, 0, 0, 40)).toBe('수정 및 답변 내용');
    } finally {
      document.free();
    }
  });
});

describe('Markdown', () => {
  it('escapes what Markdown reads as markup, at the start of a line too', () => {
    expect(escapeMarkdown('a*b*_c_ [d] <e> |f| ~g~ &h;')).toBe(
      'a\\*b\\*\\_c\\_ \\[d\\] \\<e\\> \\|f\\| \\~g\\~ \\&h;',
    );
    expect(escapeMarkdown('1. one\n- two\n# three')).toBe('1\\. one\n\\- two\n\\# three');
  });

  it('reads back as what was written', () => {
    const markdown = letterMarkdown(english);
    const text = JSON.stringify(readMarkdown(markdown).content);
    expect(text).toContain('Endogeneity & 100% of firms [Major]');
    expect(text).toContain(RESERVED.replaceAll('\\', '\\\\'));
    expect(text).toContain('[1] A new paragraph.');
    expect(markdown).toContain('> Clarify the contribution.');
  });
});

describe('files', () => {
  it('are made of each kind with its type', () => {
    expect(letterFile('tex', english).type).toBe('application/x-tex');
    expect(letterFile('md', english).type).toBe('text/markdown');
    expect(letterFile('docx', english).type).toContain('wordprocessingml');
    expect(letterFile('hwpx', english).type).toBe('application/hwp+zip');
  });
});

describe('what a letter may hold that its files may not (R1 review)', () => {
  const one = (patch: Partial<RnrEntry>, meta: Partial<LetterMeta> = {}) =>
    letterOf([entry('R1.1', patch)], { ...META, ...meta });

  it('leaves half characters and noncharacters out of TeX, and lines of control characters alone', () => {
    expect(escapeTex('a\ud800b\udc00c\ufffed\uffffe\u{1d400}')).toBe(
      'abcde\\rnrchar{\u{1d400}}{\\textsf{[U+1D400]}}',
    );
    const tex = letterLatex(
      one({
        sections: {
          comment: '\u0007\nThe point.\n\u0001',
          response: '\u0002\nAnswer.',
          changes: '\u0003\n\u0004',
        },
      }),
    );
    expect(tex).toContain('\\begin{rnrcomment}\nThe point.\n\\end{rnrcomment}');
    expect(tex).toContain('\\rnrlabel{Response.}Answer.\n');
    expect(tex).not.toMatch(/(?:^|\n)\\\\/);
    const blank = letterLatex(
      one({ sections: { comment: 'C.', response: '\u0005', changes: '' } }),
    );
    expect(blank).toContain('\\rnrlabel{Response.}\\textit{(Response to be written.)}');
  });

  it('writes a field of one line on one line in Markdown, and no character it cannot hold', () => {
    expect(escapeMarkdown('a\u0000b\ud800c\uffffd\r\ne\u000bf')).toBe('abcd\nef');
    const md = letterMarkdown(
      one(
        { title: 'Two\nlines', location: 'p. 3,\n    ## line 4\t(top)' },
        { journal: 'J\nof\tX', manuscriptId: 'ID\r\n1' },
      ),
    );
    expect(md).toContain('### R1.1 — Two lines \\[Major\\]\n');
    expect(md).toContain('**Location in the manuscript:** p. 3, ## line 4 (top)\n');
    expect(md).toContain('**Journal:** J of X  \n');
    expect(md).toContain('**Manuscript:** ID 1 — CEO Overconfidence');
  });

  it('gives Hanja a line as wide as Hangul in the Hangul file, and says the letter’s language', () => {
    const cell = (comment: string): number => {
      const xml = sectionXml(
        one({ sections: { comment, response: '', changes: '' } }, { language: 'ko' }),
      );
      const height =
        /<hp:cellAddr colAddr="0" rowAddr="1"\/><hp:cellSpan[^>]*\/><hp:cellSz width="\d+" height="(\d+)"/.exec(
          xml,
        );
      return Number(height?.[1]);
    };
    expect(cell('漢'.repeat(300))).toBe(cell('한'.repeat(300)));
    expect(cell('豈'.repeat(300))).toBe(cell('한'.repeat(300)));
    const language = (letter: ReturnType<typeof one>): string =>
      readZipMember(Buffer.from(letterHwpx(letter)), 'Contents/content.hpf').toString('utf8');
    expect(language(one({}))).toContain('<opf:language>en</opf:language>');
    expect(language(one({}, { language: 'ko' }))).toContain('<opf:language>ko</opf:language>');
  });
});

describe('what the letter says it does not know, and a heading’s last # (CodeRabbit)', () => {
  it('says a response it did not read is not read, not to be written', () => {
    const letter = letterOf(
      [entry('R1.1', { read: false, sections: { comment: '', response: '', changes: '' } })],
      META,
    );
    for (const text of [letterMarkdown(letter), letterLatex(letter)]) {
      expect(text).toContain('(Response not read.)');
      expect(text).not.toContain('(Response to be written.)');
    }
    const ko = letterOf([entry('R1.1', { read: false })], { ...META, language: 'ko' });
    expect(letterMarkdown(ko)).toContain('(답변을 읽지 못함)');
  });

  it('keeps a heading’s last # as text', () => {
    const markdown = letterMarkdown(
      letterOf([entry('R1.1', { title: 'Check #', severity: undefined })], META),
    );
    expect(markdown).toContain('### R1.1 — Check \\#\n');
    expect(JSON.stringify(readMarkdown(markdown).content)).toContain('R1.1 — Check #');
  });

  it('escapes a heading’s last # once, so that it reads back as it was', () => {
    for (const [code, title, heading] of [
      ['', '#', '#'],
      ['R1.1', 'Check ##', 'R1.1 — Check ##'],
      ['R1.1', 'C\\#', 'R1.1 — C\\#'],
    ] as const) {
      const markdown = letterMarkdown(
        letterOf([entry(code, { title, severity: undefined })], META),
      );
      expect(JSON.stringify(readMarkdown(markdown).content)).toContain(JSON.stringify(heading));
    }
  });

  it('prints in xelatex the character its font has, and the fallback where it has none', () => {
    expect(letterLatex(english)).toContain(
      '\\DeclareRobustCommand{\\rnrchar}[2]{\\ifnum\\XeTeXcharclass`#1=0 \\begingroup\\selectfont\\iffontchar\\font`#1 \\endgroup#1\\else\\endgroup#2\\fi\\else#1\\fi}',
    );
  });
});
