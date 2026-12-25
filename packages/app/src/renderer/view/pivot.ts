// SPDX-License-Identifier: MIT
// Where G, R, S and the handles turn and resize about, from the header's Pivot choice (transform-choices.ts). Parts have
// no origin of their own (the game stores faces in the ship's frame), so a part's "origin" is its box center: Median is
// the selection's box center, Individual Origins each part's own, 3D Cursor the cursor, Active Element the active part's
// box center. In edit mode Median is the picked points' mean, Individual Origins each island of picked faces (joined by
// a shared corner, so every point has one island) about its own center, Active Element the active element's center.
// A choice that can't be used falls back to the median, with a note for the status bar.
//
// Prior art: Blender's Pivot Point menu (Bounding Box Center, Median Point, 3D Cursor, Individual Origins, Active
// Element), and its edit-mode Individual Origins, which acts on each connected island of selected faces on its own.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { EditSelection } from '../model/edit-selection';
import { elementEdit, keptHalfMove } from '../model/element-transform';
import type { PivotKind } from './transform-choices';
import type { TransformMode, TransformSession } from './transform';
import type { Topology } from '../../shared/packed-topology';
import { pointsOfFace, withInside } from '../model/edit-selection';

type Box = { readonly min: readonly number[]; readonly max: readonly number[] };

/** Where a session on parts turns and resizes about: `center` for the pointer's angle and the handles, `each` a pivot per part (Individual Origins), `note` a status line when the kind fell back. */
export interface PivotPlan {
  readonly center: api.Vec3;
  readonly each: ReadonlyMap<number, api.Vec3> | null;
  readonly note?: string;
}

/** An island of picked faces (Individual Origins in edit mode): the welded points its faces use, and their mean. */
export interface Island {
  readonly points: readonly number[];
  readonly center: api.Vec3;
}

const middle = (b: Box): api.Vec3 => [0, 1, 2].map((i) => (b.min[i]! + b.max[i]!) / 2) as unknown as api.Vec3;

/** The mean of welded points `ids` of `t`. */
function meanOf(t: Topology, ids: readonly number[]): api.Vec3 {
  const sum = [0, 0, 0];
  for (const i of ids) for (let k = 0; k < 3; k++) sum[k]! += t.points[i]![k]!;
  return [sum[0]! / ids.length, sum[1]! / ids.length, sum[2]! / ids.length];
}

/**
 * The pivot a session of `mode` uses for the header's `kind`. A move goes the same way about any pivot, so it takes the
 * median, which only sets how far the pointer's travel counts, unless it comes from a handle, drawn at the chosen pivot.
 * Individual Origins means nothing to a move either.
 */
export function pivotKindFor(kind: PivotKind, mode: TransformMode, handle: boolean): PivotKind {
  if (mode !== 'move') return kind;
  return handle && kind !== 'individual' ? kind : 'median';
}

/** The pivot for parts `ids` (the movable ones selected): null when they have no box (nothing drawn). */
export function partsPivot(kind: PivotKind, o: { ids: readonly number[]; boxOf(ids: readonly number[]): Box | null; active: number | null; cursor: api.Vec3; leads?(): ReadonlyMap<number, number> }): PivotPlan | null {
  const box = o.boxOf(o.ids);
  if (!box) return null;
  const median = middle(box);
  if (kind === 'cursor') return { center: [...o.cursor] as unknown as api.Vec3, each: null };
  if (kind === 'individual') {
    const each = new Map<number, api.Vec3>();
    for (const id of o.ids) {
      const b = o.boxOf([id]);
      each.set(id, b ? middle(b) : median);
    }
    // What goes with another of the parts (Things.leads) turns and grows about that one's middle, as one thing with it.
    for (const [id, lead] of o.leads?.() ?? []) each.set(id, each.get(lead) ?? median);
    return { center: median, each };
  }
  if (kind === 'active') {
    const b = o.active === null ? null : o.boxOf([o.active]);
    return b ? { center: middle(b), each: null } : { center: median, each: null, note: TEXT.pivot.noActive };
  }
  return { center: median, each: null };
}

/**
 * The same for edit mode's pick: `islands`, each island's points and center (faces mode, Individual Origins), else
 * null. Null when nothing is picked.
 */
export function elementsPivot(
  kind: PivotKind,
  o: { sel: Pick<EditSelection, 'pivot' | 'activeCenter' | 'mode' | 'picked' | 'topology'>; cursor: api.Vec3 },
): { center: api.Vec3; islands: Island[] | null; note?: string } | null {
  const median = o.sel.pivot();
  if (!median) return null;
  if (kind === 'cursor') return { center: [...o.cursor] as unknown as api.Vec3, islands: null };
  if (kind === 'active') {
    const c = o.sel.activeCenter();
    return c ? { center: c, islands: null } : { center: median, islands: null, note: TEXT.pivot.noActive };
  }
  if (kind === 'individual') {
    if (o.sel.mode !== 'faces') return { center: median, islands: null, note: TEXT.pivot.medianInMode };
    const t = o.sel.topology;
    const islands = faceIslands(t, o.sel.picked).map((faces) => {
      const outline = [...new Set(faces.flatMap((f) => pointsOfFace(t, f)))].sort((a, b) => a - b);
      return { points: withInside(t, outline), center: meanOf(t, outline) };
    });
    return { center: median, islands };
  }
  return { center: median, islands: null };
}

/**
 * Picked faces joined by a shared corner (welded, so a point has one island), as lists of face indices in ascending
 * order, the islands in the order of their first face. A quad's two tri faces share two corners, so they are always
 * together.
 */
export function faceIslands(t: Topology, faces: readonly number[]): number[][] {
  const list = [...new Set(faces)].sort((a, b) => a - b);
  const up = list.map((_, i) => i);
  const root = (i: number): number => {
    while (up[i] !== i) i = up[i] = up[up[i]!]!;
    return i;
  };
  const owner = new Map<number, number>();
  list.forEach((f, i) => {
    for (const p of pointsOfFace(t, f)) {
      const o = owner.get(p);
      if (o === undefined) owner.set(p, i);
      else up[root(i)] = root(o);
    }
  });
  const groups = new Map<number, number[]>();
  list.forEach((f, i) => {
    const r = root(i);
    const g = groups.get(r);
    if (g) g.push(f);
    else groups.set(r, [f]);
  });
  return [...groups.values()];
}

/**
 * Each island's points with the matrix it moves by: the session's change about the island's own center, through
 * keptHalfMove. With `flip` (a tweak on the far half of live symmetry) the session runs on the far half, so each center
 * is taken there first and the move mirrored back onto the kept half.
 */
export function islandGroups(islands: readonly Island[], s: Pick<TransformSession, 'matrixAbout'>, flip: api.MirrorPlane | null): { points: readonly number[]; m: api.Mat4 }[] {
  return islands.map((i) => ({ points: i.points, m: keptHalfMove(s.matrixAbout(flip ? api.mirrorPoint(i.center, flip) : i.center), flip) }));
}

/**
 * The confirmed edits of an Individual Origins session in edit mode: one elementEdit per island (its points by
 * position), all in one step. Islands share no point, so no point is moved twice, and each edit finds its points where
 * the ones before it left them.
 */
export function islandEdits(
  part: number,
  t: Topology,
  groups: readonly { points: readonly number[]; m: api.Mat4 }[],
  live: api.Companion['symmetry'],
  uv: 'keep' | 'correct',
  links?: api.Companion['links'],
): api.Edit[] {
  return groups.flatMap((g) => elementEdit(part, { points: g.points.map((i) => [...t.points[i]!] as unknown as api.Vec3) }, g.m, live, uv, links));
}
