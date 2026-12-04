/**
 * BibTeX and RIS read in the browser, Korean and English names among them,
 * and references formatted in APA 7th and the KCI style, with the
 * citations in the text that point at them.
 */
import { describe, expect, it } from 'vitest';

import { parseBibtex, untex } from '../../../src/lib/features/academic/cite/bibtex.ts';
import {
  bibliography,
  inlineCitation,
  plainText,
  segmentsParagraph,
  sortReferences,
  yearLabels,
} from '../../../src/lib/features/academic/cite/format.ts';
import {
  initials,
  parsePeople,
  parsePerson,
} from '../../../src/lib/features/academic/cite/reference.ts';
import type { Reference } from '../../../src/lib/features/academic/cite/reference.ts';
import { parseRis } from '../../../src/lib/features/academic/cite/ris.ts';

/** The reference of `key`, failing when it is missing. */
function pick(references: readonly Reference[], key: string): Reference {
  const found = references.find((reference) => reference.key === key);
  if (!found) throw new Error(`no reference ${key}`);
  return found;
}

/** The three references the citations are tried on. */
const picked = (references: readonly Reference[]): [Reference, Reference, Reference] => [
  pick(references, 'kim2025'),
  pick(references, 'kimlee2024'),
  pick(references, 'park2024'),
];

const BIB = String.raw`
@string{jar = "Journal of Accounting Research"}
@comment{ignored @article{nope, title={x}} }
@article{kim2025,
  author = {Kim, Chulsoo and Lee, Young-Hee},
  title = {Earnings Management and {CEO} Overconfidence: Evidence from {K}orea},
  journal = jar,
  year = {2025},
  volume = {63},
  number = {1},
  pages = {1--40},
  doi = {https://doi.org/10.1111/1475-679X.12345}
}
@article{kimlee2024,
  author = {김철수 and 이영희},
  title = {경영자 과신과 이익조정},
  journal = {회계학연구},
  year = 2024,
  volume = {49},
  number = {2},
  pages = {123--145},
}
@article(park2024,
  author = "Park, Ji-Ho and Choi, Min and Jung, Hana",
  title = "Audit Quality \& Cost of Debt",
  journal = "The Accounting Review",
  year = "2024", volume = 99, number = 3, pages = "201--230"
)
@book{sung2023,
  author = {Sung, Hyunwoo},
  title = {Empirical Methods in Accounting},
  publisher = {Wiley},
  address = {Hoboken, NJ},
  year = {2023}
}
@incollection{namgoong2022,
  author = {남궁민수},
  editor = {홍길동},
  title = {재무보고의 질},
  booktitle = {회계학의 쟁점},
  publisher = {박영사},
  address = {서울},
  pages = {10--30},
  year = {2022}
}
@article{kim2025b,
  author = {Kim, Chulsoo and Lee, Young-Hee},
  title = {A Second Paper},
  journal = {Contemporary Accounting Research},
  year = {2025},
}
`;

const RIS = [
  'TY  - JOUR',
  'AU  - Kim, Chulsoo',
  'AU  - Lee, Young-Hee',
  'TI  - Disclosure and liquidity',
  'T2  - Journal of Finance',
  'PY  - 2021/05/01/',
  'VL  - 76',
  'IS  - 4',
  'SP  - 1001',
  'EP  - 1040',
  'DO  - 10.1111/jofi.13000',
  'ER  - ',
  'TY  - JOUR',
  'AU  - 최민지',
  'TI  - 감사인 교체와',
  '  감사보수',
  'JO  - 경영학연구',
  'PY  - 2020',
  'VL  - 49',
  'IS  - 1',
  'SP  - 55',
  'EP  - 80',
  'ER  - ',
].join('\r\n');

