/**
 * Works of one author that have no year are told apart as works of one year
 * are (2025a, 2025b): `n.d.-a`, `n.d.-b`, in the citations in the text and in
 * the reference list alike (APA 7th, 9.47). A lone undated work stays `n.d.`.
 * Compact initials ("J.P.") stay two, and an address's path keeps its case
 * where a record without `ID` is keyed by it.
 */
import { describe, expect, it } from 'vitest';

import { parseBibtex } from '../../../src/lib/features/academic/cite/bibtex.ts';
import {
  bibliography,
  inlineCitation,
  plainText,
  yearLabels,
} from '../../../src/lib/features/academic/cite/format.ts';
import {
  initials,
  madeKey,
  parsePerson,
} from '../../../src/lib/features/academic/cite/reference.ts';
import { parseRis } from '../../../src/lib/features/academic/cite/ris.ts';

const UNDATED = String.raw`
@book{b, author = {Kim, Chulsoo}, title = {Beta notes}, publisher = {Press}}
@book{a, author = {Kim, Chulsoo}, title = {Alpha notes}, publisher = {Press}}
@book{dated, author = {Kim, Chulsoo}, title = {Dated notes}, year = {2020}, publisher = {Press}}
@book{lone, author = {Park, Mina}, title = {Only notes}, publisher = {Press}}
`;

describe('works with no year', () => {
  const references = parseBibtex(UNDATED);

  it('are lettered where one author has more than one, in the order the list sorts them', () => {
    const labels = yearLabels(references);
    expect(labels.get('a')).toBe('n.d.-a');
    expect(labels.get('b')).toBe('n.d.-b');
    // A dated work of the same author is not one of them, and a lone one is not lettered.
    expect(labels.get('dated')).toBe('2020');
    expect(labels.get('lone') || 'n.d.').toBe('n.d.');
  });

  it('are cited by the same letters in the text and in the list, in both styles', () => {
    const labels = yearLabels(references);
    const [a, b, lone] = ['a', 'b', 'lone'].map((key) => {
      const found = references.find((reference) => reference.key === key);
      if (!found) throw new Error(`no reference ${key}`);
      return found;
    }) as [(typeof references)[number], (typeof references)[number], (typeof references)[number]];
    expect(inlineCitation([a, b], 'apa', labels)).toBe('(Kim, n.d.-a; Kim, n.d.-b)');
    expect(inlineCitation([a, b], 'kci', labels)).toBe('Kim(n.d.-a), Kim(n.d.-b)');
    expect(inlineCitation([lone], 'apa', labels)).toBe('(Park, n.d.)');
    for (const style of ['apa', 'kci'] as const) {
      const entries = bibliography(references, style).map(plainText);
      const alpha = entries.find((entry) => entry.includes('Alpha notes')) ?? '';
      const beta = entries.find((entry) => entry.includes('Beta notes')) ?? '';
      expect(alpha).toContain('n.d.-a');
      expect(beta).toContain('n.d.-b');
      expect(entries.find((entry) => entry.includes('Only notes'))).toContain('n.d.');
      expect(entries.find((entry) => entry.includes('Only notes'))).not.toContain('n.d.-');
    }
  });

  it('are lettered for Korean authors too, and for works that no author is named on', () => {
    const korean = parseBibtex(String.raw`
@book{k1, author = {김철수}, title = {가 연구}, publisher = {출판사}}
@book{k2, author = {김철수}, title = {나 연구}, publisher = {출판사}}
@misc{x1, title = {First leaflet}}
@misc{x2, title = {Second leaflet}}
`);
    const labels = yearLabels(korean);
    expect([labels.get('k1'), labels.get('k2')]).toEqual(['n.d.-a', 'n.d.-b']);
    // Works with no author stand together, as dated ones do (2025a, 2025b).
    expect([labels.get('x1'), labels.get('x2')]).toEqual(['n.d.-a', 'n.d.-b']);
  });

  it('go past z as the letters of one year do', () => {
    const many = parseBibtex(
      Array.from(
        { length: 28 },
        (_, at) =>
          `@book{u${String(at).padStart(2, '0')}, author = {Kim, C}, title = {T ${String(at).padStart(2, '0')}}}`,
      ).join('\n'),
    );
    const labels = [...yearLabels(many).values()];
    expect(new Set(labels).size).toBe(28);
    expect(labels.slice(24)).toEqual(['n.d.-y', 'n.d.-z', 'n.d.-aa', 'n.d.-ab']);
  });
});

