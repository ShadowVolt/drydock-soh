// SPDX-License-Identifier: MIT
// Bodies: Hull and Mesh parts that keep the points, lines and areas they were shaped with (rust/src/build/body, companion/body.rs). First the edits, each a builder
// that makes `{ op, args }` and changes nothing, then the questions, which Rust answers (rust/src/api/bodies.rs). Rust alone has them.
//
// The edit tools keep their names: moveElements, loopCut, pushPull and the others work on the net of a part that has one.
import { ask } from './core';
import { edit } from './plain';
import type { Companion, Design, Edit, EditDoc, EditOp, MeshElements, ParamSchema as S, Vec3 } from './types/api';
import type { BodyShape } from './types/companion/drawings';

// ------------------------------------------------------------------ the edits

export interface NewBodyOptions {
  /** 'Hull' when left out. */
  readonly type?: 'Hull' | 'Mesh';
  readonly group?: string;
  /** A linked mirrored copy across the ship's middle, which follows every change. */
  readonly bothSides?: boolean;
  /** One flat color and no texture, as addPartOfType has it; a Hull has it when left out, and is on the hull material with false. */
  readonly flatColor?: boolean;
  /** Both halves alike from the start: live symmetry about the ship's middle. Not with bothSides. */
  readonly alike?: boolean;
}
/** Edit addBody(shape, opts?): a new Hull or Mesh part from a net, which it keeps. shapeBody gives the net of a shape. */
export function addBody(shape: BodyShape, opts?: NewBodyOptions): Edit {
  return edit('addBody', shape, opts);
}

/** Edit setPoints(part, points, to): whether lines end at the points named, or run on through them. On a part without a net this and the next two make one from its faces first. */
export function setPoints(part: number, points: MeshElements, to: { readonly corner: boolean }): Edit {
  return edit('setPoints', part, points, to);
}

/** What to make of lines. What is left out stays as it is. */
export interface LineWay {
  /** Straight, or curved by the rules. */
  readonly straight?: boolean;
  /** Hard, or soft. */
  readonly hard?: boolean;
  /** Of one line, named by its ends: the ways [x, y, z] from its ends to their handles, the first for the end named first; null for those it finds by itself. */
  readonly handles?: readonly [Vec3, Vec3] | null;
  /** How many steps it is divided into; null for as many as its bend asks for. */
  readonly steps?: number | null;
}
/** Edit setLines(part, lines, to): straight, curved, soft, hard, handles and steps. Points name the lines between them, areas those round them. */
export function setLines(part: number, lines: MeshElements, to: LineWay): Edit {
  return edit('setLines', part, lines, to);
}

/** What to make of areas: one of the three shapes, or their two triangles parted the other way. `across`: the direction in which a one-way area is straight.
 * `round`, 0 to 1: how far the points inside the areas move to the roundest shape that their rim allows. The rim, points on hard lines and the end's length stay. */
export type AreaWay = { readonly shape: 'flat' } | { readonly shape: 'smooth'; readonly round?: number } | { readonly shape: 'oneWay'; readonly across: Vec3 } | { readonly turned: boolean };
/** Edit setAreas(part, areas, to): flat, one way, smooth, or its diagonal turned. */
export function setAreas(part: number, areas: MeshElements, to: AreaWay): Edit {
  return edit('setAreas', part, areas, to);
}

/** Edit setBody(part, to): New Lines Are Straight, or with `fromFaces` a net made again from the part's faces as they are, for one that was changed elsewhere (formState). */
export function setBody(part: number, to: { readonly plainLines: boolean } | { readonly fromFaces: true }): Edit {
  return edit('setBody', part, to);
}

/** Edit setCutter(part, step, shape): changes a body that a part was cut with and cuts again; null takes the cut out. `shape` is in the ship, as cutShape gives it. */
export function setCutter(part: number, step: number, shape: BodyShape | null): Edit {
  return edit('setCutter', part, step, shape);
}

const object = (properties: Readonly<Record<string, S>>, description: string, optional: readonly string[] = []): S => ({
  type: 'object', properties, required: Object.keys(properties).filter((k) => !optional.includes(k)), additionalProperties: false, description,
});
const numbers = (n: number, description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: n, maxItems: n, description });
const list = (items: S, description: string): S => ({ type: 'array', items, description });
const flag = (description: string): S => ({ type: 'boolean', description });
const id = (description: string): S => ({ type: 'integer', minimum: 1, description });

