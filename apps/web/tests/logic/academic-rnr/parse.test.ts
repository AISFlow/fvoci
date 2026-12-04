/**
 * The decision letter's parser: who wrote each part (English and Korean
 * headings, ScholarOne's "Reviewer: 1"), the comments of a part by number,
 * bullet or paragraph, the severity from the section or the words, the
 * greeting and the signature passed over, and the limits.
 */
import { describe, expect, it } from 'vitest';

import {
  MAX_ITEMS,
  MAX_LETTER_CHARS,
  readDecisionLetter,
  severityIn,
  severityOf,
} from '../../../src/lib/features/academic-rnr/parse/decision-letter.ts';
import { cleanLetter, readLine } from '../../../src/lib/features/academic-rnr/parse/lines.ts';
import { SAMPLE_LETTER } from '../../../src/lib/features/academic-rnr/parse/sample.ts';

const codes = (text: string): string[] => readDecisionLetter(text).items.map((item) => item.code);

describe('the sample letter', () => {
  const read = readDecisionLetter(SAMPLE_LETTER);

  it('gives the associate editor’s and both reviewers’ comments, coded in the letter’s order', () => {
    expect(read.items.map((item) => item.code)).toEqual([
      'AE.1',
      'AE.2',
      'R1.1',
      'R1.2',
      'R1.3',
      'R1.4',
      'R1.5',
      'R2.1',
      'R2.2',
      'R2.3',
      'R2.4',
    ]);
    expect(read.cut).toBe(false);
  });

  it('takes Major and Minor (주요/기타) from the sections, and editorial from the words', () => {
    const severity = Object.fromEntries(read.items.map((item) => [item.code, item.severity]));
    expect(severity['R1.1']).toBe('major');
    expect(severity['R1.4']).toBe('minor');
    expect(severity['R1.5']).toBe('editorial');
    expect(severity['R2.1']).toBe('major');
    expect(severity['R2.4']).toBe('editorial');
  });

  it('passes over the greeting, the summary and the signature', () => {
    expect(read.passedOver).toBeGreaterThanOrEqual(2);
    const all = read.items.map((item) => item.comment).join('\n');
    expect(all).not.toMatch(/Sincerely|Jane Doe|Editor-in-Chief/);
  });

  it('titles an item by its first sentence, without its full stop', () => {
    const first = read.items.find((item) => item.code === 'R1.1');
    expect(first?.title).toBe('Endogeneity');
    expect(first?.comment.startsWith('Endogeneity.')).toBe(true);
  });
});

