/**
 * Korean Personal Information Protection Act (PIPA) technical safeguards notice
 * (Article 5) password creation rules, mirroring `check_new_password_for` in
 * `crates/model/src/auth.rs` identically.
 */

export const MINIMUM_PASSWORD_LENGTH = 8;
export const TWO_CLASS_MINIMUM_PASSWORD_LENGTH = 10;
export const MAXIMUM_PASSWORD_BYTES = 1024;
const EMAIL_LOCAL_PART_MIN_CHARS = 3;
const MAX_CONSECUTIVE_IDENTICAL_CHARS = 3;

const UNICODE_SPACE =
  '[\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]';
const LEADING_UNICODE_SPACE = new RegExp(`^${UNICODE_SPACE}+`, 'u');
const TRAILING_UNICODE_SPACE = new RegExp(`${UNICODE_SPACE}+$`, 'u');

const utf8Encoder = new TextEncoder();

export interface PasswordIdentity {
  username?: string | undefined;
  email?: string | undefined;
}

/** Imperative handle exposed by `PasswordInput` via `bind:this`. */
export interface PasswordInputHandle {
  hide(): void;
}

/** Imperative handle exposed by `NewPasswordFields` and `AccountFields` via `bind:this`. */
export interface PasswordConfirmHandle {
  resetConfirm(): void;
  checkConfirm(): Promise<boolean>;
}

export interface PasswordEvaluation {
  ok: boolean;
  hasLengthAndClasses: boolean;
  hasNoFourRepeats: boolean;
  notMatchesIdentity: boolean;
  meetsMinimum: boolean;
  withinMaxBytes: boolean;
  noControlChars: boolean;
  classesCount: number;
  charCount: number;
}

export type PasswordRefusalReason =
  'required' | 'invalid_characters' | 'too_short' | 'too_long' | 'invalid_format';

/** Trims Unicode `White_Space` characters identically to Rust `str::trim()`. */
function trimUnicode(text: string): string {
  return text.replace(LEADING_UNICODE_SPACE, '').replace(TRAILING_UNICODE_SPACE, '');
}

/** The handle base the server gives an account that chose none (`HANDLE_BASE_MAX_LENGTH`). */
const HANDLE_BASE_MAX_LENGTH = 59;
/** The base of an address with nothing usable before its `@` (`FALLBACK_HANDLE`). */
const FALLBACK_HANDLE = 'user';
const HANDLE_SEPARATOR = /^[._-]$/;
const HANDLE_LETTER = /^[A-Za-z0-9]$/;
const SEPARATORS_AROUND = /^[._-]+|[._-]+$/g;
const SEPARATORS_AT_END = /[._-]+$/;

/**
 * The base of the handle the server makes of `email` for an account that chose
 * none, as `derive_handle_base` in `crates/model/src/handle.rs` makes it: the
 * part before the `@` without a `+tag`, in lower case, of ASCII letters, digits,
 * `.`, `_` and `-` (a run of anything else is one `-`), without separators at
 * either end, at most 59 characters; `user` where nothing is left. A password
 * that is it is refused as one that is the handle is.
 */
export function deriveHandleBase(email: string): string {
  const local = trimUnicode(email).split('@')[0] ?? '';
  const untagged = local.split('+')[0] ?? '';
  let base = '';
  let inOtherRun = false;
  for (const ch of untagged) {
    if (HANDLE_LETTER.test(ch) || HANDLE_SEPARATOR.test(ch)) {
      base += ch.toLowerCase();
      inOtherRun = false;
    } else if (!inOtherRun) {
      if (!base.endsWith('-')) base += '-';
      inOtherRun = true;
    }
  }
  // All ASCII: as many UTF-16 code units as characters.
  const clamped = base
    .replace(SEPARATORS_AROUND, '')
    .slice(0, HANDLE_BASE_MAX_LENGTH)
    .replace(SEPARATORS_AT_END, '');
  return clamped === '' ? FALLBACK_HANDLE : clamped;
}

/** Counts Unicode scalar values (code points), matching Rust `str::chars().count()`. */
function countCodePoints(text: string): number {
  let count = 0;
  for (const _ of text) count += 1;
  return count;
}

