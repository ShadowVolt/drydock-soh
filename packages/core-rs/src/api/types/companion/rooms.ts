// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Mat4 } from '../model/mat4';
import type { BodyDrawing } from './drawings';
import type { Vec2 } from './sketches';

export type Extra = Readonly<Record<string, unknown>>;

/** The companion's `rooms` entry. */
export interface RoomsEntry {
    readonly v: 1;
    readonly rooms: Readonly<Record<string, RoomRecord>>;
    readonly links: Readonly<Record<string, RoomLink>>;
    /** The number the next key takes (room-<next>, link-<next>, ...): above every key the entry has held. */
    readonly next: number;
    /** Who the ship is for; none: the game's default human. */
    readonly players?: Players;
    /** What this version doesn't know, as read. */
    readonly extra?: Extra;
}

/** Eye heights of the players a ship is for, in feet over the floor, as the game's character screen gives them. */
export interface Players {
    readonly eyeFt: number;
    /** Of the largest, where some are larger. */
    readonly largestEyeFt?: number;
}

export interface RoomRecord {
    /** Unique in the ship, ignoring case; not the game's group. */
    readonly name: string;
    /** Room to ship, a proper turn and a move. */
    readonly frame: Mat4;
    /** What the walls enclose, and where people can be: 'seen' when the same; null for a look-only room. */
    readonly seen: Space;
    readonly walked: Space | 'seen' | null;
    readonly surfaces: Readonly<Record<'floor' | 'walls' | 'ceiling', 'plain' | 'none'>>;
    /** The first area covers what the others don't. */
    readonly light: readonly LightArea[];
    readonly gravity: readonly GravityArea[];
    /** Crew use this; access is the game's byte (HOLD_ACCESS); sight is Blocks sight. */
    readonly crew: boolean;
    readonly access: number;
    readonly sight: boolean;
    readonly corridor: boolean;
    /** The rooms cut out of this one. */
    readonly inside: readonly string[];
    /** Corrections to what moves with it. Where a station's set matters, build/station-sets.ts stationSets decides which parts go together; belongs never makes a second rule for that. */
    readonly belongs: {
        readonly add: readonly number[];
        readonly remove: readonly number[];
    };
    readonly openEdges: readonly string[];
    readonly note?: {
        readonly text: string;
        readonly pictures: readonly string[];
    };
    /** A station, seat or screen, the part it takes its place from, and its place in the room's frame. */
    readonly uses: readonly {
        readonly part: number;
        readonly to: number;
        readonly at: Mat4;
    }[];
    readonly parts: readonly OwnedPart[];
    /** A crawlspace: the defaults' heights, no headroom warning. A record without it reads as false. */
    readonly crawl: boolean;
    /** Keys beside the record's own. A platform has `platform` (PlatformMark), and a room whose edges were held by hand `heldEdges`, their keys. */
    readonly extra?: Extra;
}
/** How high a platform's gravity goes: so high that the ship's largest player can jump out of it, up to the top of its room, or this many feet. */
export type GravityHeight = 'jump-out' | 'full' | number;
/** What makes a room a platform, in its record's `extra.platform`. `whole`: it goes from wall to wall of its room. */
export interface PlatformMark {
    readonly gravity: GravityHeight;
    readonly whole?: true;
}

export type Space = {
    readonly kind: 'pieces';
    readonly pieces: readonly Piece[];
}
/** A corridor's path. */
 | {
    readonly kind: 'run';
    readonly run: Run;
}
/** A model as it is. */
 | {
    readonly kind: 'parts';
    readonly ids: readonly number[];
}
/** The hull's own inside; it can't move. `at` is a place inside it, in the room's frame. */
 | {
    readonly kind: 'hull';
    readonly ids: readonly number[];
    readonly at: Vec3;
} | {
    readonly kind: 'fit';
    readonly of: readonly number[];
    readonly options: FitOptions;
    readonly pieces: readonly Piece[];
}
/** All of the inside of closed hull parts, `insetFt` in from them: where people can be in a room made from a hull part, whose seen space is the hull's own inside. Worked out from the parts as they are without Drydock's holes. */
 | {
    readonly kind: 'filled';
    readonly of: readonly number[];
    readonly insetFt: number;
}
/** Points, lines and areas that stay open to change (roomToBody). Its frame leads to the room's, and its areas face into the room. */
 | {
    readonly kind: 'body';
    readonly body: BodyDrawing;
};

