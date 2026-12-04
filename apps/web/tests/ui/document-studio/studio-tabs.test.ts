/** The studio's tabs, their keys and how documents are shown. */
import { beforeEach, describe, expect, it } from 'vitest';

import { STUDIO_KEYS } from '$lib/file-viewer/studio.ts';
import {
  closeKeyLabel,
  studioKey,
  tabKeyLabel,
} from '$lib/features/document-studio/studio-keys.ts';
import { markdownHeadings, statsOf } from '$lib/features/document-studio/studio-outline.ts';
import {
  keepTabs,
  readTabs,
  TAB_LIMIT,
  withoutTab,
  withTab,
} from '$lib/features/document-studio/studio-tabs.ts';
import type { Block } from '$lib/features/document-studio/studio-package.ts';
import { canvasItems, stepZoom } from '$lib/features/document-studio/studio-view.ts';

const tab = (fileId: string) => ({ containerId: 'b1', fileId });
const PLACE = { userId: 'u1', workspaceId: 'w1' };

beforeEach(() => {
  sessionStorage.clear();
});

describe('tabs', () => {
  it('opens a tab at the end, once, and closes the oldest past the limit', () => {
    expect(withTab([tab('a')], tab('b'))).toEqual([tab('a'), tab('b')]);
    expect(withTab([tab('a'), tab('b')], tab('a'))).toEqual([tab('a'), tab('b')]);
    const many = Array.from({ length: TAB_LIMIT }, (_, index) => tab(`f${index}`));
    const more = withTab(many, tab('new'));
    expect(more).toHaveLength(TAB_LIMIT);
    expect(more[0]).toEqual(tab('f1'));
    expect(more.at(-1)).toEqual(tab('new'));
  });

  it('lets the oldest go that loses nothing: a tab whose changes keep no draft stays', () => {
    const many = Array.from({ length: TAB_LIMIT }, (_, index) => tab(`f${index}`));
    const pinned = (each: { fileId: string }) => each.fileId === 'f0' || each.fileId === 'f1';
    const more = withTab(many, tab('new'), pinned);
    expect(more).toHaveLength(TAB_LIMIT);
    expect(more.slice(0, 3)).toEqual([tab('f0'), tab('f1'), tab('f3')]);
    expect(more.at(-1)).toEqual(tab('new'));
    // Every one pinned: the new tab still opens, past the limit, and none is lost.
    const all = withTab(many, tab('new'), () => true);
    expect(all).toHaveLength(TAB_LIMIT + 1);
  });

  it('shows the tab after one closed, else the one before, else none', () => {
    const three = [tab('a'), tab('b'), tab('c')];
    expect(withoutTab(three, tab('b'))).toEqual({ tabs: [tab('a'), tab('c')], next: tab('c') });
    expect(withoutTab(three, tab('c'))).toEqual({ tabs: [tab('a'), tab('b')], next: tab('b') });
    expect(withoutTab([tab('a')], tab('a'))).toEqual({ tabs: [], next: undefined });
    expect(withoutTab(three, tab('x'))).toEqual({ tabs: three, next: undefined });
  });

  it("keeps identifiers only, by reader and workspace, and reads no other's", () => {
    keepTabs(PLACE, [tab('a'), tab('b')]);
    expect(readTabs(PLACE)).toEqual([tab('a'), tab('b')]);
    expect(readTabs({ ...PLACE, userId: 'u2' })).toEqual([]);
    expect(readTabs({ ...PLACE, workspaceId: 'w2' })).toEqual([]);
    expect(sessionStorage.getItem(`${STUDIO_KEYS}tabs:u1:w1`)).toBe(
      JSON.stringify([tab('a'), tab('b')]),
    );
    keepTabs(PLACE, []);
    expect(sessionStorage.getItem(`${STUDIO_KEYS}tabs:u1:w1`)).toBeNull();
  });

  it('reads past anything not a tab', () => {
    sessionStorage.setItem(
      `${STUDIO_KEYS}tabs:u1:w1`,
      JSON.stringify([tab('a'), { containerId: 'b1' }, { containerId: '../x', fileId: 'f' }, 'x']),
    );
    expect(readTabs(PLACE)).toEqual([tab('a')]);
    sessionStorage.setItem(`${STUDIO_KEYS}tabs:u1:w1`, '{broken');
    expect(readTabs(PLACE)).toEqual([]);
  });
});

