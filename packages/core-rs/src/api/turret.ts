// SPDX-License-Identifier: MIT
// Turrets (rust/src/build/TURRET.md): their edits, each a builder that makes `{ op, args }` and changes nothing, then the
// questions, which Rust answers (rust/src/api/turret.rs). Rust alone has them. Angles are in radians, but for `stepDeg`.
import { ask } from './core';
import { edit } from './plain';
import type { Companion, Design, DesignState, Edit, EditDoc, ParamSchema as S, Vec3 } from './types/api';
import type { Mat4 } from './types/model/mat4';

// ------------------------------------------------------------------ the points

/** Where a turret turns and fires, whole. Places and directions are in the ship, with the turret as drawn; directions have length 1. */
export interface TurretPoints {
  /** A place on the line the base turns about, and its direction: also the middle of where crew look for targets. */
  readonly basePivot: Vec3;
  readonly baseAxis: Vec3;
  /** A place on the line the gun tilts about. */
  readonly gunPivot: Vec3;
  /** Where shots leave, and which way. */
  readonly barrel: { readonly muzzle: Vec3; readonly dir: Vec3 };
  /** The line the gun tilts about. Null when Drydock can't work it out, since the barrel runs along the base axis: the user picks one. */
  readonly gunAxis: Vec3 | null;
  /** The gunner's camera; null for the muzzle. */
  readonly sight: Vec3 | null;
}
/** A change of them. What is left out is as it was. */
export interface TurretPointsChange {
  readonly basePivot?: Vec3;
  readonly baseAxis?: Vec3;
  readonly gunPivot?: Vec3;
  readonly barrel?: { readonly muzzle?: Vec3; readonly dir?: Vec3 };
  /** A line the user picked, either way along: Drydock chooses which. Null to have it worked out again. */
  readonly gunAxis?: Vec3 | null;
  readonly sight?: Vec3 | null;
}

// ------------------------------------------------------------------ the edits

/** The two pieces that can be taken out and put in. */
export type TurretShape = 'base' | 'gun';
/** How the gunner sits or stands. The game's dialog offers all but 'Sit Swivel 3D'. */
export type TurretPosture = 'Sit' | 'Sit Swivel 3D' | 'Sit Stationary' | 'Stand' | 'Stand Stationary';

export interface MakeTurretOptions {
  /** The parts of the gun. Left out: the turret is all base. */
  readonly gun?: readonly number[];
  /** In place of what turretDefaults proposes. */
  readonly points?: TurretPointsChange;
  /** A turret module's commodity id; the energy module when left out. */
  readonly module?: number;
}
export interface TurretGunnerChange {
  /** A place on a floor: the gunner goes there, at the height their posture takes, and the screen before them. Not with `at`. */
  readonly on?: Vec3;
  /** The gunner's own place: a seated one's hips, a standing one's feet. The screen stays. */
  readonly at?: Vec3;
  /** A direction along the floor, or the screen. */
  readonly facing?: Vec3 | 'screen';
  readonly posture?: TurretPosture;
  /** `at` is its middle, `facing` the way its picture looks, `size` its width and height in feet. */
  readonly screen?: { readonly at?: Vec3; readonly facing?: Vec3; readonly size?: readonly [number, number] };
}

/**
 * Edit makeTurret(base, opts?): Mesh and Hull parts `base`, and `opts.gun`, into one turret, with the panel lines and decals that
 * belong to them. The parts go; linked copies are unlinked and live symmetry is turned off, with a note. It has no gunner yet.
 * Refused when the gun axis can't be worked out and `opts.points` gives none.
 */
export function makeTurret(base: readonly number[], opts?: MakeTurretOptions): Edit {
  return edit('makeTurret', base, opts);
}

/** Edit setTurretPoints(id, points): where turret `id` turns and fires. Its shape stays where it is. */
export function setTurretPoints(id: number, points: TurretPointsChange): Edit {
  return edit('setTurretPoints', id, points);
}

