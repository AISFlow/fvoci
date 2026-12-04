/** Personal `.ics` calendar subscription feed over HTTP. */
import type {
  CalendarFeed,
  CalendarFeedStatus,
  IssuedCalendarFeed,
} from '../state/calendar-feed.ts';

import type { Schemas } from './convert.ts';
import type { Http } from './http.ts';

const ENDPOINT = '/api/v1/users/me/calendar-feed';

function statusOf(raw: Schemas['CalendarFeedStatus']): CalendarFeedStatus {
  return {
    active: raw.active,
    createdAt: raw.createdAt ?? undefined,
    lastUsedAt: raw.lastUsedAt ?? undefined,
  };
}

/** HTTP client for the signed-in user's personal `.ics` calendar feed. */
export class ServerCalendarFeed implements CalendarFeed {
  readonly #http: Http;

  constructor(http: Http) {
    this.#http = http;
  }

  async status(): Promise<CalendarFeedStatus> {
    return statusOf(await this.#http.request<Schemas['CalendarFeedStatus']>(ENDPOINT));
  }

  async issue(): Promise<IssuedCalendarFeed> {
    const issued = await this.#http.request<Schemas['IssuedCalendarFeed']>(
      ENDPOINT,
      {},
      { method: 'POST', json: {} },
    );
    return {
      active: true,
      createdAt: issued.createdAt,
      httpsUrl: issued.httpsUrl,
      webcalUrl: issued.webcalUrl,
    };
  }

  async revoke(): Promise<void> {
    await this.#http.request(ENDPOINT, {}, { method: 'DELETE' });
  }
}
