/**
 * Table-driven tests for `earlyChunksForRoute`: verifies signed-in parallel
 * prefetching (`shell`, `shell-and-board`, `org`) and guarantees `'none'` on
 * every pre-auth or ended-session state (`signedOut`, `leaving`, `/invite/…`,
 * or unconfirmed `me()`), including mid-session 401 where `hasMe` remains true.
 */
import { describe, expect, it } from 'vitest';

import {
  earlyChunksForRoute,
  type EarlyChunkInput,
  type EarlyChunkPlan,
} from '../../../src/app/early-chunks.ts';

interface Case extends EarlyChunkInput {
  name: string;
  expected: EarlyChunkPlan;
}

const CASES: readonly Case[] = [
  {
    name: 'uninitialized workspace',
    status: undefined,
    hasMe: false,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'none',
  },
  {
    name: 'server loading before me() resolves',
    status: 'loading',
    hasMe: false,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'none',
  },
  {
    name: 'signedOut on initial 401',
    status: 'signedOut',
    hasMe: false,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'none',
  },
  {
    name: 'mid-session 401 signedOut with stale workspace.me on board route',
    status: 'signedOut',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'none',
  },
  {
    name: 'mid-session 401 signedOut with stale workspace.me on org route',
    status: 'signedOut',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'org',
    expected: 'none',
  },
  {
    name: 'account leaving state even when workspace.me is present',
    status: 'leaving',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'workspace',
    expected: 'none',
  },
  {
    name: 'invitation route while signed out',
    status: 'signedOut',
    hasMe: false,
    hasAccount: true,
    hasInvitation: true,
    routeKind: 'invite',
    expected: 'none',
  },
  {
    name: 'invitation route while signed in',
    status: 'ready',
    hasMe: true,
    hasAccount: true,
    hasInvitation: true,
    routeKind: 'invite',
    expected: 'none',
  },
  {
    name: 'in-memory backend idle before load starts',
    status: 'idle',
    hasMe: false,
    hasAccount: false,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'none',
  },
  {
    name: 'in-memory backend failed without user',
    status: 'failed',
    hasMe: false,
    hasAccount: false,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'none',
  },
  {
    name: 'in-memory backend loading on workspace root',
    status: 'loading',
    hasMe: false,
    hasAccount: false,
    hasInvitation: false,
    routeKind: 'workspace',
    expected: 'shell',
  },
  {
    name: 'in-memory backend loading on board deep link',
    status: 'loading',
    hasMe: false,
    hasAccount: false,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'shell-and-board',
  },
  {
    name: 'in-memory backend loading on org route',
    status: 'loading',
    hasMe: false,
    hasAccount: false,
    hasInvitation: false,
    routeKind: 'org',
    expected: 'org',
  },
  {
    name: 'server signed-in loading (me resolved) on board route',
    status: 'loading',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'board',
    expected: 'shell-and-board',
  },
  {
    name: 'server signed-in loading (me resolved) on wiki route',
    status: 'loading',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'wiki',
    expected: 'shell',
  },
  {
    name: 'server signed-in ready on course route',
    status: 'ready',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'course',
    expected: 'shell',
  },
  {
    name: 'server signed-in ready on org route',
    status: 'ready',
    hasMe: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'org',
    expected: 'org',
  },
  {
    name: 'non-admin on operatorAdmin route fetches zero operator chunks',
    status: 'ready',
    hasMe: true,
    isAdmin: false,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'operatorAdmin',
    expected: 'none',
  },
  {
    name: 'admin on operatorAdmin route prefetches operator-admin chunk',
    status: 'ready',
    hasMe: true,
    isAdmin: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'operatorAdmin',
    expected: 'operator-admin',
  },
  {
    name: 'signedOut admin with stale me on operatorAdmin route fetches nothing',
    status: 'signedOut',
    hasMe: true,
    isAdmin: true,
    hasAccount: true,
    hasInvitation: false,
    routeKind: 'operatorAdmin',
    expected: 'none',
  },
];

describe('earlyChunksForRoute', () => {
  it.each(CASES)('returns $expected for $name', ({ expected, ...input }) => {
    expect(earlyChunksForRoute(input)).toBe(expected);
  });
});