export interface Piece {
    /** p1, p2: never reused in a room. */
    readonly id: string;
    readonly outline: readonly Corner[];
    readonly floor: Slope;
    readonly ceiling: Slope | Dome;
}

/** A corner, and the bulge (tan(angle/4)) of the arc to the next corner, over 0 turning left. */
export interface Corner {
    readonly at: Vec2;
    readonly bulge?: number;
}

/** z + x·X + y·Y. */
export interface Slope {
    readonly z: number;
    readonly x: number;
    readonly y: number;
}

export interface Dome {
    readonly z: number;
    readonly rise: number;
}

export interface Run {
    readonly start: Vec3;
    readonly legs: readonly Leg[];
    readonly closed: boolean;
    readonly width: number;
    readonly height: number;
    readonly down?: GravityDown;
    /** Its cross-sections, where it isn't a box. */
    readonly shape?: RunShape;
}

/** A hallway's cross-sections: the ids of the corners that all of them share, in order, and where each has them. A half is mirrored across the middle. smooth: a curve through all sections, else straight from one to the next. */
export interface RunShape {
    readonly corners: readonly string[];
    readonly half: boolean;
    readonly smooth: boolean;
    /** One or more, in order. Before the first and after the last the shape stays as it is there. */
    readonly sections: readonly RunSection[];
}

/** at: its share of the way along, 0 to 1. places: each corner's way to the right of the middle, looking along the hallway, in its widths, and over the floor, in its heights. radii: in heights, 0 for a sharp corner. */
export interface RunSection {
    readonly id: string;
    readonly at: number;
    readonly places: readonly Vec2[];
    readonly radii: readonly number[];
}

/** Ends at different z: it slopes. jog: added by a sideways stretch. facing: a straight leg that leans; the way its ends face in plan, of length 1, so that it meets a door or the next leg flush. roll: radians the section turns about the centre line by this leg's end, on a frame that doesn't twist by itself. */
export interface Leg {
    readonly id: string;
    readonly to: Vec3;
    readonly bulge?: number;
    readonly jog?: true;
    readonly facing?: readonly [number, number];
    readonly roll?: number;
}

/** pieces null: every piece; [] for a light carrier (a group with no floor, carried by a sealed walked space). */
export interface LightArea {
    readonly group: string;
    readonly light: 'Bright' | 'Dim' | 'Dark';
    readonly sunlit: boolean;
    readonly pieces: readonly string[] | null;
    /** A Dim-room fix (applyDimFixes, removeDimFix): setRoom leaves it as it is, whether its list names it or not. */
    readonly fix?: LightFix;
}

/** What a Dim-room fix is about: `of` is the window or the stations, `boxes` its walked space in the room's frame, `regrouped` the parts that joined its group with the group each had, `glass` the part that took the window's inner faces. */
export interface LightFix {
    readonly kind: 'window' | 'seat';
    readonly of: readonly number[];
    readonly boxes: readonly { readonly at: readonly number[]; readonly size: readonly [number, number, number] }[];
    readonly regrouped: readonly { readonly part: number; readonly group: string | null }[];
    readonly glass?: { readonly part: number; readonly faces: readonly number[] };
}

/** turnDeg: the turn per patch; left out, 15°. A value read from a file is kept and used. */
export interface GravityArea {
    readonly mode: 'on' | 'none';
    readonly down: GravityDown;
    readonly middle: 'nobody' | 'weightless';
    readonly pieces: readonly string[] | null;
    readonly turnDeg?: number;
}

