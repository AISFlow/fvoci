/**
 * One-time tokens carried in URL fragments (`#token`) or `/invite/<token>`
 * paths: moved immediately out of the address bar and browser history into
 * tab-scoped `sessionStorage` so they survive a reload in the same tab without
 * lingering in `location.href` or history entries, and cleared once consumed
 * or rejected.
 */

import { readStoredJson, writeStored } from './device-storage.ts';

const PREFIX = 'fvoci:token:';
/** How long a kept token survives a reload in the same tab (30 minutes). */
const KEPT_FOR = 30 * 60 * 1000;

interface Kept {
  token: string;
  at: number;
}

/** Where a token is kept when `sessionStorage` is blocked by the browser in this tab. */
const memoryFallback = new Map<string, Kept>();

const keyOf = (scope: string): string => `${PREFIX}${scope}`;

function keptOf(value: unknown): Kept | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const { token, at } = value as Record<string, unknown>;
  return typeof token === 'string' && token !== '' && typeof at === 'number'
    ? { token, at }
    : undefined;
}

function readKept(scope: string, now: number): string {
  const kept = keptOf(readStoredJson(keyOf(scope), 'session')) ?? memoryFallback.get(scope);
  if (!kept) return '';
  if (now - kept.at < 0 || now - kept.at >= KEPT_FOR) {
    forgetKept(scope);
    return '';
  }
  return kept.token;
}

function writeKept(scope: string, token: string, now: number): void {
  if (writeStored(keyOf(scope), JSON.stringify({ token, at: now }), 'session')) {
    memoryFallback.delete(scope);
  } else {
    memoryFallback.set(scope, { token, at: now });
  }
}

function forgetKept(scope: string): void {
  memoryFallback.delete(scope);
  writeStored(keyOf(scope), null, 'session');
}

function stripHash(): void {
  if (location.hash !== '') {
    history.replaceState(history.state, '', `${location.pathname}${location.search}`);
  }
}

/**
 * Reads a one-time token from `location.hash`, strips `#...` from the address
 * bar and history immediately, and keeps a short-lived copy in `sessionStorage`
 * for reloads in the same tab.
 */
export function takeFragmentToken(scope: string, now: number = Date.now()): string {
  const fromHash = location.hash.slice(1);
  if (fromHash !== '') {
    writeKept(scope, fromHash, now);
    stripHash();
    return fromHash;
  }
  return readKept(scope, now);
}

/** Reads the kept fragment token for `scope` without mutating history or storage. */
export function readFragmentToken(scope: string, now: number = Date.now()): string {
  return readKept(scope, now);
}

/** Clears the kept fragment token for `scope` and ensures no hash remains in the URL. */
export function forgetFragmentToken(scope: string): void {
  forgetKept(scope);
  stripHash();
}

const INVITE_SCOPE = 'invite';

/**
 * Keeps an invitation token from `/invite/<token>`, replacing the browser
 * entry with `cleanPath` (`/invite`), or reads back the kept token on reload.
 */
export function takeInviteToken(
  fromRoute: string | undefined,
  cleanPath: string,
  now: number = Date.now(),
): string {
  if (fromRoute !== undefined && fromRoute !== '') {
    writeKept(INVITE_SCOPE, fromRoute, now);
    if (location.pathname !== cleanPath) {
      history.replaceState(history.state, '', `${cleanPath}${location.search}${location.hash}`);
    }
    return fromRoute;
  }
  return readKept(INVITE_SCOPE, now);
}

/** Clears any kept invitation token once joined or refused as unavailable. */
export function forgetInviteToken(): void {
  forgetKept(INVITE_SCOPE);
}
