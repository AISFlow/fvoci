import { describe, expect, it } from 'vitest';

import { checkMemoryNewPassword } from '$lib/state/memory/passwords.ts';
import { closeOwnSpace } from '$lib/state/memory/spaces.ts';

import { setup } from './support.ts';

describe('memory backend PIPA password rules', () => {
  it('enforces PIPA rules in checkMemoryNewPassword and closeOwnSpace', () => {
    const { world, backend } = setup();
    const reader = world.users.get(backend.userId);
    if (!reader) throw new Error('missing reader');

    expect(() => {
      checkMemoryNewPassword('', { field: 'newPassword' });
    }).toThrow(
      expect.objectContaining({
        status: 400,
        errors: [expect.objectContaining({ pointer: '/newPassword', reason: 'required' })],
      }),
    );

    expect(() => {
      checkMemoryNewPassword('Pa$$word1\n');
    }).toThrow(
      expect.objectContaining({
        status: 400,
        errors: [expect.objectContaining({ pointer: '/password', reason: 'invalid_characters' })],
      }),
    );

    expect(() => {
      checkMemoryNewPassword('aaaa1!bc', {
        username: 'guest',
        email: 'guest@example.test',
        within: 'account',
      });
    }).toThrow(
      expect.objectContaining({
        status: 400,
        errors: [
          expect.objectContaining({ pointer: '/account/password', reason: 'invalid_format' }),
        ],
      }),
    );

    expect(() => {
      checkMemoryNewPassword(reader.email, {
        username: reader.username,
        email: reader.email,
        field: 'newPassword',
      });
    }).toThrow(
      expect.objectContaining({
        status: 400,
        errors: [expect.objectContaining({ pointer: '/newPassword', reason: 'invalid_format' })],
      }),
    );

    checkMemoryNewPassword('Pa$$word1', {
      username: 'alice',
      email: 'alice@example.test',
    });

    expect(() => {
      closeOwnSpace(world, reader.id, 'short');
    }).toThrow(expect.objectContaining({ status: 400 }));
    expect(() => {
      closeOwnSpace(world, reader.id, reader.email);
    }).toThrow(expect.objectContaining({ status: 400 }));

    closeOwnSpace(world, reader.id, 'Old-pass-1!');
    expect(world.passwords.get(reader.id)).toBe('Old-pass-1!');
  });
});
