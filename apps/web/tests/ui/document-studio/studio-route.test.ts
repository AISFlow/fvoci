/** The document studio's address: `/w/{workspace}/containers/{container}/files/{file}/studio`. */
import { describe, expect, it } from 'vitest';

import {
  parseRoute,
  routePath,
  settled,
  shownContainerId,
  workspaceIdOf,
} from '../../../src/app/route-path.ts';

const STUDIO = {
  kind: 'studio',
  workspaceId: 'w1',
  containerId: 'b1',
  fileId: 'f1',
} as const;

describe('the studio route', () => {
  it('reads the address, with or without the base path', () => {
    expect(parseRoute('/w/w1/containers/b1/files/f1/studio', '')).toEqual(STUDIO);
    expect(parseRoute('/app/w/w1/containers/b1/files/f1/studio/', 'app')).toEqual(STUDIO);
  });

  it('reads escaped identifiers back as they were', () => {
    expect(parseRoute('/w/w%201/containers/b%2F1/files/f%3F1/studio', '')).toEqual({
      kind: 'studio',
      workspaceId: 'w 1',
      containerId: 'b/1',
      fileId: 'f?1',
    });
  });

  it('takes no other address under containers for the studio', () => {
    for (const path of [
      '/w/w1/containers',
      '/w/w1/containers/b1',
      '/w/w1/containers/b1/files',
      '/w/w1/containers/b1/files/f1',
      '/w/w1/containers/b1/files/f1/edit',
      '/w/w1/containers/b1/files/f1/studio/more',
      '/w/w1/containers/b1/attachments/f1/studio',
    ]) {
      expect(parseRoute(path, ''), path).toEqual({ kind: 'unknown' });
    }
  });

  it('writes the address, escaping each identifier, and reads it back the same', () => {
    expect(routePath(STUDIO, '')).toBe('/w/w1/containers/b1/files/f1/studio');
    const odd = { ...STUDIO, workspaceId: 'w 1', containerId: 'b/1', fileId: 'f?1' };
    const path = routePath(odd, 'app');
    expect(path).toBe('/app/w/w%201/containers/b%2F1/files/f%3F1/studio');
    expect(parseRoute(path, 'app')).toEqual(odd);
  });

  it('settles fields naming a container and a file as the studio', () => {
    expect(settled({ workspaceId: 'w1', containerId: 'b1', fileId: 'f1' })).toEqual(STUDIO);
    // A file without its container, or without a workspace, is no studio.
    expect(settled({ workspaceId: 'w1', fileId: 'f1' })).toEqual({
      kind: 'workspace',
      workspaceId: 'w1',
    });
    expect(settled({ containerId: 'b1', fileId: 'f1' }).kind).not.toBe('studio');
  });

  it('belongs to its workspace, and shows no container of its own behind it', () => {
    expect(workspaceIdOf(STUDIO)).toBe('w1');
    // The board's viewer scope is left: a file viewer open over the board goes as the studio opens.
    expect(shownContainerId(STUDIO)).toBeUndefined();
  });

  it('stands beside the knowledge graph: each address reads back as its own route', () => {
    const graph = { kind: 'graph', workspaceId: 'w1' } as const;
    expect(parseRoute('/w/w1/graph', '')).toEqual(graph);
    expect(routePath(graph, 'app')).toBe('/app/w/w1/graph');
    expect(parseRoute(routePath(STUDIO, 'app'), 'app')).toEqual(STUDIO);
    expect(parseRoute('/w/w1/graph/more', '')).toEqual({ kind: 'unknown' });
    expect(workspaceIdOf(graph)).toBe('w1');
  });
});
