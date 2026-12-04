/**
 * A decision letter read from a file in the browser: plain text (UTF-8 or
 * EUC-KR), a Word document whose comments are an automatic list, and a
 * Hangul one whose paragraphs are numbered by their shape; parts stored or
 * deflated; and the files refused: too large, of another kind, a part whose
 * size or sum lies, a document type.
 */
import { describe, expect, it } from 'vitest';

import {
  MAX_LETTER_CHARS,
  readDecisionLetter,
} from '../../../src/lib/features/academic-rnr/parse/decision-letter.ts';
import {
  letterKind,
  letterText,
  MAX_LETTER_BYTES,
  plainText,
  readLetterFile,
} from '../../../src/lib/features/academic-rnr/parse/letter-file.ts';
import {
  packageText,
  paragraphsOf,
} from '../../../src/lib/features/academic-rnr/parse/package-text.ts';
import { zip, type ZipMember } from '../../support/viewer-files.ts';

const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

const wp = (text: string, numbering = ''): string =>
  `<w:p>${numbering ? `<w:pPr>${numbering}</w:pPr>` : ''}<w:r><w:t xml:space="preserve">${text}</w:t></w:r></w:p>`;
const listed = (numId: string, level = '0'): string =>
  `<w:numPr><w:ilvl w:val="${level}"/><w:numId w:val="${numId}"/></w:numPr>`;

const NUMBERING = `${XML}<w:numbering xmlns:w="${W}">
<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum>
<w:num w:numId="3"><w:abstractNumId w:val="0"/></w:num>
<w:num w:numId="4"><w:abstractNumId w:val="1"/></w:num>
</w:numbering>`;

function docx(body: string, options: { stored?: boolean; extra?: ZipMember[] } = {}): Buffer {
  const stored = options.stored ?? false;
  return zip([
    { name: '[Content_Types].xml', data: Buffer.from(`${XML}<Types/>`), stored },
    {
      name: 'word/document.xml',
      data: Buffer.from(
        `${XML}<w:document xmlns:w="${W}"><w:body>${body}<w:sectPr/></w:body></w:document>`,
      ),
      stored,
    },
    { name: 'word/numbering.xml', data: Buffer.from(NUMBERING), stored },
    ...(options.extra ?? []),
  ]);
}

const HP = 'http://www.hancom.co.kr/hwpml/2011/paragraph';
const HH = 'http://www.hancom.co.kr/hwpml/2011/head';
const hp = (text: string, shape = '0'): string =>
  `<hp:p paraPrIDRef="${shape}"><hp:run charPrIDRef="0"><hp:t>${text}</hp:t></hp:run></hp:p>`;

function hwpx(sections: string[]): Buffer {
  const header = `${XML}<hh:head xmlns:hh="${HH}"><hh:refList><hh:paraProperties>
<hh:paraPr id="0"><hh:heading type="NONE" idRef="0" level="0"/></hh:paraPr>
<hh:paraPr id="5"><hh:heading type="NUMBER" idRef="1" level="0"/></hh:paraPr>
<hh:paraPr id="6"><hh:heading type="BULLET" idRef="1" level="0"/></hh:paraPr>
</hh:paraProperties></hh:refList></hh:head>`;
  return zip([
    { name: 'mimetype', data: Buffer.from('application/hwp+zip'), stored: true },
    { name: 'Contents/header.xml', data: Buffer.from(header) },
    ...sections.map((paragraphs, at) => ({
      name: `Contents/section${at}.xml`,
      data: Buffer.from(`${XML}<hs:sec xmlns:hs="h" xmlns:hp="${HP}">${paragraphs}</hs:sec>`),
    })),
  ]);
}

describe('a Word letter', () => {
  const body = [
    wp('Reviewer 1'),
    wp('Major comments'),
    wp('The sample is small &amp; old.', listed('3')),
    wp('Please extend it to 2024.', listed('3', '1')),
    wp('The instrument is weak.', listed('3')),
    wp('Minor comments'),
    wp('Typo on page 4.', listed('4')),
  ].join('');

  it('reads an automatic list’s items as numbered, its deeper levels and bullets as points', async () => {
    const text = await packageText(docx(body), 'docx');
    expect(text?.split('\n\n')).toEqual([
      'Reviewer 1',
      'Major comments',
      '1. The sample is small & old.',
      '- Please extend it to 2024.',
      '1. The instrument is weak.',
      'Minor comments',
      '- Typo on page 4.',
    ]);
  });

  it('gives its comments, stored or deflated alike', async () => {
    for (const stored of [false, true]) {
      const read = await letterText(docx(body, { stored }), 'decision.docx');
      expect(read.ok).toBe(true);
      const items = read.ok ? readDecisionLetter(read.text).items : [];
      expect(items.map((one) => [one.code, one.severity])).toEqual([
        ['R1.1', 'major'],
        ['R1.2', 'major'],
        ['R1.3', 'editorial'],
      ]);
      expect(items[0]?.comment).toContain('Please extend it to 2024.');
    }
  });

  it('refuses a part whose size lies, and a document type', async () => {
    const lying = zip([
      {
        name: 'word/document.xml',
        data: Buffer.from(`${XML}<w:document xmlns:w="${W}"><w:body>${body}</w:body></w:document>`),
        said: 10,
      },
    ]);
    expect(await packageText(lying, 'docx')).toBeUndefined();
    const withType = zip([
      {
        name: 'word/document.xml',
        data: Buffer.from(
          `<!DOCTYPE x [<!ENTITY e "boom">]><w:document xmlns:w="${W}"><w:body>${wp('&e;')}</w:body></w:document>`,
        ),
      },
    ]);
    const read = await letterText(withType, 'a.docx');
    expect(read).toEqual({ ok: false, problem: 'unreadable' });
  });
});

