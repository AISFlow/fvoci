/**
 * A suggestion of the AI assistant put at the end of a body
 * (editor/append-markdown.ts): read as Markdown, after what the body has,
 * undone by the editor's undo, and refused by a body that only reads.
 */
import { Editor } from '@tiptap/core';
import { afterEach, describe, expect, it } from 'vitest';
import * as Y from 'yjs';

import { appendMarkdown } from '$lib/editor/append-markdown.ts';
import { BODY_FIELD } from '$lib/editor/body-editor.ts';
import { BodyTidy } from '$lib/editor/body-tidy.ts';
import { CheckedCollaboration } from '$lib/editor/content-check.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { toStoredDoc, validateDoc, type DocNode } from '$lib/editor/schema.ts';
import { normalizeQuizMarkdown } from '$lib/features/ai/quiz-markdown.ts';

const editors: Editor[] = [];

function create(editable = true): Editor {
  const made = new Editor({
    element: document.createElement('div'),
    extensions: bodyExtensions(),
    content: {
      type: 'doc',
      content: [{ type: 'paragraph', content: [{ type: 'text', text: '회의' }] }],
    },
    editable,
  });
  editors.push(made);
  return made;
}

afterEach(() => {
  for (const made of editors.splice(0)) made.destroy();
});

const blocks = (editor: Editor): string[] =>
  (toStoredDoc(editor.getJSON() as DocNode).content ?? []).map((node) => node.type);