describe('readDecisionLetter', () => {
  it('reads Korean headings: 심사위원 1, 심사자 B, 제3심사위원', () => {
    const letter = [
      '심사위원 1',
      '1. 표본 기간을 늘려 주십시오.',
      '2. 변수 정의를 부록에 넣어 주십시오.',
      '심사자 B',
      '- 내생성 문제를 다루어 주십시오.',
      '제3심사위원 의견',
      '1) 결론을 줄여 주십시오.',
    ].join('\n');
    const read = readDecisionLetter(letter);
    expect(read.items.map((item) => [item.code, item.source])).toEqual([
      ['R1.1', 'reviewer1'],
      ['R1.2', 'reviewer1'],
      ['R2.1', 'reviewer2'],
      ['R3.1', 'reviewer3'],
    ]);
  });

  it('reads the editor, ScholarOne’s "Reviewer: 1" and "Comments to the Author"', () => {
    const letter = [
      'Editor’s comments:',
      'Please shorten the paper to 30 pages.',
      '',
      'Reviewer: 1',
      '',
      'Comments to the Author',
      '1. The sample period ends in 2019; please extend it.',
      '2. Typo on page 4.',
    ].join('\n');
    expect(codes(letter)).toEqual(['E.1', 'R1.1', 'R1.2']);
  });

  it('reads Major and Minor sections, numbered or not, and a heading in bold', () => {
    const letter = [
      '**Reviewer 2**',
      '',
      'MAJOR COMMENTS',
      '',
      '1. The identification relies on a weak instrument.',
      '',
      '2. Standard errors should be clustered by firm.',
      '',
      'Minor comments:',
      '',
      '- Please check the reference list for consistency.',
    ].join('\n');
    const read = readDecisionLetter(letter);
    expect(read.items.map((item) => [item.code, item.severity])).toEqual([
      ['R2.1', 'major'],
      ['R2.2', 'major'],
      ['R2.3', 'minor'],
    ]);
  });

  it('keeps a numbered comment’s following lines and sub-points in it', () => {
    const letter = [
      'Reviewer 1',
      '1. Robustness.',
      '   (a) Use the press-based measure.',
      '   (b) Report the results by industry.',
      '2. Clarity.',
    ].join('\n');
    const [first, second] = readDecisionLetter(letter).items;
    expect(first?.comment).toContain('(a) Use the press-based measure.');
    expect(first?.comment).toContain('(b) Report the results by industry.');
    expect(second?.comment).toBe('Clarity.');
  });

  it('reads a reviewer’s paragraphs as comments where nothing is numbered', () => {
    const letter = [
      'Reviewer 3',
      '',
      'The paper is interesting but the contribution is unclear.',
      '',
      'The tables lack units.',
    ].join('\n');
    expect(codes(letter)).toEqual(['R3.1', 'R3.2']);
  });

  it('gives nothing for a letter without a reviewer heading or numbered comment', () => {
    const read = readDecisionLetter('Thank you for your submission. We will be in touch.');
    expect(read.items).toEqual([]);
  });

  it('stops at its limit of items and says it was cut', () => {
    const many = [
      'Reviewer 1',
      ...Array.from({ length: MAX_ITEMS + 5 }, (_, at) => `${at + 1}. Comment ${at}.`),
    ];
    const read = readDecisionLetter(many.join('\n'));
    expect(read.items).toHaveLength(MAX_ITEMS);
    expect(read.cut).toBe(true);
  });

  it('reads CRLF, tabs, zero-width spaces and control characters as text', () => {
    const letter = 'Reviewer 1\r\n1.\tThe​ sample\u0007 is small.\r\n2. Typo.';
    const read = readDecisionLetter(letter);
    expect(read.items.map((item) => item.comment)).toEqual(['The sample is small.', 'Typo.']);
  });
});

describe('severity', () => {
  it('reads the words of a comment', () => {
    expect(severityOf('There is a typo in Table 2.')).toBe('editorial');
    expect(severityOf('맞춤법을 확인해 주십시오.')).toBe('editorial');
    expect(severityOf('A minor point: the axis label.')).toBe('minor');
    expect(severityOf('The model is misspecified.')).toBe('major');
  });

  it('keeps the section’s, but makes a minor section’s typo editorial', () => {
    expect(severityIn('major', 'There is a typo.')).toBe('major');
    expect(severityIn('minor', 'There is a typo.')).toBe('editorial');
    expect(severityIn('minor', 'Add a robustness test.')).toBe('minor');
  });
});

describe('lines', () => {
  it('cleans a letter to NFC with no control character and no lone surrogate', () => {
    const text = cleanLetter('A\u0000B\uD800C가\r\nD\u0085');
    expect(text).toBe('AB가\nD'.normalize('NFC').replace('B', 'BC'));
  });

  it('reads a numbered line, a bullet, a section and a source', () => {
    expect(readLine('3) The sample.')).toMatchObject({ kind: 'numbered' });
    expect(readLine('• The sample.')).toMatchObject({ kind: 'bullet' });
    expect(readLine('Minor Comments')).toMatchObject({ kind: 'section', severity: 'minor' });
    expect(readLine('Associate Editor')).toMatchObject({ kind: 'source', source: 'associate' });
  });
});

