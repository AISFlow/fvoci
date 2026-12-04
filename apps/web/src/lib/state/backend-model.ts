/**
 * Domain model types shared across the `Backend` data boundary (`backend.ts`):
 * users, roles, public links, cards, comments, attachments, drafts/patches,
 * and file upload/download payloads.
 */
import type { CardPreview } from '../editor/card-preview.ts';
import type { DocNode } from '../editor/schema.ts';
import type { AccountSettings, AccountSettingsPatch } from '../logic/account-settings.ts';
import type { PersonName } from '../logic/person-names.ts';
import type { UserNames } from '../logic/users.ts';
import type { Block, BoardView, Card, Container } from '../logic/wire.ts';

import type { RecurrenceChange, RecurrenceDraft } from './activity-types.ts';

export interface User extends UserNames {
  id: string;
  /** Of the reader's own user only where the backend has accounts: nobody is told another's. */
  email: string;
  /**
   * Only on the reader's own user: the address the account waits to change
   * to, until the link mailed there is opened (`Account.emailChange`).
   */
  pendingEmail?: string | undefined;
  /**
   * The parts of the name, which of them the user is shown by
   * (`displayName` is made of them), the title and the credentials: whoever
   * sees the user sees these. Left out where nothing told them.
   */
  name?: PersonName;
  /** Only on the reader's own user. */
  isAdmin?: boolean;
  /**
   * Only on the reader's own user, where the backend has accounts: false for
   * one made through an organization's provider until its person sets one.
   */
  hasPassword?: boolean;
  createdAt: number;
  updatedAt: number;
  /**
   * Present when the account waits to be deleted (or is deactivated); omitted while in use.
   * An account that was erased has an empty `username`, `createdAt` and `updatedAt` 0, and no `deletedAt`.
   */
  deletedAt?: number;
  /** Only on the reader's own user (`Me`): accepted terms of service version tag. */
  termsVersion?: string | undefined;
  /** Only on the reader's own user (`Me`): when terms of service were accepted (ms). */
  termsAcceptedAt?: number | undefined;
  /** Only on the reader's own user (`Me`): accepted privacy policy version tag. */
  privacyVersion?: string | undefined;
  /** Only on the reader's own user (`Me`): when the privacy policy was accepted (ms). */
  privacyAcceptedAt?: number | undefined;
  /** Only on the reader's own user (`Me`): when 14+ age confirmation was recorded (ms). */
  ageConfirmedAt?: number | undefined;
  /** Only on the reader's own user (`Me`): when processing was suspended under PIPA Art. 37 (ms). */
  processingSuspendedAt?: number | undefined;
}

/**
 * The reader's account settings: the time zone, the first day of the week
 * and the hour cycle, the four of the display (theme, density, how a card
 * opens, haptics), the language of the interface, and what the reader is
 * told of. The answer always holds every member.
 */
export type { AccountSettings, AccountSettingsPatch };

/** A role on a board: one of them, the highest a member has. */
export type ContainerRole = 'admin' | 'editor' | 'commenter' | 'viewer';

/**
 * A board's public link: whether it is on, and the token a reader without
 * an account reads the board with (empty while it is off and was never on).
 */
export interface PublicLink {
  enabled: boolean;
  token: string;
}

export interface PublicLinkChange {
  enabled: boolean;
  /** Makes a new token: the old link stops working. */
  regenerate?: boolean;
}

/** A card as a list has it: no body, but whether there is one and how its tasks stand. */
export interface CardSummary extends Card {
  hasBody: boolean;
  tasksTotal: number;
  tasksDone: number;
  /**
   * What a gallery shows of the body: only on a card that came in a change
   * message, whose summary of the body carries it (`cardPreviews` reads it
   * for a list).
   */
  preview?: CardPreview;
}

/** A card read on its own: with its body. */
export interface CardDetail extends CardSummary {
  body: DocNode | null;
}

export interface Comment extends Block {
  type: 'comment';
  body: DocNode | null;
  /** When its text was last changed; absent while it never was. Who changed it is `modifiedBy`. */
  editedAt?: number;
}

/** A text a comment had before it was changed: the first is the one it was posted with. */
export interface CommentVersion {
  /** Counted from 1 for the first text; versions no longer kept leave gaps. */
  version: number;
  body: DocNode | null;
  writtenBy: string;
  writtenAt: number;
}

/** A file attached to a card. It is a child block of the card; `fileId` names the bytes. */
export interface Attachment extends Block {
  type: 'attachment';
  fileId: string;
  name: string;
  size: number;
  contentType: string;
}

/** What a card is made from. The server gives it its identifier and times. */
export interface CardDraft extends RecurrenceDraft {
  parentId?: string;
  title?: string;
  icon?: string;
  properties?: Card['fields']['properties'];
  isTemplate?: boolean;
  body?: DocNode | null;
  /**
   * Said before (a copy, a card made again by redo): it tells nobody whom it
   * names or gives the card to, and makes nobody a watcher but its writer.
   */
  quiet?: boolean;
}

/** How a change of a card tells of itself. */
export interface CardTelling {
  /**
   * Said before (a change taken back by undo, or made again by redo): it
   * tells nobody whom it gives the card to, nor makes them a watcher.
   */
  quiet?: boolean;
}

export interface CardPatch extends RecurrenceChange {
  parentId?: string | null;
  title?: string;
  icon?: string;
  /** Properties to set. */
  updatedProperties?: Card['fields']['properties'];
  /** Properties to clear. */
  deletedProperties?: string[];
  /**
   * The `updatedAt` of the card as it was read: the change is refused (409) if the card
   * changed since. Sent with the completion of a card that advances its own due date, so
   * that two completions of one occurrence advance it once.
   */
  readAt?: number;
}

export interface ViewDraft {
  title: string;
  fields: BoardView['fields'];
  after?: string | null;
}

export interface BoardDraft {
  title: string;
  description?: string;
  icon?: string;
  visibility?: Container['visibility'];
  cardProperties?: Container['cardProperties'];
  scaffold?: boolean;
}

/** A write of a body: the document and the version it was based on. */
export interface BodyWrite {
  body: DocNode | null;
  /** The `updatedAt` of the comment as the writer read it. */
  readAt: number;
}

export interface UploadProgress {
  sentBytes: number;
  totalBytes: number;
}

export interface UploadOptions {
  onProgress?: (progress: UploadProgress) => void;
  /** Aborting gives up the upload; what was sent is discarded by the server. */
  signal?: AbortSignal;
}

export interface DownloadOptions {
  /** `sentBytes` counts what has arrived; `totalBytes` is 0 when the length is not known. */
  onProgress?: (progress: UploadProgress) => void;
  signal?: AbortSignal;
}

/** Bytes to be saved, under the name they come with. */
export interface DownloadedFile {
  bytes: Blob;
  name: string;
}

export interface UploadedFile {
  fileId: string;
  name: string;
  size: number;
  contentType: string;
}
