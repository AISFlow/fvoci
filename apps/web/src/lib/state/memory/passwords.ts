/**
 * Password creation, change, invitation acceptance, and recovery rules in the
 * in-memory backend, matching `crates/model::check_new_password_for` and
 * `crates/server::app::auth`.
 */
import {
  MAXIMUM_PASSWORD_BYTES,
  MINIMUM_PASSWORD_LENGTH,
  checkNewPassword,
  type PasswordIdentity,
  type PasswordRefusalReason,
} from '../../logic/password-policy.ts';

import { fail } from './refuse.ts';

function detailOf(reason: PasswordRefusalReason, field: string): string {
  switch (reason) {
    case 'required':
      return field === 'newPassword' ? 'new password is required' : 'password is required';
    case 'invalid_characters':
      return 'password must not contain control characters';
    case 'too_short':
      return `password must be at least ${MINIMUM_PASSWORD_LENGTH} characters`;
    case 'too_long':
      return `password must be at most ${MAXIMUM_PASSWORD_BYTES} bytes`;
    case 'invalid_format':
      return 'password does not meet character combination, repetition, or identity rules';
  }
}

/** Refuses `password` as the server does when it violates PIPA creation rules. */
export function checkMemoryNewPassword(
  password: string,
  options: PasswordIdentity & { field?: string; within?: string } = {},
): void {
  const field = options.field ?? 'password';
  const reason = checkNewPassword(password, options);
  if (reason !== undefined) {
    fail(400, detailOf(reason, field), {
      field,
      ...(options.within === undefined ? {} : { within: options.within }),
      reason,
    });
  }
}
