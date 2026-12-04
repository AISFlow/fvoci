/**
 * The page asking for a reset link, opened from the sign-in form with the
 * address typed there (`/forgot-password#email=…`): the field is filled in,
 * and the address leaves the address bar and the history at once.
 */
import { cleanup, render, screen } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';

import ResetPasswordApp from '../../../src/app/ResetPasswordApp.svelte';
import { Router } from '../../../src/app/router.svelte.ts';

vi.mock('../../../src/app/backend.ts', () => ({
  startPasswordRecovery: () =>
    Promise.resolve({
      available: () => Promise.resolve(true),
      request: () => Promise.resolve(),
      complete: () => Promise.resolve(),
    }),
}));

afterEach(() => {
  cleanup();
  history.replaceState(null, '', '/');
});

it('fills in the address it was opened with, and leaves it in no address or history', async () => {
  history.replaceState(
    { kept: true },
    '',
    '/forgot-password?from=sign-in#email=grace%2Bwork%40example.com',
  );
  const entries = history.length;
  render(ResetPasswordApp, { router: new Router('') });
  expect(await screen.findByLabelText('Email address')).toHaveValue('grace+work@example.com');
  expect(location.hash).toBe('');
  expect(`${location.pathname}${location.search}`).toBe('/forgot-password?from=sign-in');
  // The entry is the same one, its state kept: nothing is added to step back through.
  expect(history.length).toBe(entries);
  expect(history.state).toMatchObject({ kept: true });
});

it('starts empty when it was opened without an address', async () => {
  history.replaceState(null, '', '/forgot-password');
  render(ResetPasswordApp, { router: new Router('') });
  expect(await screen.findByLabelText('Email address')).toHaveValue('');
  expect(location.pathname).toBe('/forgot-password');
});
