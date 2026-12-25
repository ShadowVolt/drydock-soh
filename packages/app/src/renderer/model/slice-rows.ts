// SPDX-License-Identifier: MIT
// Slice's plane in the panel: set straight at a click (Across, Along, Level), its place along its arrow and its two angles typed, and which side goes. The same as its
// handles in the view do (view/plane-gizmo.ts), on the same numbers (view/plane-angles.ts). The panel draws the controls (tool-panel.ts); what they show and do is here.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { isStraight, normalOf, PLANE_WAYS, setStraight, turnOf, type PlaneWay } from '../view/plane-angles';
import type { Plane, SliceSide } from './hull-tools';
import type { FormNode } from './tool-form';

type NumberNode = Extract<FormNode, { kind: 'number' }>;
type V = api.Vec3;

const T = TEXT.toolPanel.handles;
/** The fields that say where the plane is. They are no rows of the edit's: each reads the plane and sets it. */
export const PLANE_FIELDS = ['plane.place', 'plane.tilt', 'plane.turn'] as const;
export type PlaneField = (typeof PLANE_FIELDS)[number];
export const isPlaneField = (key: string): key is PlaneField => (PLANE_FIELDS as readonly string[]).includes(key);

export const SIDES: readonly SliceSide[] = ['this', 'other', 'neither'];
/** The buttons that set the plane straight, as [name, tooltip]. */
export const WAY_BUTTONS: readonly (readonly [string, string])[] = [[T.across, T.acrossTip], [T.along, T.alongTip], [T.level, T.levelTip]];
export const SIDE_BUTTONS: readonly (readonly [string, string])[] = SIDES.map((s) => [T.sides[s], T.sidesTip[s]]);

/** The field `key` as the panel draws a number: a length, or an angle to half a turn either way. A level plane tilts both ways, where an upright one tilts and turns. */
export function planeNode(key: PlaneField, way: PlaneWay): NumberNode {
  const base = { kind: 'number' as const, path: key.split('.'), integer: false, required: true };
  if (key === 'plane.place') return { ...base, label: T.place, tip: T.placeTip, unit: 'length' };
  const level = way === 'level';
  return { ...base, label: key === 'plane.tilt' ? (level ? T.foreTilt : T.tilt) : level ? T.sideTilt : T.turn, tip: T.angleTip, unit: 'angle', min: -180, max: 180 };
}

const dot = (a: V, b: V): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const round = (x: number): number => Math.round(x * 1e9) / 1e9 + 0;

/** What field `key` shows of plane `p`: feet from `from` along its arrow, or degrees from `way`. */
export function planeValue(key: PlaneField, p: Plane, way: PlaneWay, from: V): number {
  if (key === 'plane.place') return round(dot([p.point[0] - from[0], p.point[1] - from[1], p.point[2] - from[2]], p.normal));
  const t = turnOf(p.normal, way);
  return key === 'plane.tilt' ? t.tilt : t.turn;
}

/** Plane `p` with field `key` set to `value`. */
export function planeWith(key: PlaneField, value: number, p: Plane, way: PlaneWay, from: V): Plane {
  if (key === 'plane.place') {
    const by = value - planeValue(key, p, way, from);
    return { point: [round(p.point[0] + p.normal[0] * by), round(p.point[1] + p.normal[1] * by), round(p.point[2] + p.normal[2] * by)], normal: p.normal };
  }
  return { point: p.point, normal: normalOf({ ...turnOf(p.normal, way), [key === 'plane.tilt' ? 'tilt' : 'turn']: value }) };
}

/** Plane `p` set straight by the button at `i`, through the place it has. */
export const planeStraight = (p: Plane, i: number): Plane => ({ point: p.point, normal: setStraight(p.normal, PLANE_WAYS[i]!) });

/**
 * Plane `p`, where it lies on the very plane that live symmetry `sym` mirrors a part about: moved halfway out into the half that is kept, `box` being the part's. There it
 * takes something off both halves; on the mirror's own plane it would take one half whole, which is refused. Any other plane stays.
 */
export function asideOf(p: Plane, sym: api.LiveSymmetry, box: { readonly min: readonly number[]; readonly max: readonly number[] }): Plane {
  const i = sym.axis === 'x' ? 0 : sym.axis === 'y' ? 1 : 2;
  if (Math.abs(p.normal[i]!) < 1 - 1e-9 || Math.abs(p.point[i]! - sym.at) > 1e-6) return p;
  const end = (sym.keep === 'negative' ? box.min : box.max)[i] ?? sym.at;
  const point = p.point.map((x, k) => (k === i ? round((sym.at + end) / 2) : x)) as unknown as V;
  return { point, normal: p.normal };
}

/** Which of those buttons is lit: the one that the plane stands as now, or none (-1) when it is tilted. */
export function wayLit(p: Plane): number {
  const t = turnOf(p.normal);
  return isStraight(t) ? PLANE_WAYS.indexOf(t.way) : -1;
}
