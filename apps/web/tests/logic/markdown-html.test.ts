/** The tags of HTML written in Markdown, as the toggles' readers find them (`logic/markdown-html.ts`). */
import { describe, expect, it } from 'vitest';

import {
  closedAfter,
  closesDetailsLine,
  opensDetailsLine,
  tagAt,
  tagsIn,
} from '$lib/logic/markdown-html.ts';

import { growthOverLinear } from '../support/growth.ts';

describe('a tag written in Markdown', () => {
  it('ends at the > that no quoted value holds, its name in lower case', () => {
    const text = '<DETAILS title="a > b" open>x';
    expect(tagAt(text, 0)).toEqual({ name: 'details', closing: false, end: text.indexOf('x') });
    const attributes = `<details _a:b.c-1 = 'x "y"' d=e/f g\n=h>x`;
    expect(tagAt(attributes, 0)?.end).toBe(attributes.indexOf('>x') + 1);
    expect(tagAt('</summary  >', 0)).toEqual({ name: 'summary', closing: true, end: 12 });
  });

  it('ends at />, as HTML reads an open tag written so', () => {
    expect(tagAt('<details/>x', 0)).toEqual({ name: 'details', closing: false, end: 10 });
    expect(tagAt('<details open />x', 0)?.end).toBe(16);
    expect(opensDetailsLine('<details/>')).toBe(true);
    expect(tagAt('</details/>', 0)).toBeUndefined();
  });

  it('is no tag at the first character that cannot go on with one', () => {
    for (const text of [
      '<details',
      '<details title="a>',
      '< details>',
      '<1x>',
      '<detailsx',
      // A quote in a bare word, a bare value with a quote or a backtick, an attribute
      // that starts as none does, one with no white space before it.
      "<details don't>",
      '<details a=b"c>',
      '<details a=`b`>',
      '<details !x>',
      '<details a="b"c>',
      '<details / >',
      // A value whose quote is not closed: the < after it starts a tag of its own.
      '<details x="<details>',
    ]) {
      expect(tagAt(text, 0), text).toBeUndefined();
    }
    expect(opensDetailsLine('<details x="<details>')).toBe(false);
    expect([...tagsIn('<details x="<details>')].map(({ start }) => start)).toEqual([12]);
  });

  it('holds no tag in a quoted value: the next is looked for after it', () => {
    const text = '<details title="Use <details> here"><summary a=\'</summary>\'>S</summary>';
    expect([...tagsIn(text)].map(({ name, closing }) => [name, closing])).toEqual([
      ['details', false],
      ['summary', false],
      ['summary', true],
    ]);
  });

  it('finds every tag of a text, and the first close no backslash of its own escapes', () => {
    const text = '<summary>a \\</summary> b \\\\</summary> c';
    expect([...tagsIn(text)].map(({ name, closing, start }) => [name, closing, start])).toEqual([
      ['summary', false, 0],
      ['summary', true, 12],
      ['summary', true, 27],
    ]);
    expect(closedAfter(text, 9, 'summary')).toEqual({ start: 27, end: 37 });
  });

  it('opens and closes a toggle on a line at most three spaces in', () => {
    expect(opensDetailsLine('   <details open>text')).toBe(true);
    expect(opensDetailsLine('    <details>')).toBe(false);
    expect(closesDetailsLine(' </details >')).toBe(true);
    expect(closesDetailsLine('</details> more')).toBe(false);
  });

  it('reads 100 KB of tags that never end in time linear in its length', () => {
    // Every input is read 5 times long and 80 times short: seconds on a slow or busy machine.
    // Each < starts a reading that goes on far and then fails: at a < in an unquoted place,
    // a quote left open, quotes of both kinds over each other, a summary never closed.
    const read = (text: string): void => {
      Array.from(tagsIn(text));
      closedAfter(text, 0, 'summary');
    };
    for (const [make, count, tags] of [
      [(n: number) => 'x <a b '.repeat(n), 15_000, 0],
      [(n: number) => '<a x="'.repeat(n), 17_000, 0],
      [(n: number) => '<a x=\' y="'.repeat(n), 10_000, 0],
      [(n: number) => `<a x="${"<b y=' ".repeat(n)}`, 14_300, 0],
      [(n: number) => '<summary>'.repeat(n), 11_000, 11_000],
    ] as const) {
      const text = make(count);
      expect([...tagsIn(text)]).toHaveLength(tags);
      expect(closedAfter(text, 0, 'summary')).toBeUndefined();
      expect(growthOverLinear(make, count, read), text.slice(0, 12)).toBeLessThan(4);
    }
  }, 30_000);
});
