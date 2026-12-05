/**
 * What the in-memory operator endpoints share: the checks of their text fields, the
 * digests that stand for people and addresses, and the paging of their registers.
 */
import { BackendError, refusedMember, type OperatorRegisterQuery } from '../backend.ts';

import { copy } from './shapes.ts';

const DEFAULT_LIMIT = 50;
const MAX_LIMIT = 200;
export const REASON_MAX_CHARS = 500;

function hasControlChar(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return true;
  }
  return false;
}

export function checkTextField(
  field: string,
  raw: string,
  maxChars: number,
  required: boolean,
): string {
  const trimmed = raw.trim();
  if (required && trimmed === '') {
    throw new BackendError(400, {
      detail: `${field} is required`,
      errors: [refusedMember(field, `${field} is required`, 'required')],
    });
  }
  if (Array.from(trimmed).length > maxChars) {
    throw new BackendError(400, {
      detail: `${field} is too long`,
      errors: [refusedMember(field, `${field} must be at most ${maxChars} characters`, 'too_long')],
    });
  }
  if (hasControlChar(trimmed)) {
    throw new BackendError(400, {
      detail: `${field} has control characters`,
      errors: [refusedMember(field, `${field} contains control characters`, 'invalid_characters')],
    });
  }
  return trimmed;
}

/** The SHA-256 of `text` in 64 lowercase hex digits (a stand-in hash without Web Crypto). */
async function hexDigest(text: string): Promise<string> {
  const data = new TextEncoder().encode(text);
  const subtle = (globalThis.crypto as { subtle?: SubtleCrypto } | undefined)?.subtle;
  if (subtle) {
    const hash = await subtle.digest('SHA-256', data);
    return [...new Uint8Array(hash)].map((byte) => byte.toString(16).padStart(2, '0')).join('');
  }
  let acc = 0x811c9dc5;
  for (const byte of data) acc = Math.imul(acc ^ byte, 0x01000193) >>> 0;
  return acc.toString(16).padStart(64, '0');
}

/** Deterministic non-PII hex digest matching the `sha256:<64-hex>` wire shape for memory tests. */
export async function digestRef(seed: string): Promise<string> {
  return `sha256:${await hexDigest(`fvoci:subject:${seed}`)}`;
}

/**
 * The reference of a mail address on the suppression list, in the server's shape
 * (`hmac-sha256:<64-hex>`): of the address trimmed and in lower case.
 */
export async function addressRefOf(address: string): Promise<string> {
  return `hmac-sha256:${await hexDigest(`fvoci:mail:${address.trim().toLowerCase()}`)}`;
}

/** How many entries a page of `query` holds at most. */
function limitOf(query: OperatorRegisterQuery): number {
  return Math.min(Math.max(query.limit ?? DEFAULT_LIMIT, 1), MAX_LIMIT);
}

/** `items` the latest first by `timeOf`, and then by id. */
function latestFirst<T extends { id: string }>(
  items: readonly T[],
  timeOf: (item: T) => number,
): T[] {
  return [...items].sort(
    (a, b) => timeOf(b) - timeOf(a) || (b.id > a.id ? 1 : b.id < a.id ? -1 : 0),
  );
}

/** The first `limit` of `rest`, and the cursor `cursorOf` writes of the last if more remain. */
function pageOf<T>(
  rest: readonly T[],
  limit: number,
  cursorOf: (item: T) => string,
): { entries: T[]; nextBefore?: string } {
  const page = rest.slice(0, limit).map(copy);
  const last = page[page.length - 1];
  return rest.length > limit && last
    ? { entries: page, nextBefore: cursorOf(last) }
    : { entries: page };
}

/**
 * One page of `items`, the latest first by `timeOf` and then by id, after the item
 * `query.before` names, as the server pages its registers.
 */
export function pageByCursor<T extends { id: string }>(
  items: readonly T[],
  query: OperatorRegisterQuery,
  timeOf: (item: T) => number,
): { entries: T[]; nextBefore?: string } {
  const sorted = latestFirst(items, timeOf);
  let filtered = sorted;
  if (query.before) {
    const cursor = sorted.find((entry) => entry.id === query.before);
    if (!cursor) return { entries: [] };
    filtered = sorted.filter(
      (entry) =>
        timeOf(entry) < timeOf(cursor) ||
        (timeOf(entry) === timeOf(cursor) && entry.id < cursor.id),
    );
  }
  return pageOf(filtered, limitOf(query), (entry) => entry.id);
}

const PLACE = /^(-?\d+)\.([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/;

/**
 * One page of `items` in the order of `pageByCursor`, after the place `query.before`
 * names: `<time>.<id>`, as the server writes the cursor of the suppression list. A place
 * outlives the item it was taken from, so the next page reads on after that item goes.
 * Answers 400 for a `before` that is no such place.
 */
export function pageByPlace<T extends { id: string }>(
  items: readonly T[],
  query: OperatorRegisterQuery,
  timeOf: (item: T) => number,
): { entries: T[]; nextBefore?: string } {
  let rest = latestFirst(items, timeOf);
  if (query.before) {
    const place = PLACE.exec(query.before);
    const at = Number(place?.[1]);
    const id = place?.[2] ?? '';
    if (!Number.isSafeInteger(at) || id === '') {
      const detail = 'before must be a nextBefore of the list';
      throw new BackendError(400, {
        detail,
        errors: [{ parameter: 'before', detail, reason: 'invalid' }],
      });
    }
    rest = rest.filter((entry) => timeOf(entry) < at || (timeOf(entry) === at && entry.id < id));
  }
  return pageOf(rest, limitOf(query), (entry) => `${String(timeOf(entry))}.${entry.id}`);
}

/** One page of a register, the latest entry first. */
export function paginateByCursor<T extends { id: string; createdAt: number }>(
  items: readonly T[],
  query: OperatorRegisterQuery,
): { entries: T[]; nextBefore?: string } {
  return pageByCursor(items, query, (entry) => entry.createdAt);
}
