/**
 * The board side of the studio: the codes in natural order, the items as
 * corrected (merged, split, numbered after a board's codes), a card's body
 * and its three sections read back (Korean and English headings), and the
 * coverage of a board's items by source.
 */
import { describe, expect, it } from 'vitest';

import {
  HEADINGS_EN,
  HEADINGS_KO,
  itemBody,
  NO_NAMES,
  sectionNamed,
  sectionsOf,
} from '../../../src/lib/features/academic-rnr/body.ts';
import {
  entriesOf,
  filtered,
  NO_BODIES,
  progressOf,
} from '../../../src/lib/features/academic-rnr/coverage.ts';
import {
  mergeUp,
  numbered,
  splitAt,
  splitPoint,
  titleOf,
  type RnrItem,
} from '../../../src/lib/features/academic-rnr/model.ts';
import { validateDoc, type DocNode } from '../../../src/lib/editor/schema.ts';
import {
  compareCodes,
  isRnrBoard,
  optionFor,
  rnrProperties,
  rnrProperty,
  sourceOfLabel,
  stageOfLabel,
  severityOfLabel,
} from '../../../src/lib/logic/rnr-schema.ts';
import { createCard, type PropertyTemplate } from '../../../src/lib/logic/wire.ts';

const item = (source: RnrItem['source'], comment: string, key = comment): RnrItem => ({
  key,
  source,
  severity: 'major',
  title: titleOf(comment),
  comment,
  code: '',
});

describe('codes', () => {
  it('sort naturally: R1.2 before R1.10, a code before none', () => {
    const codes = ['R1.10', 'R1.2', '', 'AE.1', 'R1.1', 'R2.1'];
    expect([...codes].sort(compareCodes)).toEqual(['AE.1', 'R1.1', 'R1.2', 'R1.10', 'R2.1', '']);
  });

  it('number each source after the highest code a board gave it', () => {
    const items = [item('reviewer2', 'B.'), item('reviewer1', 'A.'), item('editor', 'E.')];
    expect(numbered(items, ['R1.7', 'R1.10', 'R2.x', 'E.2']).map((one) => one.code)).toEqual([
      'E.3',
      'R1.11',
      'R2.1',
    ]);
  });
});

describe('items', () => {
  it('title a comment by its first sentence, cut at a word', () => {
    expect(titleOf('Endogeneity. The measure is noisy.')).toBe('Endogeneity');
    const long = `${'word '.repeat(40)}end.`;
    const title = titleOf(long);
    expect(title.endsWith('…')).toBe(true);
    expect(title.length).toBeLessThanOrEqual(80);
    expect(title).not.toMatch(/wor…$/);
  });

  it('merge into the one above of the same source only', () => {
    const items = numbered([
      item('reviewer1', 'One.'),
      item('reviewer1', 'Two.'),
      item('reviewer2', 'Three.'),
    ]);
    const merged = mergeUp(items, 1);
    expect(merged).toHaveLength(2);
    expect(merged[0]?.comment).toBe('One.\n\nTwo.');
    expect(mergeUp(merged, 1)).toEqual(merged);
  });

  it('split at a paragraph, or at the sentence nearest the middle', () => {
    expect(splitPoint('One sentence only.')).toBeUndefined();
    expect(splitPoint('First.\n\nSecond.')).toBe(6);
    const split = splitAt([item('reviewer1', 'First point here. Second point there.')], 0);
    expect(split.map((one) => one.comment)).toEqual(['First point here.', 'Second point there.']);
    expect(split[1]?.title).toBe('Second point there');
    expect(new Set(split.map((one) => one.key)).size).toBe(2);
  });
});

describe('a card body', () => {
  it('is a valid body: the comment quoted, the response and the changes to write', () => {
    const body = itemBody('Line one.\n\nLine two.', HEADINGS_KO);
    expect(validateDoc(body)).toEqual([]);
    expect(body.content?.map((node) => node.type)).toEqual([
      'heading',
      'blockquote',
      'heading',
      'paragraph',
      'heading',
      'paragraph',
    ]);
    expect(body.content?.[1]?.content).toHaveLength(2);
    expect(validateDoc(itemBody('', HEADINGS_EN))).toEqual([]);
  });

  it('reads back its sections under Korean or English headings, with or without colons', () => {
    expect(sectionNamed('저자 답변')).toBe('response');
    expect(sectionNamed('Author Response:')).toBe('response');
    expect(sectionNamed('Our response (R1)')).toBe('response');
    expect(sectionNamed('원고 수정 발췌')).toBe('changes');
    expect(sectionNamed('Referee Comment')).toBe('comment');
    expect(sectionNamed('Results')).toBeUndefined();
    const body: DocNode = itemBody('The sample is small.', HEADINGS_EN);
    const content = [...(body.content ?? [])];
    content[3] = { type: 'paragraph', content: [{ type: 'text', text: 'We added 2 years.' }] };
    content.push({
      type: 'bulletList',
      content: [
        {
          type: 'listItem',
          content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Table 3' }] }],
        },
      ],
    });
    expect(sectionsOf({ type: 'doc', content })).toEqual({
      comment: 'The sample is small.',
      response: 'We added 2 years.',
      changes: '- Table 3',
    });
    expect(sectionsOf(null)).toEqual({ comment: '', response: '', changes: '' });
  });
});