describe('a Hangul letter', () => {
  it('reads its sections in order, a numbered shape as "1." and a bulleted one as "-"', async () => {
    const file = hwpx([
      hp('심사위원 1') +
        hp('주요 의견') +
        hp('표본 기간이 짧습니다.', '5') +
        hp('통제 변수를 늘려 주십시오.', '5'),
      hp('기타 의견') + hp('오탈자를 고쳐 주십시오.', '6'),
    ]);
    const read = await letterText(file, '심사결과.hwpx');
    expect(read.ok).toBe(true);
    const items = read.ok ? readDecisionLetter(read.text).items : [];
    expect(items.map((one) => [one.code, one.severity, one.comment])).toEqual([
      ['R1.1', 'major', '표본 기간이 짧습니다.'],
      ['R1.2', 'major', '통제 변수를 늘려 주십시오.'],
      ['R1.3', 'editorial', '오탈자를 고쳐 주십시오.'],
    ]);
  });

  it('is unreadable without a section', async () => {
    const empty = zip([
      { name: 'mimetype', data: Buffer.from('application/hwp+zip'), stored: true },
    ]);
    expect(await letterText(empty, 'x.hwpx')).toEqual({ ok: false, problem: 'unreadable' });
  });
});

describe('a text letter', () => {
  it('is read as UTF-8, or as EUC-KR where it is no UTF-8', () => {
    expect(plainText(new TextEncoder().encode('﻿심사위원 1'))).toBe('심사위원 1');
    // "심사" in EUC-KR.
    expect(plainText(new Uint8Array([0xbd, 0xc9, 0xbb, 0xe7]))).toBe('심사');
  });

  it('is known by its ending', () => {
    expect(letterKind('a.TXT')).toBe('text');
    expect(letterKind('a.md')).toBe('text');
    expect(letterKind('a.docx')).toBe('docx');
    expect(letterKind('a.hwpx')).toBe('hwpx');
    expect(letterKind('a.pdf')).toBeUndefined();
    expect(letterKind('hwpx')).toBeUndefined();
  });
});

describe('a file chosen', () => {
  it('is refused when too large or of another kind, before it is read', async () => {
    const large = new File([new Uint8Array(MAX_LETTER_BYTES + 1)], 'big.txt');
    expect(await readLetterFile(large)).toEqual({ ok: false, problem: 'too-large' });
    expect(await readLetterFile(new File(['x'], 'letter.pdf'))).toEqual({
      ok: false,
      problem: 'unknown-kind',
    });
  });

  it('is unreadable when a .docx is no archive', async () => {
    expect(await readLetterFile(new File(['not a zip'], 'letter.docx'))).toEqual({
      ok: false,
      problem: 'unreadable',
    });
  });

  it('gives a text file’s letter', async () => {
    const read = await readLetterFile(new File(['Reviewer 2\n1. Clarify.'], 'letter.txt'));
    expect(read).toEqual({ ok: true, text: 'Reviewer 2\n1. Clarify.' });
  });
});

