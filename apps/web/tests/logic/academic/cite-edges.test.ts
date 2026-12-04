/**
 * Citations at their edges: year letters past z, TeX's letters and accents
 * on a dotless i, suffixes (Jr., III) and particles (van, de) in names, a
 * book under its editors, a RIS file without its last `ER`, a RIS note that
 * reads like BibTeX, and addresses that go into a body as links, as they
 * are written.
 */
import { describe, expect, it } from 'vitest';

import { parseBibtex, untex } from '../../../src/lib/features/academic/cite/bibtex.ts';
import {
  bibliography,
  bibliographyBlocks,
  inlineCitation,
  plainText,
  segmentsParagraph,
  sortReferences,
  yearLabels,
  yearLetters,
} from '../../../src/lib/features/academic/cite/format.ts';
import { fullName, parsePerson } from '../../../src/lib/features/academic/cite/reference.ts';
import { looksLikeRis, parseRis } from '../../../src/lib/features/academic/cite/ris.ts';

describe('the letters after a year', () => {
  it('go on past z as aa, ab … az, ba', () => {
    expect([0, 1, 25, 26, 27, 51, 52, 701, 702].map(yearLetters)).toEqual([
      'a',
      'b',
      'z',
      'aa',
      'ab',
      'az',
      'ba',
      'zz',
      'aaa',
    ]);
  });

  it('tell 28 reports of one institution in one year apart', () => {
    const reports = parseBibtex(
      Array.from(
        { length: 28 },
        (_, at) =>
          `@techreport{bok${at}, author = {{Bank of Korea}}, title = {Report ${at}}, year = {2024}, institution = {BOK}}`,
      ).join('\n'),
    );
    const labels = [...yearLabels(reports).values()];
    expect(new Set(labels).size).toBe(28);
    expect(labels.slice(24)).toEqual(['2024y', '2024z', '2024aa', '2024ab']);
  });
});

describe("TeX's letters", () => {
  it('read accents on a dotless i and letters written as commands', () => {
    expect(untex(String.raw`Garc{\'\i}a`)).toBe('García');
    expect(untex(String.raw`{\'{\i}}`)).toBe('í');
    expect(untex(String.raw`\"{\i}`)).toBe('ï');
    expect(untex(String.raw`{\O}stergaard`)).toBe('Østergaard');
    expect(untex(String.raw`Stra{\ss}e`)).toBe('Straße');
    expect(untex(String.raw`{\aa}se`)).toBe('åse');
    expect(untex(String.raw`\l{}od\'z`)).toBe('łodź');
  });
});

describe('names', () => {
  it('keep a suffix in the order BibTeX or RIS writes it', () => {
    for (const raw of ['King, Jr., Martin L.', 'King, Martin L., Jr.', 'Martin L. King Jr.']) {
      expect(parsePerson(raw), raw).toEqual({
        family: 'King',
        given: 'Martin L.',
        suffix: 'Jr.',
      });
    }
    expect(parsePerson('Smith, III, John')).toEqual(parsePerson('Smith, John, III'));
    expect(fullName(parsePerson('Smith, III, John'))).toBe('John Smith, III');
  });

  it('keep a particle with the family name', () => {
    expect(parsePerson('Ludwig van Beethoven')).toEqual({
      family: 'van Beethoven',
      given: 'Ludwig',
    });
    expect(parsePerson('van Beethoven, Ludwig')).toEqual(parsePerson('Ludwig van Beethoven'));
    expect(parsePerson('Jean de La Fontaine').family).toBe('de La Fontaine');
    expect(parsePerson('John Smith')).toEqual({ family: 'Smith', given: 'John' });
  });

  it('write the suffix after the initials, and the particle where it stands', () => {
    const [king] = parseBibtex(
      '@article{king, author = {King, Jr., Martin L. and van Beethoven, Ludwig}, title = {A}, journal = {J}, year = {2001}}',
    );
    if (!king) throw new Error('no reference');
    expect(plainText(bibliography([king], 'apa')[0] ?? [])).toBe(
      'King, M. L., Jr., & van Beethoven, L. (2001). A. J.',
    );
    expect(plainText(bibliography([king], 'kci')[0] ?? [])).toBe(
      'King, M. L., Jr. and L. van Beethoven(2001), "A," J.',
    );
    expect(inlineCitation([king], 'apa', yearLabels([king]))).toBe('(King & van Beethoven, 2001)');
  });
});