describe('what a referee may write (R1 review)', () => {
  const read = (text: string) =>
    readDecisionLetter(text).items.map((item) => [item.code, item.severity, item.comment]);

  it('closes a Korean letter at its sign-off', () => {
    expect(read('심사위원 1\n1. 표본 기간을 늘려 주십시오.\n\n감사합니다.\n\n홍길동 드림')).toEqual(
      [['R1.1', 'major', '표본 기간을 늘려 주십시오.']],
    );
    expect(read('심사위원 2\n표본이 작습니다.\n\n감사합니다.\n\n이상입니다.')).toEqual([
      ['R2.1', 'major', '표본이 작습니다.'],
    ]);
  });

  it('reads what follows the colon of a heading as a line of its own', () => {
    expect(read('Reviewer 1\nMajor comments: 1. First issue.\n2. Second issue.')).toEqual([
      ['R1.1', 'major', 'First issue.'],
      ['R1.2', 'major', 'Second issue.'],
    ]);
    expect(read('Reviewer 1: Minor comments\n1. Clarify Table 1.')).toEqual([
      ['R1.1', 'minor', 'Clarify Table 1.'],
    ]);
    expect(read('Reviewer 2: 1. A point.\n2. Another.')).toEqual([
      ['R2.1', 'major', 'A point.'],
      ['R2.2', 'major', 'Another.'],
    ]);
  });

  it('tells a fourth and a fifth reviewer apart from the third', () => {
    const letter =
      'Reviewer 3\n1. R3 point.\n\nReviewer 4\n1. R4 first.\n2. R4 second.\n\n심사위원 5\n1. 다섯째.';
    expect(read(letter).map(([code, , comment]) => [code, comment])).toEqual([
      ['R3.1', 'R3 point.'],
      ['R4.1', 'R4 first.'],
      ['R4.2', 'R4 second.'],
      ['R5.1', '다섯째.'],
    ]);
    expect(readLine('Referee D').kind).toBe('source');
    expect(readLine('심사위원 라')).toEqual({ kind: 'source', source: 'reviewer4', rest: '' });
  });

  it('reads a Roman reviewer as Roman: Reviewer I is the first, not the ninth', () => {
    const source = (line: string) => {
      const read = readLine(line);
      return read.kind === 'source' ? read.source : read.kind;
    };
    expect(
      ['Reviewer I', 'Reviewer II', 'Referee iv', 'Reviewer No. IX', 'Reviewer H'].map(source),
    ).toEqual(['reviewer1', 'reviewer2', 'reviewer4', 'reviewer9', 'reviewer8']);
    expect(source('Reviewer: ii')).toBe('reviewer2');
    expect(readLine('Reviewer X').kind).not.toBe('source');
  });

  it('takes a whole mark after the colon as the heading’s, and keeps a comment after it (Codex)', () => {
    expect(read('Reviewer: II\n\nPlease clarify the identification strategy.')).toEqual([
      ['R2.1', 'major', 'Please clarify the identification strategy.'],
    ]);
    expect(read('Referee: 가\n1. 표본을 늘려 주십시오.')).toEqual([
      ['R1.1', 'major', '표본을 늘려 주십시오.'],
    ]);
    expect(readLine('Reviewer: #iv')).toEqual({ kind: 'source', source: 'reviewer4', rest: '' });
    expect(readLine('Reviewer 2: Clarify the sample.')).toEqual({
      kind: 'source',
      source: 'reviewer2',
      rest: 'Clarify the sample.',
    });
  });

  it('reads a letter of 150,000 numbered lines to its first 500 items', { timeout: 30_000 }, () => {
    const many = `Reviewer 1\n${Array.from({ length: 150_000 }, () => '1. x').join('\n')}`;
    const letter = readDecisionLetter(many);
    expect(letter.items).toHaveLength(MAX_ITEMS);
    expect(letter.cut).toBe(true);
  });

  it('reads a long line of brackets or spaces at once', () => {
    for (const line of [
      `(${' '.repeat(3000)}x`,
      `[${' a'.repeat(3000)}`,
      `comment${' '.repeat(30_000)}x`,
    ]) {
      const started = performance.now();
      readLine(line);
      expect(performance.now() - started).toBeLessThan(1000);
    }
  });
});