function matchesAccountIdentity(password: string, identity: PasswordIdentity): boolean {
  const normalized = trimUnicode(password).toLowerCase();
  if (normalized.length === 0) return false;

  if (identity.username !== undefined) {
    const trimmedName = trimUnicode(identity.username);
    if (trimmedName.length > 0 && normalized === trimmedName.toLowerCase()) {
      return true;
    }
  }

  if (identity.email !== undefined) {
    const trimmedEmail = trimUnicode(identity.email);
    if (trimmedEmail.length > 0) {
      if (normalized === trimmedEmail.toLowerCase()) {
        return true;
      }
      const at = trimmedEmail.indexOf('@');
      if (at !== -1) {
        const local = trimmedEmail.slice(0, at);
        if (
          countCodePoints(local) >= EMAIL_LOCAL_PART_MIN_CHARS &&
          normalized === local.toLowerCase()
        ) {
          return true;
        }
      }
    }
  }

  return false;
}

/** Evaluates `password` against all PIPA length, class, repetition, byte, and identity rules. */
export function evaluatePassword(
  password: string,
  identity: PasswordIdentity = {},
): PasswordEvaluation {
  let charCount = 0;
  let hasAlpha = false;
  let hasDigit = false;
  let hasOther = false;
  let hasControl = false;
  let hasFourRepeats = false;
  let prevFolded = -1;
  let run = 0;

  for (const ch of password) {
    charCount += 1;
    const cp = ch.codePointAt(0) ?? 0;
    const isControl = cp <= 0x1f || (cp >= 0x7f && cp <= 0x9f);
    const isAsciiAlpha = (cp >= 0x41 && cp <= 0x5a) || (cp >= 0x61 && cp <= 0x7a);
    const isAsciiDigit = cp >= 0x30 && cp <= 0x39;

    if (isControl) hasControl = true;
    else if (isAsciiAlpha) hasAlpha = true;
    else if (isAsciiDigit) hasDigit = true;
    else hasOther = true;

    const folded = cp >= 0x41 && cp <= 0x5a ? cp + 32 : cp;
    if (folded === prevFolded) {
      run += 1;
      if (run > MAX_CONSECUTIVE_IDENTICAL_CHARS) hasFourRepeats = true;
    } else {
      prevFolded = folded;
      run = 1;
    }
  }

  const classesCount = (hasAlpha ? 1 : 0) + (hasDigit ? 1 : 0) + (hasOther ? 1 : 0);
  const meetsMinimum = charCount >= MINIMUM_PASSWORD_LENGTH;
  const withinMaxBytes = utf8Encoder.encode(password).length <= MAXIMUM_PASSWORD_BYTES;
  const noControlChars = !hasControl;
  const hasLengthAndClasses =
    (classesCount >= 3 && charCount >= MINIMUM_PASSWORD_LENGTH) ||
    (classesCount >= 2 && charCount >= TWO_CLASS_MINIMUM_PASSWORD_LENGTH);
  const hasNoFourRepeats = !hasFourRepeats;
  const notMatchesIdentity = !matchesAccountIdentity(password, identity);

  const ok =
    password.length > 0 &&
    noControlChars &&
    meetsMinimum &&
    withinMaxBytes &&
    hasLengthAndClasses &&
    hasNoFourRepeats &&
    notMatchesIdentity;

  return {
    ok,
    hasLengthAndClasses,
    hasNoFourRepeats,
    notMatchesIdentity,
    meetsMinimum,
    withinMaxBytes,
    noControlChars,
    classesCount,
    charCount,
  };
}

/**
 * Returns the exact `RefusalReason` produced by `crates/model::check_new_password_for`,
 * or `undefined` when `password` satisfies every rule.
 */
export function checkNewPassword(
  password: string,
  identity: PasswordIdentity = {},
): PasswordRefusalReason | undefined {
  if (password.length === 0) return 'required';
  const result = evaluatePassword(password, identity);
  if (!result.noControlChars) return 'invalid_characters';
  if (!result.meetsMinimum) return 'too_short';
  if (!result.withinMaxBytes) return 'too_long';
  if (!result.hasLengthAndClasses || !result.hasNoFourRepeats || !result.notMatchesIdentity) {
    return 'invalid_format';
  }
  return undefined;
}
