// SPDX-License-Identifier: MIT
// The header's live symmetry switch, worked out without the DOM: what turning it on does to a part (on at once, or a
// question first when its halves differ), which half is kept, where the plane's rectangle is drawn, and how a pick on
// the half the next rebuild replaces becomes its mirror on the kept half. The switch itself is a companion edit
// (api.setLiveSymmetry); every hand edit on the part then goes through api.handEdits (element-transform.ts).
//
// Prior art: Blender's Mirror modifier with Clipping, and the X-Mirror option in edit mode, which acts on the mirrored
// counterpart of what is picked. Pitfalls handled here: picks on the far half lost at the rebuild (mirrored to the kept
// half instead), and a lopsided part losing half its shape at the next edit without a word (the question first).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { VIEW_COLOURS } from '../theme';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { rowLabel } from '../view/picking';
import type { Box } from '../view/ship-scene';
import { keptRoomOf } from './body/room-net';
import { inCellOrder, type ElementMode } from './edit-selection';
import { partCapabilities } from '../view/part-capabilities';
import { rowOf } from '../view/part-rows';
import type { Topology } from '../../shared/packed-topology';
import { pointsOfFace } from './edit-selection';

export type Axis = 'x' | 'y' | 'z';
const AXIS_INDEX: Readonly<Record<Axis, 0 | 1 | 2>> = { x: 0, y: 1, z: 2 };

/**
 * How an axis button looks: 'on' only for the axis the live symmetry uses, 'chosen' for the axis the next turn on will
 * use while symmetry is off, nothing otherwise. A choice is not an "on" (Blender's header keeps the mirror axes apart
 * from the enable, and ARIA calls a pick in a group "checked", not "pressed").
 */
export function axisLook(on: api.LiveSymmetry | undefined, chosen: Axis, axis: Axis): 'on' | 'chosen' | null {
  if (on) return on.axis === axis ? 'on' : null;
  return chosen === axis ? 'chosen' : null;
}

/** How much the plane's rectangle is grown past the part's box on it: 5% of each side's length, half at each end. */
const PLANE_GROW = 0.05;
/** The plane's fill and outline opacity (the axis colour at 12%, its outline at 60%). */
export const PLANE_ALPHA = { fill: 0.12, outline: 0.6 } as const;

/** The colour the plane of `axis` is drawn in: the axis's own (look brief §2.4). */
export function planeColour(axis: Axis): number {
  return axis === 'x' ? VIEW_COLOURS.axisX : axis === 'y' ? VIEW_COLOURS.axisY : VIEW_COLOURS.axisZ;
}

/** The plane's drawn rectangle: on the plane, covering the part's box on it grown by 5%, its corners in feet. */
export function planeQuad(box: Box, sym: api.LiveSymmetry): [api.Vec3, api.Vec3, api.Vec3, api.Vec3] {
  const a = AXIS_INDEX[sym.axis];
  // The rectangle's two directions, in x, y, z order: (y, z) for x, (x, z) for y, (x, y) for z.
  const [u, v] = ([0, 1, 2] as const).filter((k) => k !== a) as [0 | 1 | 2, 0 | 1 | 2];
  const lo = (k: number): number => box.min[k]! - ((box.max[k]! - box.min[k]!) * PLANE_GROW) / 2;
  const hi = (k: number): number => box.max[k]! + ((box.max[k]! - box.min[k]!) * PLANE_GROW) / 2;
  const at = (pu: number, pv: number): api.Vec3 => {
    const p = [0, 0, 0];
    p[a] = sym.at;
    p[u] = pu;
    p[v] = pv;
    return p as unknown as api.Vec3;
  };
  return [at(lo(u), lo(v)), at(hi(u), lo(v)), at(hi(u), hi(v)), at(lo(u), hi(v))];
}

/**
 * A topology's points found by place within api.SNAP_FT (by index; of equally near points the first in grid-cell order),
 * and its edges and faces by their points, built once per topology.
 */
interface Index { points: api.PointLookup<number>; edges?: Map<string, number>; faces?: Map<string, number> }
const indexes = new WeakMap<Topology, Index>();

function indexOf(t: Topology): Index {
  let ix = indexes.get(t);
  if (!ix) indexes.set(t, (ix = { points: new api.PointLookup(inCellOrder(t.points.map((at, i) => ({ at, value: i })), api.SNAP_FT), api.SNAP_FT) }));
  return ix;
}

/** A set of point indices as a key, whatever their order. */
const setKey = (is: readonly number[]): string => [...is].sort((x, y) => x - y).join(',');

/** The point indices of element `i` in `mode`. */
function pointsOf(t: Topology, mode: ElementMode, i: number): readonly number[] {
  return mode === 'points' ? [i] : mode === 'edges' ? t.edges[i]! : pointsOfFace(t, i);
}

/**
 * A pick on the half the rebuild replaces becomes its mirror on the kept half; a pick on the seam (within api.SNAP_FT
 * of the plane) or the kept half stays. Points and edges by mirrored position within api.SNAP_FT, faces by the face
 * whose outline's points are the mirror of its own; a pick with no mirror (the part isn't symmetric there) stays as picked.
 */
