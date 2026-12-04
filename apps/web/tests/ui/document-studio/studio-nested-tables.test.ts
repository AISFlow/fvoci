/**
 * Tables in a table's cell, in the studio: each paragraph knows the cell it is
 * in and the cell that cell's table is in; the page draws the inner table in
 * that cell, where it comes among the cell's paragraphs, and not after the
 * outer table. Tables nested thousands deep, or of thousands of rows, are read
 * and laid out without recursion, and drawn no deeper than `TABLES_DRAWN`.
 */
import { describe, expect, it } from 'vitest';

import {
  openPackage,
  type Block,
  type StudioPackage,
} from '$lib/features/document-studio/studio-package.ts';
import {
  canvasItems,
  TABLES_DRAWN,
  type CanvasItem,
} from '$lib/features/document-studio/studio-view.ts';

import { hangulDocumentOf, wordDocumentOf } from '../../support/studio-files.ts';

async function opened(bytes: Uint8Array): Promise<StudioPackage> {
  const document = await openPackage(bytes);
  if (!document) throw new Error('not opened');
  return document;
}

/** What the page draws, as text: a paragraph's text, or a table's rows of cells. */
function drawn(items: readonly CanvasItem[], blocks: readonly Block[]): unknown[] {
  return items.map((item) =>
    item.kind === 'block'
      ? blocks[item.index]?.text
      : { table: item.rows.map((row) => row.map((cell) => drawn(cell, blocks))) },
  );
}

/** How many tables deep the page draws: the deepest table in a table's cell. */
function deepest(items: readonly CanvasItem[]): number {
  let most = 0;
  const walk: { items: readonly CanvasItem[]; depth: number }[] = [{ items, depth: 0 }];
  for (let next = walk.pop(); next; next = walk.pop()) {
    for (const item of next.items) {
      if (item.kind !== 'table') continue;
      most = Math.max(most, next.depth + 1);
      for (const row of item.rows)
        for (const cell of row) walk.push({ items: cell, depth: next.depth + 1 });
    }
  }
  return most;
}

const p = (text: string): string => `<w:p><w:r><w:t>${text}</w:t></w:r></w:p>`;
const hp = (text: string): string =>
  `<hp:p paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"><hp:t>${text}</hp:t></hp:run></hp:p>`;
const hpTable = (cells: string[]): string =>
  `<hp:p paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"><hp:tbl><hp:tr>${cells
    .map((cell) => `<hp:tc><hp:subList>${cell}</hp:subList></hp:tc>`)
    .join('')}</hp:tr></hp:tbl></hp:run></hp:p>`;

const NESTED = [
  { table: [[['before', { table: [[['nested']]] }, 'after'], ['second cell']]] },
  'below the table',
];

describe('a table in a table', () => {
  it('in a Word document is drawn in the cell that holds it, among its paragraphs', async () => {
    const inner = `<w:tbl><w:tr><w:tc>${p('nested')}</w:tc></w:tr></w:tbl>`;
    const document = await opened(
      wordDocumentOf(
        `<w:tbl><w:tr><w:tc>${p('before')}${inner}${p('after')}</w:tc><w:tc>${p('second cell')}</w:tc></w:tr></w:tbl>${p('below the table')}`,
      ),
    );
    const nested = document.blocks.find((block) => block.text === 'nested');
    expect(nested?.cell).toMatchObject({ row: 0, column: 0, depth: 1 });
    expect(nested?.cell?.outer).toMatchObject({ row: 0, column: 0, depth: 0 });
    expect(document.blocks.find((block) => block.text === 'second cell')?.cell).toMatchObject({
      column: 1,
      depth: 0,
      outer: undefined,
    });
    expect(drawn(canvasItems(document.blocks), document.blocks)).toEqual(NESTED);
  });

  it('in a Hangul document is drawn there too', async () => {
    const document = await opened(
      hangulDocumentOf(
        `${hpTable([`${hp('before')}${hpTable([hp('nested')])}${hp('after')}`, hp('second cell')])}${hp('below the table')}`,
      ),
    );
    expect(drawn(canvasItems(document.blocks), document.blocks)).toEqual(NESTED);
  });

  it('nested thousands deep opens, every paragraph drawn once, no deeper than TABLES_DRAWN', async () => {
    const depth = 3000;
    let body = p('core');
    for (let level = depth; level > 0; level -= 1)
      body = `<w:tbl><w:tr><w:tc>${p(`level ${String(level)}`)}${body}</w:tc></w:tr></w:tbl>`;
    const document = await opened(wordDocumentOf(body));
    expect(document.blocks).toHaveLength(depth + 1);
    expect(document.blocks.at(-1)?.cell?.depth).toBe(depth - 1);
    const items = canvasItems(document.blocks);
    expect(deepest(items)).toBe(TABLES_DRAWN);
    const indexes: number[] = [];
    const walk = [items];
    for (let next = walk.pop(); next; next = walk.pop())
      for (const item of next) {
        if (item.kind === 'block') indexes.push(item.index);
        else for (const row of item.rows) walk.push(...row);
      }
    expect(indexes.sort((a, b) => a - b)).toEqual(document.blocks.map((_, index) => index));
  });

  it('of thousands of rows tells each row where it is', async () => {
    const rows = 8000;
    const body = Array.from(
      { length: rows },
      (_, row) => `<w:tr><w:tc>${p(`row ${String(row)}`)}</w:tc><w:tc>${p('x')}</w:tc></w:tr>`,
    ).join('');
    const document = await opened(wordDocumentOf(`<w:tbl>${body}</w:tbl>`));
    expect(document.blocks.at(-2)?.cell).toMatchObject({ row: rows - 1, column: 0 });
    expect(document.blocks.at(-1)?.cell).toMatchObject({ row: rows - 1, column: 1 });
    const [table] = canvasItems(document.blocks);
    expect(table?.kind === 'table' ? table.rows.length : 0).toBe(rows);
  });
});