describe('keys', () => {
  const press = (
    code: string,
    mods: Partial<Record<'ctrl' | 'meta' | 'alt' | 'shift', boolean>> = {},
  ) => ({
    key: code.startsWith('Key') ? code.slice(3).toLowerCase() : code.slice(5),
    code,
    ctrlKey: mods.ctrl ?? false,
    metaKey: mods.meta ?? false,
    altKey: mods.alt ?? false,
    shiftKey: mods.shift ?? false,
  });

  it('saves with Ctrl+S, or ⌘S on Apple devices, on any layout', () => {
    expect(studioKey(press('KeyS', { ctrl: true }), 'Win32')).toEqual({ kind: 'save' });
    expect(studioKey(press('KeyS', { meta: true }), 'MacIntel')).toEqual({ kind: 'save' });
    expect(studioKey({ ...press('KeyS', { ctrl: true }), key: 'ㄴ' }, 'Linux x86_64')).toEqual({
      kind: 'save',
    });
    expect(studioKey(press('KeyS', { meta: true }), 'Win32')).toBeUndefined();
  });

  it('goes to tabs with Alt+digit, ⌃digit on Apple devices, or the browser keys where it leaves them', () => {
    expect(studioKey(press('Digit3', { alt: true }), 'Win32')).toEqual({ kind: 'tab', index: 2 });
    expect(studioKey(press('Digit1', { ctrl: true }), 'MacIntel')).toEqual({
      kind: 'tab',
      index: 0,
    });
    expect(studioKey(press('Digit9', { ctrl: true }), 'Win32')).toEqual({ kind: 'tab', index: 8 });
    expect(studioKey(press('Digit2', { meta: true }), 'MacIntel')).toEqual({
      kind: 'tab',
      index: 1,
    });
    // Option types a character on a Mac; AltGr (Ctrl with Alt) types one elsewhere.
    expect(studioKey(press('Digit1', { alt: true }), 'MacIntel')).toBeUndefined();
    expect(studioKey(press('Digit1', { alt: true, ctrl: true }), 'Win32')).toBeUndefined();
    expect(studioKey(press('Digit0', { alt: true }), 'Win32')).toBeUndefined();
    expect(studioKey(press('Digit1', { alt: true, shift: true }), 'Win32')).toBeUndefined();
  });

  it('closes the tab shown with Alt+W, ⌃W on Apple devices, never the browser key', () => {
    expect(studioKey(press('KeyW', { alt: true }), 'Win32')).toEqual({ kind: 'close' });
    expect(studioKey(press('KeyW', { ctrl: true }), 'MacIntel')).toEqual({ kind: 'close' });
    expect(studioKey(press('KeyW', { ctrl: true }), 'Win32')).toBeUndefined();
    expect(studioKey(press('KeyW', { meta: true }), 'MacIntel')).toBeUndefined();
    expect(studioKey(press('KeyW', { alt: true }), 'MacIntel')).toBeUndefined();
  });

  it('names the keys as the platform does', () => {
    expect(tabKeyLabel(0, 'MacIntel')).toBe('⌃1');
    expect(tabKeyLabel(4, 'Win32')).toBe('Alt+5');
    expect(closeKeyLabel('iPad')).toBe('⌃W');
    expect(closeKeyLabel('Linux x86_64')).toBe('Alt+W');
  });
});

describe('outline, figures and zoom', () => {
  it('reads Markdown headings by line offset, outside fenced code', () => {
    const text = '# One\ntext\n```\n# not\n```\n## Two ##\n#nope';
    expect(markdownHeadings(text)).toEqual([
      { level: 1, text: 'One', at: 0 },
      { level: 2, text: 'Two', at: text.indexOf('## Two') },
    ]);
  });

  it('closes a fence of code only by one of the same character, as long, and bare', () => {
    expect(markdownHeadings('```\n~~~\n# a\n```\n# One').map((one) => one.text)).toEqual(['One']);
    expect(markdownHeadings('````\n```\n# b\n````\n# Two').map((one) => one.text)).toEqual(['Two']);
    expect(
      markdownHeadings('```js\n# c\n``` not\n# d\n```\n# Three').map((one) => one.text),
    ).toEqual(['Three']);
  });

  it('counts characters as code points, words, and paragraphs', () => {
    expect(statsOf(true, ['가나 다\n\n😀 x\n'])).toEqual({
      characters: 7,
      words: 4,
      paragraphs: 2,
    });
    expect(statsOf(false, ['제목', '', '본문 둘'])).toEqual({
      characters: 6,
      words: 3,
      paragraphs: 2,
    });
  });

  it('draws each table where it first comes, telling apart two at the same place of two parts', () => {
    const block = (part: string, table?: number, row = 0, column = 0) =>
      ({
        part,
        cell: table === undefined ? undefined : { table, row, column },
      }) as unknown as Block;
    const items = canvasItems([
      block('s0'),
      block('s0', 40, 0, 0),
      block('s0', 40, 0, 1),
      block('s1', 40, 0, 0),
      block('s1', 40, 2, 1),
      block('s1'),
    ]);
    const at = (index: number) => [{ kind: 'block', index }];
    expect(items).toEqual([
      { kind: 'block', index: 0 },
      { kind: 'table', key: 's0#40', rows: [[at(1), at(2)]] },
      { kind: 'table', key: 's1#40', rows: [[at(3)], [], [[], at(4)]] },
      { kind: 'block', index: 5 },
    ]);
  });

  it('zooms by steps between 80% and 150%', () => {
    expect(stepZoom(100, 1)).toBe(110);
    expect(stepZoom(150, 1)).toBe(150);
    expect(stepZoom(80, -1)).toBe(80);
    expect(stepZoom(125, -1)).toBe(110);
    expect(stepZoom(97, 1)).toBe(110);
  });
});
