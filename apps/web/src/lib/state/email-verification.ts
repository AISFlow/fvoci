import type { AcceptedInvitation } from './account-types.ts';

/** Who a request for a new confirmation link names: the registration's email address. */
export interface WaitingAccount {
  email: string;
}

/** Where a confirmed registration's account was let in. */
export interface Confirmed extends AcceptedInvitation {
  /** Whether it started its organization (it gets a welcome board), or joined one by a link. */
  organizationStarted: boolean;
}

/**
 * Confirming the address of a registration, before there is an account:
 * where the server asks for it (`emailVerification` of the login options), a
 * registration makes no account until the link mailed to its address does.
 */
export interface EmailVerification {
  /**
   * Mails the registration a new link, which ends the one before. Answered
   * the same whether or not a registration waits at that address.
   */
  resend(waiting: WaitingAccount, language: string): Promise<void>;
  /**
   * Confirms by the link's token: makes the account, lets it in and signs this
   * browser in. A token that confirms nothing is refused with 400 naming
   * `/token`. One that would is enough in the browser the registration was
   * made from (its cookie shows it); anywhere else it is refused with 403
   * `password_required` until `password`, the one the registration was made
   * with, comes with it (a wrong one is 401 `invalid_credentials`, as a login's).
   * The server makes the welcome boards of what the account started as it
   * confirms; nothing is to be asked for them after.
   */
  complete(token: string, password?: string): Promise<Confirmed>;
}
