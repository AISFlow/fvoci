import { cleanup, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';

import Problems from '../../../src/app/Problems.svelte';
import { BackendError } from '$lib/state/backend.ts';

import { setup } from '../../state/support.ts';

afterEach(() => {
  cleanup();
});

describe('the problems told', () => {
  it('names the room of a board for cards when one more was refused', async () => {
    const { workspace } = setup();
    await workspace.load();
    render(Problems, { workspace });
    workspace.report(
      'save',
      new BackendError(400, { reason: 'too_many_cards', limit: 10_000, detail: 'full' }),
    );
    await tick();
    expect(screen.getByTestId('problems')).toHaveTextContent(
      'A board holds at most 10000 cards, its templates aside. Nothing changed.',
    );
  });
});