describe('a book under its editors', () => {
  const books = parseBibtex(String.raw`
@book{two, editor = {Hong, Gildong and Kim, Chulsoo}, title = {Handbook of Accounting}, publisher = {Wiley}, year = {2020}}
@book{one, editor = {Hong, Gildong}, title = {Handbook Two}, publisher = {Wiley}, year = {2021}}
@book{ko, editor = {홍길동}, title = {회계학 편람}, publisher = {박영사}, year = {2019}}
`);
  const labels = yearLabels(books);

  it('is listed, cited and sorted by its editors', () => {
    expect(bibliography(books, 'apa').map(plainText)).toEqual([
      '홍길동 (Ed.). (2019). 회계학 편람. 박영사.',
      'Hong, G., & Kim, C. (Eds.). (2020). Handbook of Accounting. Wiley.',
      'Hong, G. (Ed.). (2021). Handbook Two. Wiley.',
    ]);
    expect(bibliography(books, 'kci').map(plainText)).toEqual([
      '홍길동(편)(2019), 회계학 편람, 박영사.',
      'Hong, G. and C. Kim (eds.)(2020), Handbook of Accounting, Wiley.',
      'Hong, G. (ed.)(2021), Handbook Two, Wiley.',
    ]);
    expect(inlineCitation(books, 'apa', labels)).toBe(
      '(Hong & Kim, 2020; Hong, 2021; 홍길동, 2019)',
    );
    expect(inlineCitation(books, 'kci', labels)).toBe(
      'Hong and Kim(2020), Hong(2021), 홍길동(2019)',
    );
    expect(sortReferences(books).map((book) => book.key)).toEqual(['ko', 'two', 'one']);
  });
});

describe('RIS', () => {
  it('reads the last record when its ER is missing', () => {
    const text = [
      'TY  - JOUR',
      'AU  - Kim, Chulsoo',
      'TI  - One',
      'PY  - 2020',
      'ER  - ',
      'TY  - JOUR',
      'AU  - Lee, Young',
      'TI  - Two',
      'PY  - 2021',
      '',
    ].join('\n');
    expect(parseRis(text).map((reference) => reference.title)).toEqual(['One', 'Two']);
  });

  it('is told from BibTeX by what comes first, whatever its notes hold', () => {
    const ris =
      'TY  - JOUR\nAU  - Kim, C\nTI  - One\nN1  - cite as @article{kim, title={x}}\nER  - \n';
    expect(looksLikeRis(ris)).toBe(true);
    expect(parseRis(ris)[0]?.title).toBe('One');
    expect(looksLikeRis('@article{x, note = {TY  - JOUR}}')).toBe(false);
    expect(looksLikeRis('% TY  - JOUR\n@article{x, title={y}}')).toBe(false);
  });

  it('keys two records of no ID, one title and year, by their addresses, and one read again alike', () => {
    const record = (url: string, extra: string[] = []) =>
      [
        'TY  - RPRT',
        'AU  - Bank of Korea',
        'TI  - Financial Stability Report',
        'PY  - 2025',
        `UR  - ${url}`,
        ...extra,
        'ER  - ',
      ].join('\n');
    const text = [
      record('https://www.bok.or.kr/fsr/2025-06'),
      record('https://www.bok.or.kr/fsr/2025-12'),
      record('', ['DO  - 10.1000/fsr.2025.1']),
      record('', ['DO  - 10.1000/fsr.2025.2']),
      record('', ['VL  - 1', 'IS  - 1']),
      record('', ['VL  - 1', 'IS  - 2']),
    ].join('\n');
    const keys = parseRis(text).map((reference) => reference.key);
    expect(keys).toHaveLength(6);
    expect(new Set(keys).size).toBe(6);
    expect(parseRis(text).map((reference) => reference.key)).toEqual(keys);
  });
});

describe('addresses in a body', () => {
  const addresses = parseBibtex(String.raw`
@article{chapter, author = {Lee, A}, title = {B}, journal = {J}, year = {2002}, doi = {10.1007/978-3-319-12345-6_3}}
@article{sici, author = {Lee, B}, title = {C}, journal = {J}, year = {2003}, doi = {10.1002/(SICI)1097-0258(19980815/30)17:15/16<1661::AID-SIM968>3.0.CO;2-2}}
@misc{page, author = {Lee, C}, title = {D}, year = {2004}, url = {https://example.org/a_b*c#d}}
`);

  it('are links to themselves, as written: no backslash, no mark eaten', () => {
    const expected = [
      'https://doi.org/10.1007/978-3-319-12345-6_3',
      'https://doi.org/10.1002/(SICI)1097-0258(19980815/30)17:15/16<1661::AID-SIM968>3.0.CO;2-2',
      'https://example.org/a_b*c#d',
    ];
    for (const style of ['apa', 'kci'] as const) {
      const links = bibliography(addresses, style).map((entry) => {
        const link = segmentsParagraph(entry).content?.find((node) =>
          node.marks?.some((mark) => mark.type === 'link'),
        );
        return { text: link?.text, href: link?.marks?.[0]?.attrs?.href };
      });
      expect(links).toEqual(expected.map((address) => ({ text: address, href: address })));
    }
  });

  it('go in under a heading, one paragraph each', () => {
    const blocks = bibliographyBlocks('References', bibliography(addresses, 'apa'));
    expect(blocks[0]).toEqual({
      type: 'heading',
      attrs: { level: 2 },
      content: [{ type: 'text', text: 'References' }],
    });
    expect(blocks.slice(1).map((block) => block.type)).toEqual([
      'paragraph',
      'paragraph',
      'paragraph',
    ]);
  });
});