describe('names', () => {
  it('are read in both orders and both scripts', () => {
    expect(parsePerson('Kim, Chulsoo')).toEqual({ family: 'Kim', given: 'Chulsoo' });
    expect(parsePerson('Chulsoo Kim')).toEqual({ family: 'Kim', given: 'Chulsoo' });
    expect(parsePerson('김철수')).toEqual({ family: '김', given: '철수' });
    expect(parsePerson('남궁민수')).toEqual({ family: '남궁', given: '민수' });
    expect(parsePerson('김, 철수')).toEqual({ family: '김', given: '철수' });
    expect(parsePerson('{World Bank}')).toEqual({ family: 'World Bank', given: '', literal: true });
    expect(parsePeople('A, B and {Smith and Sons}')).toHaveLength(2);
    expect(initials('Chul-Soo Young')).toBe('C.-S. Y.');
  });
});

describe('BibTeX', () => {
  const references = parseBibtex(BIB);

  it('reads entries, macros, quotes, parentheses and numbers, and skips comments', () => {
    expect(references.map((reference) => reference.key)).toEqual([
      'kim2025',
      'kimlee2024',
      'park2024',
      'sung2023',
      'namgoong2022',
      'kim2025b',
    ]);
    const [first] = references;
    expect(first?.container).toBe('Journal of Accounting Research');
    expect(first?.title).toBe('Earnings Management and CEO Overconfidence: Evidence from Korea');
    expect(first?.pages).toBe('1–40');
    expect(first?.authors[1]).toEqual({ family: 'Lee', given: 'Young-Hee' });
    expect(references[2]?.title).toBe('Audit Quality & Cost of Debt');
    expect(references[2]?.volume).toBe('99');
    expect(references[4]?.type).toBe('chapter');
  });

  it('ends an entry in parentheses past a parenthesis in quotes', () => {
    const [entry] = parseBibtex(
      '@article(example, author="Kim, John", title="Returns (net of fees)", year=2025, journal="Finance")',
    );
    expect(entry).toMatchObject({
      key: 'example',
      title: 'Returns (net of fees)',
      year: '2025',
      container: 'Finance',
    });
  });

  it('turns TeX accents into characters', () => {
    expect(untex(String.raw`G{\"o}del and Erd\H{o}s, Garc\'{i}a`)).toBe('Gödel and Erdős, García');
  });
});

describe('RIS', () => {
  it('reads records, joins continued lines, and makes keys', () => {
    const references = parseRis(RIS);
    expect(references).toHaveLength(2);
    expect(references[0]).toMatchObject({
      type: 'article',
      year: '2021',
      pages: '1001–1040',
      container: 'Journal of Finance',
      doi: '10.1111/jofi.13000',
    });
    expect(references[1]?.title).toBe('감사인 교체와 감사보수');
    expect(references[1]?.authors[0]).toEqual({ family: '최', given: '민지' });
    expect(references[1]?.key).toMatch(/^최2020-[0-9a-z]+$/);
  });

  it('keys a record without ID by what it is, not by where it stood', () => {
    const record = (title: string) =>
      ['TY  - JOUR', 'AU  - Kim, Chulsoo', `TI  - ${title}`, 'PY  - 2025', 'ER  - '].join('\n');
    const [first] = parseRis(record('Audit fees'));
    const [other] = parseRis(record('Analyst coverage'));
    const [again] = parseRis(record('Audit fees'));
    expect(first?.key).not.toBe(other?.key);
    expect(again?.key).toBe(first?.key);
  });
});

