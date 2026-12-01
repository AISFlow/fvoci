/**
 * Wire framing, latency queues, access/update validation, and debounced body
 * persistence for in-memory collaborative document rooms (`memory/rooms.ts`).
 */
import * as Y from 'yjs';

import { storedSize } from '../../editor/schema.ts';
import {
  decodeCaretFrame,
  decodeDocFrame,
  encodeDocFrame,
  SYNC_STEP_2,
  SYNC_UPDATE,
} from '../../logic/doc-frame.ts';
import type { DocMode, RoomMessage } from '../../logic/doc-room-types.ts';
import { ROOM_LIMITS } from '../../logic/doc-room.ts';

import { leftByWriters, roomWrote, writersLeft } from './body-versions.ts';
import { roleOn } from './comments.ts';
import { reads } from './container-access.ts';
import type { MemoryCarets } from './room-carets.ts';
import { bodyOf, documentOf, readBodyOf, sameBody, tabKey } from './room-docs.ts';
import type { Room, RoomUser, Seat } from './room-seats.ts';
import { bodyFileIds, changeOf, LIMITS } from './shapes.ts';
import { mendTables } from './table-mend.ts';
import type { StoredCard, World } from './world.ts';

/** When a body is written after a change: after a pause, at most after the first change. */
const QUIET_WAIT = 2000;
const LONGEST_WAIT = 10_000;

/**
 * Takes what a seat said after the user's latency, in the order said; not once it has left.
 * Each arrival takes the oldest thing on its way, not the one its timer was set for.
 */
export function hearFromSeat(seat: Seat, take: () => void): void {
  seat.inAt = Math.max(Date.now() + seat.user.latency, seat.inAt);
  seat.coming.push(take);
  setTimeout(() => {
    const next = seat.coming.shift();
    if (seat.up) next?.();
  }, seat.inAt - Date.now());
}

/** Says something to a seat after the user's latency, in the order said. */
export function sayToSeat(
  seat: Seat,
  what: { message: RoomMessage } | { frame: Uint8Array },
): void {
  seat.outAt = Math.max(Date.now() + seat.user.latency, seat.outAt);
  seat.going.push(() => {
    if ('message' in what) seat.hears.message(what.message);
    else {
      const frame = decodeDocFrame(what.frame);
      const carets = frame ? undefined : decodeCaretFrame(what.frame);
      if (frame) seat.hears.frame(frame);
      else if (carets) seat.hears.carets(carets);
    }
  });
  setTimeout(() => {
    const next = seat.going.shift();
    if (seat.hearing) next?.();
  }, seat.outAt - Date.now());
}

export function sendWholeToSeat(seat: Seat, room: Room, update: Uint8Array): void {
  const doc = seat.doc;
  if (doc === undefined) return;
  sayToSeat(seat, {
    frame: encodeDocFrame({ doc, epoch: room.epoch, sync: SYNC_STEP_2, payload: update }),
  });
}

/** An update the room took goes to every seat in it but the one it came from. */
export function spreadRoomUpdate(room: Room, update: Uint8Array, from: Seat | undefined): void {
  for (const other of room.seats) {
    if (other === from || other.doc === undefined) continue;
    sayToSeat(other, {
      frame: encodeDocFrame({
        doc: other.doc,
        epoch: room.epoch,
        sync: SYNC_UPDATE,
        payload: update,
      }),
    });
  }
}

export function roomCardOf(
  world: World,
  containerId: string,
  cardId: string,
): StoredCard | undefined {
  const block = world.blocks.get(cardId);
  const bodied = block && ['card', 'page', 'entry', 'unit'].includes(block.type);
  return bodied && block.containerId === containerId ? (block as StoredCard) : undefined;
}

/** The way the user may be in the room now; undefined when not at all. */
export function roomModeOf(
  world: World,
  user: RoomUser,
  containerId: string,
  cardId: string,
): DocMode | undefined {
  if (!roomCardOf(world, containerId, cardId)) return undefined;
  const role = roleOn(world.members.get(containerId) ?? [], user.userId);
  // An open wiki's page is read by whoever works there: written only by its editors.
  if (role === '') return reads(world, user.userId, containerId) ? 'read' : undefined;
  return role === 'admin' || role === 'editor' ? 'write' : 'read';
}