describe('a letter cut at its length (Codex)', () => {
  it('is cut between characters, not inside one', () => {
    const head = 'Reviewer 1\n1. ';
    const text = `${head}${'a'.repeat(MAX_LETTER_CHARS - head.length - 1)}\u{1f600}`;
    const comment = readDecisionLetter(text).items[0]?.comment ?? '';
    expect(comment).not.toMatch(/[\ud800-\udbff](?![\udc00-\udfff])/);
    expect(comment.endsWith('a')).toBe(true);
  });
});

describe('a sign-off, and a comment that starts as one (CodeRabbit)', () => {
  const comments = (text: string) => readDecisionLetter(text).items.map((item) => item.comment);

  it('keeps a paragraph that only starts with “Best”', () => {
    expect(
      comments(
        'Reviewer 1\n1. Compare the estimators.\n\nBest linear unbiased estimates should be reported.\n\nInclude standard errors.',
      ),
    ).toEqual([
      'Compare the estimators.\n\nBest linear unbiased estimates should be reported.\n\nInclude standard errors.',
    ]);
  });

  it('keeps a comment after a thanks, and a sentence after closing words', () => {
    expect(
      comments(
        'Reviewer 1\n1. The IV is weak.\n\nThank you for adding Table 4.\n\nPlease also report N.\n\n2. Best, the authors should cluster by firm.',
      ),
    ).toEqual([
      'The IV is weak.\n\nThank you for adding Table 4.\n\nPlease also report N.',
      'Best, the authors should cluster by firm.',
    ]);
  });

  it('keeps a Korean comment that only starts as a thanks', () => {
    expect(
      comments('심사위원 1\n1. 표본을 밝히십시오.\n\n감사합니다만, 3장의 가정은 불명확합니다.'),
    ).toEqual(['표본을 밝히십시오.\n\n감사합니다만, 3장의 가정은 불명확합니다.']);
    expect(comments('심사위원 1\n\n감사합니다만, 3장의 가정은 불명확합니다.')).toEqual([
      '감사합니다만, 3장의 가정은 불명확합니다.',
    ]);
  });

  it('keeps a thanks with more said after it, in a block of paragraphs too', () => {
    expect(comments('Reviewer 1\nThank you for adding Table 4.\nPlease also report N.')).toEqual([
      'Thank you for adding Table 4. Please also report N.',
    ]);
    expect(
      comments('Reviewer 1\n\nThank you for adding Table 4.\n\nPlease also report N.'),
    ).toEqual(['Thank you for adding Table 4.', 'Please also report N.']);
    expect(comments('Reviewer 1\n1. The IV is weak.\n\nThank you. Please also report N.')).toEqual([
      'The IV is weak.\n\nThank you. Please also report N.',
    ]);
  });

  it('drops a thanks at the end of a block of paragraphs, or just before its closing', () => {
    expect(
      comments(
        'Reviewer 1\n\nReport N.\n\nThank you for your consideration.\n\nSincerely,\nThe Editor',
      ),
    ).toEqual(['Report N.']);
    expect(comments('Reviewer 1\n\nReport N.\n\nThank you for your time.')).toEqual(['Report N.']);
  });

  it('drops the thanks that come just before the closing', () => {
    expect(
      comments(
        'Reviewer 1\n1. Report the errors.\n\nThank you for your consideration.\n\nSincerely yours,\nThe Editor',
      ),
    ).toEqual(['Report the errors.']);
    expect(comments('심사위원 1\n1. 표준오차를 보고하십시오.\n\n감사합니다.\n홍길동 드림')).toEqual(
      ['표준오차를 보고하십시오.'],
    );
  });

  it('still closes the letter at a sign-off and the name under it', () => {
    for (const close of [
      'Best regards,\nJohn Smith',
      'Best,\n\nJane',
      'Sincerely',
      'Best regards\nJohn Smith',
      'Kind regards, Dr. Kim',
    ]) {
      expect(comments(`Reviewer 1\n1. Report the errors.\n\n${close}`)).toEqual([
        'Report the errors.',
      ]);
    }
  });
});