/** Edit setTurretGunner(id, gunner): the gunner's place, the way they face, their posture and their screen. A turret without a screen gets one. setOperatorPlace takes a turret too, and does the same with `at` and `facing`. */
export function setTurretGunner(id: number, gunner: TurretGunnerChange): Edit {
  return edit('setTurretGunner', id, gunner);
}

/** Edit takeOutTurretPiece(id, piece): the base or the gun of turret `id` as a Mesh part to model on. The turret keeps its points, and that piece of it is empty until parts are used as it. */
export function takeOutTurretPiece(id: number, piece: TurretShape): Edit {
  return edit('takeOutTurretPiece', id, piece);
}

/** Edit useAsTurretPiece(id, piece, ids): Mesh and Hull parts `ids` as the base or the gun of turret `id`. The parts go, and a shape that was there comes out as a Mesh part. The points stay, but a turret that never had a gun gets the points proposed for this one. */
export function useAsTurretPiece(id: number, piece: TurretShape, ids: readonly number[]): Edit {
  return edit('useAsTurretPiece', id, piece, ids);
}

/** Edit clearTurretFrames(id): drops the firing and reloading frames of turret `id`, which the game never shows on a ship. */
export function clearTurretFrames(id: number): Edit {
  return edit('clearTurretFrames', id);
}

const object = (properties: Readonly<Record<string, S>>, description: string): S => ({ type: 'object', properties, additionalProperties: false, description });
const point = (description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description });
const orNull = (v: S, description: string): S => ({ anyOf: [v, { type: 'null' }], description });
const PIECE: S = { enum: ['base', 'gun'], description: "'base' (it turns) or 'gun' (it turns with the base and tilts)" };
const POINTS: S = object(
  {
    basePivot: point('a place [x, y, z] on the line the base turns about, ft'),
    baseAxis: point('the direction of that line, away from the hull; crew shoot only at what lies on this side'),
    gunPivot: point('a place [x, y, z] on the line the gun tilts about, ft'),
    barrel: object({ muzzle: point('where shots leave [x, y, z], ft'), dir: point('the way they go, as the gun is modeled') }, 'the barrel'),
    gunAxis: orNull(point('the direction of the line the gun tilts about; either way along does'), 'left out, it follows the base axis and the barrel; null works it out again. Needed only where the barrel runs along the base axis'),
    sight: orNull(point("the gunner's camera [x, y, z], ft"), 'null for the muzzle'),
  },
  'where the turret turns and fires, in the ship as the turret is modeled',
);

