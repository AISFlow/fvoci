/**
 * Self-check quizzes whose answers are `<details>` nested in the entries of a list
 * (features/ai/quiz-markdown.ts, quiz-list-details.ts): indented as the entry's own
 * content, after a blank line or none, they are toggles of their own after their
 * question, not indented code, and a fence around the quiz comes off; flat quizzes and
 * code read as before. Code in an entry stays code, a fence opened on its marker's line
 * too, and an entry ends where CommonMark ends it.
 */
import { Editor } from '@tiptap/core';
import { afterEach, describe, expect, it } from 'vitest';

import { appendMarkdown } from '$lib/editor/append-markdown.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { toStoredDoc, type DocNode } from '$lib/editor/schema.ts';
import { normalizeQuizMarkdown } from '$lib/features/ai/quiz-markdown.ts';

import { growthOverLinear } from '../support/growth.ts';

const editors: Editor[] = [];

afterEach(() => {
  for (const made of editors.splice(0)) made.destroy();
});

/** The blocks a body holds after the quiz is put at its end, as stored. */
function appended(markdown: string): DocNode[] {
  const editor = new Editor({
    element: document.createElement('div'),
    extensions: bodyExtensions(),
    content: { type: 'doc', content: [{ type: 'paragraph' }] },
  });
  editors.push(editor);
  expect(appendMarkdown(editor, markdown)).toBe(true);
  return (toStoredDoc(editor.getJSON() as DocNode).content ?? []).slice(1);
}

/** The text of a node and all it holds. */
function textOf(node: DocNode | undefined): string {
  if (!node) return '';
  return (node.text ?? '') + (node.content ?? []).map(textOf).join('');
}

/** The summary's text and the blocks of what a toggle hides. */
function toggle(node: DocNode | undefined): { summary: string; hidden: DocNode[] } {
  expect(node?.type).toBe('details');
  return {
    summary: textOf(node?.content?.[0]),
    hidden: node?.content?.[1]?.content ?? [],
  };
}

describe('quiz answers nested in a numbered list', () => {
  it('unwraps a fenced quiz whose answers follow a blank line, four spaces in', () => {
    const quiz = normalizeQuizMarkdown(
      [
        '```markdown',
        '1. 소유권 규칙은?',
        '',
        '    <details><summary>정답</summary>값마다 소유자가 하나입니다.</details>',
        '',
        '2. 빌림 규칙은?',
        '',
        '    <details><summary>정답</summary>불변과 가변 참조는 함께 쓸 수 없습니다.</details>',
        '```',
      ].join('\n'),
    );
    expect(quiz).toBe(
      [
        '1. 소유권 규칙은?',
        '',
        '<details>',
        '<summary>정답</summary>',
        '',
        '값마다 소유자가 하나입니다.',
        '',
        '</details>',
        '',
        '2. 빌림 규칙은?',
        '',
        '<details>',
        '<summary>정답</summary>',
        '',
        '불변과 가변 참조는 함께 쓸 수 없습니다.',
        '',
        '</details>',
      ].join('\n'),
    );
    const blocks = appended(quiz);
    expect(blocks.map((node) => node.type)).toEqual([
      'orderedList',
      'details',
      'orderedList',
      'details',
    ]);
    expect(textOf(blocks[0])).toBe('소유권 규칙은?');
    expect(blocks[2]?.attrs?.start, 'the second question keeps its number').toBe(2);
    const first = toggle(blocks[1]);
    expect(first.summary).toBe('정답');
    expect(first.hidden.map(textOf)).toEqual(['값마다 소유자가 하나입니다.']);
    expect(toggle(blocks[3]).hidden.map(textOf)).toEqual([
      '불변과 가변 참조는 함께 쓸 수 없습니다.',
    ]);
  });

  it('reads answers of several lines with no blank line, their code kept as code', () => {
    const quiz = normalizeQuizMarkdown(
      [
        '1. 첫 질문',
        '    <details>',
        '    <summary>답 보기</summary>',
        '    첫 답입니다.',
        '    </details>',
        '2. 둘째 질문',
        '    <details>',
        '    <summary>답 보기</summary>',
        '',
        '    ```rust',
        '    let x = String::from("<details>");',
        '    ```',
        '    </details>',
      ].join('\n'),
    );
    const blocks = appended(quiz);
    expect(blocks.map((node) => node.type)).toEqual([
      'orderedList',
      'details',
      'orderedList',
      'details',
    ]);
    expect(toggle(blocks[1]).hidden.map(textOf)).toEqual(['첫 답입니다.']);
    const code = toggle(blocks[3]).hidden;
    expect(code.map((node) => node.type)).toEqual(['codeBlock']);
    expect(textOf(code[0])).toBe('let x = String::from("<details>");');
  });

  it('takes the answers of a bulleted list out too, two spaces in', () => {
    const blocks = appended(
      normalizeQuizMarkdown(
        [
          '- Q1. 수도는?',
          '  <details><summary>정답</summary>서울</details>',
          '- Q2. 강은?',
          '  <details><summary>정답</summary>한강</details>',
        ].join('\n'),
      ),
    );
    expect(blocks.map((node) => node.type)).toEqual([
      'bulletList',
      'details',
      'bulletList',
      'details',
    ]);
    expect(toggle(blocks[3]).hidden.map(textOf)).toEqual(['한강']);
  });

  it('leaves a toggle in a fenced code block of an entry as code', () => {
    const quiz = [
      '1. HTML로 접는 법은?',
      '',
      '    ```html',
      '    <details><summary>예시</summary>본문</details>',
      '    ```',
    ].join('\n');
    // Nothing to read as a toggle outside code: the text is left as it is.
    expect(normalizeQuizMarkdown(quiz)).toBe(quiz);
    const blocks = appended(quiz);
    expect(blocks.map((node) => node.type)).toEqual(['orderedList']);
    expect(textOf(blocks[0])).toContain('<details><summary>예시</summary>본문</details>');
  });
});