const PROPERTIES: PropertyTemplate[] = [
  {
    id: 'src',
    name: '심사자',
    type: 'select',
    options: [
      { id: 's-ae', label: 'Associate Editor', color: 'purple' },
      { id: 's-r1', label: 'Reviewer 1', color: 'blue' },
      { id: 's-r2', label: '심사위원 2', color: 'green' },
    ],
  },
  { id: 'code', name: '항목 번호', type: 'text', options: [] },
  {
    id: 'sev',
    name: 'Severity',
    type: 'select',
    options: [
      { id: 'v-major', label: 'Major', color: 'red' },
      { id: 'v-minor', label: 'Minor', color: 'yellow' },
    ],
  },
  {
    id: 'status',
    name: '대응 상태',
    type: 'select',
    options: [
      { id: 't-todo', label: '미착수', color: 'gray' },
      { id: 't-done', label: '답변 완료', color: 'green' },
    ],
  },
  { id: 'loc', name: 'Manuscript Location', type: 'text', options: [] },
];

const card = (id: string, title: string, values: Record<string, string>) =>
  createCard({ id, title, fields: { properties: values } } as never);

describe('the schema', () => {
  it('finds the R&R properties by name and type, in Korean or English', () => {
    const found = rnrProperties(PROPERTIES);
    expect(found.source?.id).toBe('src');
    expect(found.severity?.id).toBe('sev');
    expect(found.status?.id).toBe('status');
    expect(found.location?.id).toBe('loc');
    expect(found.owner).toBeUndefined();
    expect(isRnrBoard(PROPERTIES)).toBe(true);
    expect(isRnrBoard([{ id: 'x', name: 'Status', type: 'select', options: [] }])).toBe(false);
  });

  it('takes a select named "Status" for the stage only where its options name R&R stages', () => {
    const status = (labels: string[]): PropertyTemplate => ({
      id: 's',
      name: 'Status',
      type: 'select',
      options: labels.map((label, at) => ({ id: `o${at}`, label, color: 'gray' })),
    });
    expect(rnrProperties([status(['To do', 'Doing', 'Done'])]).status).toBeUndefined();
    expect(rnrProperties([status(['Not started', 'Analysis / extra analysis'])]).status?.id).toBe(
      's',
    );
    expect(stageOfLabel('Analysis / extra analysis')).toBe('analysis');
    expect(stageOfLabel('분석 / 추가분석')).toBe('analysis');
  });

  it('reads option labels in either language', () => {
    expect(sourceOfLabel('심사자 B')).toBe('reviewer2');
    expect(sourceOfLabel('Referee 3')).toBe('reviewer3');
    expect(severityOfLabel('주요')).toBe('major');
    expect(stageOfLabel('Answered')).toBe('answered');
    expect(optionFor(PROPERTIES[0], 'reviewer2', sourceOfLabel)).toBe('s-r2');
    expect(optionFor(PROPERTIES[0], 'reviewer3', sourceOfLabel)).toBeUndefined();
  });
});

describe('coverage', () => {
  const cards = [
    card('c1', 'Typo', {
      src: 's-r1',
      code: 'R1.10',
      sev: 'v-minor',
      status: 't-done',
      loc: 'p. 3',
    }),
    card('c2', 'Sample', { src: 's-r1', code: 'R1.2', sev: 'v-major', status: 't-todo' }),
    card('c3', 'Contribution', { src: 's-ae', code: 'AE.1', status: 't-done' }),
    card('c4', 'Unrelated card', {}),
    card('c5', 'Loose', { code: 'X.1' }),
  ];
  const bodies = new Map<string, DocNode | null>([
    ['c1', itemBody('Fix the typo.', HEADINGS_EN)],
    ['c3', null],
  ]);
  const entries = entriesOf(cards, PROPERTIES, bodies);

  it('reads the R&R cards in the letter’s order: the editors, the reviewers, then the rest', () => {
    expect(entries.map((entry) => entry.code)).toEqual(['AE.1', 'R1.2', 'R1.10', 'X.1']);
    expect(entries[2]).toMatchObject({
      severity: 'minor',
      stage: 'answered',
      location: 'p. 3',
      read: true,
    });
    expect(entries[2]?.sections.comment).toBe('Fix the typo.');
  });

  it('counts each source’s answered items', () => {
    expect(progressOf(entries).map((one) => [one.source, one.answered, one.total])).toEqual([
      ['associate', 1, 1],
      ['reviewer1', 1, 2],
      [undefined, 0, 1],
    ]);
  });

  it('shows those not answered, or those read with no response', () => {
    expect(filtered(entries, 'open').map((entry) => entry.code)).toEqual(['R1.2', 'X.1']);
    expect(filtered(entries, 'empty').map((entry) => entry.code)).toEqual(['AE.1', 'R1.10']);
    expect(entriesOf(cards, PROPERTIES, NO_BODIES).every((entry) => !entry.read)).toBe(true);
  });
});