describe('APA 7th', () => {
  const references = parseBibtex(BIB);
  const labels = yearLabels(references);
  const list = bibliography(references, 'apa').map(plainText);

  it('lists Korean sources first, then the rest alphabetically, years lettered', () => {
    expect(list[0]).toBe(
      '김철수, 이영희 (2024). 경영자 과신과 이익조정. 회계학연구, 49(2), 123–145.',
    );
    expect(list[1]).toBe(
      '남궁민수 (2022). 재무보고의 질. In 홍길동 (Ed.), 회계학의 쟁점 (pp. 10–30). 박영사.',
    );
    expect(list[2]).toBe(
      'Kim, C., & Lee, Y.-H. (2025a). A Second Paper. Contemporary Accounting Research.',
    );
    expect(list[3]).toBe(
      'Kim, C., & Lee, Y.-H. (2025b). Earnings Management and CEO Overconfidence: Evidence from Korea. Journal of Accounting Research, 63(1), 1–40. https://doi.org/10.1111/1475-679X.12345',
    );
    expect(list[4]).toBe(
      'Park, J.-H., Choi, M., & Jung, H. (2024). Audit Quality & Cost of Debt. The Accounting Review, 99(3), 201–230.',
    );
    expect(list[5]).toBe('Sung, H. (2023). Empirical Methods in Accounting. Wiley.');
    expect(labels.get('kim2025')).toBe('2025b');
  });

  it('italicizes the journal and the volume, or the book, and links the address', () => {
    const paragraphs = bibliography(references, 'apa').map(segmentsParagraph);
    const italic = (at: number) =>
      (paragraphs[at]?.content ?? [])
        .filter((node) => node.marks?.some((mark) => mark.type === 'italic'))
        .map((node) => node.text);
    expect(italic(3)).toEqual(['Journal of Accounting Research', '63']);
    expect(italic(5)).toEqual(['Empirical Methods in Accounting.']);
    const address = 'https://doi.org/10.1111/1475-679X.12345';
    expect(paragraphs[3]?.content?.at(-1)).toEqual({
      type: 'text',
      text: address,
      marks: [{ type: 'link', attrs: { href: address } }],
    });
  });

  it('puts the title in the place of no author, the date kept after it', () => {
    const [report] = parseBibtex(
      '@techreport{fasb, title = {Conceptual Framework}, year = {2018}, institution = {FASB}}',
    );
    if (!report) throw new Error('no reference');
    expect(plainText(bibliography([report], 'apa')[0] ?? [])).toBe(
      'Conceptual Framework. (2018). FASB.',
    );
  });

  it('cites in parentheses: two authors with &, three with et al., Korean in full', () => {
    const [kim, kimlee, park] = picked(references);
    expect(inlineCitation([kim], 'apa', labels)).toBe('(Kim & Lee, 2025b)');
    expect(inlineCitation([park, kimlee], 'apa', labels)).toBe(
      '(Park et al., 2024; 김철수, 이영희, 2024)',
    );
  });
});

describe('KCI', () => {
  const references = parseBibtex(BIB);
  const labels = yearLabels(references);
  const list = bibliography(references, 'kci');

  it('writes Korean and English sources each in its way', () => {
    const text = list.map(plainText);
    expect(text[0]).toBe(
      '김철수, 이영희(2024), "경영자 과신과 이익조정," 회계학연구, 49(2), 123-145.',
    );
    expect(text[1]).toBe(
      '남궁민수(2022), "재무보고의 질," 홍길동(편), 회계학의 쟁점, 서울: 박영사, 10-30.',
    );
    expect(text[3]).toBe(
      'Kim, C. and Y.-H. Lee(2025b), "Earnings Management and CEO Overconfidence: Evidence from Korea," Journal of Accounting Research, 63(1), 1-40. https://doi.org/10.1111/1475-679X.12345',
    );
    expect(text[4]).toBe(
      'Park, J.-H., M. Choi, and H. Jung(2024), "Audit Quality & Cost of Debt," The Accounting Review, 99(3), 201-230.',
    );
    expect(text[5]).toBe('Sung, H.(2023), Empirical Methods in Accounting, Hoboken, NJ: Wiley.');
    // English journals in italics; Korean ones not.
    expect(list[0]?.some((segment) => segment.italic)).toBe(false);
    expect(list[3]?.find((segment) => segment.italic)?.text).toBe('Journal of Accounting Research');
  });

  it('cites by name: 김철수·이영희(2024), Kim and Lee(2025b), Park et al.(2024)', () => {
    const [kim, kimlee, park] = picked(references);
    expect(inlineCitation([kimlee], 'kci', labels)).toBe('김철수·이영희(2024)');
    expect(inlineCitation([kim, park], 'kci', labels)).toBe(
      'Kim and Lee(2025b), Park et al.(2024)',
    );
  });

  it('sorts Korean first whatever order they came in', () => {
    const sorted = sortReferences([...references].reverse()).map((reference) => reference.key);
    expect(sorted.slice(0, 2)).toEqual(['kimlee2024', 'namgoong2022']);
  });
});