/** The types of `node` and of all it holds, depth first. */
function typesIn(node: DocNode): string[] {
  return [node.type, ...(node.content ?? []).flatMap(typesIn)];
}

describe('code in a list entry, and entries that end, as CommonMark reads them', () => {
  const sample = '<details><summary>예시</summary>본문</details>';
  const fenced: Record<string, string[]> = {
    'a fence on the marker line, the toggle four columns in after a blank line': [
      '1. ```html',
      '',
      `    ${sample}`,
      '    ```',
    ],
    'its tilde twin': ['1. ~~~', '', `    ${sample}`, '    ~~~'],
    'a bullet, the toggle five columns in': ['- ```', `     ${sample}`, '  ```'],
    'a fence on the marker line, the toggle three columns in, and an entry after': [
      '1. ```html',
      `   ${sample}`,
      '   ```',
      '2. 다음',
    ],
  };
  for (const [shape, lines] of Object.entries(fenced)) {
    it(`keeps a toggle in a fence of an entry as code: ${shape}`, () => {
      const quiz = lines.join('\n');
      expect(normalizeQuizMarkdown(quiz), 'nothing to take out').toBe(quiz);
      const blocks = appended(quiz);
      expect(blocks.map((node) => node.type)).toEqual([
        lines[0]?.startsWith('-') ? 'bulletList' : 'orderedList',
      ]);
      const types = blocks.flatMap(typesIn);
      expect(types).toContain('codeBlock');
      expect(types, 'no toggle').not.toContain('details');
      expect(textOf(blocks[0])).toContain(sample);
      if (lines.at(-1) === '2. 다음') expect(blocks[0]?.content).toHaveLength(2);
    });
  }

  it('keeps code of a fence four columns in, and takes the answer of the next entry out', () => {
    const blocks = appended(
      normalizeQuizMarkdown(
        [
          '1. 접는 HTML은?',
          '    ```html',
          `    ${sample}`,
          '    ```',
          '2. 수도는?',
          '    <details><summary>정답</summary>서울</details>',
        ].join('\n'),
      ),
    );
    expect(blocks.map((node) => node.type)).toEqual(['orderedList', 'details']);
    expect(blocks[0]?.content, 'both questions').toHaveLength(2);
    expect(blocks.slice(0, 1).flatMap(typesIn)).toContain('codeBlock');
    expect(toggle(blocks[1]).hidden.map(textOf)).toEqual(['서울']);
  });

  it('ends an entry with nothing on its marker line at a blank line: what is indented after is code', () => {
    const quiz = ['1.', '', `    ${sample}`].join('\n');
    expect(normalizeQuizMarkdown(quiz)).toBe(quiz);
    expect(appended(quiz).map((node) => node.type)).toEqual(['orderedList', 'codeBlock']);
  });

  it('ends a list at a block quote: a toggle indented after it is code', () => {
    const quiz = ['1. 질문', '> 인용', '', `    ${sample}`].join('\n');
    expect(normalizeQuizMarkdown(quiz)).toBe(quiz);
    expect(appended(quiz).map((node) => node.type)).toEqual([
      'orderedList',
      'blockquote',
      'codeBlock',
    ]);
  });

  it('keeps the next question an entry after text that follows an answer taken out', () => {
    const blocks = appended(
      normalizeQuizMarkdown(
        [
          '1. 첫 질문',
          '    <details><summary>답</summary>첫 답</details>',
          '    참고: 설명입니다.',
          '2. 둘째 질문',
          '    <details><summary>답</summary>둘째 답</details>',
        ].join('\n'),
      ),
    );
    expect(blocks.map((node) => node.type)).toEqual([
      'orderedList',
      'details',
      'paragraph',
      'orderedList',
      'details',
    ]);
    expect(textOf(blocks[2])).toBe('참고: 설명입니다.');
    expect(blocks[3]?.attrs?.start, 'numbered on').toBe(2);
    expect(textOf(blocks[3])).toBe('둘째 질문');
    expect(toggle(blocks[4]).hidden.map(textOf)).toEqual(['둘째 답']);
  });
});