export type GravityDown = {
    readonly kind: 'flat';
    readonly dir: Vec3;
} | {
    readonly kind: 'point';
    readonly at: Vec3;
    readonly to: 'in' | 'out';
} | {
    readonly kind: 'line';
    readonly at: Vec3;
    readonly along: Vec3;
    readonly to: 'in' | 'out';
}
/** Square to the floor under each place: a twisting run, a loop that turns over. */
 | {
    readonly kind: 'floor';
}
/** Toward (in) or away from (out) the nearest point of a flat path in the frame's xy plane: a closed circle of arcs for a torus, an open path for a spine. */
 | {
    readonly kind: 'curve';
    readonly frame: Mat4;
    readonly path: readonly Corner[];
    readonly closed: boolean;
    readonly to: 'in' | 'out';
};

export interface FitOptions {
    readonly headroomFt: number;
    readonly maxSlopeDeg: number;
    readonly insetFt: number;
    readonly floorFt: number;
    readonly sideFt: number;
    readonly maxFaces: number;
}

export interface RoomLink {
    readonly kind: 'door' | 'opening' | 'window' | 'lift' | 'ladder' | 'stairs' | 'slope' | 'entrance';
    /** A lift has an end for each stop. */
    readonly ends: readonly LinkEnd[];
    readonly outline: readonly Corner[];
    /** The door, window or lift itself. */
    readonly part: number | null;
    readonly planned: boolean;
    readonly gap: Gap | null;
    /** Crew use it. On a lift, the per-lift crew switch: true means crew ride it. Lifts Drydock makes start false. */
    readonly crew: boolean;
    readonly parts: readonly OwnedPart[];
    /** `outer` among it: the outline at the hull of a joint to the outside, where it isn't the same as at the room. */
    readonly extra?: Extra;
}

/** at: in the room's frame, or the ship's for outside. */
export type LinkEnd = {
    readonly room: string;
    readonly at: Mat4;
    readonly on?: {
        readonly piece?: string;
        readonly edge?: number;
        readonly leg?: string;
        readonly t?: number;
    };
} | {
    readonly outside: true;
    readonly at: Mat4;
};

export interface Gap {
    readonly why: GapReason;
    readonly at: Vec3;
}

export type GapReason = 'far-end-gone' | 'not-a-corridor' | 'edited' | 'no-wall' | 'height' | 'too-short' | 'turns-back' | 'too-narrow' | 'through-room' | 'through-hull';

export type OwnedJob = 'walked' | 'surfaces' | 'light' | 'edge' | 'sight' | 'solid' | 'doorway' | 'path' | 'lining' | 'steps' | 'use' | 'aboard';

/** A part Drydock made (or found) for a room or link. part null: the user deleted it. key: which one, such as p1.3. */
export interface OwnedPart {
    readonly part: number | null;
    readonly job: OwnedJob;
    readonly key: string;
    readonly whose: 'drydock' | 'user';
    readonly written: Written | null;
    readonly settings: string;
    readonly surfaces?: readonly SurfaceMark[];
}

/** One surface of a Room part: floor p1, ceiling p1, wall p1.3. looks hashes its faces' attributes and texture scale. */
export interface SurfaceMark {
    readonly key: string;
    readonly whose: 'drydock' | 'user';
    readonly written: Written;
    readonly looks: string;
}

/** Flat areas, each a list of loops, each loop x, y, z in thousandths of a foot, in the owner's frame. */
export type Written = readonly (readonly (readonly number[])[])[];

export interface Box {
    readonly min: Vec3;
    readonly max: Vec3;
}

/** The records readRooms kept aside because they had the wrong shape, as read, by key. */
export interface RoomsUnused {
    readonly rooms?: Readonly<Record<string, unknown>>;
    readonly links?: Readonly<Record<string, unknown>>;
}
