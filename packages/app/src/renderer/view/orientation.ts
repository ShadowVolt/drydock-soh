// SPDX-License-Identifier: MIT
// Which way X, Y and Z point for G, R, S and the handles, from the header's Orientation choice (transform-choices.ts):
// Global is the world's axes; Local a linked copy's own axes, as its placement turns them (every other part has none
// of its own, so its Local is Global); Normal, in edit mode, has Z along the picked faces' area-weighted normal, and in
// object mode is Local, as in Blender. A choice with no axes of its own to give (a part that isn't a turned linked copy,
// a pick with no area) keeps its name and uses the world's axes, with a note.
//
// The axis keys cycle through two frames (framesFor), as Blender's: the first press locks to the header's orientation,
// the second to the other one (Normal on a face pick in edit mode, else Local, when the header says Global; Global
// otherwise), the third frees. The second press is never dropped: when the other frame is the world's, it locks the
// same axis again, and the status line names the orientation.
//
// Prior art: Blender's Transform Orientation menu (Global, Local, Normal), its axis key cycling (pressing an axis key
// twice switches to the other orientation), and the Normal orientation built from the selection's normal.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { ElementMode } from '../model/edit-selection';
import type { OrientationKind } from './transform-choices';
import type { Welded } from '../../shared/packed-topology';

/** Unit X, Y and Z, square to each other and right-handed. */
export type Frame = readonly [api.Vec3, api.Vec3, api.Vec3];

export const GLOBAL_FRAME: Frame = Object.freeze([
  Object.freeze([1, 0, 0]),
  Object.freeze([0, 1, 0]),
  Object.freeze([0, 0, 1]),
]) as unknown as Frame;

/** The orientations' names, as the header and the status line give them. */
export const ORIENTATION_NAMES: Readonly<Record<OrientationKind, string>> = {
  global: TEXT.orientation.global,
  local: TEXT.orientation.local,
  normal: TEXT.orientation.normal,
};

// A frame's axes this close to the world's are the world's: a placement with no turn of its own.
const SAME = 1e-9;
// A normal or an axis shorter than this has no direction.
const TINY = 1e-12;

const sub = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const len = (a: api.Vec3): number => Math.hypot(a[0], a[1], a[2]);
const unit = (a: api.Vec3): api.Vec3 => {
  const l = len(a);
  return [a[0] / l, a[1] / l, a[2] / l];
};
const along = (a: api.Vec3, b: api.Vec3, k: number): api.Vec3 => [a[0] - b[0] * k, a[1] - b[1] * k, a[2] - b[2] * k];

/** Whether two frames point the same way, axis by axis. */
export function sameFrame(a: Frame, b: Frame): boolean {
  return a.every((v, i) => v.every((x, k) => Math.abs(x - b[i]![k]!) <= SAME));
}

/**
 * A linked copy's own axes, its placement's turn (scale and a mirror taken out, so right-handed); null for a part
 * with no turn of its own (not a linked copy, or placed without a turn, as its group's first member is).
 */
export function localFrame(links: api.Companion['links'], part: number | null): Frame | null {
  if (part === null) return null;
  for (const g of Object.values(links)) {
    const m = g.parts.find((p) => p.id === part)?.matrix;
    if (!m) continue;
    // Row-major, a point p maps to M·p: the placement's X, Y and Z are its first three columns.
    const col = (j: number): api.Vec3 => [m[j]!, m[4 + j]!, m[8 + j]!];
    const cx = col(0);
    const cy = col(1);
    if (len(cx) < TINY) return null;
    const x = unit(cx);
    const yRaw = along(cy, x, dot(cy, x));
    if (len(yRaw) < TINY) return null;
    const y = unit(yRaw);
    // Z from X and Y, so a mirrored placement still gives a right-handed frame.
    const f: Frame = [x, y, cross(x, y)];
    return sameFrame(f, GLOBAL_FRAME) ? null : f;
  }
  return null;
}

/** An edge's key, whichever way round its ends are given. */
const edgeKey = (a: number, b: number): string => (a < b ? `${a},${b}` : `${b},${a}`);

/**
 * The faces a pick covers: the picked faces, or the faces round picked points (any corner) or edges (a side of the
 * face). One pass over the faces' corners, whatever the pick's size.
 */
function facesOfPick(t: Welded, mode: ElementMode, picked: readonly number[]): number[] {
  if (mode === 'faces') return [...new Set(picked)];
  const out: number[] = [];
  if (mode === 'points') {
    const on = new Set(picked);
    t.faces.forEach((f, i) => {
      if (f.some((p) => on.has(p))) out.push(i);
    });
    return out;
  }
  const on = new Set(picked.flatMap((e) => (t.edges[e] ? [edgeKey(t.edges[e][0], t.edges[e][1])] : [])));
  t.faces.forEach((f, i) => {
    if (f.some((p, k) => on.has(edgeKey(p, f[(k + 1) % f.length]!)))) out.push(i);
  });
  return out;
}

/**
 * The picked faces' area-weighted normal (in points or edges mode, of the faces round the pick), toward each face's
 * front, the side the game draws (core's triNormal: (c - a) × (b - a)); null for none or no area.
 */