/** Why the server would not take an update into the document; undefined when it would. */
function checkRoomUpdate(world: World, room: Room, update: Uint8Array): string | undefined {
  const probe = new Y.Doc();
  try {
    Y.applyUpdate(probe, Y.encodeStateAsUpdate(room.doc));
    Y.applyUpdate(probe, update);
  } catch {
    return 'update_refused';
  }
  if (probe.store.pendingStructs !== null || probe.store.pendingDs !== null) {
    return 'update_out_of_step';
  }
  // An empty body is null, a body: only what is none is mended.
  const read = readBodyOf(probe);
  const checked = !read.ok && mendTables(probe) ? readBodyOf(probe) : read;
  if (!checked.ok) return checked.reason;
  const { body } = checked;
  if (body === null) return undefined;
  if (storedSize(body) > LIMITS.bodyBytes) return 'document_too_large';
  // An image or a file block names a file of this board or wiki, or none.
  const files = world.files;
  const badFile = bodyFileIds(body).some((id) => files.get(id)?.containerId !== room.containerId);
  return badFile ? 'update_refused' : undefined;
}

/** Why the server would not take a change from a seat; undefined when it would. */
export function refusalOfRoomUpdate(
  world: World,
  seat: Seat,
  room: Room,
  epoch: number,
  update: Uint8Array,
): string | undefined {
  if (seat.mode === 'read') return 'document_read_only';
  if (epoch !== room.epoch) return 'update_out_of_step';
  if (update.length > ROOM_LIMITS.updateBytes) return 'update_too_large';
  // A card deleted meanwhile: the room stays until the roles are asked again.
  if (!roomCardOf(world, room.containerId, room.cardId)) return 'not_found';
  return checkRoomUpdate(world, room, update);
}

/** Writes the body from the document, if it says something else, and tells the board. */
export function writeRoomBody(world: World, room: Room): void {
  clearTimeout(room.quiet);
  clearTimeout(room.longest);
  room.quiet = undefined;
  room.longest = undefined;
  const card = roomCardOf(world, room.containerId, room.cardId);
  const body = bodyOf(room.doc);
  if (!card || body === undefined) return;
  if (sameBody(body, card.body ?? null)) return;
  card.body = body;
  card.updatedAt = card.bodyUpdatedAt = world.now();
  card.modifiedBy = room.lastWriter ?? card.modifiedBy;
  world.tellContainer(room.containerId, changeOf(room.containerId, card));
  roomWrote(world, card);
}

export function scheduleRoomWrite(world: World, room: Room): void {
  clearTimeout(room.quiet);
  room.quiet = setTimeout(() => {
    writeRoomBody(world, room);
  }, QUIET_WAIT);
  room.longest ??= setTimeout(() => {
    writeRoomBody(world, room);
  }, LONGEST_WAIT);
}

/**
 * Nobody who writes is in the room any more, or none who wrote since the newest
 * version: its body is written, and what was written is kept as a version.
 */
export function afterSeatLeft(world: World, room: Room): void {
  const staying = [...room.seats].filter((seat) => seat.mode === 'write');
  const users = staying.map((seat) => seat.user.userId);
  if (staying.length > 0 && !leftByWriters(world, room.cardId, users)) return;
  writeRoomBody(world, room);
  const card = roomCardOf(world, room.containerId, room.cardId);
  if (card) writersLeft(world, card);
}

/** The card's body was written whole: the room's document is made anew from it, of the next epoch. */
export function remakeRoomDoc(world: World, room: Room, carets: MemoryCarets<Seat, Room>): void {
  const card = roomCardOf(world, room.containerId, room.cardId);
  // As the server: a body written whole that is what the document holds changes nothing.
  if (sameBody(bodyOf(room.doc) ?? null, card?.body ?? null)) return;
  clearTimeout(room.quiet);
  clearTimeout(room.longest);
  room.quiet = undefined;
  room.longest = undefined;
  room.doc.destroy();
  room.doc = documentOf(card?.body ?? null);
  carets.forget(room);
  room.epoch += 1;
  room.tab = tabKey(card, room.cardId, room.epoch);
  const whole = Y.encodeStateAsUpdate(room.doc);
  for (const seat of room.seats) {
    const doc = seat.doc;
    if (doc === undefined) continue;
    sayToSeat(seat, { message: { type: 'docReset', doc, epoch: room.epoch } });
    sendWholeToSeat(seat, room, whole);
  }
}

/** The roles were changed: each seat is let stay as it may now, or put out. */
export function recheckRoomSeats(world: World, room: Room, carets: MemoryCarets<Seat, Room>): void {
  for (const seat of [...room.seats]) {
    const doc = seat.doc;
    if (doc === undefined) continue;
    const mode = roomModeOf(world, seat.user, room.containerId, room.cardId);
    if (mode === undefined) {
      room.seats.delete(seat);
      seat.doc = undefined;
      carets.left(room, seat);
      sayToSeat(seat, { message: { type: 'docLeft', doc, reason: 'not_found' } });
    } else if (mode !== seat.mode) {
      seat.mode = mode;
      if (mode === 'read') carets.gone(room, seat);
      sayToSeat(seat, { message: { type: 'docModeChanged', doc, mode } });
    }
  }
  afterSeatLeft(world, room);
}
