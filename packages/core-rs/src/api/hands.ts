// SPDX-License-Identifier: MIT
// Rooms by hand: what is under the pointer, what a pull of it makes, rooms as bodies, and the same room many times. First the edits, each a builder that
// makes `{ op, args }` and changes nothing, then the questions, which Rust answers (rust/src/api/hands.rs). Rust alone has them.
//
// The page asks roomGrab for each frame that the pointer moved, so it goes by the record alone and never by drawn faces.
import { ask } from './core';
import { INTERIOR_DOCS } from './interior-docs';
import { edit } from './plain';
import type { Companion, Design, Edit, EditDoc, EditOp, Mat4, ParamSchema as S } from './types/api';
import type { BodyShape } from './types/companion/drawings';
import type { As, DuplicateRoomsOptions, Grab, GrabAsk, Held, PullMeans, PullTo } from './types/hands';
import type { ContentsArray, RoomRef } from './types/interior';

// ------------------------------------------------------------------ the edits

/**
 * Edit pullRoom(grab, to): pulls a thing of a room, as roomGrab gave it, and makes what that means: a bay, a hallway joined to the room by an opening, a ledge, a wall moved, a slope, a bend and the
 * rest (pullMeans tells which before). It is one step, whatever it is made of. A pull that comes to nonsense is refused with its reason.
 */
export function pullRoom(grab: Grab, to: PullTo): Edit {
  return edit('pullRoom', grab, to);
}

/** Edit roomToBody(room): from now on what one sees of a room is kept as points, lines and areas, which the hull's tools work on, and where people can be is fitted to it. Its name, light, down, joints, paint and contents stay. A hallway's path is given up. */
export function roomToBody(room: RoomRef): Edit {
  return edit('roomToBody', room);
}

/** Edit duplicateRooms(rooms, matrix, opts?): copies of rooms with what is in them and the joints between them, moved by `matrix` in the ship. `linked`: the copies follow each other from then on. */
export function duplicateRooms(rooms: readonly RoomRef[], matrix: Mat4, opts?: DuplicateRoomsOptions): Edit {
  return edit('duplicateRooms', rooms, matrix, opts);
}

/** Edit arrayRooms(rooms, spec): linked copies of rooms in a row, a row along a wall, or a ring, as arrayContents takes it. The first copy is the rooms themselves. */
export function arrayRooms(rooms: readonly RoomRef[], spec: ContentsArray): Edit {
  return edit('arrayRooms', rooms, spec);
}

/** Edit unlinkRooms(rooms): each of these rooms is its own from now on. The other copies go on following each other. */
export function unlinkRooms(rooms: readonly RoomRef[]): Edit {
  return edit('unlinkRooms', rooms);
}

const HELD: readonly Held[] = ['wall', 'floor', 'ceiling', 'end', 'edge', 'break', 'post', 'rim', 'sill', 'middle', 'stretch'];
const AS: readonly As[] = ['bay', 'hallway', 'room', 'ledge', 'raised', 'platform', 'wall', 'slope', 'stairs', 'tiers', 'balcony', 'height', 'opening', 'move', 'longer', 'bend', 'twist', 'closed'];

const object = (properties: Readonly<Record<string, S>>, description: string, optional: readonly string[] = []): S => ({
  type: 'object', properties, required: Object.keys(properties).filter((k) => !optional.includes(k)), additionalProperties: false, description,
});
const numbers = (n: number, description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: n, maxItems: n, description });
const list = (items: S, description: string): S => ({ type: 'array', items, description });
const flag = (description: string): S => ({ type: 'boolean', description });
const ROOM: S = { anyOf: [{ type: 'string' }, { type: 'integer', minimum: 0 }], description: "a room's key ('room-1'), or the id of one of its parts" };
const ROOMS: S = { type: 'array', items: ROOM, minItems: 1, description: 'the rooms' };

