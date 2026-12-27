// SPDX-License-Identifier: MIT
// What Shift+A's shapes build: each kind's options and their defaults, its points, lines and areas centered on the 3D cursor and turned to its axis, the edit that adds it as
// one part, and where a kit piece lands. Every shape is a body (api.shapeBody, api.addBody): the part keeps its net and stays open to change in edit mode, its lines curved
// from the start. How finely a round one is divided is the core's, by how much it bends. A cylinder or a cone with a number of sides is a prism or a pyramid, with straight
// lines. Built about +z and turned by its frame. No DOM here: add-panel.ts draws the rows.
//
// Prior art: Blender's Add › Mesh (Cube, Cylinder, Cone, UV Sphere, Torus), placed at the 3D cursor, with its Adjust
// Last Operation panel for size, sides and alignment.
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../shared/grid-snap';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { formatLength } from '../units';

export type AddKind = 'box' | 'wedge' | 'cylinder' | 'cone' | 'sphere' | 'capsule' | 'torus';

/** Every kind, in the Add menu's order. */
export const ADD_KINDS: readonly AddKind[] = Object.freeze(['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus']);

export interface AddOptions {
  readonly sizeFt: api.Vec3; // box, wedge
  readonly radiusFt: number; // cylinder, cone, sphere, capsule
  readonly heightFt: number; // cylinder, cone, capsule
  readonly ringRadiusFt: number; // torus
  readonly tubeRadiusFt: number; // torus
  /** Of a cylinder, cone, sphere, capsule, or torus: 3 to 64 flat ones, or null for a round one. */
  readonly sides: number | null;
  readonly axis: 'x' | 'y' | 'z'; // not box
  readonly slope: api.WedgeSlope; // wedge
  readonly type: 'Hull' | 'Mesh';
  /** One flat color and no texture, or the default texture. */
  readonly look: 'plain' | 'texture';
}

/** The rows each kind's panel shows, in order. */
export const ADD_ROWS: Readonly<Record<AddKind, readonly (keyof AddOptions)[]>> = Object.freeze({
  box: ['sizeFt', 'type', 'look'],
  wedge: ['sizeFt', 'slope', 'axis', 'type', 'look'],
  cylinder: ['radiusFt', 'heightFt', 'sides', 'axis', 'type', 'look'],
  cone: ['radiusFt', 'heightFt', 'sides', 'axis', 'type', 'look'],
  sphere: ['radiusFt', 'sides', 'axis', 'type', 'look'],
  capsule: ['radiusFt', 'heightFt', 'sides', 'axis', 'type', 'look'],
  torus: ['ringRadiusFt', 'tubeRadiusFt', 'sides', 'axis', 'type', 'look'],
});

const M = FEET_PER_METER;
/** Two halves are alike when each point has its mirror image this near: a thousandth of a millimeter. */
const ALIKE_FT = 3e-6;

/**
 * A kind's options to start with: box and wedge 2 m a side (the wedge rising toward +y); cylinder and cone radius 1 m,
 * 2 m tall, both round; sphere radius 1 m; capsule radius 0.5 m, 2 m tall; torus ring radius 1 m, tube 0.25 m; along Z; the part type `type` (Hull when left out; the page passes the type the next shape
 * is added as, new-part-choice.ts); `look` Plain (the page passes the last one used, the setting newShapeLook).
 */
export function addDefaults(kind: AddKind, type: 'Hull' | 'Mesh' = 'Hull', look: AddOptions['look'] = 'plain'): AddOptions {
  return {
    sizeFt: [2 * M, 2 * M, 2 * M],
    radiusFt: kind === 'capsule' ? 0.5 * M : M,
    heightFt: 2 * M,
    ringRadiusFt: M,
    tubeRadiusFt: 0.25 * M,
    sides: null,
    axis: 'z',
    slope: 'y+',
    type,
    look,
  };
}

/** The turn that takes +z to `axis`: none for z, a quarter turn about y for x, about x for y (right-handed, no mirror). */
function turnTo(axis: 'x' | 'y' | 'z'): api.Mat4 | null {
  if (axis === 'x') return api.rotation([0, 1, 0], 90);
  if (axis === 'y') return api.rotation([1, 0, 0], -90);
  return null;
}

/** The arguments of the kind's shape about +z, centered on the origin. */
function argsOf(kind: AddKind, o: AddOptions): readonly unknown[] {
  const half = (v: number): number => v / 2;
  const box = (): [api.Vec3, api.Vec3] => [
    [-half(o.sizeFt[0]), -half(o.sizeFt[1]), -half(o.sizeFt[2])],
    [half(o.sizeFt[0]), half(o.sizeFt[1]), half(o.sizeFt[2])],
  ];
  // The cylinder, cone and capsule builders put their base at the point given, so it goes half the height down.
  const base: api.Vec3 = [0, 0, -half(o.heightFt)];
  switch (kind) {
    case 'box':
      return box();
    case 'wedge':
      return [...box(), o.slope];
    case 'cylinder':
      return [base, o.radiusFt, o.heightFt, o.sides];
    case 'cone':
      return [base, o.radiusFt, o.heightFt, o.sides];
    case 'sphere':
      return o.sides === null ? [[0, 0, 0], o.radiusFt] : [[0, 0, 0], o.radiusFt, o.sides];
    case 'capsule':
      return o.sides === null ? [base, o.radiusFt, o.heightFt] : [base, o.radiusFt, o.heightFt, o.sides];
    case 'torus':
      return o.sides === null ? [[0, 0, 0], o.ringRadiusFt, o.tubeRadiusFt] : [[0, 0, 0], o.ringRadiusFt, o.tubeRadiusFt, o.sides];
  }
}

