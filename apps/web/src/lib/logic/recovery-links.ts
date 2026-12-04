/**
 * The page that asks for a password reset link, and the address it is filled
 * in with: in the fragment (`/forgot-password#email=<address>`), which no
 * request carries to the server or to a log.
 */

/** `page` (the address of that page) filled in with `email`, if it is one. */
export function withRecoveryEmail(page: string, email: string | undefined): string {
  const address = email?.trim() ?? '';
  // What was typed to sign in may be no address yet, which no address field takes.
  if (!address.includes('@')) return page;
  return `${page}#${new URLSearchParams({ email: address }).toString()}`;
}

/** The page under `home` (the app's root), filled in with `email` if any. */
export function forgotPasswordHref(home: string, email: string | undefined): string {
  return withRecoveryEmail(`${home.replace(/\/$/, '')}/forgot-password`, email);
}

/** The address the page was opened with, from its fragment (`hash`); empty for none. */
export function emailOfForgotPassword(hash: string): string {
  return new URLSearchParams(hash.replace(/^#/, '')).get('email') ?? '';
}