/** A net as a caller gives it. */
const SHAPE: S = object(
  {
    frame: numbers(16, 'from its own frame to the ship: 16 numbers, a 4x4 matrix row by row'),
    points: list(object({ id: id('its own; points, lines and areas count together'), at: numbers(3, '[x, y, z]'), corner: flag('no line runs on through it') }, 'a point', ['corner']), 'its points'),
    lines: list(
      object(
        {
          id: id('its own'), ends: list({ type: 'integer', minimum: 1 }, 'the ids of its two points'), straight: flag('else curved'), hard: flag('else soft'),
          handles: list(numbers(3, '[x, y, z]'), 'the ways from its ends to their handles; left out for those it finds by itself'), held: flag('the handles are a tool\'s, and go when the line is pulled'), steps: id('how many steps it is divided into; left out for as many as its bend asks for'),
        },
        'a line', ['straight', 'hard', 'handles', 'held', 'steps'],
      ),
      'its lines, one for each two neighbors in a ring',
    ),
    areas: list(
      object({ id: id('its own'), ring: list({ type: 'integer', minimum: 1 }, 'the ids of its points, counterclockwise from outside'), inner: list(numbers(3, '[x, y, z]'), "how far its patch's four inner points are from where the rules put them"), turned: flag('its two triangles part the other way') }, 'an area', ['inner', 'turned']),
      'its areas',
    ),
    plainLines: flag('new lines are straight'),
    next: id('the next id to give'),
  },
  'the net',
);
/** Points, edges or faces of a part, or areas of a body by their ids. */
const ELEMENTS = (what: string): S => ({
  anyOf: [
    object({ points: list(numbers(3, '[x, y, z]'), 'places of points') }, 'points'),
    object({ edges: list(object({ a: numbers(3, 'one end'), b: numbers(3, 'the other') }, 'a line by its ends'), 'lines') }, 'lines'),
    object({ faces: list({ type: 'integer', minimum: 0 }, 'numbers of faces') }, 'the areas that these faces of the part lie on'),
    object({ areas: list({ type: 'integer', minimum: 1 }, 'ids of areas') }, 'areas by their ids'),
  ],
  description: what,
});

