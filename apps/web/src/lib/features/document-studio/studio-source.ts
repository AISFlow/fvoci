/**
 * The versions of a file open in the studio, for its list (FileVersions.svelte)
 * and its saves: the same as a card's attachment has (features/card), with no
 * card. The reader may write them where they edit the container
 * (`myPermissions`), or where they would once joined to it: an open board or
 * wiki they are no member of, whose least role edits, is written as the board
 * and the wiki write it (`state/join-on-write.ts`): its first write joins it.
 *
 * A file that went up to become a version and did not (somebody else wrote one
 * meanwhile) stays a file of the container, where the studio's list of
 * documents finds it: there is no card to attach it to, so `attachApart` has
 * nothing more to do.
 */
import type { VersionsSource } from '$lib/file-viewer/versions.svelte.ts';
import { permissionsOfRole } from '$lib/state/authority-types.ts';
import { roleOf } from '$lib/state/board-parts.ts';
import { versionRefusal } from '$lib/state/file-refusal.ts';
import { FILE_BEING_EDITED } from '$lib/state/file-versions.ts';
import { isBackendError } from '$lib/state/backend.ts';
import type { Workspace } from '$lib/state/workspace.svelte.ts';
import { joinedPermissions, JoinOnWrite, joinsOnWrite } from '$lib/state/join-on-write.ts';

export interface StudioFile {
  readonly containerId: string;
  readonly fileId: string;
}

/** What the reader may do with the versions of a file open in the studio. */
export interface StudioAccess {
  canWrite(): boolean;
  /** Whether their next write joins the container first (`writesOnJoin`). */
  joins(): boolean;
  /** They joined it by a write: whether they edit it now, as read again. */
  joined(canEdit: boolean): void;
}

/**
 * Whether the reader, who does not edit the container, would once joined to
 * it by a write: an open board or wiki of the workspace, no template, that
 * they are no member of, whose least role edits. Not where it cannot be read.
 */
export async function writesOnJoin(workspace: Workspace, containerId: string): Promise<boolean> {
  const { backend } = workspace;
  try {
    const [container, members] = await Promise.all([
      backend.container(containerId),
      backend.members(containerId),
    ]);
    if (container.kind !== 'board' && container.kind !== 'wiki') return false;
    if (container.workspaceId !== workspace.info?.id || container.isTemplate) return false;
    const me = workspace.me?.id;
    const member = roleOf(members.find((one) => one.userId === me)) !== '';
    const joinable = container.visibility === 'open' && !member;
    return (
      joinsOnWrite(joinable, workspace, container.minimumRole) &&
      joinedPermissions(container.minimumRole, false).canEdit
    );
  } catch {
    return false;
  }
}

/** The versions of `file`; undefined where the backend keeps none. */
export function studioVersions(
  workspace: Workspace,
  file: StudioFile,
  access: StudioAccess,
): VersionsSource | undefined {
  const { backend } = workspace;
  const versions = backend.fileVersions;
  if (!versions) return undefined;
  const { containerId, fileId } = file;
  // Every write goes through it: where it is the reader's first, it joins the container first.
  const joining = new JoinOnWrite(
    {
      workspace,
      members: [],
      get joinsOnWrite() {
        return access.joins();
      },
    },
    async (role) => {
      const read = await backend.myPermissions(containerId).catch(() => permissionsOfRole(role));
      access.joined(read.canEdit);
    },
  );
  const write = <T>(send: () => Promise<T>): Promise<T> => joining.run(containerId, send);
  return {
    get canWrite() {
      return access.canWrite();
    },
    list: () => versions.list(containerId, fileId),
    bytes: (version, signal) => versions.bytes(containerId, fileId, version, signal),
    diff: (fromVersion, toVersion, signal) =>
      versions.diff(containerId, fileId, fromVersion, toVersion, signal),
    // Shown where every upload is, which says why one failed; one given up there says nothing.
    upload: (upload) =>
      write(async () => {
        let given: AbortSignal | undefined;
        const uploaded = await workspace.transfers.upload({
          file: upload,
          send: (options) => {
            given = options.signal;
            return backend.upload(containerId, upload, options);
          },
        }).done;
        return uploaded ?? (given?.aborted ? 'stopped' : undefined);
      }),
    add: (baseVersion, upload) =>
      write(() => versions.add(containerId, fileId, baseVersion, upload)),
    restore: (version, baseVersion) =>
      write(() => versions.restore(containerId, fileId, version, baseVersion)),
    attachApart: () => Promise.resolve(),
    refusalOf: versionRefusal,
    userName: (userId) => workspace.userName(userId),
    learnUsers: (userIds) => workspace.learnUsers(userIds),
    get me() {
      return workspace.me?.id;
    },
    lease: () => write(() => versions.lease(containerId, fileId)),
    holdLease: (leaseId) =>
      write(async () => {
        try {
          return await versions.holdLease(containerId, fileId, leaseId);
        } catch (error) {
          if (isBackendError(error) && error.reason === FILE_BEING_EDITED) return 'editing';
          throw error;
        }
      }),
    releaseLease: (leaseId, keepalive) =>
      versions.releaseLease(containerId, fileId, leaseId, { keepalive }),
  };
}