describe('a package made to be read slowly, or many times (R1 review)', () => {
  it('is refused where two parts have one name', async () => {
    const section = `${XML}<hs:sec xmlns:hs="h" xmlns:hp="${HP}">${hp('심사위원 1')}${hp('1. 하나.')}</hs:sec>`;
    const twice = zip([
      { name: 'mimetype', data: Buffer.from('application/hwp+zip'), stored: true },
      { name: 'Contents/section0.xml', data: Buffer.from(section) },
      { name: 'Contents/section0.xml', data: Buffer.from(section) },
    ]);
    expect(await packageText(twice, 'hwpx')).toBeUndefined();
  });

  it('reads no section after the letter’s length', async () => {
    const long = hp('x'.repeat(MAX_LETTER_CHARS + 1));
    const read = await packageText(hwpx([long, hp('MARKER')]), 'hwpx');
    expect(read?.length).toBe(MAX_LETTER_CHARS + 1);
    expect(read).not.toContain('MARKER');
    expect(await packageText(hwpx([hp('short'), hp('MARKER')]), 'hwpx')).toBe('short\n\nMARKER');
  });

  it('reads tags left open in time proportional to the part', async () => {
    const reading = {
      paragraph: 'p',
      text: 't',
      tab: ['tab'],
      lineBreak: ['br'],
      mark: () => undefined,
    };
    for (const open of ['<a', '<!--', '<?', '<![CDATA[', '<a b="']) {
      const started = performance.now();
      paragraphsOf(`<w:body><w:p><w:t>ok</w:t></w:p>${open.repeat(60_000)}`, reading);
      expect(performance.now() - started).toBeLessThan(1000);
    }
    const started = performance.now();
    await packageText(hwpx(['<hp:p '.repeat(60_000)]), 'hwpx');
    expect(performance.now() - started).toBeLessThan(1500);
  });

  it('reads on past a stray end of text, and numbers a paragraph at its own level', async () => {
    const stray = await packageText(
      docx('<w:p><w:r></w:t><w:t>Lost comment</w:t></w:r></w:p>'),
      'docx',
    );
    expect(stray).toBe('Lost comment');
    const levels = await packageText(
      docx(
        `<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/></w:numPr></w:pPr><w:r><w:t>Sub</w:t></w:r></w:p>${wp('Top', '<w:numPr><w:numId w:val="3"/></w:numPr>')}`,
      ),
      'docx',
    );
    expect(levels?.split('\n\n')).toEqual(['Sub', '1. Top']);
  });
});

describe('a Word list numbered by its paragraph style (CodeRabbit)', () => {
  const STYLES = `${XML}<w:styles xmlns:w="${W}">
<w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="ListNumber"><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Comment"><w:basedOn w:val="ListNumber"/></w:style>
<w:style w:type="paragraph" w:styleId="Loop"><w:basedOn w:val="Loop"/></w:style>
<w:style w:type="paragraph" w:styleId="WasList"><w:pPr><w:pPrChange w:id="3"><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr></w:pPrChange></w:pPr></w:style>
</w:styles>`;
  const styled = (style: string, text: string, more = ''): string =>
    `<w:p><w:pPr><w:pStyle w:val="${style}"/>${more}</w:pPr><w:r><w:t>${text}</w:t></w:r></w:p>`;

  it('numbers a paragraph whose style, or a style it is based on, is a list', async () => {
    const read = await packageText(
      docx(
        `${styled('ListNumber', 'First')}${styled('Comment', 'Second')}${styled('Normal', 'Plain')}${styled('Loop', 'Looped')}`,
        { extra: [{ name: 'word/styles.xml', data: Buffer.from(STYLES) }] },
      ),
      'docx',
    );
    expect(read?.split('\n\n')).toEqual(['1. First', '1. Second', 'Plain', 'Looped']);
  });

  it('reads a paragraph’s properties as they are now, not as a tracked change had them', async () => {
    const changed =
      '<w:numPr><w:numId w:val="0"/></w:numPr><w:pPrChange w:id="1"><w:pPr><w:pStyle w:val="Normal"/><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr></w:pPrChange>';
    const read = await packageText(
      docx(styled('ListNumber', 'No longer listed', changed), {
        extra: [{ name: 'word/styles.xml', data: Buffer.from(STYLES) }],
      }),
      'docx',
    );
    expect(read).toBe('No longer listed');
  });

  it('reads no list that only a tracked change had, in a paragraph or its style', async () => {
    const old =
      '<w:pPrChange w:id="2"><w:pPr><w:pStyle w:val="ListNumber"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr></w:pPrChange>';
    const read = await packageText(
      docx(
        `<w:p><w:pPr>${old}</w:pPr><w:r><w:t>Plain now</w:t></w:r></w:p>${styled('WasList', 'Plain style')}${styled('ListNumber', 'Listed')}`,
        { extra: [{ name: 'word/styles.xml', data: Buffer.from(STYLES) }] },
      ),
      'docx',
    );
    expect(read?.split('\n\n')).toEqual(['Plain now', 'Plain style', '1. Listed']);
  });

  it('takes the paragraph’s own list over its style’s', async () => {
    const read = await packageText(
      docx(
        `${styled('ListNumber', 'Bulleted', '<w:numPr><w:numId w:val="4"/></w:numPr>')}${styled('ListNumber', 'Not listed', '<w:numPr><w:numId w:val="0"/></w:numPr>')}`,
        { extra: [{ name: 'word/styles.xml', data: Buffer.from(STYLES) }] },
      ),
      'docx',
    );
    expect(read?.split('\n\n')).toEqual(['- Bulleted', 'Not listed']);
  });
});
