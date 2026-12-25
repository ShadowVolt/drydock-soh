// SPDX-License-Identifier: MIT
// Landing gear that folds (rust/src/build/GEAR.md): its edits, each a builder that makes `{ op, args }` and changes nothing, then
// the questions, which Rust answers (rust/src/api/gear.rs). Rust alone has them.
import { ask } from './core';
import { edit } from './plain';
import type { Companion, Design, Edit, EditDoc, MeshElements, ParamSchema as S, Problem } from './types/api';
import type { Folding, GearMove } from './types/companion/folding';
import type { Mat4 } from './types/model/mat4';
import type { Vec3 } from './types/api';

// ------------------------------------------------------------------ the edits

/** A piece as makeGear and setGearMotion take it. What is left out is as it was; for new gear: riding on nothing, modeled landed, without moves. */
export interface GearPieceSpec {
  /** In makeGear the id of the picked part; after that the piece's key. */
  readonly piece: number;
  readonly name?: string | null;
  /** What it rides on, named as `piece` is; null for nothing. */
  readonly on?: number | null;
  /** The pose its faces are in now, which stays as it is when the moves change. */
  readonly modeled?: 'landed' | 'flying';
  /** All its moves, in order. Places and directions are in the ship with the gear landed. */
  readonly moves?: readonly GearMove[];
  /** A cover (a piece with a move there and back) stays open when landed, or shuts again. */
  readonly staysOpen?: boolean;
}
export interface GearSpec {
  /** Pieces it doesn't name stay as they are. */
  readonly pieces?: readonly GearPieceSpec[];
  /** The steps stored between landed and flying, of 1 to 9; all nine for new gear. */
  readonly between?: readonly number[];
  /** setGearMotion only: the keys of pieces that leave the gear, each a Mesh part again. */
  readonly leave?: readonly number[];
}
/** The plane square to `axis` at `at` feet. */
export interface GearPlane {
  readonly axis: 'x' | 'y' | 'z';
  readonly at: number;
}

/**
 * Edit makeGear(ids, spec?): Mesh and Hull parts `ids` into one landing gear, a piece each in this order, with the panel lines and
 * decals that belong to them. Landed is the pose it is stored in, and Drydock makes the other states from it by the moves. The parts
 * go; linked copies are unlinked and live symmetry is turned off, with a note.
 */
export function makeGear(ids: readonly number[], spec?: GearSpec): Edit {
  return edit('makeGear', ids, spec);
}

/** Edit setGearMotion(id, spec): how landing gear `id` folds. Drydock's states are made again and the user's own stay. Gear made elsewhere becomes gear of one piece first. */
export function setGearMotion(id: number, spec: GearSpec): Edit {
  return edit('setGearMotion', id, spec);
}

/** Edit takeOutGear(id, what): the landed pieces ('pieces') or one state ({ step }, 10 being flying) as Mesh parts to model on. The gear can't be finalized until they are back or deleted. */
export function takeOutGear(id: number, what: 'pieces' | { readonly step: number }): Edit {
  return edit('takeOutGear', id, what);
}

/**
 * Edit putBackGear(id, opts?): what was taken out of gear `id` goes back in, as it is now. Pieces: every state Drydock makes is made
 * again. A step: it is the user's from then on. `add`: Mesh and Hull parts that weren't taken out, each a new piece after the others,
 * landed, riding on nothing and without moves; they may go in with nothing out.
 */
export function putBackGear(id: number, opts?: { readonly add?: readonly number[] }): Edit {
  return edit('putBackGear', id, opts);
}

/** Edit setGearStep(id, state, how): state 1 to 10 of gear `id` is Drydock's to make again ('made'), or stored without faces ('empty'), so that the game shows the one before it. */
export function setGearStep(id: number, state: number, how: 'made' | 'empty'): Edit {
  return edit('setGearStep', id, state, how);
}

/** Edit mirrorGear(id, plane?): the same gear on the other side, a part of its own. Used again it brings that one up to date and keeps its id and ties. Left out, the plane is the one used before, else x = 0. */
export function mirrorGear(id: number, plane?: GearPlane): Edit {
  return edit('mirrorGear', id, plane);
}

