// SPDX-License-Identifier: MIT
// What one item-panel entry does, without the DOM: where the selection is, which way a screen faces, and the edit a
// typed value makes, for parts and, in edit mode, for the pick (elementEntryEdit). Lengths are feet in the design;
// `entryEdit` reads typed numbers in the unit shown.
import * as api from '@drydock-soh/core/api';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { parseLength } from '../units';
import { figuresOf, ownBox, rowOf } from './part-rows';
import type { Box } from './ship-scene';
import { aboutPivot } from './transform';
import { elementEdit } from '../model/element-transform';

// A plain number, as typed for a turn or a heading (no unit).
const NUMBER = /^\s*([+-]?(?:\d+(?:\.\d*)?|\.\d+))\s*$/;
// Below this many feet a typed location is the present one: no step.
const SAME_FT = 1e-9;
// A heading is read where the normal is within a degree of one direction, and has this much of its length sideways.
const MIN_SIDEWAYS = 0.2;

/**
 * What the panel's pick rows belong to: edit mode and the part picked in. While it stays the same, a new pick or an
 * outside edit leaves the text the user has typed; when it changes, that text no longer applies.
 */
export function pickScope(editing: boolean, part: number | undefined): string {
  return editing ? `edit:${part ?? 'none'}` : 'parts';
}

/** The box's centre: the pivot that G, R and S use. */
export function locationOf(box: Box): api.Vec3 {
  return [0, 1, 2].map((i) => (box.min[i]! + box.max[i]!) / 2) as unknown as api.Vec3;
}

/** The parts moved so that a point at `from` goes to `to`. */
export function moveTo(ids: readonly number[], from: api.Vec3, to: api.Vec3): api.Edit {
  return api.transformParts(ids, api.translation([to[0] - from[0], to[1] - from[1], to[2] - from[2]]));
}

/** The parts turned `degrees` counter-clockwise seen from above, about the vertical line through `pivot`. */
export function turnAboutZ(ids: readonly number[], pivot: api.Vec3, degrees: number): api.Edit {
  return api.transformParts(ids, aboutPivot(pivot, api.rotation([0, 0, 1], degrees)));
}

/**
 * Which way a screen faces: 0 is the bow (+y), 90 is starboard (+x), clockwise seen from above. Null unless every
 * face's visible side has one flat normal (within 1 degree) that is at least 0.2 sideways, so a floor or a box has none.
 */
export function headingOf(d: api.Design, id: number): number | null {
  if (!rowOf(d, id)?.faces) return null; // no faces of its own
  const first = figuresOf(d, [id], ['normal']).normal;
  if (!first || Math.hypot(first[0], first[1]) < MIN_SIDEWAYS) return null;
  const deg = (Math.atan2(first[0], first[1]) * 180) / Math.PI;
  return deg < 0 ? deg + 360 : deg;
}

/** The parts turned so that a screen that faces `now` faces `to`: headings run clockwise, so the turn is their difference reversed. */
export function turnToHeading(ids: readonly number[], pivot: api.Vec3, now: number, to: number): api.Edit {
  return turnAboutZ(ids, pivot, -(to - now));
}

/**
 * Why the item panel's rows are greyed out for what it shows (`kind`), or null when they can be used: a locked picture
 * can't be moved. (In edit mode the panel shows the pick's own rows instead of the part's.)
 */
export function heldBack(kind: 'parts' | 'points' | 'plane', locked: boolean): string | null {
  return kind === 'plane' && locked ? TEXT.reference.lockedTip : null;
}

export type Field = { kind: 'location' | 'moveBy'; axis: 0 | 1 | 2 } | { kind: 'turn' | 'heading' };

/**
 * One item-panel entry on a plane: 'location' sets the centre on one axis, 'moveBy' moves it, 'turn' turns it about Z
 * through its centre, 'width' sets its width keeping the aspect. Through transformReference (an even scale about the
 * centre for the width, as scaleReference keeps the aspect), so the rule is core's: a locked plane is refused there.
 */