export type BodyOp = Extract<EditOp, 'addBody' | 'setPoints' | 'setLines' | 'setAreas' | 'setBody' | 'setCutter'>;
/** A ready-made shape by name, centered on the ship's origin unless `frame` moves it. */
const READY: S = object(
  {
    primitive: object(
      {
        kind: { enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus'] },
        sizeFt: numbers(3, 'box, wedge: [x, y, z] in feet'),
        radiusFt: { type: 'number', description: 'cylinder, cone, sphere, capsule' },
        heightFt: { type: 'number', description: 'cylinder, cone, capsule' },
        ringRadiusFt: { type: 'number', description: 'torus' },
        tubeRadiusFt: { type: 'number', description: 'torus' },
        sides: { type: 'integer', minimum: 3, maximum: 64, description: 'round when left out' },
        axis: { enum: ['x', 'y', 'z'], description: "which way it stands, 'z' by default" },
        slope: { enum: ['x+', 'x-', 'y+', 'y-'], description: 'wedge: the side its slope faces' },
      },
      'what it is', ['sizeFt', 'radiusFt', 'heightFt', 'ringRadiusFt', 'tubeRadiusFt', 'sides', 'axis', 'slope'],
    ),
    frame: numbers(16, "where it goes: a 4x4 matrix row by row; its center is the 4th, 8th and 12th"),
  },
  'a ready-made shape', ['frame'],
);

export const BODY_DOCS: Readonly<Record<BodyOp, EditDoc>> = {
  addBody: {
    summary: "Makes a box, wedge, cylinder, cone, sphere, capsule or torus, as shape { primitive: { kind: 'box', sizeFt: [20, 40, 10] }, frame? }, or a part from points, lines and areas.",
    params: {
      shape: { anyOf: [READY, SHAPE], description: "a ready-made shape, or a net" },
      opts: object({ type: { enum: ['Hull', 'Mesh'], description: "the new part's type; 'Hull' by default" }, group: { type: 'string', description: "the new part's group" }, bothSides: flag('a linked mirrored copy on the other side of the ship'), flatColor: flag('one flat color and no texture'), alike: flag("both halves stay alike about the ship's middle") }, 'options', ['type', 'group', 'bothSides', 'flatColor', 'alike']),
    },
  },
  setPoints: {
    summary: 'Sets whether the lines of a part run on through points or end there.',
    params: { points: ELEMENTS('the points'), to: object({ corner: flag('true: lines end there; false: they run on') }, 'what to make of them') },
  },
  setLines: {
    summary: 'Makes lines of a part straight or curved, and hard or soft.',
    params: {
      lines: ELEMENTS('the lines: points name those between them, areas those round them'),
      to: object(
        {
          straight: flag('true: straight; false: curved through its points'), hard: flag('true: a sharp edge; false: the areas beside it run into each other'),
          handles: { anyOf: [list(numbers(3, '[x, y, z]'), 'two ways, one from each end'), { type: 'null' }], description: 'for one line: how it bends; null for the way it finds by itself' },
          steps: { anyOf: [{ type: 'integer', minimum: 1, maximum: 64 }, { type: 'null' }], description: 'how finely it is divided; null for as finely as it bends' },
        },
        'what to make of them', ['straight', 'hard', 'handles', 'steps'],
      ),
    },
  },
  setAreas: {
    summary: 'Makes areas of a part flat, bent one way, or smooth both ways.',
    params: {
      areas: ELEMENTS('the areas'),
      to: object(
        { shape: { enum: ['flat', 'oneWay', 'smooth'], description: 'what they are to be' }, across: numbers(3, "for 'oneWay': the direction in which they are straight"), round: { type: 'number', minimum: 0, maximum: 1, description: "for 'smooth': how far the points inside the areas move to the roundest shape over their rim, 1 for all the way; the rim and the end's length stay" }, turned: flag('in place of shape: part an area of two triangles the other way') },
        'what to make of them', ['shape', 'across', 'round', 'turned'],
      ),
    },
  },
  setBody: {
    summary: 'Sets whether new lines of a part are straight, or takes its faces as they are for its lines.',
    params: { to: object({ plainLines: flag('new lines are straight'), fromFaces: flag('true: its points, lines and areas are made again from its faces') }, 'one of the two', ['plainLines', 'fromFaces']) },
  },
  setCutter: {
    summary: 'Changes the body that a part was cut with, and cuts again.',
    params: { shape: { anyOf: [SHAPE, { type: 'null' }], description: 'the cutter as it is to be, in the ship; null takes the cut out' } },
  },
};

// ------------------------------------------------------------------ the questions

/** The kinds of shape that Add makes as nets. */
export type BodyKind = 'box' | 'wedge' | 'cylinder' | 'cone' | 'sphere' | 'capsule' | 'torus';
/**
 * What each kind takes, in the order of the shape of that name in shapeFaces. `sides`, 3 to 64, makes a cylinder a prism and a cone a pyramid: as many points a ring,
 * straight lines, and hard edges where two sides meet at more than 40 degrees. Left out or null they are round, as the last three always are.
 */
export interface BodyArgs {
  readonly box: readonly [min: Vec3, max: Vec3];
  readonly wedge: readonly [min: Vec3, max: Vec3, slope: 'x+' | 'x-' | 'y+' | 'y-'];
  readonly cylinder: readonly [center: Vec3, radius: number, height: number, sides?: number | null];
  readonly cone: readonly [center: Vec3, radius: number, height: number, sides?: number | null];
  readonly sphere: readonly [center: Vec3, radius: number, sides?: number | null];
  readonly capsule: readonly [bottom: Vec3, radius: number, height: number, sides?: number | null];
  readonly torus: readonly [center: Vec3, ringRadius: number, tubeRadius: number, sides?: number | null];
}
/** shapeBody(kind, args): the net of a shape. BodyArgs says what each kind takes; it is refused in words when that isn't what it gets. */
export function shapeBody(kind: BodyKind, args: readonly unknown[]): BodyShape {
  return ask('shapeBody', [kind, args]);
}

/** A body as the page draws it and picks on it, in the ship. An index is a place in one of its lists, never an id. */
export interface BodyView {
  /** Three corners a triangle, three numbers a corner, wound as a part's faces are. */
  readonly positions: Float32Array;
  readonly normals: Float32Array;
  /** For each triangle, the index of its area. */
  readonly area: Uint32Array;
  readonly pointIds: Uint32Array;
  /** Three numbers a point. */
  readonly points: Float64Array;
  readonly lineIds: Uint32Array;
  /** Two a line: the indices of its points. */
  readonly ends: Uint32Array;
  /** For each line 1 where it is hard, on an open rim too, 0 where it is soft. */
  readonly hard: Uint8Array;
  /** The lines as they are drawn, one after another: three numbers a place, from the first end to the second. */
  readonly curves: Float64Array;
  /** Where each line begins in `curves`, in places, and the end of the last: one more than there are lines. */
  readonly curveFrom: Uint32Array;
  readonly areaIds: Uint32Array;
  /** The areas' rings one after another: the indices of their points, counterclockwise from outside. */
  readonly rings: Uint32Array;
  /** Where each area begins in `rings`, and the end of the last. */
  readonly ringFrom: Uint32Array;
}
/** bodyView(shape): what a net looks like, a cutter's too, before anything is cut from it. */
export function bodyView(shape: BodyShape): BodyView {
  return ask('bodyView', [shape]);
}

/**
 * bodyAfter(shape, edit): a net after an edit of points, lines or areas, by the very code that the edit runs on the part. It takes the wrappers of handEdits round the edit
 * too, and does both halves then. Faces of the part mean nothing to a net alone: name areas by their ids ({ areas }).
 */
export function bodyAfter(shape: BodyShape, edit: Edit): BodyShape {
  return ask('bodyAfter', [shape, edit]);
}

/**
 * bodyLoop(shape, line, what): through the line with this id, the lines that run on into each other ('lines'), or the areas that a ring across its middle crosses
 * ('areas'), by their ids.
 */
export function bodyLoop(shape: BodyShape, line: number, what: 'lines' | 'areas'): readonly number[] {
  return ask('bodyLoop', [shape, line, what]);
}

/** What holds for a pick; 'mixed' where it holds for some of it. A field that the pick has nothing for is left out. */
export interface BodyReading {
  readonly corner?: boolean | 'mixed';
  readonly straight?: boolean | 'mixed';
  readonly hard?: boolean | 'mixed';
  /** The steps that were typed, where all picked lines have the same. */
  readonly steps?: number;
  /** Of one line: the ways from its ends to its handles, the first for the end named first, whether they were set or it found them. */
  readonly handles?: readonly [Vec3, Vec3];
  readonly shape?: 'flat' | 'oneWay' | 'smooth' | 'mixed';
  /** Whether an area among them is two triangles that can part the other way. */
  readonly turns: boolean;
  /** Whether they do so already, there when `turns` is. Before anybody turned it an area parts along its shorter diagonal. */
  readonly turned?: boolean | 'mixed';
  readonly plainLines: boolean;
  /** What the whole body costs, before anything is cut from it. */
  readonly triangles: number;
}
/** bodyReading(design, companion, part, elements, step?): what a pick is, for a part with a net and without one. `step`: of the body it was cut with there. */
export function bodyReading(d: Design, c: Companion, part: number, elements: MeshElements, step: number | null = null): BodyReading {
  return ask('bodyReading', [d, c, part, elements, step]);
}

/** For each stored face of a part, what it lies on: an area of the part's own net, or an area of a body it was cut with. 0 where there is none. */
export interface BodyFaces {
  readonly area: Uint32Array;
  /** The step whose cutter it lies on. */
  readonly cut: Uint32Array;
  readonly cutArea: Uint32Array;
}
/** bodyFaces(design, companion, part): null for a part without a net. */
export function bodyFaces(d: Design, c: Companion, part: number): BodyFaces | null {
  return ask('bodyFaces', [d, c, part]);
}

/** A cut, a slice or plates that a body keeps. */
export interface CutRow {
  /** Its id, for cutShape and setCutter. */
  readonly step: number;
  readonly op: 'cutPart' | 'slicePart' | 'addPlates';
  /** A cut's or a slice's. */
  readonly mode?: string;
  /** Whether what it was made with can be opened and changed. */
  readonly open: boolean;
  /** Whether it fits the body or form as it is now. One that doesn't isn't made, stays in the list, and is made again as soon as it does. */
  readonly fits: boolean;
}
/** cutsOf(design, companion, part): what was done to a body or a form and is done again after each change, in order, one that doesn't fit now among them. */
export function cutsOf(d: Design, c: Companion, part: number): readonly CutRow[] {
  return ask('cutsOf', [d, c, part]);
}

/** cutShape(companion, part, step): the body that a part was cut with, in the ship; null for a step that keeps none. A form's is read from the faces it keeps. */
export function cutShape(c: Companion, part: number, step: number): BodyShape | null {
  return ask('cutShape', [c, part, step]);
}