describe('a work whose year is given as n.d.', () => {
  const entry = (key: string, title: string, year?: string): string =>
    `@book{${key}, author = {Kim, Chulsoo}, title = {${title}}, ${
      year === undefined ? '' : `year = {${year}}, `
    }publisher = {Press}}`;

  it('is lettered with the hyphen, as one with no year is', () => {
    const labels = yearLabels(
      parseBibtex([entry('a', 'Alpha', 'n.d.'), entry('b', 'Beta', 'n.d.')].join('\n')),
    );
    expect([labels.get('a'), labels.get('b')]).toEqual(['n.d.-a', 'n.d.-b']);
  });

  it('is one of the works of the author that have none, whichever of them says n.d. and whichever is first', () => {
    for (const [first, second] of [
      ['n.d.', undefined],
      [undefined, 'n.d.'],
    ] as const) {
      const references = parseBibtex(
        [entry('a', 'Alpha', first), entry('b', 'Beta', second)].join('\n'),
      );
      const labels = yearLabels(references);
      expect([labels.get('a'), labels.get('b')]).toEqual(['n.d.-a', 'n.d.-b']);
      expect(inlineCitation(references, 'apa', labels)).toBe('(Kim, n.d.-a; Kim, n.d.-b)');
      for (const style of ['apa', 'kci'] as const) {
        const entries = bibliography(references, style).map(plainText);
        expect(entries[0]).toContain('n.d.-a');
        expect(entries[1]).toContain('n.d.-b');
      }
    }
  });

  it('is taken in any case and with any space about it', () => {
    const labels = yearLabels(
      parseBibtex(
        [entry('a', 'Alpha', 'N.D.'), entry('b', 'Beta', ' n.d. '), entry('c', 'Gamma')].join('\n'),
      ),
    );
    expect([labels.get('a'), labels.get('b'), labels.get('c')]).toEqual([
      'n.d.-a',
      'n.d.-b',
      'n.d.-c',
    ]);
  });

  it('stays n.d. where it is the only one, and apart from a dated work', () => {
    const labels = yearLabels(
      parseBibtex([entry('a', 'Alpha', 'n.d.'), entry('b', 'Beta', '2020')].join('\n')),
    );
    expect([labels.get('a'), labels.get('b')]).toEqual(['n.d.', '2020']);
  });
});

describe('initials written close together', () => {
  it('stay as many initials as were written', () => {
    expect(initials('J.P.')).toBe('J. P.');
    expect(initials('j.p.')).toBe('J. P.');
    expect(initials('A.B.C.')).toBe('A. B. C.');
    expect(initials('J.P. Mary')).toBe('J. P. M.');
    expect(initials('J.P.-L.')).toBe('J. P.-L.');
  });

  it('stay as many without the last stop, as exports often write them', () => {
    expect(initials('J.P')).toBe('J. P.');
    expect(initials('J.P.M')).toBe('J. P. M.');
    expect(initials('j.p')).toBe('J. P.');
    expect(initials('J.P Mary')).toBe('J. P. M.');
    expect(initials('J.P-L')).toBe('J. P.-L.');
    expect(initials('É.J')).toBe('É. J.');
    expect(initials('А.Б')).toBe('А. Б.');
  });

  it('leave the forms that were right as they are', () => {
    expect(initials('J. P.')).toBe('J. P.');
    expect(initials('J.-P.')).toBe('J.-P.');
    expect(initials('J.')).toBe('J.');
    expect(initials('Chul-Soo Young')).toBe('C.-S. Y.');
    expect(initials('Jean')).toBe('J.');
    // A name with a stop in it is no run of initials.
    expect(initials('Ph.D')).toBe('P.');
    expect(initials('St.Paul')).toBe('S.');
  });

  it('are printed so in the reference list', () => {
    const [book] = parseBibtex('@book{s, author = {Smith, J.P.}, title = {T}, year = {2020}}');
    if (!book) throw new Error('no reference');
    expect(parsePerson('Smith, J.P.').given).toBe('J.P.');
    expect(plainText(bibliography([book], 'apa')[0] ?? [])).toMatch(/^Smith, J\. P\. \(2020\)/);
    const [bare] = parseBibtex('@book{s, author = {Smith, J.P}, title = {T}, year = {2020}}');
    expect(plainText(bibliography(bare ? [bare] : [], 'apa')[0] ?? [])).toMatch(
      /^Smith, J\. P\. \(2020\)/,
    );
  });
});

describe('the key of a record that has none', () => {
  const record = (url: string) =>
    [
      'TY  - RPRT',
      'AU  - Bank of Korea',
      'TI  - Financial Stability Report',
      'PY  - 2025',
      `UR  - ${url}`,
      'ER  - ',
    ].join('\n');

  it('tells two addresses that differ in the case of their path apart', () => {
    const [upper, lower] = parseRis(
      [record('https://example.org/Report'), record('https://example.org/report')].join('\n'),
    );
    expect(upper?.key).toBeTruthy();
    expect(upper?.key).not.toBe(lower?.key);
  });

  it('tells the query and the fragment apart by case too', () => {
    const keys = [
      'https://example.org/r?Id=A',
      'https://example.org/r?id=a',
      'https://example.org/r#Top',
    ].map((url) => parseRis(record(url))[0]?.key);
    expect(new Set(keys).size).toBe(3);
  });

  it('takes the scheme and the host as one in whatever case they are written', () => {
    const [shouting, quiet] = parseRis(
      [record('HTTPS://Example.ORG/Report'), record('https://example.org/Report')].join('\n'),
    );
    expect(shouting?.key).toBe(quiet?.key);
  });

  it('still takes a title, a DOI and the rest as one in any case, and keeps what is no address', () => {
    const [first] = parseRis(record('https://example.org/a'));
    if (!first) throw new Error('no record');
    const same = madeKey({ ...first, title: first.title.toUpperCase(), doi: '10.1000/ABC' });
    expect(same).toBe(madeKey({ ...first, title: first.title, doi: '10.1000/abc' }));
    expect(madeKey({ ...first, url: 'not an address/Path' })).not.toBe(
      madeKey({ ...first, url: 'not an address/path' }),
    );
  });
});
