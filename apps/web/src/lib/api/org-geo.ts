/** The organization's map service on the server (`/org/{orgId}/geo-settings`): whether it is on and whose key it uses. */
import type { OrgGeo, OrgGeoChange, OrgGeoSettings } from '../state/trip-types.ts';

import type { Schemas } from './convert.ts';
import type { Http } from './http.ts';

const PATH = '/api/v1/org/{orgId}/geo-settings';

export class ServerOrgGeo implements OrgGeo {
  readonly #http: Http;

  constructor(http: Http) {
    this.#http = http;
  }

  settings(orgId: string): Promise<OrgGeoSettings> {
    return this.#http.request<Schemas['OrgGeoSettingsView']>(PATH, { orgId });
  }

  save(orgId: string, change: OrgGeoChange): Promise<OrgGeoSettings> {
    const json: Schemas['OrgGeoSettingsChange'] = change;
    return this.#http.request<Schemas['OrgGeoSettingsView']>(
      PATH,
      { orgId },
      { method: 'PUT', json },
    );
  }

  remove(orgId: string): Promise<OrgGeoSettings> {
    return this.#http.request<Schemas['OrgGeoSettingsView']>(PATH, { orgId }, { method: 'DELETE' });
  }
}
