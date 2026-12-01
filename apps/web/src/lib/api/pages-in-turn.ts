/**
 * A list read page after page of `perPage`, each page once the one before it
 * came back, until one is short: for a list whose route takes fewer items a
 * page than lists do (`getSharedBlocks` below a card takes at most 100). An
 * item that moved to a later page meanwhile is kept once, where it was first
 * read.
 */
export async function pagesInTurn<T extends { id: string }>(
  read: (paging: { page: number; perPage: number }) => Promise<T[]>,
  perPage: number,
): Promise<T[]> {
  const seen = new Set<string>();
  const items: T[] = [];
  for (let page = 0; ; page += 1) {
    const one = await read({ page, perPage });
    for (const item of one) {
      if (seen.has(item.id)) continue;
      seen.add(item.id);
      items.push(item);
    }
    if (one.length < perPage) return items;
  }
}