export function mirrorPick(t: Topology, mode: ElementMode, i: number, sym: api.LiveSymmetry): number {
  const own = pointsOf(t, mode, i);
  if (!own.length) return i;
  // On the far half when any corner lies past the seam there; a corner on the seam alone doesn't make it far.
  const sides = own.map((k) => api.sideOfPlane(t.points[k]!, sym));
  if (!sides.includes(-1) || sides.includes(1)) return i;
  const ix = indexOf(t);
  const mates: number[] = [];
  for (const k of own) {
    const m = ix.points.near(api.mirrorPoint(t.points[k]!, sym));
    if (m === undefined) return i;
    mates.push(m);
  }
  if (mode === 'points') return mates[0]!;
  if (mode === 'edges') {
    ix.edges ??= new Map(t.edges.map((e, j) => [setKey(e), j]));
    return ix.edges.get(setKey(mates)) ?? i;
  }
  // Each face by its outline's points, so that its mirror is found however either is cut; the lowest stored face names it.
  if (!ix.faces) {
    ix.faces = new Map();
    for (let f = 0; f < t.faces.length; f++) if (t.face[f] === f) ix.faces.set(setKey(pointsOfFace(t, f)), f);
  }
  return ix.faces.get(setKey(mates)) ?? i;
}

/**
 * What the switch does when turned on for a part of `faces` (`label` its name, "Hull #7") on the plane square to
 * `axis`: the symmetry it sets (api.livePlaneFor, the rule Claude's set_live_symmetry uses too), and the question to
 * ask first when the halves differ (TEXT.symmetry.halvesDiffer), or null when the part is already symmetric.
 */
export function switchOn(faces: readonly api.Face[], axis: Axis, label: string): { sym: api.LiveSymmetry; ask: string | null } {
  const sym: api.LiveSymmetry = api.livePlaneFor(faces, axis);
  const keep = sym.keep;
  if (api.isMirrored(faces, sym)) return { sym, ask: null };
  const sign = keep === 'positive' ? 1 : -1;
  return { sym, ask: TEXT.symmetry.halvesDiffer(label, TEXT.ship.side(axis, sign), TEXT.ship.side(axis, (-sign) as 1 | -1)) };
}

/** The faces the switch works on for part `id`: a symmetry-capable mesh-base part's own; null for any other part or none. */
function switchFaces(d: api.Design, id: number): readonly api.Face[] | null {
  const p = rowOf(d, id);
  if (!p || !partCapabilities(p.type).canSymmetry) return null;
  return api.shownFaces(d, id)?.faces ?? null;
}

/** Whether the switch is for part `id`: a symmetry-capable mesh-base part, or the walls of a room that has a net. */
export function takesSymmetry(d: api.Design, c: api.Companion, id: number): boolean {
  const p = rowOf(d, id);
  return p !== null && (partCapabilities(p.type).canSymmetry || keptRoomOf(c, id) !== null);
}

/**
 * The symmetry of the room whose walls part `id` shows, by the box round its net, as its walls may have holes; null for any other part. Nothing is asked first: a room is
 * never made whole from one half, and what has no mirror image is changed on its own side alone.
 */
function roomPlane(host: DocumentHost, id: number, axis: Axis): api.LiveSymmetry | null {
  const room = keptRoomOf(host.companion, id);
  const net = room && api.netOfRoom(host.design, host.companion, room.key);
  if (!net) return null;
  const { positions } = api.bodyView(net);
  const [min, max] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  positions.forEach((x, i) => {
    min[i % 3] = Math.min(min[i % 3]!, x);
    max[i % 3] = Math.max(max[i % 3]!, x);
  });
  return api.livePlaneFor(api.box(min as unknown as api.Vec3, max as unknown as api.Vec3), axis);
}

/**
 * The header's switch on part `id`: `axis` turns it on with the plane square to `axis` where api.livePlaneFor puts it, null turns it off. On a part whose
 * halves differ it asks first (`ask`: the question and its buttons, answering the button's index): Make symmetric now
 * is one undo step carrying the rebuild from the kept half and the switch (one edit request), Turn on anyway only the
 * switch, Cancel nothing. Each other way is one companion edit. A refusal is said through `status` and changes nothing.
 * Answers what became of the switch: 'on', 'off', or 'cancelled' (nothing changed).
 */
export async function turnSymmetry(
  host: DocumentHost,
  id: number,
  axis: Axis | null,
  ask: (message: string, buttons: string[]) => Promise<number>,
  status: StatusFn = () => undefined,
): Promise<'on' | 'off' | 'cancelled'> {
  const faces = switchFaces(host.design, id);
  if (!faces && !takesSymmetry(host.design, host.companion, id)) {
    status(TEXT.symmetry.needsPart, 'problem');
    return 'cancelled';
  }
  try {
    if (axis === null) {
      if (Object.hasOwn(host.companion.symmetry, String(id))) await host.companionEdit(api.setLiveSymmetry(id, null));
      return 'off';
    }
    if (!faces) {
      const sym = roomPlane(host, id, axis);
      if (sym) {
        await host.companionEdit(api.setLiveSymmetry(id, sym));
        return 'on';
      }
      status(TEXT.symmetry.needsPart, 'problem');
      return 'cancelled';
    }
    const plan = switchOn(faces, axis, rowLabel(rowOf(host.design, id)!, host.companion));
    const on = api.setLiveSymmetry(id, plan.sym);
    if (plan.ask === null) {
      await host.companionEdit(on);
      return 'on';
    }
    const answer = await ask(plan.ask, [TEXT.symmetry.makeSymmetric, TEXT.symmetry.turnOnAnyway, TEXT.symmetry.cancel]);
    // Through api.handEdits as every hand edit, so a linked copy's mates are made symmetric in the same step.
    if (answer === 0) await host.edit(TEXT.symmetry.makeSymmetricStep, api.handEdits([api.symmetrizePart(id, { axis, at: plan.sym.at, keep: plan.sym.keep })], host.companion), { companion: on });
    else if (answer === 1) await host.companionEdit(on);
    else return 'cancelled';
    return 'on';
  } catch (err) {
    if (!(err instanceof Error) || err.name !== 'SohError') console.error('the symmetry switch failed', err);
    status(err instanceof Error ? err.message.replace(/^edit [0-9]+( \([A-Za-z]+\))?: /, '') : String(err), 'problem');
    return 'cancelled';
  }
}