describe('labels a board may already use (R1 review)', () => {
  it('reads the academic editor, a fourth reviewer and 제N심사위원 as sources', () => {
    expect(sourceOfLabel('Academic Editor')).toBe('associate');
    expect(sourceOfLabel('Reviewer 4')).toBe('reviewer4');
    expect(sourceOfLabel('제2심사위원')).toBe('reviewer2');
    expect(sourceOfLabel('심사위원 라')).toBe('reviewer4');
    expect(sourceOfLabel('Reviewer 10')).toBeUndefined();
    expect(sourceOfLabel('Reviewer II')).toBe('reviewer2');
    expect(sourceOfLabel('Referee I')).toBe('reviewer1');
  });

  it('takes a select named 상태 for the stage where its options name one', () => {
    const select = (name: string, labels: string[]): PropertyTemplate => ({
      id: name,
      name,
      type: 'select',
      options: labels.map((label) => ({ id: label, label, color: 'default' })),
    });
    expect(rnrProperty([select('상태', ['미착수', '원고 반영'])], 'status')?.id).toBe('상태');
    expect(rnrProperty([select('상태', ['할 일', '완료'])], 'status')).toBeUndefined();
  });
});

describe('a response that names somebody or something (Codex)', () => {
  const body: DocNode = {
    type: 'doc',
    content: [
      { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Response' }] },
      {
        type: 'paragraph',
        content: [
          { type: 'text', text: 'As ' },
          { type: 'mention', attrs: { userId: 'u-1' } },
          { type: 'text', text: ' wrote in ' },
          { type: 'reference', attrs: { id: 'card-1' } },
          { type: 'text', text: '.' },
        ],
      },
    ],
  };

  it('keeps a mention and a reference by name', () => {
    const names = {
      user: (id: string) => (id === 'u-1' ? '김하나' : undefined),
      reference: (id: string) => (id === 'card-1' ? 'Robustness checks' : undefined),
    };
    expect(sectionsOf(body, names).response).toBe('As @김하나 wrote in Robustness checks.');
  });

  it('keeps them by their ids where no name is known', () => {
    expect(sectionsOf(body, NO_NAMES).response).toBe('As @u-1 wrote in [card-1].');
  });
});

describe('a response with a toggle, and a title cut at an emoji (Codex)', () => {
  const lone = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;

  it('keeps a toggle’s summary with what it hides', () => {
    const body: DocNode = {
      type: 'doc',
      content: [
        { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Response' }] },
        {
          type: 'details',
          content: [
            {
              type: 'detailsSummary',
              content: [
                { type: 'text', text: 'The robustness tests exclude observations before 2008.' },
              ],
            },
            {
              type: 'detailsContent',
              content: [
                {
                  type: 'paragraph',
                  content: [{ type: 'text', text: 'All results remain significant.' }],
                },
              ],
            },
          ],
        },
      ],
    };
    expect(sectionsOf(body).response).toBe(
      'The robustness tests exclude observations before 2008.\n\nAll results remain significant.',
    );
  });

  it('cuts a title between characters, not inside one', () => {
    const title = titleOf(`${'가'.repeat(78)}\u{1f600} and more words that run on`);
    expect(title).not.toMatch(lone);
    expect(title).toBe(`${'가'.repeat(78)}\u{1f600}…`);
    expect(titleOf(`${'가'.repeat(79)}\u{1f600}`)).toBe(`${'가'.repeat(79)}\u{1f600}`);
  });
});

describe('a code past the safe integers (CodeRabbit)', () => {
  it('is no highest code: the items after it are numbered apart', () => {
    const codes = numbered(
      [item('reviewer1', 'One.'), item('reviewer1', 'Two.')],
      ['R1.9007199254740993', 'R1.9007199254740991', 'R1.4'],
    ).map((one) => one.code);
    expect(codes).toEqual(['R1.5', 'R1.6']);
  });

  it('counts a long code it gave, and gives no code that is taken', () => {
    const codes = (taken: string[]): string[] =>
      numbered([item('reviewer1', 'One.'), item('reviewer1', 'Two.')], taken).map(
        (one) => one.code,
      );
    expect(codes(['R1.999999999'])).toEqual(['R1.1000000000', 'R1.1000000001']);
    expect(codes(['R1.999999999', 'R1.1000000000', 'R1.1000000001'])).toEqual([
      'R1.1000000002',
      'R1.1000000003',
    ]);
    expect(codes(['R1.999999999999999', 'R1.1000000000000000', 'R1.1000000000000002'])).toEqual([
      'R1.1000000000000001',
      'R1.1000000000000003',
    ]);
  });
});