describe('a suggestion put at the end of a body', () => {
  it('comes after what the body has, as the blocks its Markdown stands for', () => {
    const editor = create();
    expect(appendMarkdown(editor, '## 할 일\n\n- [ ] 배포 준비\n- [x] 회의록')).toBe(true);
    expect(blocks(editor)).toEqual(['paragraph', 'heading', 'taskList']);
    expect(editor.getText()).toContain('배포 준비');
    expect(editor.commands.undo()).toBe(true);
    expect(blocks(editor)).toEqual(['paragraph']);
  });

  it('keeps a line that starts with a date as Korean writes it as text', () => {
    const editor = create();
    expect(appendMarkdown(editor, '2026. 11. 30. 배포 회의\n- [ ] 준비')).toBe(true);
    expect(blocks(editor)).toEqual(['paragraph', 'paragraph', 'taskList']);
    expect(editor.getText()).toContain('2026. 11. 30. 배포 회의');
  });

  it('is refused by a body that only reads, and by nothing to put', () => {
    expect(appendMarkdown(create(false), '- [ ] 배포')).toBe(false);
    const editor = create();
    expect(appendMarkdown(editor, '   ')).toBe(false);
    expect(blocks(editor)).toEqual(['paragraph']);
  });

  it('isolates the AI insertion from immediate prior and follow-up typing in undo history', () => {
    const editor = create();
    editor.view.dispatch(editor.state.tr.insertText(' 메모', editor.state.doc.content.size - 1));
    expect(editor.getText()).toBe('회의 메모');

    expect(appendMarkdown(editor, '- [ ] AI 체크리스트')).toBe(true);
    expect(editor.getText()).toContain('회의 메모');
    expect(editor.getText()).toContain('AI 체크리스트');

    editor.view.dispatch(editor.state.tr.insertText(' 후속', editor.state.doc.content.size - 1));
    expect(editor.getText()).toContain('후속');

    // First undo reverts only the follow-up typing.
    expect(editor.commands.undo()).toBe(true);
    expect(editor.getText()).not.toContain('후속');
    expect(editor.getText()).toContain('AI 체크리스트');

    // Second undo reverts only the AI insertion while preserving prior user typing.
    expect(editor.commands.undo()).toBe(true);
    expect(editor.getText()).not.toContain('AI 체크리스트');
    expect(editor.getText()).toBe('회의 메모');
  });

  it('appends normalized self-check quiz details blocks with single-step undo across collaborative Yjs peers', () => {
    const docA = new Y.Doc();
    const docB = new Y.Doc();
    const sync = (): void => {
      Y.applyUpdate(docB, Y.encodeStateAsUpdate(docA));
      Y.applyUpdate(docA, Y.encodeStateAsUpdate(docB));
    };

    const makeCollab = (doc: Y.Doc): Editor => {
      const made = new Editor({
        element: document.createElement('div'),
        extensions: [
          CheckedCollaboration.configure({ document: doc, field: BODY_FIELD }),
          BodyTidy.configure({}),
          ...bodyExtensions({ history: false }),
        ],
        editable: true,
      });
      editors.push(made);
      return made;
    };

    const editorA = makeCollab(docA);
    const editorB = makeCollab(docB);
    editorA.commands.setContent({
      type: 'doc',
      content: [{ type: 'paragraph', content: [{ type: 'text', text: '단원 본문' }] }],
    });
    sync();

    const quizMarkdown = normalizeQuizMarkdown(
      [
        '```markdown',
        '<details><summary>Q1. 소유권 규칙은?</summary>값마다 소유자가 하나입니다.</details>',
        '<details>',
        '<summary>Q2. 빌림 규칙은?</summary>',
        '불변 참조와 가변 참조는 동시에 쓸 수 없습니다.',
        '</details>',
        '<details>',
        '<summary>Q3. 코드 예시</summary>',
        '```rust',
        'let x = String::from("<details>");',
        '```',
        '</details>',
        '```',
      ].join('\n'),
    );

    expect(appendMarkdown(editorA, quizMarkdown)).toBe(true);
    sync();

    const storedA = toStoredDoc(editorA.getJSON() as DocNode);
    const storedB = toStoredDoc(editorB.getJSON() as DocNode);
    expect(validateDoc(storedA)).toEqual([]);
    expect(storedB).toEqual(storedA);
    expect(blocks(editorA)).toEqual(['paragraph', 'details', 'details', 'details']);

    const detailsNodes = (storedA.content ?? []).filter((node) => node.type === 'details');
    expect(detailsNodes).toHaveLength(3);
    expect(detailsNodes[0]?.content?.[0]?.type).toBe('detailsSummary');
    expect(detailsNodes[0]?.content?.[0]?.content?.[0]?.text).toBe('Q1. 소유권 규칙은?');
    expect(detailsNodes[0]?.content?.[1]?.type).toBe('detailsContent');
    expect(detailsNodes[0]?.content?.[1]?.content?.[0]?.type).toBe('paragraph');
    expect(detailsNodes[0]?.content?.[1]?.content?.[0]?.content?.[0]?.text).toBe(
      '값마다 소유자가 하나입니다.',
    );
    expect(detailsNodes[2]?.content?.[1]?.content?.[0]?.type).toBe('codeBlock');

    // A single Cmd+Z / undo removes all three quiz details blocks in one Yjs undo step.
    expect(editorA.commands.undo()).toBe(true);
    sync();
    expect(blocks(editorA)).toEqual(['paragraph']);
    expect(blocks(editorB)).toEqual(['paragraph']);
    expect(editorA.getText()).toBe('단원 본문');
    expect(editorB.getText()).toBe('단원 본문');
  });

  it('normalizes quiz markdown edge cases without corrupting code spans, separate fences, or fenced blank lines', () => {
    // 1. Inline code span containing `</details>` must not split or prematurely close the block.
    const inlineCode = normalizeQuizMarkdown(
      '<details><summary>Q1. 닫는 태그</summary>Use `</details>` to close it.</details>',
    );
    expect(inlineCode).toBe(
      '<details>\n<summary>Q1. 닫는 태그</summary>\n\nUse `</details>` to close it.\n\n</details>',
    );
    const e1 = create();
    expect(appendMarkdown(e1, inlineCode)).toBe(true);
    expect(blocks(e1)).toEqual(['paragraph', 'details']);
    expect(e1.getText()).toContain('Use </details> to close it.');

    // 2. Two adjacent top-level fenced code blocks must never be unwrapped.
    const adjacentFences = [
      '```html',
      '<details><summary>A</summary>B</details>',
      '```',
      '',
      '```html',
      '<details><summary>C</summary>D</details>',
      '```',
    ].join('\n');
    expect(normalizeQuizMarkdown(adjacentFences)).toBe(adjacentFences);

    // 3. Inline triple-backtick code span on one line must not open a fence (CommonMark §4.5).
    const inlineTriple = normalizeQuizMarkdown(
      ['```code```', '<details><summary>Q2. 다음 질문</summary>정답입니다.</details>'].join('\n'),
    );
    expect(inlineTriple).toBe(
      [
        '```code```',
        '',
        '<details>',
        '<summary>Q2. 다음 질문</summary>',
        '',
        '정답입니다.',
        '',
        '</details>',
      ].join('\n'),
    );
    const e3 = create();
    expect(appendMarkdown(e3, inlineTriple)).toBe(true);
    expect(blocks(e3)).toEqual(['paragraph', 'paragraph', 'details']);

    // 4. Two `<details>` blocks on a single line protect both `<summary>` spans and separate cleanly.
    const sameLine = normalizeQuizMarkdown(
      '<details><summary>Q1</summary>A1</details><details><summary>Q2</summary>A2</details>',
    );
    expect(sameLine).toBe(
      [
        '<details>',
        '<summary>Q1</summary>',
        '',
        'A1',
        '',
        '</details>',
        '',
        '<details>',
        '<summary>Q2</summary>',
        '',
        'A2',
        '',
        '</details>',
      ].join('\n'),
    );
    const e4 = create();
    expect(appendMarkdown(e4, sameLine)).toBe(true);
    expect(blocks(e4)).toEqual(['paragraph', 'details', 'details']);

    // 5. Consecutive blank lines inside a fenced code block remain byte-for-byte intact.
    const fencedBlanks = [
      '<details>',
      '<summary>Q3. 파이썬 문자열</summary>',
      '',
      '```python',
      'text = """first',
      '',
      '',
      'last"""',
      '```',
      '',
      '</details>',
    ].join('\n');
    const normalizedBlanks = normalizeQuizMarkdown(fencedBlanks);
    expect(normalizedBlanks).toContain('text = """first\n\n\nlast"""');
    const e5 = create();
    expect(appendMarkdown(e5, normalizedBlanks)).toBe(true);
    const stored5 = toStoredDoc(e5.getJSON() as DocNode);
    const codeText = stored5.content?.[1]?.content?.[1]?.content?.[0]?.content?.[0]?.text;
    expect(codeText).toBe('text = """first\n\n\nlast"""');

    // 6. CommonMark 4-space (and tab) indented code blocks containing `<details>` / `<summary>`
    //    stay verbatim code blocks rather than splitting or prematurely closing quiz `<details>`.
    const indentedInQuiz = normalizeQuizMarkdown(
      [
        '<details>',
        '<summary>Q4. HTML 접기 태그 문법</summary>',
        '    <details><summary>안쪽 예시</summary>코드 본문</details>',
        '',
        '',
        '\t<details>',
        '\t<summary>탭 들여쓰기</summary>',
        '\t</details>',
        '</details>',
      ].join('\n'),
    );
    const e6 = create();
    expect(appendMarkdown(e6, indentedInQuiz)).toBe(true);
    expect(blocks(e6)).toEqual(['paragraph', 'details']);
    const stored6 = toStoredDoc(e6.getJSON() as DocNode);
    const q4Content = stored6.content?.[1]?.content?.[1]?.content;
    expect(q4Content?.[0]?.type).toBe('codeBlock');
    expect(q4Content?.[0]?.content?.[0]?.text).toBe(
      [
        '<details><summary>안쪽 예시</summary>코드 본문</details>',
        '',
        '',
        '<details>',
        '<summary>탭 들여쓰기</summary>',
        '</details>',
      ].join('\n'),
    );

    // Top-level 4-space indented code block on line 0 is also preserved as a code block.
    const topLevelIndented = '    <details><summary>코드만</summary>예시</details>';
    expect(normalizeQuizMarkdown(topLevelIndented)).toBe(topLevelIndented);
    const e7 = create();
    expect(appendMarkdown(e7, normalizeQuizMarkdown(topLevelIndented))).toBe(true);
    expect(blocks(e7)).toEqual(['paragraph', 'codeBlock']);

    // 7. CommonMark lazy paragraph continuation (4+ spaces immediately after a paragraph line,
    //    both inside an outer fence and bare) unwraps and normalizes `<details>` instead of skipping,
    //    while inline backtick/escaped `<details>` on a lazy line keeps the outer fence intact.
    const lazyBare = normalizeQuizMarkdown(
      ['퀴즈 안내:', '    <details><summary>Q5. 지연 줄</summary>정답</details>'].join('\n'),
    );
    const e8 = create();
    expect(appendMarkdown(e8, lazyBare)).toBe(true);
    expect(blocks(e8)).toEqual(['paragraph', 'paragraph', 'details']);

    const lazyFenced = normalizeQuizMarkdown(
      [
        '```markdown',
        '퀴즈 안내:',
        '    <details><summary>Q6. 펜스 안 지연 줄</summary>정답</details>',
        '```',
      ].join('\n'),
    );
    const e9 = create();
    expect(appendMarkdown(e9, lazyFenced)).toBe(true);
    expect(blocks(e9)).toEqual(['paragraph', 'paragraph', 'details']);

    const lazyInlineCodeFence = [
      '```markdown',
      '설명:',
      '    `<details>` 및 \\<details> 리터럴',
      '```',
    ].join('\n');
    expect(normalizeQuizMarkdown(lazyInlineCodeFence)).toBe(lazyInlineCodeFence);

    // 8. 10,000 consecutive blank lines inside an indented code block normalize in linear time (< 50ms).
    const hugeIndented = [
      '<details><summary>Q7. 대용량 빈 줄</summary>본문</details>',
      '',
      '    const start = 1;',
      ...Array.from({ length: 10_000 }, () => ''),
      '    const end = 2;',
    ].join('\n');
    const t0 = performance.now();
    const hugeOut = normalizeQuizMarkdown(hugeIndented);
    const elapsedMs = performance.now() - t0;
    expect(elapsedMs).toBeLessThan(50);
    expect(hugeOut).toContain(
      '    const start = 1;\n' + '\n'.repeat(10_000) + '    const end = 2;',
    );
  });
});
