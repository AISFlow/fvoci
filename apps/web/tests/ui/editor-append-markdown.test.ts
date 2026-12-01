/**
 * A suggestion of the AI assistant put at the end of a body
 * (editor/append-markdown.ts): read as Markdown, after what the body has,
 * undone by the editor's undo, and refused by a body that only reads.
 */
import { Editor } from '@tiptap/core';
import { afterEach, describe, expect, it } from 'vitest';

import { appendMarkdown } from '$lib/editor/append-markdown.ts';
import { bodyExtensions } from '$lib/editor/extensions.ts';
import { toStoredDoc, type DocNode } from '$lib/editor/schema.ts';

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
});
