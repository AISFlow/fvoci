/**
 * The rooms of the bodies edited together, as the server keeps them
 * (`contracts/websocket.md`, section 6), for the backend in memory: one Y
 * document a card, made from its body on the first joining, and the
 * readers in its room. They speak the server's messages and frames to the
 * same room client (`doc-client.ts`), so that what the screens do is what
 * they do against the server, without one.
 *
 * - A reader is let in to write with a role that edits the board, to read
 *   with any other role, and not at all without one (`not_found`).
 * - A change is checked as the server would (read only, another `epoch`,
 *   too large, not a body, resting on what the document lacks) and refused
 *   with its reason; one taken is answered and sent to the room's others.
 * - The card's body is written from the document 2 seconds after the last
 *   change, 10 at most after the first, and when the last who writes leaves:
 *   the board's listeners are told the card, as `blockChanged` tells them.
 * - A body written whole (`MemoryBackend.writeCardBody`, a version restored)
 *   is written after the room's changes, and makes the document anew
 *   (`docReset`). Versions are kept as it is written in and left.
 *
 * The tabs of one browser that each run a world in memory can be joined
 * (`shareRooms`): their documents are made alike from the seed, so that the
 * changes of each go to the others' as they would through one server. Two
 * rooms are one only when they are of the same card (board, identifier and
 * time of making: the worlds make identifiers alike) and their documents
 * were made from the same body in the same epoch.
 *
 * Unlike the server, a change that leaves no body is refused, not repaired
 * (`update_refused`), but for tables that merged changes left wrong, mended
 * as the server mends them (table-mend.ts); limits of frames, rooms and
 * connections are not kept; the roles are asked again when the members
 * change, not on a timer; and a room is kept for the life of the world.
 */
import * as Y from 'yjs';

import { BODY_FIELD } from '../../editor/body-editor.ts';
import {
  decodeCaretFrame,
  decodeDocFrame,
  encodeCaretFrame,
  encodeDocFrame,
  SYNC_STEP_1,
} from '../../logic/doc-frame.ts';
import type { RoomHeld, RoomLine, RoomPort } from '../../logic/doc-room-types.ts';

import { typedBy } from './body-versions.ts';
import { MemoryCarets } from './room-carets.ts';
import { bodyOf, documentOf, lackedBy, sameBody, tabKey } from './room-docs.ts';
import {
  afterSeatLeft,
  hearFromSeat,
  recheckRoomSeats,
  refusalOfRoomUpdate,
  remakeRoomDoc,
  roomCardOf,
  roomModeOf,
  sayToSeat,
  scheduleRoomWrite,
  sendWholeToSeat,
  spreadRoomUpdate,
  writeRoomBody,
} from './room-protocol.ts';
import type { Room, RoomUser, Seat, TabMessage } from './room-seats.ts';
import { mendTables } from './table-mend.ts';
import type { World } from './world.ts';

/** The shared type the editor binds to (`@tiptap/extension-collaboration`). */
export const FIELD = BODY_FIELD;
export { bodyOf } from './room-docs.ts';
export type { RoomUser } from './room-seats.ts';

