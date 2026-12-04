/**
 * Minimal in-memory `Organizations` implementation for `?org=1` preview/E2E
 * sweeps of the `/org/<orgId>` administration screen without a server.
 */
import type { MemberApiToken, OrgApiTokens } from '../api-tokens.ts';
import type { OrgAi, OrgAiChange, OrgAiSettings, OrgAiTest } from '../assistant.ts';
import type { OrgGeo, OrgGeoChange, OrgGeoSettings } from '../trip-types.ts';
import type { OidcProvider, OidcSettings } from '../oidc.ts';
import type {
  AuditRecord,
  Organization,
  OrganizationPatch,
  Organizations,
  OrgMember,
  OrgRole,
  OrgWorkspace,
} from '../organization.ts';
import { BackendError } from '../problems.ts';
import type { WorkspaceInfo } from '../workspace-types.ts';

import type { World } from './world.ts';

const DEFAULT_ORG_ID = '00000000-0000-7000-8000-000000000001';

export class MemoryOrganizations implements Organizations {
  readonly #world: World;
  readonly #orgId: string;
  #org: Organization;
  #workspaces: OrgWorkspace[];
  #members: OrgMember[];
  #oidc: OidcProvider | undefined = undefined;
  #tokens: MemberApiToken[];
  #aiSettings: OrgAiSettings;
  readonly #records: AuditRecord[];

  readonly apiTokens: OrgApiTokens;
  readonly ai: OrgAi;
  readonly geo: OrgGeo;

