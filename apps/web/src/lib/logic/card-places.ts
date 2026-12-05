/**
 * The places of a board's cards in its manual order, made as the server makes
 * them (`crates/model/src/card_order.rs`): each card that is no template has
 * its own (`order`, {@link orderBetween}), and cards placed among others take
 * places between their new neighbours. Only where there is no room (a card
 * before the place has none, two neighbours have the same, or the places would
 * grow past {@link CARD_ORDER_MAX_CHARS}) is the whole board numbered anew,
 * evenly ({@link spreadOrders}). What the server answers is what counts: this
 * is for a board held in memory, and for tests that the two agree.
 */
import { orderBetween } from './page-order.ts';

const DIGITS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';

/** The longest place given between two others: longer, the board is numbered anew. */
export const CARD_ORDER_MAX_CHARS = 32;

/** A card as the manual order knows it: its place, where it has one, and when it was made. */
export interface PlacedCard {
  id: string;
  order: string | undefined;
  createdAt: number;
}

/** Where {@link placeCardsAt} puts cards. */
export interface CardPlacing {
  /** The places of the cards placed, in the order they were given in. */
  orders: string[];
  /** The other cards whose place changes to leave room, with their new place. */
  renumbered: [id: string, order: string][];
}

/** `count` evenly spaced places, as the server's `spread_view_orders` makes them. */
export function spreadOrders(count: number): string[] {
  if (count <= 0) return [];
  const base = DIGITS.length;
  const slots = count + 1;
  let width = 1;
  while (base ** width < slots * 2) width += 1;
  const span = base ** width;
  return Array.from({ length: count }, (_, index) => {
    let value = Math.floor(((index + 1) * span) / slots);
    const digits: string[] = Array.from({ length: width }, () => '0');
    for (let place = width - 1; place >= 0; place -= 1) {
      digits[place] = DIGITS.charAt(value % base);
      value = Math.floor(value / base);
    }
    while (digits.length > 1 && digits.at(-1) === '0') digits.pop();
    return digits.join('');
  });
}

/** `count` places between `low` and `high`, ascending: one after another at an open end, by halves between two. */
function ordersBetween(
  low: string | undefined,
  high: string | undefined,
  count: number,
  out: string[],
): void {
  if (count <= 0) return;
  if (high === undefined) {
    let last = low;
    for (let index = 0; index < count; index += 1) {
      last = orderBetween(last, undefined);
      out.push(last);
    }
    return;
  }
  const middle = orderBetween(low, high);
  const left = Math.floor((count - 1) / 2);
  ordersBetween(low, middle, left, out);
  out.push(middle);
  ordersBetween(middle, high, count - 1 - left, out);
}

/**
 * Places `count` cards, one after another, at `at` among `others`: the board's
 * other cards in their manual order. `at` is clamped to `others.length`.
 */
export function placeCardsAt(
  others: readonly PlacedCard[],
  at: number,
  count: number,
): CardPlacing {
  const place = Math.max(0, Math.min(at, others.length));
  if (count <= 0) return { orders: [], renumbered: [] };
  if (others.slice(0, place).every((card) => card.order !== undefined)) {
    const low = place > 0 ? others[place - 1]?.order : undefined;
    // Cards without a place come after every placed one: one there is no bound.
    const high = others[place]?.order;
    // Neighbours of one place leave no room: the board is numbered anew.
    if (low === undefined || high === undefined || low < high) {
      const orders: string[] = [];
      ordersBetween(low, high, count, orders);
      if (orders.every((order) => order.length <= CARD_ORDER_MAX_CHARS)) {
        return { orders, renumbered: [] };
      }
    }
  }
  const spread = spreadOrders(others.length + count);
  const renumbered: [string, string][] = [];
  others.forEach((card, index) => {
    const given = spread[index < place ? index : index + count] ?? '';
    if (card.order !== given) renumbered.push([card.id, given]);
  });
  return { orders: spread.slice(place, place + count), renumbered };
}