export const TURRET_DOCS: Readonly<Record<'makeTurret' | 'setTurretPoints' | 'setTurretGunner' | 'takeOutTurretPiece' | 'useAsTurretPiece' | 'clearTurretFrames', EditDoc>> = {
  makeTurret: {
    summary: 'Makes Mesh and Hull parts into one turret: a base that turns and a gun that tilts on it. A turret is no hull, so hull volume goes down when Hull parts are used. Give it a gunner next, or nobody can man it.',
    params: {
      opts: object(
        {
          gun: { type: 'array', items: { type: 'integer', minimum: 0 }, description: 'the parts of the gun, by id; the others are the base' },
          points: POINTS,
          module: { type: 'integer', minimum: 0, description: "the weapon's module by commodity id; the energy turret module by default" },
        },
        'its gun, its points and its module',
      ),
    },
  },
  setTurretPoints: { summary: 'Changes where a turret turns, tilts and fires. Its shape stays as it is.', params: { points: POINTS } },
  setTurretGunner: {
    summary: 'Places the gunner of a turret and their screen, usually in a room inside the hull. The gun turns with the gunner: the way they face when they sit down is the way the gun turns to.',
    params: {
      gunner: object(
        {
          on: point('a place [x, y, z] on a floor: the gunner and the screen go there. Not with at'),
          at: point("the gunner's own place [x, y, z]: a seated one's hips, a standing one's feet; the screen stays"),
          facing: { anyOf: [point('a direction [x, y, z] along the floor'), { const: 'screen' }], description: "a direction to face, or 'screen' to face the screen" },
          posture: { enum: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'], description: 'how they sit or stand; the gun turns with all of them' },
          screen: object(
            { at: point('its middle [x, y, z], ft'), facing: point('the way its picture looks, toward the gunner'), size: { type: 'array', items: { type: 'number', exclusiveMinimum: 0 }, minItems: 2, maxItems: 2, description: 'width and height, ft' } },
            'the gunner screen',
          ),
        },
        'what to change; what is left out stays',
      ),
    },
  },
  takeOutTurretPiece: { summary: 'Takes the base or the gun out of a turret as a Mesh part to model on. The turret keeps its pivots and its muzzle.', params: { piece: PIECE } },
  useAsTurretPiece: { summary: 'Makes Mesh and Hull parts the base or the gun of a turret. A shape that was there comes out as a Mesh part.', params: { piece: PIECE } },
  clearTurretFrames: { summary: 'Drops the firing and reloading frames of a turret. The game never shows them on a ship, and they cost size.', params: {} },
};

// ------------------------------------------------------------------ the questions

/** The ship's side nearest to a direction. */
export type ShipWay = 'forward' | 'aft' | 'port' | 'starboard' | 'up' | 'down';

export interface TurretDefaults {
  /** Which of the parts are the base and which the gun, as given or as guessed. */
  readonly base: readonly number[];
  readonly gun: readonly number[];
  /** Each part with the panel lines that go with it, the base's first. */
  readonly picks: readonly { readonly part: number; readonly lines: readonly number[] }[];
  /** What Drydock proposes. */
  readonly points: TurretPoints;
  /** The ship's hull volume now and after, as Finalize counts it. */
  readonly volumeBefore: number | null;
  readonly volumeAfter: number | null;
  /** Linked copies and parts kept symmetric, which end. */
  readonly unlinked: readonly number[];
}
/** What can be said of a turret's shots. */
export interface TurretFacts {
  readonly part: number;
  /** The module by commodity id, or null when it has none Drydock knows. */
  readonly module: number | null;
  /** At the ship's quality, whole meters; 0 without a module. */
  readonly rangeM: number;
  /** The gunner sees the ship upside down, as under the belly. Aiming still works. */
  readonly viewUpsideDown: boolean;
  /** Why its shots can't be worked out, in words for the user; null when they can. */
  readonly problem: string | null;
}
export interface TurretInfo {
  readonly points: TurretPoints;
  /** The faces of each piece: null when the turret has no such piece, 0 while it is taken out. */
  readonly pieces: { readonly base: number | null; readonly gun: number | null; readonly screen: number | null };
  /** `facing` is null without a screen, as nobody can sit there then. */
  readonly gunner: { readonly at: Vec3; readonly facing: Vec3 | null; readonly facesScreen: boolean; readonly posture: TurretPosture | null };
  readonly screen: { readonly at: Vec3; readonly facing: Vec3; readonly size: readonly [number, number] } | null;
  /** Which way the gun points as drawn; null where `facts.problem` says why not. */
  readonly drawn: { readonly dir: Vec3; readonly way: ShipWay } | null;
  /** Which way it points once somebody sits down and looks ahead, and the turn for turretPose that shows it; null without a screen as well. */
  readonly manned: { readonly turn: number; readonly dir: Vec3; readonly way: ShipWay } | null;
  /** Its firing and reloading frames, and what they add to the ship's size in the game's count. */
  readonly frames: { readonly count: number; readonly bytes: number };
  readonly facts: TurretFacts;
}
export interface TurretPose {
  /** `matrices[i]` turns the turret's drawn faces from `starts[i]` on: its base, its gun and what stands still, in the order they are drawn. */
  readonly starts: readonly number[];
  readonly matrices: readonly Mat4[];
  /** Null where the turret's points don't say. */
  readonly muzzle: { readonly at: Vec3; readonly dir: Vec3 } | null;
}
/** Every way a turret can point, in cells, and what becomes of a shot there. */
export interface TurretSweep {
  readonly part: number;
  readonly stepDeg: number;
  /** The map's size. Cell `tilt * turns + turn` of each list; `sweepPose` gives its middle. */
  readonly turns: number;
  readonly tilts: number;
  /** 0 clear, 1 hits the ship, 2 crew hold fire and a player's shot passes. */
  readonly cells: Uint8Array;
  /** The first part in the way, or -1. */
  readonly parts: Int32Array;
  /** How far the line goes from the muzzle, ft: to that part, or to the farthest range. */
  readonly far: Float32Array;
  /** Shares of all the ways a player can aim; they add to 1. */
  readonly player: { readonly clear: number; readonly hits: number };
  /** Shares of the ways on the mount's side, where crew look for targets; both 0 when the gun never points there. */
  readonly crew: { readonly clear: number; readonly stopped: number };
  /** The parts in the way, by their share of the whole, largest first. */
  readonly blockers: readonly { readonly part: number; readonly share: number }[];
}

/** turretDefaults(design, companion, ids, gun?): what makeTurret would make of parts `ids`. `gun` names those that are the gun ([] for none); left out, Drydock guesses. Throws the refusals makeTurret gives. */
export function turretDefaults(d: Design, c: Companion, ids: readonly number[], gun?: readonly number[]): TurretDefaults {
  return ask('turretDefaults', [d, c, ids, gun]);
}

/** changedTurretPoints(points, change): `points` as setTurretPoints would leave them, the gun axis worked out. For the marks under a drag, before Make as after. */
export function changedTurretPoints(points: TurretPoints, change: TurretPointsChange): TurretPoints {
  return ask('changedTurretPoints', [points, change]);
}

/** turretInfo(design, companion, id): the points of turret `id`, its pieces, its gunner, and which way it points as drawn and once manned. */
export function turretInfo(d: Design, c: Companion, id: number): TurretInfo {
  return ask('turretInfo', [d, c, id]);
}

/** turretPose(design, id, { turn?, tilt? }): where the pieces of turret `id` are when it is turned and tilted so far (radians, 0 as drawn), and its muzzle. It makes no meshes. */
export function turretPose(d: Design, id: number, at: { readonly turn?: number; readonly tilt?: number }): TurretPose {
  return ask('turretPose', [d, id, at]);
}

/**
 * turretSweep(design, id, state?, stepDeg?): where turret `id` can shoot and what of its own ship is in the way, in cells of `stepDeg`
 * degrees (0.5 to 45; 6 when left out). `state` is flight with the doors shut when left out. It can take seconds. Throws
 * `facts.problem` when that is set.
 */
export function turretSweep(d: Design, id: number, state?: DesignState, stepDeg?: number): TurretSweep {
  return ask('turretSweep', [d, id, state, stepDeg]);
}

/** turretSweep as a generator: the map in cells of 6 degrees to show meanwhile, then in cells of 2 as its end. A step can't be interrupted, so a host runs it in a thread of its own and stops it by ending that thread, as it does with fitWalkedSteps. */
export function* turretSweepSteps(d: Design, id: number, state?: DesignState): Generator<TurretSweep, TurretSweep> {
  yield turretSweep(d, id, state, 6);
  return turretSweep(d, id, state, 2);
}

/** sweepPose(sweep, turn, tilt): the pose at the middle of a cell, for turretPose. */
export function sweepPose(sweep: Pick<TurretSweep, 'turns' | 'tilts'>, turn: number, tilt: number): { readonly turn: number; readonly tilt: number } {
  return { turn: ((2 * turn + 1) / sweep.turns - 1) * Math.PI, tilt: ((2 * tilt + 1) / sweep.tilts - 1) * (Math.PI / 2) };
}
