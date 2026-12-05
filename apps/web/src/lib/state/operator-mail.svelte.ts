/**
 * Reactive state of the `/admin` tab of the suppression list of outgoing mail: the
 * pages of the list, the latest lookup of an address, and the operator's suppressions
 * and lifts. It belongs to the `OperatorAdminStore`, which handles step-up, sign-out
 * and a missing admin role for it. Like that store, it stays out of
 * `lib/state/index.ts`.
 */
import type { MailSuppression, MailSuppressionLookup, OperatorAdminApi } from './backend.ts';

const PAGE_SIZE = 50;

/** What the owning store does for this one. */
export interface OperatorMailHooks {
  /** True when `error` asked for step-up, sign-in or the admin role and was handled. */
  intercept(error: unknown): boolean;
  /**
   * Called after each audited action, a read of the list included: the overview's
   * counts may have moved.
   */
  changed(): Promise<void>;
}

export class OperatorMailStore {
  readonly #api: OperatorAdminApi;
  readonly #hooks: OperatorMailHooks;

  entries = $state.raw<MailSuppression[]>([]);
  nextBefore = $state<string | undefined>(undefined);
  loading = $state(false);
  error = $state.raw<unknown>(undefined);
  loaded = false;
  /**
   * The answer of the latest lookup or suppression, for the address the form names:
   * `forgetLookup` drops it, and one under way, once the form names another.
   */
  lookup = $state.raw<MailSuppressionLookup | undefined>(undefined);

  #listGen = 0;
  #lookupGen = 0;

  constructor(api: OperatorAdminApi, hooks: OperatorMailHooks) {
    this.#api = api;
    this.#hooks = hooks;
  }

  /**
   * Reads the list's first page (`reset`, the default) or its next one, and says whether
   * it did. A failure the owning store does not handle is kept in `error`, which the tab
   * shows; a read overtaken by a later one changes nothing. The server records each
   * read, so a read refreshes the overview.
   */
  async load(options: { reset?: boolean } = {}): Promise<boolean> {
    const gen = ++this.#listGen;
    const reset = options.reset ?? true;
    const before = reset ? undefined : this.nextBefore;
    this.loading = true;
    this.error = undefined;
    try {
      const page = await this.#api.listMailSuppressions({ limit: PAGE_SIZE, before });
      if (gen !== this.#listGen) return false;
      this.entries = reset ? page.entries : [...this.entries, ...page.entries];
      this.nextBefore = page.nextBefore ?? undefined;
      this.loaded = true;
    } catch (error) {
      if (gen === this.#listGen) {
        if (reset) this.loaded = false;
        if (!this.#hooks.intercept(error)) this.error = error;
      }
      return false;
    } finally {
      if (gen === this.#listGen) this.loading = false;
    }
    await this.#hooks.changed();
    return true;
  }

  /**
   * Drops the answer shown, and any lookup or suppression under way: the form names
   * another address now, and those answers are of the one before.
   */
  forgetLookup(): void {
    this.#lookupGen++;
    this.lookup = undefined;
  }

  /** Looks `address` up; an earlier lookup that answers later is dropped. */
  async lookUp(address: string, reason: string): Promise<MailSuppressionLookup | undefined> {
    const gen = ++this.#lookupGen;
    let found: MailSuppressionLookup;
    try {
      found = await this.#api.lookupMailSuppression(address, reason);
    } catch (error) {
      if (this.#hooks.intercept(error)) return undefined;
      throw error;
    }
    if (gen === this.#lookupGen) this.lookup = found;
    await this.#hooks.changed();
    return found;
  }

  /** Puts `address` on the list by hand, then reads the list's first page again. */
  async suppress(address: string, reason: string): Promise<MailSuppression | undefined> {
    const gen = ++this.#lookupGen;
    let suppression: MailSuppression;
    try {
      suppression = await this.#api.suppressMailAddress(address, reason);
    } catch (error) {
      if (this.#hooks.intercept(error)) return undefined;
      throw error;
    }
    if (gen === this.#lookupGen) {
      const softBounces = 0;
      this.lookup = { addressRef: suppression.addressRef, suppression, softBounces };
    }
    await this.#afterChange();
    return suppression;
  }

  /** Lifts the suppression `suppressionId`, then reads the list's first page again. */
  async lift(suppressionId: string, reason: string): Promise<MailSuppression | undefined> {
    let lifted: MailSuppression;
    try {
      lifted = await this.#api.liftMailSuppression(suppressionId, reason);
    } catch (error) {
      if (this.#hooks.intercept(error)) return undefined;
      throw error;
    }
    this.entries = this.entries.filter((entry) => entry.id !== suppressionId);
    if (this.lookup?.suppression?.id === suppressionId) {
      this.lookup = { ...this.lookup, suppression: null };
    }
    await this.#afterChange();
    return lifted;
  }

  /**
   * Reads the list's first page again after a change, also while a first read is under
   * way: that read may have begun before the change, and the new one overtakes it. A
   * read refreshes the overview; without one, or if it fails, this does.
   */
  async #afterChange(): Promise<void> {
    if ((this.loaded || this.loading) && (await this.load({ reset: true }))) return;
    await this.#hooks.changed();
  }
}