export function pickNormal(t: Welded, mode: ElementMode, picked: readonly number[]): api.Vec3 | null {
  const n: [number, number, number] = [0, 0, 0];
  for (const f of facesOfPick(t, mode, picked)) {
    for (const [ia, ib, ic] of t.corners[f] ?? []) {
      const a = t.points[ia]!;
      const c = cross(sub(t.points[ic]!, a), sub(t.points[ib]!, a));
      n[0] += c[0];
      n[1] += c[1];
      n[2] += c[2];
    }
  }
  return len(n) < TINY ? null : unit(n);
}

/** Z along `n`; Y the world's up laid square to it (the world's +y where up runs along n); X = Y × Z. */
export function normalFrame(n: api.Vec3): Frame {
  const z = unit(n);
  const upRaw = along([0, 0, 1], z, z[2]);
  const y = len(upRaw) < 1e-6 ? unit(along([0, 1, 0], z, z[1])) : unit(upRaw);
  return [cross(y, z), y, z];
}

export interface OrientationFrames {
  readonly first: { kind: OrientationKind; frame: Frame };
  /** Null only for a session given no frames (GLOBAL_ONLY): framesFor always gives a second. */
  readonly second: { kind: OrientationKind; frame: Frame } | null;
  readonly note?: string;
}

/**
 * The frames the axis keys cycle through for the header's `kind`. Global's second is Normal on a pick with a normal in
 * edit mode, else Local; Local's and Normal's second is Global. A Local or Normal with no axes of its own (not a turned
 * linked copy, or no pick with area) keeps its kind with the world's axes and a note, so the cycle is the same
 * whatever the part. In object mode Normal is Local (Blender's); in edit mode Local is the edited part's. `part` is
 * the edited part, or in object mode the active part (the first selected when none is).
 */
export function framesFor(
  kind: OrientationKind,
  o: { mode: 'object' | 'edit'; links: api.Companion['links']; part: number | null; normal: api.Vec3 | null },
): OrientationFrames {
  const global = { kind: 'global' as const, frame: GLOBAL_FRAME };
  const turn = localFrame(o.links, o.part);
  const local = { kind: 'local' as const, frame: turn ?? GLOBAL_FRAME };
  const normal = o.normal ? { kind: 'normal' as const, frame: normalFrame(o.normal) } : null;
  if (kind === 'global') return { first: global, second: o.mode === 'edit' && normal ? normal : local };
  if (kind === 'local' || o.mode === 'object') {
    // Object mode's Normal is Local, its note naming Normal.
    return { first: local, second: global, ...(turn ? {} : { note: TEXT.orientation.asGlobal(ORIENTATION_NAMES[kind]) }) };
  }
  return normal ? { first: normal, second: global } : { first: { kind: 'normal', frame: GLOBAL_FRAME }, second: global, note: TEXT.orientation.asGlobal(ORIENTATION_NAMES.normal) };
}

/** Global alone: what a session started with no frames cycles through. */
export const GLOBAL_ONLY: OrientationFrames = { first: { kind: 'global', frame: GLOBAL_FRAME }, second: null };

/**
 * The part whose axes Local takes in object mode: the active part, or the first selected when none is active. With
 * several selected, that one frame serves them all (the header's tooltip says so).
 */
export function framePart(selection: { readonly ids: readonly number[]; readonly active: number | null }): number | null {
  return selection.active ?? selection.ids[0] ?? null;
}

type ViewState = {
  editing: boolean;
  edit: { readonly part: number; readonly topology: Welded; readonly mode: ElementMode; readonly picked: readonly number[] } | null;
  links: api.Companion['links'];
  selection: { readonly ids: readonly number[]; readonly active: number | null };
};

/** The frames for the view as it is: edit mode's pick (`edit`, null in object mode) or the selected parts. */
export function viewFrames(kind: OrientationKind, o: ViewState): OrientationFrames {
  if (o.editing) {
    const e = o.edit;
    return framesFor(kind, { mode: 'edit', links: o.links, part: e?.part ?? null, normal: e && pickNormal(e.topology, e.mode, e.picked) });
  }
  return framesFor(kind, { mode: 'object', links: o.links, part: framePart(o.selection), normal: null });
}

/**
 * The first frame alone, for the handles each draw: the pick's normal is worked out only when the header says Normal
 * in edit mode.
 */
export function firstFrame(kind: OrientationKind, o: ViewState): Frame {
  if (kind === 'global') return GLOBAL_FRAME;
  if (kind === 'normal' && o.editing) return viewFrames(kind, o).first.frame;
  const part = o.editing ? (o.edit?.part ?? null) : framePart(o.selection);
  return localFrame(o.links, part) ?? GLOBAL_FRAME;
}

/**
 * The header's Orientation tooltip: `tip` (its keys already named), then the frames' note when the choice works as
 * Global here, then, with several parts selected in object mode, that they all take the active part's axes (Local, or
 * the second press under Global).
 */
export function orientationTip(tip: string, frames: OrientationFrames, several: boolean): string {
  let out = tip;
  if (frames.note) out = TEXT.orientation.tipWith(out, frames.note);
  if (several) out = TEXT.orientation.tipWith(out, TEXT.orientation.activeOnly);
  return out;
}