export class MemoryRooms {
  readonly #world: World;
  readonly #rooms = new Map<string, Room>();
  #numbers = 0;
  #channel: BroadcastChannel | undefined;
  /** Where the readers who write are (room-carets.ts). */
  readonly #carets = new MemoryCarets<Seat, Room>({
    userOf: (seat) => seat.user.userId,
    tell: (room, to, update) => {
      if (to.doc === undefined) return;
      sayToSeat(to, { frame: encodeCaretFrame({ doc: to.doc, epoch: room.epoch, update }) });
    },
    post: (room, caret) => {
      this.#post({ kind: 'caret', cardId: room.cardId, tab: room.tab, caret });
    },
  });

  constructor(world: World, channel?: string) {
    this.#world = world;
    world.bodyFlushed = (cardId) => {
      const room = this.#rooms.get(cardId);
      if (room) writeRoomBody(this.#world, room);
    };
    world.bodyUnwritten = (cardId) => {
      const room = this.#rooms.get(cardId);
      const body = room && bodyOf(room.doc);
      const card = room && roomCardOf(this.#world, room.containerId, cardId);
      return !!card && body !== undefined && !sameBody(body, card.body ?? null);
    };
    world.bodyWritten = (cardId) => {
      const room = this.#rooms.get(cardId);
      if (room) remakeRoomDoc(this.#world, room, this.#carets);
    };
    if (channel !== undefined && typeof BroadcastChannel !== 'undefined') {
      this.#channel = new BroadcastChannel(channel);
      this.#channel.onmessage = (event: MessageEvent<TabMessage>) => {
        this.#fromTab(event.data);
      };
    }
  }

  /** A way into a card's room for a user. */
  line(user: RoomUser, containerId: string, cardId: string): RoomLine {
    return (hears) => {
      const seat: Seat = {
        user,
        hears,
        doc: undefined,
        mode: 'read',
        up: true,
        hearing: true,
        inAt: 0,
        outAt: 0,
        coming: [],
        going: [],
      };
      const port: RoomPort = {
        connected: true,
        // What a seat says reaches the room after the user's latency, as over a network.
        join: (held) => {
          hearFromSeat(seat, () => {
            this.#join(seat, containerId, cardId, held);
          });
        },
        send: (bytes) => {
          hearFromSeat(seat, () => {
            this.#take(seat, cardId, bytes);
          });
        },
        // Leaving comes after what was sent before it, as `leaveDoc` does.
        close: () => {
          seat.hearing = false;
          hearFromSeat(seat, () => {
            seat.up = false;
            this.#leave(seat, cardId);
          });
        },
      };
      return port;
    };
  }

  /** How many readers are in a card's room (for tests). */
  members(cardId: string): number {
    return this.#rooms.get(cardId)?.seats.size ?? 0;
  }

  /** Writes every room's body now (for tests: as if the waits had passed). */
  flush(): void {
    for (const room of this.#rooms.values()) writeRoomBody(this.#world, room);
  }

  #room(containerId: string, cardId: string): Room {
    const known = this.#rooms.get(cardId);
    if (known) return known;
    const card = roomCardOf(this.#world, containerId, cardId);
    const doc = documentOf(card?.body ?? null);
    const room: Room = {
      containerId,
      cardId,
      doc,
      epoch: 1,
      seats: new Set(),
      lastWriter: undefined,
      quiet: undefined,
      longest: undefined,
      tab: tabKey(card, cardId, 1),
    };
    this.#world.watch({
      containerId,
      userId: '',
      listener: (change) => {
        if (change.kind === 'members') recheckRoomSeats(this.#world, room, this.#carets);
      },
    });
    this.#rooms.set(cardId, room);
    // Another tab may have written in it already.
    this.#post({ kind: 'ask', cardId, tab: room.tab, vector: Y.encodeStateVector(doc) });
    return room;
  }

  #post(message: TabMessage): void {
    this.#channel?.postMessage(message);
  }

  #join(seat: Seat, containerId: string, cardId: string, held?: RoomHeld): void {
    const mode = roomModeOf(this.#world, seat.user, containerId, cardId);
    // Refused, the room before (if any) stays the seat's.
    if (mode === undefined) {
      sayToSeat(seat, { message: { type: 'docRefused', reason: 'not_found' } });
      return;
    }
    const room = this.#room(containerId, cardId);
    // In the room anew, the seat has no caret until it says so again, under another number.
    this.#carets.left(room, seat);
    this.#numbers += 1;
    const doc = this.#numbers;
    seat.doc = doc;
    seat.mode = mode;
    room.seats.add(seat);
    sayToSeat(seat, { message: { type: 'docJoined', doc, epoch: room.epoch, mode } });
    // Who holds this document already, and writes, is sent the room's state vector and what
    // they lack of it; who reads has nothing to send, and is sent the whole.
    const named = mode === 'write' && held?.epoch === room.epoch ? held.stateVector : undefined;
    const lacked = named && lackedBy(room.doc, named);
    if (lacked) {
      const vector = Y.encodeStateVector(room.doc);
      const asked = { doc, epoch: room.epoch, sync: SYNC_STEP_1, payload: vector };
      sayToSeat(seat, { frame: encodeDocFrame(asked) });
    }
    sendWholeToSeat(seat, room, lacked ?? Y.encodeStateAsUpdate(room.doc));
    this.#carets.joined(room, seat);
  }

  #leave(seat: Seat, cardId: string): void {
    const room = this.#rooms.get(cardId);
    seat.doc = undefined;
    if (!room?.seats.delete(seat)) return;
    this.#carets.left(room, seat);
    afterSeatLeft(this.#world, room);
  }

  #take(seat: Seat, cardId: string, bytes: Uint8Array): void {
    const room = this.#rooms.get(cardId);
    const frame = decodeDocFrame(bytes);
    const doc = seat.doc;
    if (!room || doc === undefined || !room.seats.has(seat)) return;
    const carets = frame ? undefined : decodeCaretFrame(bytes);
    // A caret of who writes, of the document the room holds: any other is dropped.
    if (carets?.doc === doc && carets.epoch === room.epoch && seat.mode === 'write') {
      this.#carets.said(room, seat, carets.update);
    }
    if (frame?.doc !== doc) return;
    if (frame.sync === SYNC_STEP_1) {
      if (frame.epoch !== room.epoch) return;
      let whole: Uint8Array;
      try {
        whole = Y.encodeStateAsUpdate(room.doc, frame.payload);
      } catch {
        // Not a state vector: no answer.
        return;
      }
      sendWholeToSeat(seat, room, whole);
      return;
    }
    const refusal = refusalOfRoomUpdate(this.#world, seat, room, frame.epoch, frame.payload);
    if (refusal) {
      sayToSeat(seat, {
        message: { type: 'docNack', doc, epoch: frame.epoch, reason: refusal },
      });
      return;
    }
    const card = roomCardOf(this.#world, room.containerId, room.cardId);
    const holdsAll = (): boolean => sameBody(bodyOf(room.doc) ?? null, card?.body ?? null);
    if (card) typedBy(this.#world, card, seat.user.userId, holdsAll);
    Y.applyUpdate(room.doc, frame.payload, seat);
    room.lastWriter = seat.user.userId;
    sayToSeat(seat, { message: { type: 'docAck', doc, epoch: frame.epoch } });
    spreadRoomUpdate(room, frame.payload, seat);
    this.#post({ kind: 'update', cardId, tab: room.tab, update: frame.payload });
    this.#mend(room);
    scheduleRoomWrite(this.#world, room);
  }

  /** What merged changes left wrong in a table is mended, and goes to every seat and tab. */
  #mend(room: Room): void {
    const mended = mendTables(room.doc);
    if (!mended) return;
    spreadRoomUpdate(room, mended, undefined);
    this.#post({ kind: 'update', cardId: room.cardId, tab: room.tab, update: mended });
  }

  /** What another tab's world said. */
  #fromTab(message: TabMessage): void {
    const room = this.#rooms.get(message.cardId);
    if (room?.tab !== message.tab) return;
    if (message.kind === 'caret') {
      this.#carets.fromTab(room, message.caret);
      return;
    }
    if (message.kind === 'ask') {
      const update = Y.encodeStateAsUpdate(room.doc, message.vector);
      this.#post({ kind: 'update', cardId: room.cardId, tab: room.tab, update });
      // Who comes in there is told the carets of the readers here, as who comes in here is.
      this.#carets.tellTabs(room);
      return;
    }
    Y.applyUpdate(room.doc, message.update, this);
    spreadRoomUpdate(room, message.update, undefined);
    this.#mend(room);
    scheduleRoomWrite(this.#world, room);
  }
}

/** The rooms of a world: one set for every backend that acts on it. */
const ofWorld = new WeakMap<World, MemoryRooms>();

export function roomsOf(world: World): MemoryRooms {
  let rooms = ofWorld.get(world);
  if (!rooms) {
    rooms = new MemoryRooms(world, world.shareRooms);
    ofWorld.set(world, rooms);
  }
  return rooms;
}
