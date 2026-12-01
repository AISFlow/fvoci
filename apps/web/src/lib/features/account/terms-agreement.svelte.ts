/**
 * The agreement a registration gives where the server names the pages of its
 * terms (`lib/logic/legal-links.ts`): that its person is 14 or older and
 * agrees to them. A registration on a server that names none is sent as it
 * always was.
 *
 * The pages are read as the form opens, and again as a registration is sent
 * (`check`): one is not sent before they are known, so that it cannot go out
 * without the agreement because the first reading failed or was slow. A
 * registration without it is not sent; the form says why beside the box
 * (`TermsConsent.svelte`) and moves the focus to it.
 */
import { tick } from 'svelte';

import { m } from '$lib/i18n/paraglide/messages.js';
import { hasLegalLinks, type LegalLinks } from '$lib/logic/legal-links.ts';

/** The identifier of the box, which the focus goes to when it is not checked. */
export const CONSENT_ID = 'account-consent';

export class TermsAgreement {
  /** The pages the server names; none until they are read, or where it names none. */
  links = $state.raw<LegalLinks>({});
  agreed = $state(false);
  /** What is said beside the box, where a registration was not sent without it. */
  problem = $state<string | undefined>(undefined);
  readonly #read: () => Promise<LegalLinks> | undefined;

  /** `read` gives the pages (`Account.legalLinks`); none where it gives nothing. */
  constructor(read: () => Promise<LegalLinks> | undefined) {
    this.#read = read;
    this.#refresh().catch(() => undefined);
  }

  /** Whether a registration is to agree: the server names a page. */
  get asked(): boolean {
    return hasLegalLinks(this.links);
  }

  async #refresh(): Promise<LegalLinks> {
    this.links = (await this.#read()) ?? {};
    return this.links;
  }

  /**
   * Before a registration is sent: whether it may be. Where it may not, says
   * why beside the box and moves the focus there. Rejects where the pages
   * cannot be read, for the form to tell as it tells a refusal.
   */
  async check(): Promise<boolean> {
    this.problem = undefined;
    const links = await this.#refresh();
    if (!hasLegalLinks(links) || this.agreed) return true;
    this.problem = m.account_consent_required();
    await tick();
    document.getElementById(CONSENT_ID)?.focus();
    return false;
  }

  /** The box was checked or not: what was said of it goes once it is checked. */
  changed(): void {
    if (this.agreed) this.problem = undefined;
  }
}