export function planeEntry(p: api.ReferencePlane, f: Field | { kind: 'width' }, value: number): api.ReferencePlane {
  const o = p.origin as api.Vec3;
  if (f.kind === 'location' || f.kind === 'moveBy') {
    const by = [0, 0, 0];
    by[f.axis] = f.kind === 'location' ? value - o[f.axis] : value;
    return api.transformReference(p, api.translation(by as unknown as api.Vec3));
  }
  if (f.kind === 'turn') return api.transformReference(p, aboutPivot(o, api.rotation([0, 0, 1], value)));
  if (f.kind === 'width') {
    const k = value / p.widthFt;
    return api.transformReference(p, aboutPivot(o, api.scaling([k, k, k])));
  }
  throw new Error('a reference picture has no heading');
}

/** What one item-panel entry does, without the DOM: null when it changes nothing, 'bad' when the text can't be read. */
export function entryEdit(
  field: Field,
  text: string,
  at: { ids: readonly number[]; location: api.Vec3; heading: number | null; units: Units },
): { label: 'Move' | 'Rotate'; edit: api.Edit } | null | 'bad' {
  if (field.kind === 'location' || field.kind === 'moveBy') {
    const ft = parseLength(text, at.units);
    if (ft === null) return 'bad';
    const delta = field.kind === 'location' ? ft - at.location[field.axis] : ft;
    if (Math.abs(delta) < SAME_FT) return null;
    const by = [0, 0, 0];
    by[field.axis] = delta;
    return { label: 'Move', edit: api.transformParts(at.ids, api.translation(by as unknown as api.Vec3)) };
  }
  const m = NUMBER.exec(text);
  if (!m) return 'bad';
  const deg = Number(m[1]);
  if (field.kind === 'turn') return deg === 0 ? null : { label: 'Rotate', edit: turnAboutZ(at.ids, at.location, deg) };
  if (at.heading === null) return null;
  // Same heading, a full turn apart, is the same heading.
  if (Math.abs((((deg - at.heading) % 360) + 540) % 360 - 180) < 1e-9) return null;
  return { label: 'Rotate', edit: turnToHeading(at.ids, at.location, at.heading, deg) };
}

export type PickField = { kind: 'median' | 'moveBy'; axis: 0 | 1 | 2 };
type PickAt = { part: number; elements: api.MeshElements; median: api.Vec3; units: Units; live: api.Companion['symmetry']; links?: api.Companion['links']; uv: 'keep' | 'correct' };

/** How far one edit-mode entry moves the pick along its axis: null for no move, 'bad' when the text isn't a length. */
function pickDelta(field: PickField, text: string, median: api.Vec3, units: Units): number | null | 'bad' {
  const ft = parseLength(text, units);
  if (ft === null) return 'bad';
  const delta = field.kind === 'median' ? ft - median[field.axis] : ft;
  return Math.abs(delta) < SAME_FT ? null : delta;
}

/**
 * What one edit-mode row does: Median (Point, with one picked) moves the pick by the difference between the typed value
 * and `median` (EditSelection.pivot(), the picked points' mean), Move by moves it by the typed amount. One translation
 * through elementEdit, as a confirmed G makes, so live symmetry (`live`), linked duplicates (`links`) and Correct UVs (`uv`) apply. Null when it
 * changes nothing, 'bad' when the text can't be read as a length.
 */
export function elementEntryEdit(field: PickField, text: string, at: PickAt): { label: 'Move'; edits: api.Edit[] } | null | 'bad' {
  const d = pickDelta(field, text, at.median, at.units);
  if (d === null || d === 'bad') return d;
  const by: [number, number, number] = [0, 0, 0];
  by[field.axis] = d;
  return { label: 'Move', edits: elementEdit(at.part, at.elements, api.translation(by), at.live, at.uv, at.links) };
}

/**
 * Several edit-mode entries applied together as one step: each worked out on the median as the entries before it left
 * it, all in one translation (`by`), so the edit names the picked elements where they are now. `bad` lists the entries
 * whose text can't be read; then nothing is to be applied. Null `edit` when they move nothing.
 */
