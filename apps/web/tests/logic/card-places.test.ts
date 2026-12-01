/**
 * The places of a board's cards, held against the vectors the server passes too
 * (`contracts/card-order-vectors.json`): byte for byte the same places between
 * two, the same board numbered anew, the same cards placed among others.
 */
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

import { placeCardsAt, spreadOrders, type PlacedCard } from '$lib/logic/card-places.ts';
import { orderBetween } from '$lib/logic/page-order.ts';

interface Vectors {
  between: { before: string | null; after: string | null; order: string }[];
  spread: { count: number; orders: string[] }[];
  place: {
    note: string;
    others: { id: string; order: string | null; createdAt: number }[];
    at: number;
    count: number;
    orders: string[];
    renumbered: [string, string][];
  }[];
}

const CONTRACTS = path.resolve(import.meta.dirname, '../../../../contracts');
const vectors = JSON.parse(
  readFileSync(path.join(CONTRACTS, 'card-order-vectors.json'), 'utf8'),
) as Vectors;

describe('the places of cards, as the server gives them', () => {
  it('between two', () => {
    expect(vectors.between.length).toBeGreaterThan(5);
    for (const { before, after, order } of vectors.between) {
      expect(orderBetween(before ?? undefined, after ?? undefined), `${before} ${after}`).toBe(
        order,
      );
    }
  });

  it('spread over a board numbered anew', () => {
    for (const { count, orders } of vectors.spread) {
      expect(spreadOrders(count), String(count)).toEqual(orders);
    }
  });

  it('placed among the other cards', () => {
    for (const { note, others, at, count, orders, renumbered } of vectors.place) {
      const placed: PlacedCard[] = others.map((other) => ({
        id: other.id,
        order: other.order ?? undefined,
        createdAt: other.createdAt,
      }));
      expect(placeCardsAt(placed, at, count), note).toEqual({ orders, renumbered });
    }
  });
});