const object = (properties: Readonly<Record<string, S>>, description: string, optional: readonly string[] = []): S => ({
  type: 'object', properties, required: Object.keys(properties).filter((k) => !optional.includes(k)), additionalProperties: false, description,
});
const point = (description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description });
const times = (description: string): S => ({ type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 2, maxItems: 2, description });
const WHEN = {
  go: times('when it moves, [start, end], 0 landed to 1 flying'),
  back: times('for there and back: when it moves back, [start, end], not before go ends'),
  opens: times('kept by Drydock for a cover that stays open; give it back as it was'),
};
const MOVE: S = {
  anyOf: [
    object(
      { kind: { enum: ['hinge'], description: 'a turn' }, at: point('a point on the hinge line [x, y, z], ft, with the gear landed'), axis: point('the direction of the line; the turn is counterclockwise seen from the end it points to'), angleDeg: { type: 'number', exclusiveMinimum: 0, maximum: 360, description: 'how far it turns, degrees' }, ...WHEN },
      'a hinge', ['back', 'opens'],
    ),
    object({ kind: { enum: ['slide'], description: 'a slide' }, by: point('how far and which way [x, y, z], ft'), ...WHEN }, 'a slide', ['back', 'opens']),
  ],
  description: 'a move of a piece',
};
const spec = (made: boolean): S =>
  object(
    {
      pieces: {
        type: 'array',
        items: object(
          {
            piece: { type: 'integer', minimum: 0, description: made ? "the piece's key" : 'the picked part it is made of, by id' },
            name: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'its name' },
            on: { anyOf: [{ type: 'integer', minimum: 0 }, { type: 'null' }], description: `the piece it rides on, by its ${made ? 'key' : "part's id"}; null for none` },
            modeled: { enum: ['landed', 'flying'], description: 'the pose its faces are in now; the other pose follows from the moves' },
            moves: { type: 'array', items: MOVE, description: 'all its moves, in order; each carries the ones after it' },
            staysOpen: { type: 'boolean', description: 'for a cover, a piece with a move there and back: it stays open when landed' },
          },
          'a piece', ['name', 'on', 'modeled', 'moves', 'staysOpen'],
        ),
        description: 'the pieces to set; the others stay as they are',
      },
      between: { type: 'array', items: { type: 'integer', minimum: 1, maximum: 9 }, description: 'the steps stored between landed and flying; all nine by default, and fewer make the ship smaller and the move faster' },
      ...(made ? { leave: { type: 'array', items: { type: 'integer', minimum: 1 }, description: 'the keys of pieces that leave the gear and are Mesh parts again' } } : {}),
    },
    'how the gear folds', ['pieces', 'between', 'leave'],
  );

export const GEAR_DOCS: Readonly<Record<'makeGear' | 'setGearMotion' | 'takeOutGear' | 'putBackGear' | 'setGearStep' | 'mirrorGear', EditDoc>> = {
  makeGear: {
    summary: 'Makes Mesh and Hull parts into one landing gear that folds: each part is a piece with hinges and slides, and a piece may ride on another. Landing gear is no hull, so hull volume goes down when Hull parts are used.',
    params: { spec: spec(false) },
  },
  setGearMotion: { summary: 'Changes how landing gear folds. States the user modeled stay as they are.', params: { spec: spec(true) } },
  takeOutGear: {
    summary: 'Takes the landed pieces, or one step, out of landing gear as Mesh parts to model on. Put them back before Finalize.',
    params: {
      what: {
        anyOf: [{ enum: ['pieces'] }, object({ step: { type: 'integer', minimum: 1, maximum: 10, description: 'a step from 1 to 9, or 10 for the flying pose' } }, 'one step')],
        description: "'pieces' or { step }",
      },
    },
  },
  putBackGear: {
    summary: 'Puts back what was taken out of landing gear, as it is now, and makes its steps again. It can also add parts to the gear as new pieces.',
    params: {
      opts: object(
        { add: { type: 'array', items: { type: 'integer', minimum: 0 }, description: 'Mesh and Hull parts to add, by id, each a new piece: as landed, without moves until setGearMotion gives it some' } },
        'what to add', ['add'],
      ),
    },
  },
  setGearStep: {
    summary: "Lets Drydock make a step of landing gear again, or leaves the step without faces.",
    params: {
      state: { type: 'integer', minimum: 1, maximum: 10, description: 'a step from 1 to 9, or 10 for the flying pose' },
      how: { enum: ['made', 'empty'], description: "'made': from the landed pose and the moves; 'empty': no faces, so the game shows the step before it" },
    },
  },
  mirrorGear: {
    summary: 'Makes the same landing gear on the other side of the ship, or brings the one it made before up to date.',
    params: { plane: object({ axis: { enum: ['x', 'y', 'z'], description: 'the axis the plane is square to' }, at: { type: 'number', description: 'where on that axis, ft' } }, 'the mirror plane; x = 0 by default') },
  },
};

