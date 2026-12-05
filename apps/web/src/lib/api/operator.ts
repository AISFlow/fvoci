/**
 * Server HTTP implementation of the `/api/v1/operator/*` SaaS operator
 * compliance boundary (`OperatorAdminApi`). Dynamically imported only when
 * an instance administrator enters `/admin`.
 */
import type {
  AdminPrivilegePage,
  MailSuppression,
  MailSuppressionLookup,
  MailSuppressionPage,
  OperatorAdminApi,
  OperatorAuditInspectResult,
  OperatorAuditPage,
  OperatorAuditQuery,
  OperatorOverview,
  OperatorPolicies,
  OperatorPoliciesRequest,
  OperatorRegisterQuery,
  OperatorSuspensionResult,
  OperatorUserSearchResponse,
  PersonalDataPackage,
  PrivacyDestructionPage,
} from '../state/compliance-types.ts';

import type { Schemas } from './convert.ts';
import type { Http } from './http.ts';

export class ServerOperatorAdmin implements OperatorAdminApi {
  readonly #http: Http;

  constructor(http: Http) {
    this.#http = http;
  }

  overview(): Promise<OperatorOverview> {
    return this.#http.request<Schemas['OperatorOverview']>('/api/v1/operator/overview');
  }

  updatePolicies(request: OperatorPoliciesRequest): Promise<OperatorPolicies> {
    const json: Schemas['OperatorPoliciesRequest'] = {
      termsVersion: request.termsVersion,
      privacyVersion: request.privacyVersion,
      reason: request.reason,
    };
    return this.#http.request<Schemas['OperatorPolicies']>(
      '/api/v1/operator/policies',
      {},
      { method: 'PUT', json },
    );
  }

  searchUsers(query: string, reason: string): Promise<OperatorUserSearchResponse> {
    const json: Schemas['OperatorUserSearchRequest'] = { query, reason };
    return this.#http.request<Schemas['OperatorUserSearchResponse']>(
      '/api/v1/operator/users/search',
      {},
      { method: 'POST', json },
    );
  }

  personalDataPackage(userId: string, reason: string): Promise<PersonalDataPackage> {
    const json: Schemas['OperatorReasonRequest'] = { reason };
    return this.#http.request<Schemas['PersonalDataPackage']>(
      '/api/v1/operator/users/{userId}/personal-data-package',
      { userId },
      { method: 'POST', json },
    );
  }

  setSuspension(
    userId: string,
    suspended: boolean,
    reason: string,
  ): Promise<OperatorSuspensionResult> {
    const json: Schemas['OperatorSuspensionRequest'] = { suspended, reason };
    return this.#http.request<Schemas['OperatorSuspensionResult']>(
      '/api/v1/operator/users/{userId}/suspension',
      { userId },
      { method: 'POST', json },
    );
  }

  async verifyEmail(userId: string, reason: string): Promise<void> {
    const json: Schemas['OperatorReasonRequest'] = { reason };
    await this.#http.request(
      '/api/v1/operator/users/{userId}/verify-email',
      { userId },
      { method: 'POST', json },
    );
  }

  async eraseUser(userId: string, reason: string): Promise<void> {
    const json: Schemas['OperatorReasonRequest'] = { reason };
    await this.#http.request(
      '/api/v1/operator/users/{userId}/erase',
      { userId },
      { method: 'POST', json },
    );
  }

  async releaseOrgSso(orgId: string, reason: string): Promise<void> {
    const json: Schemas['OperatorReasonRequest'] = { reason };
    await this.#http.request(
      '/api/v1/operator/orgs/{orgId}/release-sso',
      { orgId },
      { method: 'POST', json },
    );
  }

  listAudit(query: OperatorAuditQuery = {}): Promise<OperatorAuditPage> {
    return this.#http.request<Schemas['OperatorAuditPage']>(
      '/api/v1/operator/registers/audit',
      {},
      {
        query: {
          limit: query.limit,
          before: query.before,
          uninspectedOnly: query.uninspectedOnly ? 'true' : undefined,
        },
      },
    );
  }

  inspectAudit(upToId: string, note: string): Promise<OperatorAuditInspectResult> {
    const json: Schemas['OperatorAuditInspectRequest'] = { upToId, note };
    return this.#http.request<Schemas['OperatorAuditInspectResult']>(
      '/api/v1/operator/registers/audit/inspect',
      {},
      { method: 'POST', json },
    );
  }

  listPrivileges(query: OperatorRegisterQuery = {}): Promise<AdminPrivilegePage> {
    return this.#http.request<Schemas['AdminPrivilegePage']>(
      '/api/v1/operator/registers/privileges',
      {},
      { query: { limit: query.limit, before: query.before } },
    );
  }

  listDestructions(query: OperatorRegisterQuery = {}): Promise<PrivacyDestructionPage> {
    return this.#http.request<Schemas['PrivacyDestructionPage']>(
      '/api/v1/operator/registers/destructions',
      {},
      { query: { limit: query.limit, before: query.before } },
    );
  }

  listMailSuppressions(query: OperatorRegisterQuery = {}): Promise<MailSuppressionPage> {
    return this.#http.request<Schemas['MailSuppressionPage']>(
      '/api/v1/operator/mail-suppressions',
      {},
      { query: { limit: query.limit, before: query.before } },
    );
  }

  lookupMailSuppression(address: string, reason: string): Promise<MailSuppressionLookup> {
    const json: Schemas['MailSuppressionAddressRequest'] = { address, reason };
    return this.#http.request<Schemas['MailSuppressionLookup']>(
      '/api/v1/operator/mail-suppressions/lookup',
      {},
      { method: 'POST', json },
    );
  }

  suppressMailAddress(address: string, reason: string): Promise<MailSuppression> {
    const json: Schemas['MailSuppressionAddressRequest'] = { address, reason };
    return this.#http.request<Schemas['MailSuppression']>(
      '/api/v1/operator/mail-suppressions',
      {},
      { method: 'POST', json },
    );
  }

  liftMailSuppression(suppressionId: string, reason: string): Promise<MailSuppression> {
    const json: Schemas['OperatorReasonRequest'] = { reason };
    return this.#http.request<Schemas['MailSuppression']>(
      '/api/v1/operator/mail-suppressions/{suppressionId}/lift',
      { suppressionId },
      { method: 'POST', json },
    );
  }
}