/**
 * The shape's points, lines and areas, centered on `at`, its main axis along `axis`. A box keeps its axes. Throws core's SohError for values it refuses (a capsule shorter
 * than its width, say).
 */
export function shapeNet(kind: AddKind, o: AddOptions, at: api.Vec3): api.BodyShape {
  const net = api.shapeBody(kind, argsOf(kind, o));
  const turn = kind === 'box' ? null : turnTo(o.axis);
  const move = api.translation(at);
  return { ...net, frame: api.multiply(turn ? api.multiply(move, turn) : move, net.frame) };
}

/** Whether a shape stands across the ship's middle and is the same on both sides of it. */
export function acrossMiddle(shape: api.BodyShape): boolean {
  const at = shape.points.map((p) => api.applyPoint(shape.frame, p.at));
  const near = (p: api.Vec3, q: api.Vec3): boolean => Math.abs(p[0] + q[0]) <= ALIKE_FT && Math.abs(p[1] - q[1]) <= ALIKE_FT && Math.abs(p[2] - q[2]) <= ALIKE_FT;
  return at.some((p) => p[0] > ALIKE_FT) && at.every((p) => at.some((q) => near(p, q)));
}

/** A length as the panel's rows show it, with its unit: 2 decimals in meters, 3 in feet ("1.00 m", "3.281 ft"). */
export function panelLength(ft: number, u: Units): string {
  return formatLength(ft, u, u === 'm' ? 2 : 3);
}

const LENGTH_LABELS: Partial<Record<keyof AddOptions, string>> = {
  sizeFt: TEXT.add.size,
  radiusFt: TEXT.add.radius,
  heightFt: TEXT.add.height,
  ringRadiusFt: TEXT.add.ringRadius,
  tubeRadiusFt: TEXT.add.tubeRadius,
};

/**
 * The panel's own check of the lengths core would refuse, so the refusal names them in the window's unit: what to say
 * under row `key` (the row just changed) in a unit, or null when the lengths build. A length of 0 or less, a capsule
 * shorter than twice its radius, a torus tube as wide as its ring. Core still checks everything (its words are the
 * fallback for the rest); these only come first because core's words give lengths in feet.
 */
export function lengthRefusal(kind: AddKind, o: AddOptions, key: string): ((u: Units) => string) | null {
  const label = LENGTH_LABELS[key as keyof AddOptions];
  if (label !== undefined && ADD_ROWS[kind].includes(key as keyof AddOptions)) {
    const v = o[key as keyof AddOptions];
    const values = Array.isArray(v) ? (v as readonly number[]) : [v as number];
    if (!values.every((x) => typeof x === 'number' && Number.isFinite(x) && x > 0)) return () => TEXT.add.moreThanZero(label);
  }
  if (kind === 'capsule' && !(o.heightFt >= 2 * o.radiusFt)) {
    return key === 'radiusFt'
      ? (u) => TEXT.add.atMostHalfHeight(panelLength(o.heightFt / 2, u))
      : (u) => TEXT.add.atLeastTwiceRadius(panelLength(2 * o.radiusFt, u));
  }
  if (kind === 'torus' && !(o.tubeRadiusFt < o.ringRadiusFt)) {
    return key === 'ringRadiusFt'
      ? (u) => TEXT.add.moreThanTube(panelLength(o.tubeRadiusFt, u))
      : (u) => TEXT.add.lessThanRing(panelLength(o.ringRadiusFt, u));
  }
  return null;
}

/**
 * The edit that adds the shape as one part of type `o.type`, in one flat color when it is Plain, which is always said: the core's own choice for a Hull part is plain. One across the ship's middle that is the same on both sides begins with live
 * symmetry on, so that what is done to one half happens on the other.
 */
export function addEdit(kind: AddKind, o: AddOptions, at: api.Vec3): api.Edit {
  const shape = shapeNet(kind, o, at);
  return api.addBody(shape, { type: o.type, flatColor: o.look === 'plain', ...(acrossMiddle(shape) ? { alike: true } : {}) });
}

/** A kit piece placed with its box's bottom center on `at`, in `group`. */
export function kitPlacement(piece: api.KitPiece, group: string, at: api.Vec3): api.KitPlacement {
  const { min, max } = piece.bounds;
  const bottom: api.Vec3 = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, min[2]];
  return { piece: piece.name, matrix: api.translation([at[0] - bottom[0], at[1] - bottom[1], at[2] - bottom[2]]), group };
}