// ------------------------------------------------------------------ the questions

/** Whose a stored state is: the landed one everything is made from, one Drydock makes, the user's, or the user's without faces. */
export type GearStateOf = 'landed' | 'drydock' | 'yours' | 'empty';
export interface GearState {
  readonly state: number;
  readonly of: GearStateOf;
  readonly faces: number;
  /** Drydock's by the record, but another program changed it since: the next edit of the gear makes it the user's. */
  readonly differs: boolean;
}
/** The gear's size in the game's count with these steps between. */
export interface GearSize {
  readonly between: readonly number[];
  readonly bytes: number;
}
export interface GearInfo {
  /** The record, or for gear without one what it would be: one piece, its states the user's. */
  readonly folding: Folding;
  readonly recorded: boolean;
  /** The first stored face of each piece in the landed mesh. */
  readonly starts: readonly number[];
  /** For each piece, where a new hinge starts: its longest edge. */
  readonly hinges: readonly (GearHinge | null)[];
  readonly states: readonly GearState[];
  readonly bytes: number;
  /** With nine, four, two and no steps between. */
  readonly sizes: readonly GearSize[];
  /** The lowest point in each pose, ft; null without faces. */
  readonly lowestLanded: number | null;
  readonly lowestFlying: number | null;
  /** Moves that no stored step shows under way: the piece's key and the move's place in its list. */
  readonly skipped: readonly { readonly piece: number; readonly index: number }[];
}
/** A hinge line; `axis` has length 1. */
export interface GearHinge {
  readonly at: Vec3;
  readonly axis: Vec3;
}
export interface GearDefaults {
  /** The picked parts, each with the panel lines that go with it and where a new hinge starts. */
  readonly picks: readonly { readonly part: number; readonly lines: readonly number[]; readonly hinge: GearHinge | null }[];
  /** The ship's hull volume now and after, as Finalize counts it. */
  readonly volumeBefore: number | null;
  readonly volumeAfter: number | null;
  /** Rooms, seats and stations inside the picked parts, which don't move with them. */
  readonly standing: readonly number[];
  /** Linked copies and parts kept symmetric, which end. */
  readonly unlinked: readonly number[];
  readonly sizes: readonly GearSize[];
}
export interface GearPose {
  readonly starts: readonly number[];
  readonly matrices: readonly Mat4[];
}

/** gearInfo(design, companion, id): the pieces of landing gear `id`, whose each state is, its size by number of steps and its lowest points. */
export function gearInfo(d: Design, c: Companion, id: number): GearInfo {
  return ask('gearInfo', [d, c, id]);
}

/** gearDefaults(design, companion, ids): what makeGear would make of parts `ids`, and what to tell the user first. Throws the refusals makeGear gives. */
export function gearDefaults(d: Design, c: Companion, ids: readonly number[]): GearDefaults {
  return ask('gearDefaults', [d, c, ids]);
}

/** gearHinge(design, part, elements): the hinge line along an edge, through two points, or through the middle of a round loop of edges. For gear, the elements are those of its landed state; for a turret, those of its base and gun as drawn. */
export function gearHinge(d: Design, part: number, elements: MeshElements): GearHinge {
  return ask('gearHinge', [d, part, elements]);
}

/** gearPose(design, companion, id, at, spec?): where each piece is at time `at` (0 landed, 1 flying): `matrices[i]` turns the landed faces from `starts[i]` on. With `spec`, as if setGearMotion had it: for a drag, which makes no meshes. */
export function gearPose(d: Design, c: Companion, id: number, at: number, spec?: GearSpec): GearPose {
  return ask('gearPose', [d, c, id, at, spec]);
}

/** gearProblems(design, companion): what the checks find in folding gear by its record. checkDesign has none of them, as it is given no companion. Gear with something taken out blocks Finalize. */
export function gearProblems(d: Design, c: Companion): readonly Problem[] {
  return ask('gearProblems', [d, c]);
}

/** gearOutRefusal(companion): why Finalize is refused while something of a gear is out, or null. finalizeCopy throws it. */
export function gearOutRefusal(c: Companion): string | null {
  return ask('gearOutRefusal', [c]);
}