  constructor(world: World, readerId: string) {
    this.#world = world;
    const ws = world.workspace;
    this.#orgId = ws.orgId ?? DEFAULT_ORG_ID;
    ws.orgId = this.#orgId;
    const now = world.now();
    this.#org = {
      id: this.#orgId,
      name: ws.title || 'Sample Organization',
      publicLinks: true,
      allowCopyOut: true,
      allowApiTokens: true,
      defaultWorkspaceId: ws.id,
    };
    this.#workspaces = [
      {
        id: ws.id,
        name: ws.title || 'Workspace',
        memberCount: world.workspaceMembers.size,
        isDefault: true,
        role: 'admin',
        joinedAsOrgAdmin: false,
      },
    ];
    this.#members = [...world.users.values()].map((user) => ({
      userId: user.id,
      username: user.username,
      displayName: user.displayName,
      ...(user.name ? { name: user.name } : {}),
      role: user.id === readerId ? 'admin' : 'member',
    }));
    this.#tokens = [
      {
        id: world.newId(),
        userId: readerId,
        name: 'CI automation token',
        tokenPrefix: 'fvoci_pat_demo01',
        scope: 'read',
        workspaces: [{ workspaceId: ws.id, orgId: this.#orgId, name: ws.title || 'Workspace' }],
        createdAt: now - 86_400_000,
        expiresAt: now + 30 * 86_400_000,
        lastUsedAt: now - 3_600_000,
      },
    ];
    this.#aiSettings = {
      enabled: false,
      provider: 'anthropic',
      model: '',
      defaultModel: 'claude-sonnet-4-5',
      hasOrgApiKey: false,
      keyHint: '',
      operatorKeyAvailable: false,
      effectiveSource: 'none',
      updatedAt: now,
    };
    this.#records = this.#initialRecords(world, readerId, now);
    this.apiTokens = this.#buildApiTokens();
    this.ai = this.#buildAi();
    this.geo = this.#buildGeo();
  }

  #initialRecords(world: World, readerId: string, now: number): AuditRecord[] {
    const ws = world.workspace;
    const reader = world.users.get(readerId);
    return [
      {
        id: world.newId(),
        action: 'workspace_created',
        actor: {
          kind: 'person',
          id: readerId,
          username: reader?.username ?? 'admin',
          displayName: reader?.displayName ?? 'Admin',
        },
        subject: null,
        targetId: ws.id,
        targetName: ws.title || 'Workspace',
        detail: null,
        identity: null,
        createdAt: now - 86_400_000,
      },
    ];
  }

  #buildApiTokens(): OrgApiTokens {
    return {
      list: (orgId: string) => {
        this.#requireOrg(orgId);
        return Promise.resolve([...this.#tokens]);
      },
      revoke: (orgId: string, tokenId: string) => {
        this.#requireOrg(orgId);
        this.#tokens = this.#tokens.filter((token) => token.id !== tokenId);
        return Promise.resolve();
      },
    };
  }

  #buildAi(): OrgAi {
    return {
      settings: (orgId: string) => {
        this.#requireOrg(orgId);
        return Promise.resolve({ ...this.#aiSettings });
      },
      save: (orgId: string, change: OrgAiChange) => {
        this.#requireOrg(orgId);
        this.#aiSettings = {
          ...this.#aiSettings,
          enabled: change.enabled,
          model: change.model,
          updatedAt: this.#world.now(),
        };
        return Promise.resolve({ ...this.#aiSettings });
      },
      test: (orgId: string, _apiKey?: string, model?: string): Promise<OrgAiTest> => {
        this.#requireOrg(orgId);
        return Promise.resolve({
          outcome: 'no_key',
          source: 'none',
          model: model || this.#aiSettings.defaultModel,
        });
      },
    };
  }

  /** The map service: the key is kept only as whether there is one and its last characters. */
  #buildGeo(): OrgGeo {
    const view = (): OrgGeoSettings => {
      const geo = this.#world.tripGeo;
      return {
        enabled: geo.enabled,
        hasOrgApiKey: geo.hasKey,
        keyHint: geo.keyHint,
        operatorKeyAvailable: false,
        effectiveSource: geo.hasKey ? 'org' : 'none',
        updatedAt: geo.updatedAt,
      };
    };
    return {
      settings: (orgId: string) => {
        this.#requireOrg(orgId);
        return Promise.resolve(view());
      },
      save: (orgId: string, change: OrgGeoChange) => {
        this.#requireOrg(orgId);
        if (change.apiKey && change.clearApiKey) {
          throw new BackendError(400, {
            type: 'bad_request',
            detail: 'apiKey and clearApiKey together',
          });
        }
        const geo = this.#world.tripGeo;
        const key = change.apiKey?.trim();
        this.#world.tripGeo = {
          enabled: change.enabled,
          hasKey: key ? true : change.clearApiKey ? false : geo.hasKey,
          keyHint: key ? `…${key.slice(-4)}` : change.clearApiKey ? '' : geo.keyHint,
          updatedAt: this.#world.now(),
        };
        return Promise.resolve(view());
      },
      remove: (orgId: string) => {
        this.#requireOrg(orgId);
        this.#world.tripGeo = {
          enabled: false,
          hasKey: false,
          keyHint: '',
          updatedAt: this.#world.now(),
        };
        return Promise.resolve(view());
      },
    };
  }

  #requireOrg(orgId: string): void {
    if (orgId !== this.#orgId) {
      throw new BackendError(404, { type: 'not_found', detail: 'organization not found' });
    }
  }

  administered(workspaces: readonly WorkspaceInfo[]): Promise<string | undefined> {
    return Promise.resolve(
      workspaces.some((ws) => ws.orgId === this.#orgId) ? this.#orgId : undefined,
    );
  }

  oidcProvider(orgId: string): Promise<OidcProvider | undefined> {
    this.#requireOrg(orgId);
    return Promise.resolve(this.#oidc);
  }

  saveOidcProvider(orgId: string, settings: OidcSettings): Promise<OidcProvider> {
    this.#requireOrg(orgId);
    const now = this.#world.now();
    const saved: OidcProvider = {
      issuer: settings.issuer,
      clientId: settings.clientId,
      hasClientSecret: Boolean(settings.clientSecret),
      autoJoin: settings.autoJoin,
      enabled: settings.enabled,
      ssoRequired: settings.ssoRequired,
      canRequireSso: false,
      redirectUri: `${location.origin}/api/v1/auth/oidc/${orgId}/callback`,
      createdAt: this.#oidc?.createdAt ?? now,
      updatedAt: now,
      pending: null,
      former: null,
    };
    this.#oidc = saved;
    return Promise.resolve(saved);
  }

  deleteOidcProvider(orgId: string): Promise<void> {
    this.#requireOrg(orgId);
    this.#oidc = undefined;
    return Promise.resolve();
  }

  discardOidcPending(orgId: string): Promise<void> {
    this.#requireOrg(orgId);
    return Promise.resolve();
  }

  endOidcFormer(orgId: string, _createdAt: number): Promise<void> {
    this.#requireOrg(orgId);
    return Promise.resolve();
  }

  startOidcTrial(orgId: string): Promise<string> {
    this.#requireOrg(orgId);
    return Promise.resolve(`${location.origin}/org/${orgId}`);
  }

  createOrganization(name: string): Promise<WorkspaceInfo> {
    return Promise.resolve({
      id: this.#world.newId(),
      orgId: this.#orgId,
      title: name,
      kind: 'shared',
      role: 'admin',
    });
  }

  organization(orgId: string): Promise<Organization> {
    this.#requireOrg(orgId);
    return Promise.resolve({ ...this.#org });
  }

  changeOrganization(orgId: string, patch: OrganizationPatch): Promise<Organization> {
    this.#requireOrg(orgId);
    this.#org = { ...this.#org, ...patch };
    return Promise.resolve({ ...this.#org });
  }

  members(orgId: string): Promise<OrgMember[]> {
    this.#requireOrg(orgId);
    return Promise.resolve(this.#members.map((member) => ({ ...member })));
  }

  setRole(orgId: string, userId: string, role: OrgRole): Promise<void> {
    this.#requireOrg(orgId);
    this.#members = this.#members.map((member) =>
      member.userId === userId ? { ...member, role } : member,
    );
    return Promise.resolve();
  }

  removeMember(orgId: string, userId: string): Promise<void> {
    this.#requireOrg(orgId);
    this.#members = this.#members.filter((member) => member.userId !== userId);
    return Promise.resolve();
  }

  workspaces(orgId: string): Promise<OrgWorkspace[]> {
    this.#requireOrg(orgId);
    return Promise.resolve(this.#workspaces.map((ws) => ({ ...ws })));
  }

  createWorkspace(orgId: string, name: string): Promise<OrgWorkspace> {
    this.#requireOrg(orgId);
    const created: OrgWorkspace = {
      id: this.#world.newId(),
      name,
      memberCount: 1,
      isDefault: false,
      role: 'admin',
      joinedAsOrgAdmin: false,
    };
    this.#workspaces = [...this.#workspaces, created];
    return Promise.resolve({ ...created });
  }

  renameWorkspace(orgId: string, workspaceId: string, name: string): Promise<OrgWorkspace> {
    this.#requireOrg(orgId);
    let updated: OrgWorkspace | undefined;
    this.#workspaces = this.#workspaces.map((ws) => {
      if (ws.id !== workspaceId) return ws;
      updated = { ...ws, name };
      return updated;
    });
    if (!updated) {
      throw new BackendError(404, { type: 'not_found', detail: 'workspace not found' });
    }
    return Promise.resolve({ ...updated });
  }

  deleteWorkspace(orgId: string, workspaceId: string): Promise<void> {
    this.#requireOrg(orgId);
    const now = this.#world.now();
    this.#workspaces = this.#workspaces.map((ws) =>
      ws.id === workspaceId ? { ...ws, deletedAt: now } : ws,
    );
    return Promise.resolve();
  }

  restoreWorkspace(orgId: string, workspaceId: string): Promise<OrgWorkspace> {
    this.#requireOrg(orgId);
    let restored: OrgWorkspace | undefined;
    this.#workspaces = this.#workspaces.map((ws) => {
      if (ws.id !== workspaceId) return ws;
      const { deletedAt: _deletedAt, ...keep } = ws;
      restored = keep;
      return restored;
    });
    if (!restored) {
      throw new BackendError(404, { type: 'not_found', detail: 'workspace not found' });
    }
    return Promise.resolve({ ...restored });
  }

  joinWorkspace(orgId: string, workspaceId: string): Promise<OrgWorkspace> {
    this.#requireOrg(orgId);
    let joined: OrgWorkspace | undefined;
    this.#workspaces = this.#workspaces.map((ws) => {
      if (ws.id !== workspaceId) return ws;
      joined = { ...ws, role: 'admin', joinedAsOrgAdmin: true };
      return joined;
    });
    if (!joined) {
      throw new BackendError(404, { type: 'not_found', detail: 'workspace not found' });
    }
    return Promise.resolve({ ...joined });
  }

  leaveWorkspace(orgId: string, workspaceId: string): Promise<OrgWorkspace> {
    this.#requireOrg(orgId);
    let left: OrgWorkspace | undefined;
    this.#workspaces = this.#workspaces.map((ws) => {
      if (ws.id !== workspaceId) return ws;
      left = { ...ws, role: null, joinedAsOrgAdmin: false };
      return left;
    });
    if (!left) {
      throw new BackendError(404, { type: 'not_found', detail: 'workspace not found' });
    }
    return Promise.resolve({ ...left });
  }

  records(orgId: string): Promise<AuditRecord[]> {
    this.#requireOrg(orgId);
    return Promise.resolve([...this.#records]);
  }

  workspaceRecords(_workspaceId: string): Promise<AuditRecord[]> {
    return Promise.resolve([]);
  }
}
