/**
 * Server body-version endpoints shared across cards, wiki pages, course units,
 * and diary entries via a single generic implementation (`ServerItemBodyVersions`).
 */
import type {
  BodyVersion,
  BodyVersionContent,
  BodyVersions,
  KeptBodyVersion,
} from '../state/body-versions.ts';

import { bodyOf, cardDetailOf, type Schemas } from './convert.ts';
import type { RequestOptions } from './http.ts';
import type { WorkspacePath } from './requests.ts';

/** A request under the workspace of the container that `params` names. */
type Ask = <T>(
  path: WorkspacePath,
  params: Record<string, string>,
  options?: RequestOptions,
) => Promise<T>;

interface VersionEndpoints {
  readonly list: WorkspacePath;
  readonly one: WorkspacePath;
  readonly restore: WorkspacePath;
  readonly containerKey: string;
  readonly itemKey: string;
}

class ServerItemBodyVersions<TRaw, TOut> implements BodyVersions {
  readonly #ask: Ask;
  readonly #endpoints: VersionEndpoints;
  readonly #map: ((raw: TRaw) => TOut) | undefined;

  constructor(ask: Ask, endpoints: VersionEndpoints, map?: (raw: TRaw) => TOut) {
    this.#ask = ask;
    this.#endpoints = endpoints;
    this.#map = map;
  }

  #params(containerId: string, itemId: string, version?: number): Record<string, string> {
    const base = {
      [this.#endpoints.containerKey]: containerId,
      [this.#endpoints.itemKey]: itemId,
    };
    return version === undefined ? base : { ...base, version: String(version) };
  }

  list(containerId: string, itemId: string): Promise<BodyVersion[]> {
    return this.#ask<Schemas['BodyVersion'][]>(
      this.#endpoints.list,
      this.#params(containerId, itemId),
    );
  }

  async read(containerId: string, itemId: string, version: number): Promise<BodyVersionContent> {
    const kept = await this.#ask<Schemas['BodyVersionContent']>(
      this.#endpoints.one,
      this.#params(containerId, itemId, version),
    );
    return { ...kept, body: bodyOf(kept.body) };
  }

  async restore(containerId: string, itemId: string, version: number): Promise<TOut | undefined> {
    const restored = await this.#ask<TRaw>(
      this.#endpoints.restore,
      this.#params(containerId, itemId, version),
      { method: 'POST' },
    );
    return this.#map?.(restored);
  }

  keep(containerId: string, itemId: string): Promise<KeptBodyVersion> {
    return this.#ask<Schemas['KeptBodyVersion']>(
      this.#endpoints.list,
      this.#params(containerId, itemId),
      { method: 'POST' },
    );
  }
}

const CARD_ENDPOINTS: VersionEndpoints = {
  list: '/cards/{cardId}/body-versions',
  one: '/cards/{cardId}/body-versions/{version}',
  restore: '/cards/{cardId}/body-versions/{version}/restore',
  containerKey: 'boardId',
  itemKey: 'cardId',
};

const PAGE_ENDPOINTS: VersionEndpoints = {
  list: '/wikis/{wikiId}/pages/{pageId}/body-versions',
  one: '/wikis/{wikiId}/pages/{pageId}/body-versions/{version}',
  restore: '/wikis/{wikiId}/pages/{pageId}/body-versions/{version}/restore',
  containerKey: 'wikiId',
  itemKey: 'pageId',
};

const UNIT_ENDPOINTS: VersionEndpoints = {
  list: '/courses/{courseId}/units/{unitId}/body-versions',
  one: '/courses/{courseId}/units/{unitId}/body-versions/{version}',
  restore: '/courses/{courseId}/units/{unitId}/body-versions/{version}/restore',
  containerKey: 'courseId',
  itemKey: 'unitId',
};

const ENTRY_ENDPOINTS: VersionEndpoints = {
  list: '/diaries/{diaryId}/entries/{entryId}/body-versions',
  one: '/diaries/{diaryId}/entries/{entryId}/body-versions/{version}',
  restore: '/diaries/{diaryId}/entries/{entryId}/body-versions/{version}/restore',
  containerKey: 'diaryId',
  itemKey: 'entryId',
};

/** The versions of a card's body on the server. */
export class ServerBodyVersions extends ServerItemBodyVersions<Schemas['Card'], unknown> {
  constructor(ask: Ask) {
    super(ask, CARD_ENDPOINTS, cardDetailOf);
  }
}

/** The versions of a wiki page's body on the server. */
export class ServerPageVersions<T = unknown> extends ServerItemBodyVersions<Schemas['Page'], T> {
  constructor(ask: Ask, map?: (page: Schemas['Page']) => T) {
    super(ask, PAGE_ENDPOINTS, map);
  }
}

/** The versions of a course unit's body on the server. */
export class ServerUnitVersions<T = unknown> extends ServerItemBodyVersions<Schemas['Unit'], T> {
  constructor(ask: Ask, map?: (unit: Schemas['Unit']) => T) {
    super(ask, UNIT_ENDPOINTS, map);
  }
}

/** The versions of a diary entry's body on the server. */
export class ServerEntryVersions<T = unknown> extends ServerItemBodyVersions<
  Schemas['DiaryEntry'],
  T
> {
  constructor(ask: Ask, map?: (entry: Schemas['DiaryEntry']) => T) {
    super(ask, ENTRY_ENDPOINTS, map);
  }
}