export type HandOp = Extract<EditOp, 'pullRoom' | 'roomToBody' | 'duplicateRooms' | 'arrayRooms' | 'unlinkRooms'>;
export const HAND_DOCS: Readonly<Record<HandOp, EditDoc>> = {
  pullRoom: {
    summary: 'Pulls a wall, an edge, a floor, an opening or the end of a hallway, and makes what that means: a bay, a hallway, a ledge, a slope, a bend and more.',
    params: {
      grab: object(
        {
          held: { enum: HELD, description: 'what is held' },
          room: ROOM,
          of: { type: 'string', description: "which one: 'p1.2' a wall, 'p1.floor', 'p1.2/floor' an edge, 'l3' a leg, 'start' or 'end', 'link-4.top', 'a7' an area" },
          at: numbers(3, 'a place on it, in the ship'),
          out: numbers(3, 'the way out of the room there'),
          up: numbers(3, 'the way up there'),
          stretch: numbers(2, 'from where to where along it, in feet from its middle'),
          lines: list(list(numbers(3, '[x, y, z]'), 'a line'), 'its lines in the view'),
          found: flag('Drydock does not keep the room yet'),
          whole: flag('all of the wall, not a stretch of it'),
          space: { enum: ['seen', 'walked'], description: 'which of the two spaces of the room; left out, the one that is seen' },
        },
        'what is held, as roomGrab gives it', ['space'],
      ),
      to: object(
        {
          by: numbers(3, 'how far, in the ship, feet'),
          turnDeg: { type: 'number', description: "a turn of a hallway's end about its way, degrees" },
          bendDeg: numbers(2, "a bend of a hallway's leg: to the side and up, degrees"),
          as: { enum: AS, description: 'what it is to be; left out, what the pull means by itself' },
          twin: flag('on both sides of the ship, as twins'),
          walkedToo: flag('where a platform comes of it: make a walkable space of the room that was made outside Drydock again, with the platform cut out of it: ask the user first'),
        },
        'the pull', ['by', 'turnDeg', 'bendDeg', 'as', 'twin', 'walkedToo'],
      ),
    },
  },
  roomToBody: { summary: "Makes a room's shape one of points, lines and areas, which the hull's tools then work on. The rest of the room stays as it is; a hallway can no longer be bent or twisted along its path.", params: { room: ROOM } },
  duplicateRooms: {
    summary: 'Copies rooms with what is in them and the joints between them.',
    params: { rooms: ROOMS, matrix: numbers(16, 'how the copies are moved, in the ship: 16 numbers, a 4x4 matrix row by row, a turn and a move'), opts: object({ linked: flag('the copies follow each other from now on') }, 'options', ['linked']) },
  },
  arrayRooms: { summary: 'Repeats rooms in a row or a ring. The copies follow each other: change one, and the others change with it.', params: { rooms: ROOMS, spec: INTERIOR_DOCS.arrayContents.params.spec! } },
  unlinkRooms: { summary: 'Lets rooms go from their linked copies. They stay as they are.', params: { rooms: ROOMS } },
};

// ------------------------------------------------------------------ the questions

/** roomGrab(design, companion, ask): what of a room is at a place, or null where there is nothing of any. Quick enough for each frame. */
export function roomGrab(d: Design, c: Companion, a: GrabAsk): Grab | null {
  return ask('roomGrab', [d, c, a]);
}

/** pullMeans(design, companion, grab, to): what pullRoom would make of it. A pull that would be refused says why. */
export function pullMeans(d: Design, c: Companion, grab: Grab, to: PullTo): PullMeans {
  return ask('pullMeans', [d, c, grab, to]);
}

/** pullMade(design, companion, grab, to): asked of the ship after a pull, the thing it made or moved, for the next pull to go on from; null where that is gone. */
export function pullMade(d: Design, c: Companion, grab: Grab, to: PullTo): Grab | null {
  return ask('pullMade', [d, c, grab, to]);
}

/** netOfRoom(design, companion, room): the points, lines and areas of what one sees of a room, as roomToBody would keep them; null for a room of a model or of the hull's inside. */
export function netOfRoom(d: Design, c: Companion, room: RoomRef): BodyShape | null {
  return ask('netOfRoom', [d, c, room]);
}

/** linkedWith(companion, room): the keys of the rooms that follow this one and that it follows (duplicateRooms, arrayRooms), without its own. */
export function linkedWith(c: Companion, room: RoomRef): readonly string[] {
  return ask('linkedWith', [c, room]);
}