export function pickEntries(
  entries: readonly { field: PickField; text: string }[],
  at: PickAt,
): { edit: { label: 'Move'; edits: api.Edit[]; by: api.Vec3 } | null; bad: number[] } {
  const by: [number, number, number] = [0, 0, 0];
  const bad: number[] = [];
  for (const [i, { field, text }] of entries.entries()) {
    const now: api.Vec3 = [at.median[0] + by[0], at.median[1] + by[1], at.median[2] + by[2]];
    const d = pickDelta(field, text, now, at.units);
    if (d === 'bad') bad.push(i);
    else if (d !== null) by[field.axis] += d;
  }
  if (bad.length || by.every((x) => Math.abs(x) < SAME_FT)) return { edit: null, bad };
  return { edit: { label: 'Move', edits: elementEdit(at.part, at.elements, api.translation(by), at.live, at.uv, at.links), by }, bad };
}

/**
 * The box of what parts `ids` draw in `d`, as the 3D view draws them; null when none of them draws anything. A door or
 * landing gear stored in a state with no faces (new gear is stored Retracted, empty) counts the faces of all its stored
 * states instead, so it can still be placed: the game's designer moves it too. A part hidden with the game's flag draws
 * nothing and counts for nothing, so the item panel never offers a Location for a part the user can't see.
 */
export function shownBox(d: api.Design, ids: readonly number[]): Box | null {
  return figuresOf(d, ids, ['box'], { drawn: true }).box as Box | null;
}

/** The box of parts `ids` with those the view doesn't draw itself, `undrawn` (ShipScene.drawsItself), by their own places, as ShipScene.pickBox has it. */
export function pickedBox(d: api.Design, ids: readonly number[], undrawn: readonly number[]): Box | null {
  const away = new Set(undrawn);
  const drawn = shownBox(d, away.size ? ids.filter((id) => !away.has(id)) : ids);
  const boxes = [...(drawn ? [drawn] : []), ...undrawn.flatMap((id) => ownBox(d, id) ?? [])];
  if (!boxes.length) return null;
  const by = (f: (...x: number[]) => number, end: 'min' | 'max'): api.Vec3 => [0, 1, 2].map((k) => boxes.reduce((x, b) => f(x, b[end][k]!), boxes[0]![end][k]!)) as unknown as api.Vec3;
  return { min: by(Math.min, 'min'), max: by(Math.max, 'max') };
}

/** The heading of a single part in `d`, as the item panel reads it; null for several parts or none. */
export function headingIn(d: api.Design, ids: readonly number[]): number | null {
  return ids.length === 1 ? headingOf(d, ids[0]!) : null;
}

/**
 * The edits for several typed entries on parts, applied together as one step. Each entry is worked out on the parts as
 * the entries before it left them, so a Location typed with a Turn lands where typed even when the turn moved the box
 * centre. `facing`: the part whose heading is set, where others move with it. `undrawn` are those of `ids` the view doesn't draw itself (pickedBox). `bad` lists the entries whose text can't be read; then the edits are not to be applied.
 */
export function partEntries(
  d: api.Design,
  ids: readonly number[],
  entries: readonly { field: Field; text: string }[],
  units: Units,
  undrawn: readonly number[] = [],
  facing: readonly number[] = ids,
): { edits: api.Edit[]; label: 'Move' | 'Rotate' | null; bad: number[] } {
  const edits: api.Edit[] = [];
  const bad: number[] = [];
  let label: 'Move' | 'Rotate' | null = null;
  let now = d;
  for (const [i, { field, text }] of entries.entries()) {
    const box = pickedBox(now, ids, undrawn);
    if (!box) break;
    const r = entryEdit(field, text, { ids, location: locationOf(box), heading: headingIn(now, facing), units });
    if (r === 'bad') {
      bad.push(i);
      continue;
    }
    if (!r || bad.length > 0) continue;
    edits.push(r.edit);
    label = label === 'Move' || r.label === 'Move' ? 'Move' : r.label;
    now = api.applyEdit(now, r.edit).design;
  }
  return { edits, label, bad };
}
