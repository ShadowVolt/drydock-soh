// SPDX-License-Identifier: MIT
// The user's groups, and what belongs to what: what a click takes as one thing. The groups' edits, each a builder that makes
// `{ op, args }` and changes nothing, then the questions, which Rust answers (rust/src/api/belongs.rs). Rust alone has them.
import { ask } from './core';
import { edit } from './plain';
import type { Companion, Design, Edit, EditDoc } from './types/api';
import type { RoomRef } from './types/interior';

// ------------------------------------------------------------------ the groups

/** What setGroup changes: another name, parts and rooms put in and taken out. What is left out stays. */
export interface GroupPatch {
  readonly name?: string;
  readonly add?: readonly number[];
  readonly remove?: readonly number[];
  readonly addRooms?: readonly RoomRef[];
  readonly removeRooms?: readonly RoomRef[];
}

/**
 * Edit groupParts(ids, name): these parts as one group, kept in the companion (`groups`). A group all of whose parts are among them goes
 * in whole and stays a group inside the new one; any other part leaves the group it was in. Where all of them stand in one group, the
 * new one stands in it too. Refused for parts that are one group already.
 */
export function groupParts(ids: readonly number[], name: string): Edit {
  return edit('groupParts', ids, name);
}

/**
 * Edit groupRooms(rooms, name): these rooms as one group. It keeps the rooms themselves, so it has them still when their parts are made again. A group whose rooms are all among them goes in whole,
 * as with groupParts; rooms and parts can stand in one group (setGroup).
 */
export function groupRooms(rooms: readonly RoomRef[], name: string): Edit {
  return edit('groupRooms', rooms, name);
}

/** Edit setGroup(group, patch): renames group `group` (its key, 'group-1'), puts parts and rooms in it and takes them out. A group with nothing left in it goes. */
export function setGroup(group: string, patch: GroupPatch): Edit {
  return edit('setGroup', group, patch);
}

/** Edit ungroup(group): the group is no more; its parts and the groups inside it stay, in the group it stood in, if any. */
export function ungroup(group: string): Edit {
  return edit('ungroup', group);
}

const ROOMS = (description: string) => ({ type: 'array', items: { anyOf: [{ type: 'string' }, { type: 'integer', minimum: 0 }], description: "a room's key ('room-1'), or the id of one of its parts" }, minItems: 1, description }) as const;
const GROUP = { type: 'string', description: "the group's key, like 'group-1'" } as const;

export const GROUP_DOCS: Readonly<Record<'groupParts' | 'groupRooms' | 'setGroup' | 'ungroup', EditDoc>> = {
  groupParts: {
    summary: "Makes parts one named group, which a click in the app takes whole. A group whose parts are all among them stays a group inside it. Kept beside the design; the game's own group field isn't touched.",
    params: { name: { type: 'string', description: "the group's name, 1 to 64 characters" } },
  },
  groupRooms: {
    summary: 'Makes rooms one named group, which keeps them when they are reshaped.',
    params: { rooms: ROOMS('the rooms'), name: { type: 'string', description: "the group's name, 1 to 64 characters" } },
  },
  setGroup: {
    summary: 'Renames a group, puts parts or rooms in it or takes them out.',
    params: {
      group: GROUP,
      patch: {
        type: 'object',
        properties: {
          name: { type: 'string', description: 'another name' },
          add: { type: 'array', items: { type: 'integer', minimum: 0 }, description: 'part ids to put in' },
          remove: { type: 'array', items: { type: 'integer', minimum: 0 }, description: 'part ids to take out' },
          addRooms: ROOMS('rooms to put in'),
          removeRooms: ROOMS('rooms to take out'),
        },
        additionalProperties: false,
        description: 'what to change, at least one',
      },
    },
  },
  ungroup: { summary: 'Takes a group apart. Its parts stay where they are.', params: { group: GROUP } },
};

// ------------------------------------------------------------------ what belongs to what

/** A part with parts that belong to it: a hull with the panel lines on it alone (`lines`), or a station, console or turret with the rest of its set (`set`). */
export interface Belonging {
  readonly part: number;
  readonly lines: readonly number[];
  readonly set: readonly number[];
}
/** A part of panel lines that lies over more than one hull. */
export interface SharedLines {
  readonly part: number;
  readonly hulls: readonly number[];
}
export interface Belongings {
  readonly of: readonly Belonging[];
  readonly shared: readonly SharedLines[];
}
/** The faces of a part of panel lines that lie on the hulls asked about; `all`: they are all it has. */
export interface LineFaces {
  readonly part: number;
  readonly faces: readonly number[];
  readonly all: boolean;
}

/**
 * belongings(design, companion): what belongs to which part, by id, those with nothing left out. Panel lines are the parts that follow a
 * hull in every edit: a Decal part or one marked to follow (setOverlay), or a Mesh part all of which lies just over a hull.
 */
export function belongings(d: Design, c: Companion): Belongings {
  return ask('belongings', [d, c]);
}

/** linesOn(design, companion, parts): the panel lines on hulls `parts`, those that lie on other hulls too with only the faces on these. */
export function linesOn(d: Design, c: Companion, parts: readonly number[]): readonly LineFaces[] {
  return ask('linesOn', [d, c, parts]);
}

/** A part that goes along with another whenever that one is moved. */
export interface CarriedBy {
  readonly part: number;
  readonly by: number;
}

/**
 * carriedBy(design, companion, parts): of `parts`, those that an edit of another of them takes along by itself (what lies on it, what is attached
 * to it, what stops people at it), each with the one it goes with in the end. A step that turns each part about its own middle turns these with that one.
 */
export function carriedBy(d: Design, c: Companion, parts: readonly number[]): readonly CarriedBy[] {
  return ask('carriedBy', [d, c, parts]);
}

/** volumeParts(design): the boxes Finalize added for hull volume, known by how it makes them; one that was moved or reshaped since isn't. */
export function volumeParts(d: Design): readonly number[] {
  return ask('volumeParts', [d]);
}
