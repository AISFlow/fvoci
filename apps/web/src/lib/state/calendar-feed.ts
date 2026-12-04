/** Personal subscribable `.ics` calendar feed state types. */

/** Current status of the reader's personal `.ics` calendar subscription feed. */
export interface CalendarFeedStatus {
  /** Whether an active subscription token exists. */
  readonly active: boolean;
  /** When the active token was created, in milliseconds since the Unix epoch. */
  readonly createdAt?: number;
  /** When a calendar client last fetched the feed with this token, if ever. */
  readonly lastUsedAt?: number;
}

/** Newly issued (or rotated) calendar subscription URLs, shown once after creation. */
export interface IssuedCalendarFeed {
  readonly active: true;
  readonly createdAt: number;
  readonly httpsUrl: string;
  readonly webcalUrl: string;
}

/** Managing the signed-in reader's personal `.ics` calendar subscription feed. */
export interface CalendarFeed {
  /** Current feed status without exposing the secret token or URLs. */
  status(): Promise<CalendarFeedStatus>;
  /** Issues a new secret token (immediately rotating any existing token) and returns URLs once. */
  issue(): Promise<IssuedCalendarFeed>;
  /** Immediately revokes the active calendar subscription token. */
  revoke(): Promise<void>;
}