describe('flat quizzes, as before', () => {
  it('separates adjacent toggles at the top level', () => {
    const blocks = appended(
      normalizeQuizMarkdown(
        '<details><summary>Q1</summary>A1</details>\n<details><summary>Q2</summary>A2</details>',
      ),
    );
    expect(blocks.map((node) => node.type)).toEqual(['details', 'details']);
    expect(toggle(blocks[1]).hidden.map(textOf)).toEqual(['A2']);
  });

  it('keeps a toggle indented four spaces after a blank line, outside any list, as code', () => {
    const quiz = ['질문 목록', '', '    <details><summary>코드</summary>예시</details>'].join('\n');
    expect(normalizeQuizMarkdown(quiz)).toBe(quiz);
    expect(appended(quiz).map((node) => node.type)).toEqual(['paragraph', 'codeBlock']);
  });
});

describe('the tags of toggles in a quiz, as CommonMark reads a tag', () => {
  it('leaves a line with no tag of a toggle as it is written', () => {
    expect(normalizeQuizMarkdown('<detailsx>- \n<details>')).toBe('<detailsx>- \n\n<details>');
  });

  it('reads 100 KB of tags that never end, and of summaries never closed, in linear time', () => {
    // Every input is read 5 times long and 80 times short: seconds on a slow or busy machine.
    for (const [make, count] of [
      [(n: number) => `<details>\n${'<a x="'.repeat(n)}`, 20_000],
      [(n: number) => `<details>\n${'<a b '.repeat(n)}`, 20_000],
      [(n: number) => `<details>\n${'<summary>'.repeat(n)}`, 11_200],
      [(n: number) => `<details>\n${'<summary>'.repeat(n)}\`</summary>\``, 11_200],
    ] as const) {
      const quiz = make(count);
      expect(normalizeQuizMarkdown(quiz).startsWith('<details>\n')).toBe(true);
      expect(growthOverLinear(make, count, normalizeQuizMarkdown), quiz.slice(10, 22)).toBeLessThan(
        4,
      );
    }
  }, 30_000);
});
