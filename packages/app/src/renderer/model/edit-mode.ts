// SPDX-License-Identifier: MIT
// Edit mode in the view, as Blender's: Tab on one editable part (list, quad, state, or path) shows its points, edges and faces; 1, 2 and 3 pick
// the select mode; a click picks, Shift+click toggles, Alt+click takes a loop; A, Alt+A and Ctrl+I; Shift+G opens
// Select Similar; M opens Merge and X or Delete the Delete menu. A press is the view's (press.ts, as in object mode): a
// drag on the pick moves, turns or resizes it, the Select tool picks what it drags first, and a drag from anything
// else, or after B (adds) or Shift+B (takes away), draws a box, which picks only what is in sight (in X-Ray and wireframe,
// everything under it but the hidden faces, as Blender's X-Ray box does: boxShown, boxElements). G, R, S and the
// handles at the pick's median are the view's sessions (view-pane.ts), previewed here on the overlay. The pick itself
// is EditSelection's (Task 9) and the rules core's; this file wires them to the pointer, the keys, the overlay, the
// status bar and what the worker is told for Claude's get_selection. Loop cut's hover (LoopHover, loopCutLines) and
// where the drag-set tools measure from (dragFrame) are edit mode's side of the hull tools' pointer (hull-tools.ts);
// Ctrl+R, E, I and Ctrl+B open them. H, Shift+H and Alt+H hide and show faces of the part (core's hideFaces and
// showFaces, kept in the companion): hidden faces aren't drawn in edit mode, nor picked, nor the points and edges only
// they use (EditSelection.setHidden, ShipScene.setHiddenFaces); object mode draws every face.
//
// Prior art: Blender's edit mode (Tab; 1/2/3 with Emulate Numpad off in edit mode; Alt+click loops; B and a drag box
// select limited to visible elements in solid shading) and its occlusion-aware selection buffer, here one depth render
// per box or pick (view/depth-pass.ts). Picking a face goes through the scene's drawn-triangle map, never the raycast's
// triangle index, since the drawn buffers are grouped by look. Loop cut's hover follows Blender's Loop Cut and Slide:
// the ring of faces through the edge under the pointer (core's faceLoop, asked once per edge) with the cut drawn across
// it.
//
// It opens on all 4 editable part kinds (list, quad, state, and path): mesh-base, Room, void and barrier parts, single-quad
// parts (transform only), state parts (Door, LandingGear, Lift, Turret) on their active state, and walk paths/ladders/fences
// against their shape marked as it is dragged (part-troubles.ts), and walk paths and ladders by their two ends, where an
// end that comes to another path's joins it exactly. Those show through the ship, so their points are drawn and picked
// through it too, and Mesh's menus have nothing to do on a path.
//
// On a part that keeps its lines (body/body-state.ts) the points, edges and faces are the body's points, lines and areas, by a topology of their
// own, and the rest stays as it is. Loops and what loop cut would draw are asked of the core by ids there. A click on the wall, the rim or the floor of
// a cut opens the body that made it, which is seen and picked through the ship; one on the hull goes back.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { WindowView } from '@drydock-soh/tools';
import type { PickAnswer } from '../../shared/doc-protocol';
import { KEYMAP, withKeys, type Binding } from '../../shared/keys';
import { unpackTopology, type Topology } from '../../shared/packed-topology';
import type { FoldsShown } from '@drydock-soh/core-rs';
import type { Folded } from '../view/fold-preview';
import { DOUBLE_MS } from '../mouse-map';
import { isClick } from '../view/navigation';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import { picksThrough } from '../../shared/display-state';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { commitEditsOrReport } from '../workspaces';
import { projector, visibleTest } from '../view/depth-pass';
import { EditOverlay, type ShownPick } from '../view/edit-overlay';
import { FloatingMenu } from '../view/floating-menu';
import { pickNormal } from '../view/orientation';
import { rowLabel, type Selection } from '../view/picking';
import type { ElementPress, ElementTarget } from '../view/press';
import { subjectSource } from '../view/session-subject';
import { nearAreas, seenOf, type NearAreas } from './body/room-net';
import type { ViewPane } from '../view/view-pane';
import { byDistanceStatus, deleteChoices, dissolveChoices, type DeleteId, mergeChoices, mergedLine, type MenuChoice, similarChoices } from './edit-menus';
import { parseLength } from '../units';
import type { Units } from '../../shared/ipc';
import { deleteEdit, dissolveEdit, mergeEdit, mergeMoves, MoveMemory, setOpenPath, SHADING, shadingEdit, type ShadingAction } from './element-transform';
import { joinedLine, joinFacesEdits, joinFlatEdits } from './join-faces';
import { facesAt, hasRules, PartTroubles } from './part-troubles';
import { mirrorPick } from './symmetry-switch';
import { BodyDrag } from './body/body-drag';
import { BodyState } from './body/body-state';
import { bodyTopology, drawnPlaces, isCutter } from './body/body-topology';
import { adoptEnds, adoptTopology, EditSelection, edgesOfFace, inBox, keptCut, lineInSight, nearestElement, pointsOfFace, topologyOfPart, type ElementMode, type KeptCut } from './edit-selection';
import type { DragFrame, LoopCuts, ToolEdit } from './hull-tools';
import { partCapabilities, type PartCapabilities } from '../view/part-capabilities';
import { partRows, rowOf } from '../view/part-rows';
import { overlayDepthTest } from '../../shared/display-state';

/** A drag on faces whose normal is this close to the line of sight (cos 25°) goes up the screen (dragFrame). */
const HEAD_ON = Math.cos((25 * Math.PI) / 180);

// The loop pick's 4 px (view/navigation.ts), kept here for edit mode's callers.
export { altClickIsLoop } from '../view/navigation';

/** What B or Shift+B set up for the next drag: a box that adds, or one that takes away. */
export type BoxArmed = 'add' | 'remove';

/**
 * How a box combines with the pick, as Blender's. A box after B (`armed` 'add') adds, unless Shift is held or the drag
 * is the middle button's, which take away; after Shift+B (`armed` 'remove') it takes away. A plain drag (`armed` null,
 * Blender's Select Box tool) replaces, adds with Shift and takes away with Ctrl, Ctrl winning when both are held.
 */
export function boxHow(o: { armed: BoxArmed | null; middle: boolean; shift: boolean; ctrl: boolean }): 'replace' | 'add' | 'remove' {
  if (o.armed) return o.armed === 'remove' || o.middle || o.shift ? 'remove' : 'add';
  return o.ctrl ? 'remove' : o.shift ? 'add' : 'replace';
}

/** Whether segment a-b on screen meets the box [x0, y0, x1, y1] (Liang-Barsky clipping). */
function segmentMeetsBox(a: readonly [number, number], b: readonly [number, number], x0: number, y0: number, x1: number, y1: number): boolean {
  let lo = 0;
  let hi = 1;
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  for (const [p, q] of [[-dx, a[0] - x0], [dx, x1 - a[0]], [-dy, a[1] - y0], [dy, y1 - a[1]]] as const) {
    if (p === 0) {
      if (q < 0) return false;
      continue;
    }
    const r = q / p;
    if (p < 0) lo = Math.max(lo, r);
    else hi = Math.min(hi, r);
    if (lo > hi) return false;
  }
  return true;
}

/**
 * The in-sight test for edit mode's box and click on pick `s`. In solid shading it is `inSight()` (the depth pass, made
 * only when first asked); `through` (X-Ray or wireframe, picksThrough) takes every point but those only hidden faces use,
 * so a box takes the faces behind as well, as Blender's X-Ray does.
 */
export function boxShown(through: boolean, s: Pick<EditSelection, 'isHidden'>, inSight: () => (point: number) => boolean): BoxSight {
  if (through) return Object.assign((i: number) => !s.isHidden('points', i), { through: true });
  let seen: ((point: number) => boolean) | null = null;
  return (i) => (seen ??= inSight())(i);
}

/** An in-sight test of a box; `through`: it looks through the faces, as X-Ray does. */
export type BoxSight = ((point: number) => boolean) & { readonly through?: boolean };

/**
 * What a box over `box` takes on pick `s` in its select mode, with in-sight test `shown` (boxShown): edges by boxEdges,
 * points and faces by inBox. The elements hidden in edit mode are left out (a hidden face's corners can be shown by the
 * faces round it, so the point test alone doesn't keep the face out; pre-flight F17).
 */
export function boxElements(
  s: Pick<EditSelection, 'isHidden' | 'mode' | 'topology'>,
  box: readonly [number, number, number, number],
  project: (p: api.Vec3) => readonly [number, number],
  shown: BoxSight,
  cut: KeptCut | null = null,
): number[] {
  const t = s.topology;
  const seen = pastCut(shown, cut);
  const picked = s.mode === 'edges' ? boxEdges(t, box, project, seen, cut) : inBox(s.mode, t, box, project, seen, undefined, cut, !shown.through);
  return picked.filter((i) => !s.isHidden(s.mode, i) && elementKept(t, s.mode, i, cut));
}

/**
 * The in-sight test under the view's cut (the floor view, height cut and clipping box): a point the cut keeps is as
 * `shown` says; one it takes away doesn't hide its edge or face, since what is drawn of them is drawn. elementKept then
 * leaves out what the cut takes whole.
 */
function pastCut(shown: (point: number) => boolean, cut: KeptCut | null): (point: number) => boolean {
  return cut === null ? shown : (i) => !cut.kept(i) || shown(i);
}

/** Whether the cut leaves element `i` of `mode` drawn: a point it keeps, an edge or face with a part it keeps. */
export function elementKept(t: Topology, mode: ElementMode, i: number, cut: KeptCut | null): boolean {
  if (cut === null) return true;
  if (mode === 'points') return cut.kept(i);
  if (mode === 'edges') {
    const e = t.edges[i];
    const drawn = drawnPlaces(t);
    if (!drawn) return e !== undefined && cut.segment(e[0], e[1]) !== null;
    for (let k = drawn.from[i]!; k + 1 < drawn.from[i + 1]!; k++) if (cut.segment(k, k + 1) !== null) return true;
    return false;
  }
  const c = t.faces[i];
  return c !== undefined && c.length > 0 && cut.centre(c) !== null;
}

/** Whether a world point lies on the kept side of every one of `planes` (three.js's, as ShipScene.clipPlanes). */
export function keptBy(planes: readonly THREE.Plane[]): (p: readonly number[]) => boolean {
  const v = new THREE.Vector3();
  return (p) => planes.every((pl) => pl.distanceToPoint(v.set(p[0]!, p[1]!, p[2]!)) >= 0);
}

/**
 * A click's point or edge nearest `px` (nearestElement's rule) among the pickable ones the view's cut leaves drawn: a
 * point the cut takes is never taken, and an edge is reached by its kept segment only.
 */
export function nearestKept(
  mode: 'points' | 'edges',
  t: Topology,
  px: readonly [number, number],
  project: (p: api.Vec3) => readonly [number, number],
  shown: (point: number) => boolean,
  pickable: (i: number) => boolean,
  cut: KeptCut | null,
): number | null {
  return nearestElement(mode, t, px, project, null, pastCut(shown, cut), undefined, (i) => pickable(i) && elementKept(t, mode, i, cut), cut);
}

/**
 * The stored face under `ray` on the edited part's drawn `mesh` (`face` maps a drawn triangle to it) and where: the
 * nearest hit that is neither a hidden face nor cut away by `planes`, as the view draws it. Null where there is none.
 */
export function faceUnder(
  mesh: THREE.Object3D,
  ray: THREE.Ray,
  face: (drawn: number) => number | undefined,
  hidden: (face: number) => boolean,
  planes: readonly THREE.Plane[],
): { face: number; point: api.Vec3 } | null {
  mesh.updateMatrixWorld(true);
  const caster = new THREE.Raycaster();
  caster.ray.copy(ray);
  const kept = keptBy(planes);
  for (const h of caster.intersectObject(mesh, false)) {
    if (h.faceIndex === undefined || h.faceIndex === null) continue;
    const f = face(h.faceIndex);
    if (f === undefined || hidden(f) || !kept([h.point.x, h.point.y, h.point.z])) continue;
    return { face: f, point: [h.point.x, h.point.y, h.point.z] };
  }
  return null;
}

/**
 * An edges-mode box, as Blender's: the edges wholly inside the box with both ends in sight (inBox); when there are
 * none, the edges crossing the box with both ends in sight, so a box drawn across a long edge still takes it. Under the
 * view's cut (`cut`) each edge is its kept segment, in both tests.
 */
export function boxEdges(
  t: Topology,
  box: readonly [number, number, number, number],
  project: (p: api.Vec3) => readonly [number, number],
  visible: (point: number) => boolean,
  cut: KeptCut | null = null,
): number[] {
  const whole = inBox('edges', t, box, project, visible, undefined, cut);
  if (whole.length) return whole;
  const drawn = drawnPlaces(t);
  const [x0, x1] = box[0] <= box[2] ? [box[0], box[2]] : [box[2], box[0]];
  const [y0, y1] = box[1] <= box[3] ? [box[1], box[3]] : [box[3], box[1]];
  const at = new Map<number, readonly [number, number]>();
  const screen = (i: number): readonly [number, number] => {
    let s = at.get(i);
    if (!s) at.set(i, (s = project((drawn?.points ?? t.points)[i]!)));
    return s;
  };
  if (drawn) {
    // A body's line crosses the box where one of the stretches it is drawn in does.
    return t.edges.flatMap((_, e) => {
      for (let k = drawn.from[e]!; k + 1 < drawn.from[e + 1]!; k++) {
        const seg = cut ? cut.segment(k, k + 1) : null;
        if (cut && !seg) continue;
        const [p, q] = seg ? [project(seg[0]), project(seg[1])] : [screen(k), screen(k + 1)];
        if (segmentMeetsBox(p, q, x0, y0, x1, y1)) return lineInSight(drawn, e, visible) ? [e] : [];
      }
      return [];
    });
  }
  return t.edges.flatMap(([a, b], e) => {
    // Under the view's cut, only the edge's kept segment can cross the box.
    const seg = cut ? cut.segment(a, b) : null;
    if (cut && !seg) return [];
    const [p, q] = seg ? [project(seg[0]), project(seg[1])] : [screen(a), screen(b)];
    return segmentMeetsBox(p, q, x0, y0, x1, y1) && visible(a) && visible(b) ? [e] : [];
  });
}

/**
 * A press on element `element` of the select mode (null: none under it): picked when the pick holds it, or its mirror
 * on the kept half with live symmetry on (EditSelection.holds). In points mode that is one of the picked points. `far`:
 * it lies on the half live symmetry replaces, so a Tweak there is mirrored onto the pick (tweakSide).
 */
export function elementTargetOf(sel: EditSelection, element: number | null): ElementTarget | null {
  return element === null ? null : { element, picked: sel.holds(element), far: sel.onFarHalf(element) };
}

/**
 * The faces of `part` (its faces as edit mode has them) that Hide takes for pick `s`, ascending, leaving out those hidden
 * already. H: the faces the picked elements reach (a point or edge reaches every face using it). Shift+H (`unpicked`):
 * the faces the unpicked shown elements reach, except those the picked ones reach. In faces mode that is Blender's Hide
 * Unselected; in points and edges mode Blender would also hide a face with any unpicked corner, and the picked points
 * would go with it, since a point here is shown only through its faces, so the faces round the pick stay shown.
 */
export function facesToHide(part: api.Part, s: EditSelection, unpicked: boolean): number[] {
  const picked = s.elements();
  const elements = unpicked ? s.unpicked() : picked;
  if (!elements) return [];
  const keep = unpicked && picked ? new Set(api.facesOfElements(part, picked)) : null;
  return api.facesOfElements(part, elements).filter((f) => !s.isHidden('faces', f) && !keep?.has(f));
}

/** A Select-tool tweak on an element not picked: it replaces the pick, as a click on it would. */
export function pickForTweak(sel: EditSelection, element: number): void {
  sel.click(element, false);
}

/** How near another path's end, in pixels, a dragged end joins it. */
const JOINT_PX = 10;
/** How near its rim, in pixels, a click opens a cut: as near as a point or an edge is taken (nearestElement). */
const RIM_PX = 12;
/** How long the cuts of loop cut's hover on a body may take to be made: those not made by then aren't drawn. */
const HOVER_MS = 40;

/**
 * The part Tab opens edit mode on: the active part of the selection `ids` when it is one of the 4 editable kinds
 * (`list`, `quad`, `state`, `path`), else what to say instead (TEXT.model.editNeedsOne with no part, its key from
 * `keymap`; editWrongType naming any other, with its name from companion `c`).
 */
export function editTarget(d: api.Design, ids: readonly number[], active: number | null, keymap: readonly Binding[] = KEYMAP, c: api.Companion = api.EMPTY_COMPANION): { part: number } | { refused: string } {
  if (!ids.length || active === null) return { refused: withKeys(TEXT.model.editNeedsOne, keymap) };
  const p = rowOf(d, active);
  if (!p) return { refused: withKeys(TEXT.model.editNeedsOne, keymap) };
  if (!partCapabilities(p.type).canEdit) return { refused: TEXT.model.editWrongType(rowLabel(p, c)) };
  return { part: p.id };
}

/** Part `id` as the status bar names it (rowLabel, 'Bridge (Hull #3)'); its bare number once it is gone. */
function labelOf(host: DocumentHost, id: number): string {
  const p = rowOf(host.design, id);
  return p ? rowLabel(p, host.companion) : TEXT.parts.gone;
}

/** The active state id stored on a `state` part (Door, LandingGear, Lift, Turret); undefined for other kinds. */
function activeStateOf(d: api.Design, id: number): number | undefined {
  const p = api.getPart(d, id);
  if (!p || p.kind !== 'state') return undefined;
  return api.storedStates(d, id)?.current;
}

/**
 * The faces edit mode works on for part `id`: for a list or quad part, the ones the game draws (or stored ones); for a
 * state part, its active state's faces (`state` when given); for a path, an empty list whose welded view is its two ends.
 */
function facesOfPart(d: api.Design, id: number, state?: number): readonly api.Face[] | null {
  const p = rowOf(d, id);
  if (!p) return null;
  const caps = partCapabilities(p.type);
  if (!caps.canEdit) return null;
  if (caps.isPathEditable) return endsAsFaces(d, id);
  if (caps.isStateEditable) {
    const st = state ?? activeStateOf(d, id);
    if (st !== undefined) return api.stateShownFaces(d, id, st)?.faces ?? api.facesOf(d, id, st);
    return api.facesOf(d, id);
  }
  return api.shownFaces(d, id)?.faces ?? api.facesOf(d, id);
}

/** By the path, which a step that leaves it alone keeps, so that its list stays the same one too. */
const pathFaces = new WeakMap<api.Part, readonly api.Face[]>();
function endsAsFaces(d: api.Design, id: number): readonly api.Face[] | null {
  const p = api.getPart(d, id);
  const ends = p && api.pathEnds(d, id);
  if (!p || !ends) return null;
  let list = pathFaces.get(p);
  if (!list) {
    pathFaces.set(p, (list = []));
    adoptEnds(list, ends);
  }
  return list;
}

/**
 * api.hiddenFaceIndices with no part sent to the core: which faces the companion's hidden ones `stored` hide, ascending.
 * `corners` are the part's (questions.corners), three numbers each; `tris`, each face's count of triangles. A face is known
 * by its corners' slots, a slot being the first stored corner within the weld's distance.
 */
export function hiddenAmong(stored: readonly (readonly api.Vec3[])[], corners: Float64Array, tris: readonly number[]): number[] {
  const find = new api.PointLookup(stored.flat().map((at, value) => ({ at, value })), api.FUZZ, { first: true });
  const keyOf = (points: Iterable<readonly number[]>): string | null => {
    const slots = new Set<number>();
    for (const p of points) {
      const s = find.near(p);
      if (s === undefined) return null;
      slots.add(s);
    }
    return [...slots].sort((a, b) => a - b).join(',');
  };
  const keys = new Set(stored.map(keyOf));
  let at = 0;
  return tris.flatMap((n, f) => {
    const from = at;
    at += 9 * n;
    const k = keyOf(Array.from({ length: 3 * n }, (_, i) => corners.subarray(from + 3 * i, from + 3 * i + 3) as unknown as readonly number[]));
    return k !== null && keys.has(k) ? [f] : [];
  });
}

type Px = [number, number];

/**
 * The lines loop cut would cut across `ring` (core's faceLoop through `edge`, face indices of `t`), for `cuts`: each
 * face of the ring with four points on its outline (a quad, or one of several stored faces) is crossed from one side to the one
 * across from it, starting at `edge` and walking both ways round. A cut sits at each of `count` even places along the
 * crossed edges, or at `at` measured from `edge`'s first end (t.edges[edge][0]), as core's loop cut measures it.
 */
export function loopCutLines(t: Topology, ring: readonly number[], edge: number, cuts: LoopCuts): [api.Vec3, api.Vec3][] {
  const inRing = new Set(ring);
  const side = (a: number, b: number): string => (a < b ? `${a},${b}` : `${b},${a}`);
  // Each ring face's quad as its points in order round it, by the face's number: a face with four points on its outline.
  const quads = new Map<number, readonly number[]>();
  for (const f of ring) {
    const n = t.face[f];
    if (n === undefined || quads.has(n) || pointsOfFace(t, n).length !== 4) continue;
    const next = new Map<number, number[]>();
    for (const e of edgesOfFace(t, n)) {
      const [x, y] = t.edges[e]!;
      next.set(x, [...(next.get(x) ?? []), y]);
      next.set(y, [...(next.get(y) ?? []), x]);
    }
    const round = [pointsOfFace(t, n)[0]!];
    while (round.length < 4) {
      const to = next.get(round[round.length - 1]!)?.find((p) => !round.includes(p));
      if (to === undefined) break;
      round.push(to);
    }
    if (round.length === 4) quads.set(n, round);
  }
  const holders = new Map<string, number[]>();
  for (const [k, q] of quads) for (let i = 0; i < 4; i++) {
    const key = side(q[i]!, q[(i + 1) % 4]!);
    holders.set(key, [...(holders.get(key) ?? []), k]);
  }
  const at = (a: number, b: number, f: number): api.Vec3 => {
    const [p, q] = [t.points[a]!, t.points[b]!];
    return [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f, p[2] + (q[2] - p[2]) * f];
  };
  const n = Math.max(1, Math.round(cuts.count ?? 1));
  const places = cuts.at !== undefined ? [cuts.at] : Array.from({ length: n }, (_, k) => (k + 1) / (n + 1));
  const lines: [api.Vec3, api.Vec3][] = [];
  const seen = new Set<number>();
  const [ea, eb] = t.edges[edge] ?? [-1, -1];
  for (const first of holders.get(side(ea, eb)) ?? []) {
    let unit: number | undefined = first;
    let [a, b] = [ea, eb];
    while (unit !== undefined && !seen.has(unit)) {
      seen.add(unit);
      const q = quads.get(unit)!;
      const i = q.findIndex((x, j) => side(x, q[(j + 1) % 4]!) === side(a, b));
      if (i < 0) break;
      // Across the quad: a's side runs to q[i + 3] or q[i + 2], whichever is joined to it, b's to the other.
      const [p0, p1] = q[i] === a ? [q[(i + 3) % 4]!, q[(i + 2) % 4]!] : [q[(i + 2) % 4]!, q[(i + 3) % 4]!];
      for (const f of places) lines.push([at(a, b, f), at(p0, p1, f)]);
      [a, b] = [p0, p1];
      const from: number = unit;
      unit = holders.get(side(a, b))?.find((u) => u !== from && !seen.has(u));
    }
  }
  return lines;
}

/**
 * Loop cut's hover: the edge under the pointer, the face loop core gives through it (asked once each time the pointer
 * comes over another edge, never per move), and the cut drawn across it for the panel's cuts. An answer for an edge the
 * pointer has left, or for a part changed since, is dropped.
 */
export class LoopHover {
  private now: number | null = null;
  private ring: { edge: number; faces: readonly number[]; t: Topology } | null = null;

  constructor(
    private readonly o: {
      ask(edge: number): Promise<PickAnswer>;
      draw(lines: [api.Vec3, api.Vec3][] | null): void;
      topology(): Topology | null;
      cuts(): LoopCuts;
      /** The cut through an edge of a body, as the core would make it: its lines are curves. */
      body?(edge: number, cuts: LoopCuts): [api.Vec3, api.Vec3][];
    },
  ) {}

  /** The edge the pointer is over, or null. */
  get edge(): number | null {
    return this.now;
  }

  /** The pointer over edge `edge` (null: over none). */
  over(edge: number | null): void {
    if (edge === this.now) return;
    this.now = edge;
    this.ring = null;
    this.o.draw(null);
    const t = this.o.topology();
    if (edge === null || !t) return;
    if (t.curves) {
      this.ring = { edge, faces: [], t };
      return this.redraw();
    }
    void this.o.ask(edge).then((a) => {
      if (this.now !== edge || this.o.topology() !== t) return;
      if (a.ok && 'faces' in a) this.ring = { edge, faces: a.faces, t };
      this.redraw();
    });
  }

  /** The loop drawn again for the cuts as they are now, asking nothing. */
  redraw(): void {
    const r = this.ring;
    const lines = !r ? [] : r.t.curves ? (this.o.body?.(r.edge, this.o.cuts()) ?? []) : loopCutLines(r.t, r.faces, r.edge, this.o.cuts());
    this.o.draw(lines.length ? lines : null);
  }
}

/**
 * What hiding takes of a body, as facesToHide does of a part: the areas that the pick reaches (a point or line reaches every area round it), or with
 * `unpicked` those that the elements not picked reach and the picked ones don't. By place, without those hidden already.
 */
export function areasToHide(s: EditSelection, unpicked: boolean): number[] {
  const t = s.topology;
  const on = new Set(s.picked);
  const parts = (f: number): readonly number[] => (s.mode === 'faces' ? [f] : s.mode === 'edges' ? edgesOfFace(t, f) : pointsOfFace(t, f));
  return t.faces.flatMap((_, f) => (!s.isHidden('faces', f) && parts(f).some((x) => on.has(x)) !== unpicked ? [f] : []));
}

/** Each Delete menu entry but Collapse: the kind it reads the pick as, and whether it deletes (or dissolves). */
const DELETE_KINDS: Record<Exclude<DeleteId, 'collapse'>, readonly [ElementMode, boolean]> = {
  points: ['points', true],
  edges: ['edges', true],
  faces: ['faces', true],
  dissolvePoints: ['points', false],
  dissolveEdges: ['edges', false],
  dissolveFaces: ['faces', false],
};

export class EditMode implements ElementPress, ToolEdit {
  private sel: EditSelection | null = null;
  private faces: readonly api.Face[] | null = null;
  /** The active state being edited when open on a `state` part (Door, LandingGear, Lift, Turret). */
  private activeState: number | undefined = undefined;
  private unsub: () => void = () => undefined;
  private readonly overlay: EditOverlay;
  /** What is worked on while the open part keeps its points, lines and areas: every step goes out by its `commits`. */
  readonly body: BodyState;
  /** How a drag of any tool on it is drawn. */
  readonly bodyDrag: BodyDrag;
  private readonly menu = new FloatingMenu();
  private readonly listeners = new Set<() => void>();
  /**
   * The header's Correct UVs: while on, a confirmed G, R or S slides the points over the texture (moveElements' uv:
   * 'correct'). Off when the window opens and kept while it stays open, whichever design is in it: it is how the user
   * edits, not part of the design, so the companion doesn't keep it.
   */
  correctUvs = false;
  /** Whether the lines inside faces are drawn (Show Triangles), for the window. */
  showTriangles = false;
  /** The confirmed G, R and S of this visit, so the pick follows its points through them, their undo and redo. */
  readonly moves = new MoveMemory();
  /** The worker's mark of the design as the last step left it, to tell a move's own step, undo and redo apart. */
  private lastMark = '';
  /** The companion's hidden faces of the edited part as last drawn (the stored list), to tell a companion step from a shape change. */
  private hiddenStored: unknown = undefined;
  /** What the game's rules have against the edited part's shape, marked in the view. */
  private readonly troubles: PartTroubles;
  /** Follows the display modes while edit mode is on: a part of the game's side keeps its points over the ship. */
  private offDisplay: () => void = () => undefined;
  /** Show Hidden sent and not yet landed: the faces it shows, picked once they are shown (Blender's Reveal). */
  private revealing: { s: EditSelection; faces: readonly number[] } | null = null;

  constructor(
    private readonly o: {
      pane: ViewPane;
      host: () => DocumentHost;
      parts: Selection;
      status: StatusFn;
      tell(): void;
      units(): Units;
      /** The effective keymap now: the keys its refusals and menus name. */
      keymap(): readonly Binding[];
    },
  ) {
    this.overlay = new EditOverlay(o.pane.scene);
    this.body = new BodyState({ host: o.host, enter: (part) => this.openOn(part) });
    this.bodyDrag = new BodyDrag({
      state: this.body, scene: o.pane.scene, invalidate: () => o.pane.viewport.invalidate(), element: o.pane.element,
      hidden: () => new Set(this.sel?.hiddenFaces.map((f) => this.sel!.topology.areas?.[f] ?? 0)), links: () => o.host().companion,
    });
    this.body.onChange((what) => {
      if (what === 'ahead') this.drawAhead();
      else if (what === 'subject') this.turnTo();
    });
    this.troubles = new PartTroubles({ view: o.pane, host: o.host });
    this.loopHover = new LoopHover({
      ask: (edge) => this.askLoop(edge),
      draw: (lines) => {
        // With live symmetry on, the cut shows on both halves, as the edit makes it. On a body the edit has made both.
        const sym = this.sel?.topology.curves ? undefined : this.mirror();
        if (lines && sym) lines = [...lines, ...lines.map(([a, b]): [api.Vec3, api.Vec3] => [api.mirrorPoint(a, sym), api.mirrorPoint(b, sym)])];
        this.overlay.cuts(lines);
        // Only for the smoke test: how many lines loop cut's hover draws.
        const el = this.o.pane.element;
        if (lines) el.dataset.loopCut = String(lines.length);
        else delete el.dataset.loopCut;
        this.o.pane.viewport.invalidate();
      },
      topology: () => this.sel?.topology ?? null,
      cuts: () => this.loopCuts,
      body: (edge, cuts) => this.cutThrough(edge, cuts),
    });
  }

  /** Loop cut's hover, and the cuts it draws (the panel's count or place along the edge). */
  private readonly loopHover: LoopHover;
  private loopCuts: LoopCuts = { count: 1 };

  get on(): boolean {
    return this.sel !== null;
  }

  get selection(): EditSelection | null {
    return this.sel;
  }

  /** The part being edited, or null in object mode. */
  get part(): number | null {
    return this.sel?.part ?? null;
  }

  /** Told when edit mode opens or closes, and when the select mode changes. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** Capabilities of the currently edited part, or null in object mode. */
  private get caps(): PartCapabilities | null {
    const p = this.sel && rowOf(this.o.host().design, this.sel.part);
    return p ? partCapabilities(p.type) : null;
  }
  /** Whether the edited part is a path, ladder, or fence, which has ends and no faces. */
  private get onPath(): boolean {
    return this.caps?.isPathEditable === true;
  }
  /** Whether the edited part is a single-quad part (transform only). */
  get onQuad(): boolean {
    return this.caps?.kind === 'quad';
  }
  /** Whether the edited part is a state part (Door, LandingGear, Lift, Turret). */
  get onState(): boolean {
    return this.caps?.isStateEditable === true;
  }
  /** Whether topology-mutating tools are allowed on the edited part. */
  get canEditTopology(): boolean {
    return this.caps?.canEditTopology === true;
  }
  /** The active state id when editing a state part; undefined otherwise. */
  get editingState(): number | undefined {
    return this.activeState;
  }
  /** Refusal message when topology editing isn't allowed on the current part, else null. */
  private topologyRefusal(): string | null {
    if (this.onPath) return TEXT.interior.gameParts.pathOnly;
    if (this.onQuad) return TEXT.model.quadNoTopology;
    return null;
  }
  /** Whether the pick is a path's ends, which have nothing to slide along. */
  get onEnds(): boolean {
    return this.onPath;
  }
  /** Whether the edited part is one of the game's side, seen and picked through the ship. */
  private get seenThrough(): boolean {
    return this.sel !== null && this.o.pane.scene.gameSide(this.sel.part) !== null;
  }

  /** On: needs one part with points active (TEXT.model.editNeedsOne / editWrongType(label)); off: back to object mode, the part still selected. */
  toggle(): void {
    if (this.on) return this.leave();
    const d = this.o.host().design;
    // With no part picked, what else is: a room opens its Room part (session-subject.ts).
    const t = (this.o.parts.ids.length ? null : subjectSource()?.shape()) ?? editTarget(d, this.o.parts.ids, this.o.parts.active, this.o.keymap(), this.o.host().companion);
    if ('refused' in t) return this.o.status(t.refused, 'problem');
    this.enter(t.part);
  }

  /** Switches to select mode `mode` (the header's buttons and 1, 2, 3). */
  setMode(mode: ElementMode): void {
    if (!this.sel || this.sel.mode === mode) return;
    this.sel.setMode(mode);
    this.changed();
  }

  /** What the worker is told: the part, the mode, the selector and its count; null in object mode or with nothing picked. */
  elementsView(): NonNullable<WindowView['selection']['elements']> | null {
    const s = this.sel;
    // Of a body that made a cut nothing is the part's, so there is no name for it that an edit of the part takes.
    const selector = s && !isCutter(s.topology) ? s.elements() : null;
    if (!s || !selector) return null;
    return { part: s.part, mode: s.mode, selector: selector as api.MeshElements, count: s.pickedCount };
  }

  /**
   * Edit mode drawn over a fresh scene (the overlay is the scene's), with the welded view built. Core's loop view is
   * built in the document worker, which answers the loops and Select Similar (it is told the part here).
   */
  private enter(id: number): void {
    const d = this.o.host().design;
    const state = activeStateOf(d, id);
    const faces = facesOfPart(d, id, state);
    if (!faces) return this.o.status(TEXT.model.editWrongType(labelOf(this.o.host(), id)), 'problem');
    this.activeState = state;
    this.faces = faces;
    this.moves.clear();
    this.lastMark = this.o.host().mark;
    this.follow(id);
    this.sel = new EditSelection(id, this.topologyNow(d, id, faces));
    this.hiddenStored = this.storedHidden(id);
    this.hiddenNow = this.hiddenOf(d, id, faces);
    this.sel.setHidden(this.hiddenOn(this.sel.topology));
    this.drawHidden();
    // From here the worker welds the part after each step that changes it, so the page doesn't (onPartChanged).
    this.o.host().tell({ type: 'editing', part: id });
    this.unsub = this.sel.onChange(() => this.picked());
    this.offDisplay = this.o.pane.scene.onDisplay(() => this.overlayDepth());
    this.syncMirror();
    const row = rowOf(d, id);
    this.troubles.open(row && hasRules(row.typeName) ? id : null);
    this.troubles.shaped(faces);
    this.followPath(d);
    this.picked();
    this.changed();
    if (this.onPath) this.o.status(TEXT.interior.gameParts.pathEnds);
    else if (this.onQuad) this.o.status(TEXT.model.quadNoTopology);
    else if (this.body.room?.record.seen.kind === 'run') this.o.status(TEXT.interior.shapeRoom.hallway);
    else this.o.status(TEXT.model.editHint);
    this.offLook = this.body.room ? this.o.pane.onDraw(() => this.look()) : () => undefined;
  }

  /** What is picked on: a body's points, lines and areas while the part has a net, else the part's faces welded. */
  private topologyNow(d: api.Design, id: number, faces: readonly api.Face[]): Topology {
    return this.body.topology ?? topologyOfPart(d, id, faces);
  }

  /** Tells the body of the open part and of each step. What it answers by a change of its subject is taken up by the caller, with the pick. */
  private follow(part: number | null): void {
    this.following = true;
    try {
      this.body.follow(part);
    } finally {
      this.following = false;
    }
  }
  private following = false;

  /** Opens on part `part`, from another one or from object mode (BodyState.open). */
  private openOn(part: number): void {
    this.leave();
    this.o.parts.click(part);
    this.toggle();
  }

  // ---------------------------------------------------------------- a room, seen from inside

  private offLook: () => void = () => undefined;
  private nearNow: NearAreas | null = null;
  /** What `nearNow` was found on: a step makes another net. */
  private nearOn: Topology | null = null;

  /** Before each draw of a room that is shaped: the walls between the viewer and the room are left out, and others are when the camera went round it. */
  private look(): void {
    const s = this.sel;
    // While a drag draws its own copy the ones it began with stay left out.
    if (!s || this.body.ahead) return;
    const now = this.nearOf(s);
    const same = now?.key === this.nearNow?.key && this.nearOn === s.topology;
    [this.nearNow, this.nearOn] = [now, s.topology];
    if (same) return;
    this.overlay.show(s.topology, this.looked(s), s.mode, this.showTriangles);
  }

  private nearOf(s: EditSelection): NearAreas | null {
    const { view, room } = this.body;
    if (!room || !view || !s.topology.areas) return null;
    const cam = this.o.pane.viewport.placedCamera();
    const at = (v: THREE.Vector3): api.Vec3 => [v.x, v.y, v.z];
    return nearAreas(s.topology, view, 'isOrthographicCamera' in cam && cam.isOrthographicCamera ? { toward: at(new THREE.Vector3(0, 0, 1).applyQuaternion(cam.quaternion)) } : { at: at(cam.position) });
  }

  /** The pick as it is drawn: of a room without what stands between it and the viewer. */
  private looked(s: EditSelection): ShownPick {
    if (this.nearOn !== s.topology) [this.nearNow, this.nearOn] = [this.nearOf(s), s.topology];
    const near = this.nearNow;
    if (!near?.areas.size) return s;
    return { picked: s.picked, active: s.active, hiddenFaces: [...new Set([...s.hiddenFaces, ...near.areas])].sort((a, b) => a - b), isHidden: (mode, i) => s.isHidden(mode, i) || near.isNear(mode, i) };
  }

  /** Whether an element stands between the viewer and the room that is shaped, so that no click takes it. */
  private isNear(mode: ElementMode, i: number): boolean {
    return this.body.room !== null && (this.nearNow?.isNear(mode, i) ?? false);
  }

  /** The body that is worked on is another one now, by a click or from the list of cuts: nothing of it is picked yet. */
  private turnTo(): void {
    const s = this.sel;
    if (!s || this.following || !this.faces) return;
    const next = this.topologyNow(this.o.host().design, s.part, this.faces);
    this.loopHover.over(null);
    this.menu.close();
    this.quiet = true;
    try {
      s.none();
      s.carryTo(next, undefined, this.hiddenOn(next));
    } finally {
      this.quiet = false;
    }
    const t = TEXT.model.body.edit;
    this.o.status(isCutter(next) ? t.cutOpened : t.bodyAgain);
    this.changed();
  }

  /** The overlay on a body as a drag has it, the pick on the same points, lines and areas; or as the ship has it, once the drag is over. */
  private drawAhead(): void {
    const s = this.sel;
    if (!s?.topology.ids || this.following) return;
    const view = this.body.aheadView;
    if (!view) this.overlay.show(s.topology, this.looked(s), s.mode, this.showTriangles);
    else {
      // The pick goes along as it will through the step.
      const t = bodyTopology(view, { of: s.topology.of });
      const there = new EditSelection(s.part, s.topology, s.mode);
      there.setMany(s.picked, 'replace');
      const areas = new Map(t.areas!.map((id, i) => [id, i]));
      there.carryTo(t, undefined, s.hiddenFaces.flatMap((f) => areas.get(s.topology.areas![f]!) ?? []));
      const [was, now] = s.mode === 'points' ? [s.topology.ids.points, t.ids!.points] : s.mode === 'edges' ? [s.topology.ids.lines, t.ids!.lines] : [s.topology.areas!, t.areas!];
      const active = s.active === null ? -1 : Array.from(now).indexOf(was[s.active]!);
      this.overlay.show(t, {
        picked: there.picked, active: active < 0 ? null : active, hiddenFaces: there.hiddenFaces, isHidden: (mode, i) => there.isHidden(mode, i),
      }, s.mode, this.showTriangles);
    }
    this.o.pane.viewport.invalidate();
  }

  /** The overlay hides behind the faces as the display mode has it, but over the game's side, a translucent window, or a body that made a cut, never. */
  private overlayDepth(): void {
    const isWindow = this.sel !== null && rowOf(this.o.host().design, this.sel.part)?.typeName === 'Window';
    this.overlay.setDepthTest(!this.seenThrough && !isWindow && !(this.sel && isCutter(this.sel.topology)) && overlayDepthTest(this.o.pane.scene.display));
  }

  /** Highlights the point, edge or face currently under `px` (null: clear). Returns true when the highlight changed. */
  hoverAt(px: Px | null): boolean {
    if (!this.sel || this.loopHover.edge !== null) return this.overlay.setHover(null);
    return this.overlay.setHover(px ? this.elementAt(px) : null);
  }

  /** The ends of the other paths, for the edited one's to join: worked out once for each step, compared on screen as an end is dragged. */
  private followPath(d: api.Design): void {
    const s = this.sel;
    const ends = s && this.onPath ? api.pathEnds(d, s.part) : null;
    if (!s || !ends) return setOpenPath(null);
    const others = partRows(d).flatMap((p) => (partCapabilities(p.type).isPathEditable && p.id !== s.part ? (api.pathEnds(d, p.id) ?? []) : []));
    const { viewport } = this.o.pane;
    setOpenPath({
      part: s.part,
      t: s.topology,
      ends,
      joint: (q) => {
        if (!others.length || !viewport.inFront(q)) return null;
        const at = viewport.project(q);
        let best: api.Vec3 | null = null;
        let least = JOINT_PX;
        for (const e of others) {
          const px = viewport.inFront(e) ? viewport.project(e) : null;
          const far = px ? Math.hypot(px[0] - at[0], px[1] - at[1]) : Infinity;
          if (far <= least) [best, least] = [e, far];
        }
        return best;
      },
    });
  }

  /** Back to object mode; the part stays selected. `say` replaces the status line. */
  private leave(say = ''): void {
    if (!this.sel) return;
    // Object mode draws every face.
    this.o.pane.scene.setHiddenFaces(this.sel.part, null);
    this.hiddenStored = undefined;
    this.hiddenNow = [];
    this.hiddenSet = null;
    this.revealing = null;
    this.unsub();
    this.unsub = () => undefined;
    this.sel = null;
    this.offLook();
    this.offLook = () => undefined;
    this.nearNow = this.nearOn = null;
    this.follow(null);
    this.troubles.open(null);
    this.offDisplay();
    this.offDisplay = () => undefined;
    setOpenPath(null);
    this.mirrored = undefined;
    this.activeState = undefined;
    this.faces = null;
    this.moves.clear();
    this.o.host().tell({ type: 'editing', part: null });
    this.loopHover.over(null);
    this.cancelGestures();
    this.overlay.clear();
    // Told first: a hull tool closing with the mode clears its own hint, so the line said here comes after it.
    this.changed();
    this.o.status(say);
    this.o.pane.viewport.invalidate();
  }

  /**
   * Draws the overlay's points at `p` during a G, R or S preview (ElementPreview.positions); null puts them back.
   * `moved` is ElementPreview.movedSides().
   */
  /** The faces that fold once the welded points `points` leave their planes, asked as a drag starts; null for none. */
  foldsAhead(points: readonly number[]): FoldsShown | null {
    const s = this.sel;
    // A body's areas bend in place of folding.
    if (!s || this.onPath || !points.length || s.topology.areas) return null;
    const host = this.o.host();
    const at = points.map((i) => [...s.topology.points[i]!] as api.Vec3);
    try {
      const folds = questions.folds({ design: host.design, companion: host.companion }, s.part, { points: at });
      return folds?.faces.length ? folds : null;
    } catch (e) {
      // Without them the drag shows the faces bending, and the step folds them all the same.
      if (e instanceof Error && e.name === 'SohError') return null;
      throw e;
    }
  }

  previewPositions(p: Float32Array | null, moved?: { plusX: number; minusX: number }, folded?: Folded | null): void {
    this.overlay.setPositions(p, folded);
    const s = this.sel;
    if (s && this.faces && this.troubles.watching) this.troubles.shaped(p ? facesAt(this.faces, s.topology, p) : this.faces);
    const el = this.o.pane.element;
    if (!p || !moved) return void delete el.dataset.previewMoved;
    // Only for the smoke test, which has no other way to see the preview: counted over the pick alone, written on change.
    const said = JSON.stringify(moved);
    if (el.dataset.previewMoved !== said) el.dataset.previewMoved = said;
  }

  /** The live symmetry of the design's parts, as the companion holds it: what every hand edit on a part is wrapped by. */
  live(): api.Companion['symmetry'] {
    return this.o.host().companion.symmetry;
  }

  /** The linked duplicates of the design's parts, as the companion holds them: an edit on one is carried to the rest (api.handEdits). */
  links(): api.Companion['links'] {
    return this.o.host().companion.links;
  }

  /**
   * With live symmetry on the edited part, picks on the half the next rebuild replaces are taken as their mirror on
   * the kept half (mirrorPick), so the selection shows there, as Blender's X-Mirror acts on the counterpart. Not on a
   * body: its tools do both halves, whichever is picked, so what was clicked stays picked.
   */
  private syncMirror(): void {
    const s = this.sel;
    if (!s) return;
    const sym = this.live()[String(s.part)];
    if (sym === this.mirrored) return;
    this.mirrored = sym;
    s.setMirror(sym ? (mode, i) => (s.topology.areas ? i : mirrorPick(s.topology, mode, i, sym)) : null);
  }
  /** The live symmetry the pick follows now (syncMirror). */
  private mirrored: api.LiveSymmetry | undefined = undefined;

  /** The clip planes G, R and S keep the edited part's seam points on (Task 12: its live symmetry plane). */
  clip(): api.SymmetrySpec[] {
    const s = this.sel;
    const l = s ? this.live()[String(s.part)] : undefined;
    return l ? [{ axis: l.axis, at: l.at, keep: l.keep }] : [];
  }

  /**
   * The edited part's live symmetry plane, or undefined: the G, R and S preview moves each kept-half point's mirror
   * partner with it (ElementPreview), so both halves show the move while dragging.
   */
  mirror(): api.MirrorPlane | undefined {
    const s = this.sel;
    return s ? this.live()[String(s.part)] : undefined;
  }

  /** Leaves edit mode without a word: a new design was opened. */
  reset(): void {
    this.leave();
  }

  /** While set, a pick change redraws and tells the worker but leaves the status line alone (Claude's words are there). */
  private quiet = false;

  /** The pick changed: redraw, say how many, tell the worker. */
  private picked(): void {
    const s = this.sel;
    if (!s) return;
    this.overlay.show(s.topology, this.looked(s), s.mode, this.showTriangles);
    this.overlayDepth();
    const words = s.topology.areas ? TEXT.model.body.edit.picked : TEXT.model.picked;
    if (!this.quiet) this.o.status(words(labelOf(this.o.host(), s.part), s.pickedCount, s.mode));
    this.showState();
    this.o.tell();
    this.o.pane.viewport.invalidate();
  }

  private changed(): void {
    this.showState();
    this.o.tell();
    for (const fn of [...this.listeners]) fn();
  }

  /** Read by the smoke test: the mode, the part, the select mode, how many are picked and what is drawn. */
  private showState(): void {
    const el = this.o.pane.element;
    const s = this.sel;
    el.dataset.mode = s ? 'edit' : 'object';
    if (!s) {
      delete el.dataset.edit;
      return;
    }
    el.dataset.edit = JSON.stringify({ part: s.part, mode: s.mode, picked: s.pickedCount, drawn: this.overlay.drawn });
  }

  /**
   * After any step on the design (the user's, Claude's, an undo): the pick is carried to the part's new welded view,
   * or, with the part gone, the view goes back to object mode and says so (TEXT.model.partGone), as it does with the
   * part hidden or locked (TEXT.model.leftHidden: by hand, by Claude or by an undo). `quiet`: the status
   * line keeps what is there (what Claude said about its step) instead of the count.
   *
   * The new welded view is the one the document worker sent with the step (DocumentHost.weld), so a step on a big part
   * doesn't hold the page while it welds (about 300 ms at 50 000 triangles); the page welds only when none came. Core's
   * loop cache isn't warmed after a step: on a big part that costs as much again, so the first loop after a step
   * builds it instead.
   */
  onPartChanged(d: api.Design, quiet = false, by: 'user' | 'claude' = 'claude', inPlace = this.o.host().inPlace): void {
    const s = this.sel;
    if (!s) return;
    // A confirmed G, R or S, its undo or its redo: where its points went, so the pick follows them (MoveMemory); the
    // undo of a merge: the pick from before it, taken again by position.
    const host = this.o.host();
    const now = host.mark;
    // A save's own change in place (the hull volume it stores) is no step: the moves that ended there end at its new mark.
    if (inPlace) this.moves.renamed(this.lastMark, now);
    const step = inPlace ? undefined : this.moves.stepped(this.lastMark, now, by);
    this.lastMark = now;
    const state = activeStateOf(d, s.part);
    this.activeState = state;
    const faces = facesOfPart(d, s.part, state);
    if (!faces || (!faces.length && !this.onPath && !this.onState)) return this.leave(TEXT.model.partGone);
    const part = rowOf(d, s.part);
    if (part && (part.hidden || part.locked)) return this.leave(TEXT.model.leftHidden);
    this.follow(s.part);
    // The switch may have changed in this step (by hand, by Claude or by an undo): picks follow it at once.
    this.syncMirror();
    const stored = this.storedHidden(s.part);
    // A body's net can change where its part doesn't, as when the cutter that is open is moved in the open air.
    if (faces === this.faces && this.topologyNow(d, s.part, faces) === s.topology) {
      // A step on the companion (Hide, Show, Claude's hide_elements, their undo) or on another part.
      if (stored !== this.hiddenStored) {
        this.hiddenStored = stored;
        this.hiddenNow = this.hiddenOf(d, s.part, faces);
        s.setHidden(this.hiddenOn(s.topology));
      }
      // Also after a step that drew the part afresh (a palette change draws every part again).
      this.drawHidden();
      this.reveal();
      // Another path's end may have moved.
      this.followPath(d);
      return;
    }
    // A change of shape that moved a hidden face's corners shows it again, said once (the stored faces stay, stale).
    const hiddenBefore = this.hiddenNow.length;
    const sameStored = stored === this.hiddenStored;
    this.hiddenStored = stored;
    this.hiddenNow = this.hiddenOf(d, s.part, faces);
    this.faces = faces;
    this.troubles.shaped(faces);
    // The hovered loop was the old mesh's: the next pointer move asks again.
    this.loopHover.over(null);
    const weld = this.o.host().weld;
    if (weld && weld.part === s.part) adoptTopology(faces, unpackTopology(weld));
    const next = this.topologyNow(d, s.part, faces);
    const hidden = this.hiddenOn(next);
    this.quiet = quiet;
    try {
      if (step && 'restore' in step) {
        const was = s.mode;
        this.quiet = true;
        s.carryTo(next, undefined, hidden);
        this.quiet = quiet;
        s.restore(step.restore); // tells the listener, which redraws, says the count and tells the worker
        // The pick comes back in its own select mode: the header's buttons follow.
        if (s.mode !== was) this.changed();
      } else s.carryTo(next, step?.map, hidden); // the same
    } finally {
      this.quiet = false;
    }
    this.followPath(d);
    this.drawHidden();
    if (sameStored && this.hiddenNow.length < hiddenBefore) this.o.status(TEXT.edit.hiddenShown(hiddenBefore - this.hiddenNow.length));
  }

  // ---------------------------------------------------------------- hiding (H, Shift+H, Alt+H)

  /** The companion's hidden faces of part `id` as stored: the same object while no step changed them. */
  private storedHidden(id: number): unknown {
    return this.o.host().companion.hiddenFaces?.[String(id)];
  }

  /** The faces of part `id` (its faces `faces`) the companion hides now. */
  private hiddenOf(d: api.Design, id: number, faces: readonly api.Face[]): number[] {
    const stored = this.o.host().companion.hiddenFaces?.[String(id)];
    return stored?.length ? hiddenAmong(stored, questions.corners({ design: d, companion: api.EMPTY_COMPANION }, id), faces.map((f) => f.tris.length)) : [];
  }

  /** The part's hidden faces, by the stored ones (hiddenOf). */
  private hiddenNow: readonly number[] = [];

  /** Those of topology `t` that are hidden: the same, or of a body the areas of which nothing shows in the part. */
  private hiddenOn(t: Topology): number[] {
    if (!t.areas) return [...this.hiddenNow];
    if (!this.hiddenNow.length) return [];
    const off = new Set(this.hiddenNow);
    return t.areas.flatMap((_, f) => {
      const on = t.stored?.[f] ?? [];
      return on.length && on.every((x) => off.has(x)) ? [f] : [];
    });
  }

  /** The hidden faces as the scene was given them last: one set for each list there was. */
  private hiddenSet: { list: readonly number[]; set: ReadonlySet<number> } | null = null;

  /** The edited part drawn without its hidden faces (nothing to do when the scene has them already). */
  private drawHidden(): void {
    const s = this.sel;
    if (!s) return;
    const list = s.topology.areas ? this.hiddenNow : s.hiddenFaces;
    if (this.hiddenSet?.list !== list) this.hiddenSet = { list, set: new Set(list) };
    this.o.pane.scene.setHiddenFaces(s.part, list.length ? this.hiddenSet.set : null);
    this.o.pane.viewport.invalidate();
  }

  /** Hide (H) or Hide Unselected (Shift+H, `unpicked`): the faces facesToHide gives, as one undo step "Hide". They leave the pick. */
  hide(unpicked = false): void {
    const s = this.sel;
    const faces = this.faces;
    if (!s || !faces || this.onPath) return;
    if (!unpicked && !s.picked.length) return this.o.status(TEXT.edit.nothingPicked, 'problem');
    const p = api.getPart(this.o.host().design, s.part);
    if (!p) return;
    const t = s.topology;
    // A hidden face is known by its corners: a body's areas by those of the stored faces on them.
    const corners = t.areas
      ? areasToHide(s, unpicked).flatMap((f) => t.stored?.[f] ?? []).map((f) => [...new Map(faces[f]!.tris.flatMap((c) => c.map(({ pos }) => [pos.join(), [...pos] as api.Vec3] as const))).values()])
      : facesToHide({ ...p, faces }, s, unpicked).map((f) => t.faces[f]!.map((i) => [...t.points[i]!] as api.Vec3));
    if (!corners.length) return;
    this.o.host().companionEdit(api.hideFaces(s.part, corners)).catch((err: unknown) =>
      this.o.status(err instanceof Error ? err.message : String(err), 'problem'),
    );
  }

  /** Show Hidden (Alt+H): the part's hidden faces shown again and picked, as Blender's Reveal does; one undo step "Show". */
  showHidden(): void {
    const s = this.sel;
    if (!s || this.storedHidden(s.part) === undefined) return;
    this.revealing = { s, faces: s.hiddenFaces };
    this.o.host().companionEdit(api.showFaces(s.part)).then(
      () => this.reveal(),
      (err: unknown) => {
        this.revealing = null;
        this.o.status(err instanceof Error ? err.message : String(err), 'problem');
      },
    );
  }

  /** Picks what Show Hidden showed, once the step has landed and they are shown (the step and its answer come in either order). */
  private reveal(): void {
    const r = this.revealing;
    if (!r) return;
    if (this.sel !== r.s) return void (this.revealing = null);
    if (r.faces.some((f) => r.s.isHidden('faces', f))) return;
    this.revealing = null;
    r.s.addFaces(r.faces);
  }

  // ---------------------------------------------------------------- the pointer

  /** The camera placed for this draw, the canvas size, and a projector to its pixels. */
  private camera(): { camera: THREE.Camera; size: readonly [number, number]; project: (p: api.Vec3) => readonly [number, number] } {
    const v = this.o.pane.viewport;
    const camera = v.placedCamera();
    const size = v.cssSize;
    const full = projector(camera, size);
    return { camera, size, project: (p) => {
      const r = full(p);
      return [r[0], r[1]];
    } };
  }

  /** In-sight test for the edited part alone (other parts don't hide its points, as in Blender's edit mode). */
  private visible(camera: THREE.Camera, size: readonly [number, number]): (point: number) => boolean {
    const r = this.o.pane.viewport.gl;
    if (!r || !this.sel) return () => true;
    const scene = this.o.pane.scene;
    return visibleTest(r, scene, camera, size, this.places(this.sel.topology), [this.sel.part], { clip: scene.clipPlanes() });
  }

  /** The places that the tests of sight and of the view's cut go by: the points, and on a body those its lines are drawn through and its areas' middles. */
  private places(t: Topology): readonly api.Vec3[] {
    return drawnPlaces(t)?.points ?? (t.points as readonly api.Vec3[]);
  }

  /** The face, or on a body the area, under `px`, and where the ray meets it; null for none, and on a body for a cut. The walls and the floor that the open cutter made are its areas. */
  private hitAt(px: Px): { face: number; point: api.Vec3 } | null {
    const s = this.sel;
    const hit = this.storedAt(px);
    if (!s?.topology.areas) return hit;
    const face = hit ? s.ofStored([hit.face])[0] : undefined;
    if (hit && face !== undefined) return { face, point: hit.point };
    // Of the open cutter what is buried or stands out is there to be taken as well, through the ship.
    const under = this.bodyDrag.cutterUnder(this.o.pane.viewport.ray(px));
    return under && !s.isHidden('faces', under.area) ? { face: under.area, point: under.point } : null;
  }

  /** Where the ray through `px` meets the edited part, and the stored face there (via the drawn map), or null: hidden faces and what the view's cut takes away are passed through, and the glass round one texture alone where something behind it shows. */
  private storedAt(px: Px): { face: number; point: api.Vec3 } | null {
    const s = this.sel;
    const mesh = s ? this.o.pane.scene.object(s.part) : null;
    const maps = s ? this.o.pane.scene.drawnMaps(s.part) : null;
    if (!s || !mesh || !maps) return null;
    const { scene, viewport } = this.o.pane;
    const off = s.topology.areas ? new Set(this.hiddenNow) : null;
    if (off && this.nearNow) for (const a of this.nearNow.areas) s.topology.stored?.[a]?.forEach((f) => off.add(f));
    const under = (through: (f: number) => boolean): ReturnType<typeof faceUnder> =>
      faceUnder(mesh, viewport.ray(px), (i) => (maps.drawnToFace[i]! >= 0 ? maps.drawnToFace[i] : undefined), (f) => (off ? off.has(f) : s.isHidden('faces', f)) || through(f), scene.clipPlanes());
    return (scene.only ? under((f) => scene.glass(s.part, f)) : null) ?? under(() => false);
  }

  /** The in-sight test for the edited part's points (boxShown). */
  private inSight(s: EditSelection, camera: THREE.Camera, size: readonly [number, number]): BoxSight {
    return boxShown(this.seenThrough || isCutter(s.topology) || picksThrough(this.o.pane.scene.display), s, () => this.visible(camera, size));
  }

  /** What the view's cut leaves of the pick's part (null with no cut). */
  private cut(): KeptCut | null {
    const planes = this.o.pane.scene.clipPlanes();
    const t = this.sel?.topology;
    return planes.length && t ? keptCut({ points: this.places(t), edges: t.edges, faces: t.faces, corners: t.corners }, planes) : null;
  }

  /** The element under `px` in the select mode, among those in sight. */
  private elementAt(px: Px, mode: ElementMode = this.sel!.mode): number | null {
    const s = this.sel!;
    const t = s.topology;
    if (mode === 'faces') return this.hitAt(px)?.face ?? null;
    const { camera, size, project } = this.camera();
    // In X-Ray and wireframe the element nearest the pointer is taken, in front or behind.
    const shown = this.inSight(s, camera, size);
    return nearestKept(mode, t, px, project, shown, (i) => !s.isHidden(mode, i) && !this.isNear(mode, i), this.cut());
  }

  /** The element under `px` in the select mode, with elementAt's rules, and whether it is picked (the view's press). */
  elementTarget(px: Px): ElementTarget | null {
    return this.sel ? elementTargetOf(this.sel, this.elementAt(px)) : null;
  }

  /** A Select-tool tweak on an element not picked: the pick becomes that element. */
  pickElement(element: number): void {
    if (this.sel) pickForTweak(this.sel, element);
  }

  /**
   * The Surface tab's face pick across parts (surface/face-pick.ts), while it shows: offered each click and box first,
   * so a click on another part's face picks that face; null on every other tab, where edit mode works on one part.
   */
  facePick: { clickAt(px: Px, shift: boolean): boolean; boxPick(b: [number, number, number, number], how: 'replace' | 'add' | 'remove'): void } | null = null;

  /** A click at `px`: picks the element there (on nothing, clears); Shift toggles. The Surface tab's face pick goes first. */
  clickAt(px: Px, shift: boolean): void {
    if (this.facePick?.clickAt(px, shift)) return;
    const s = this.sel;
    if (!s) return;
    let i = this.elementAt(px);
    const last = this.lastFaceClick;
    this.lastFaceClick = null;
    if (i === null && s.topology.areas && !shift && this.crossed(px)) {
      // On another body now, where what was clicked is picked at once. The line in the status bar says which, and stays.
      this.quiet = true;
      try {
        i = this.elementAt(px);
        if (i !== null) s.click(i, false);
      } finally {
        this.quiet = false;
      }
      return;
    }
    if (s.mode === 'faces' && i !== null) {
      if (last && performance.now() - last.at <= DOUBLE_MS && isClick(last.px, px)) return this.pickFlat(s, s.topology.areas ? (this.storedAt(px)?.face ?? null) : i, shift);
      this.lastFaceClick = { px, at: performance.now() };
    }
    s.click(i, shift);
  }

  /**
   * A click at `px` that met nothing of the body worked on: whether it was for another. The wall, the floor or the rim of a cut opens the body that made it, or says why it
   * can't be opened, the pick staying as it is; the hull goes back from there to the part's own.
   */
  private crossed(px: Px): boolean {
    const s = this.sel;
    const now = this.body.subject;
    const on = s && now ? this.body.onFaces : null;
    if (!s || !now || !on) return false;
    // Beside a line or point of the open cutter, but on it: that is no click on the hull.
    if (now.cut !== null && this.bodyDrag.cutterUnder(this.o.pane.viewport.ray(px))) return false;
    const hit = this.storedAt(px);
    const cut = (hit ? on.cut[hit.face]! : 0) || (now.cut === null ? this.rimAt(px) : 0);
    if (cut) {
      // One made with plain faces keeps nothing to open.
      if (!this.body.open({ part: s.part, cut })) this.o.status(TEXT.model.body.parts.cantOpen);
      return true;
    }
    return hit !== null && now.cut !== null && this.body.open({ part: s.part, cut: null });
  }

  /** The step of the cut whose rim, or edge between two walls, is drawn within reach of `px` and in sight; 0 for none. */
  private rimAt(px: Px): number {
    const edges = this.sel?.topology.cuts ?? [];
    if (!this.sel || !edges.length) return 0;
    const { camera, size, project } = this.camera();
    const points = edges.flatMap(({ a, b }) => [a, b]);
    const { scene, viewport } = this.o.pane;
    const planes = scene.clipPlanes();
    const mesh = { points, edges: edges.map((_, i): [number, number] => [2 * i, 2 * i + 1]), faces: [], corners: [] };
    const seen = picksThrough(scene.display) || !viewport.gl ? () => true : visibleTest(viewport.gl, scene, camera, size, points, [this.sel.part], { clip: planes });
    const e = nearestElement('edges', mesh, px, project, null, seen, RIM_PX, undefined, planes.length ? keptCut(mesh, planes) : null);
    return e === null ? 0 : edges[e]!.step;
  }

  /** Where and when the last click on a face fell, for a double click. */
  private lastFaceClick: { px: Px; at: number } | null = null;

  /** A double click on a face: the flat surface it lies in, over paint and texture borders; Shift adds it to the pick. */
  private pickFlat(s: EditSelection, face: number | null, add: boolean): void {
    const { design, companion } = this.o.host();
    const surface = face === null ? null : questions.flatSurface({ design, companion }, s.part, face);
    const faces = surface ? s.ofStored([...surface]) : [];
    if (faces.length) s.setMany(faces, add ? 'add' : 'replace');
  }

  /**
   * Alt+click (Shift adds): the loop through the edge nearest `px`; TEXT.model.noLoop when none runs there. Core works
   * the loop out in the document worker, which holds the part welded after each step (Task 10 review F-1); when its
   * design is a step ahead or behind, the page asks core itself. An answer that comes after the part changed again, or
   * after edit mode closed, is dropped.
   */
  loopAt(px: Px, add: boolean): void {
    const s = this.sel;
    if (!s) return;
    const edge = this.elementAt(px, 'edges');
    if (edge === null) return;
    const near = this.hitAt(px)?.point;
    const t = s.topology;
    const kind = s.loopKind;
    if (t.ids) {
      if (!s.takeLoop(edge, this.bodyLoop(s, edge, kind === 'faceLoop' ? 'areas' : 'lines'), add, near)) this.o.status(TEXT.model.noLoop);
      return;
    }
    void this.o.host().pick(s.part, { kind, edge: s.edgeRef(edge) }).then((a) => {
      if (this.sel !== s || s.topology !== t || s.loopKind !== kind) return;
      const took = a.ok ? s.takeLoop(edge, a, add, near) : 'stale' in a ? s.loop(edge, add, near) : false;
      if (!took) this.o.status(TEXT.model.noLoop);
    });
  }

  /** The loop through line `edge` of the body worked on: the lines it runs on into, or the areas a ring across it goes through, without those of a room that stand between it and the viewer. Empty where the core finds none. */
  private bodyLoop(s: EditSelection, edge: number, what: 'lines' | 'areas'): { edges: { a: api.Vec3; b: api.Vec3 }[] } | { faces: number[] } {
    const [t, shape] = [s.topology, this.body.shape];
    let ids: readonly number[] = [];
    try {
      if (shape && t.ids) ids = api.bodyLoop(shape, t.ids.lines[edge]!, what);
    } catch (err) {
      if (!(err instanceof Error && err.name === 'SohError')) throw err;
    }
    const near = this.body.room ? this.nearNow : null;
    if (what === 'areas') return { faces: seenOf(t.areas!, ids, 'faces', near) };
    return { edges: seenOf(t.ids!.lines, ids, 'edges', near).map((e) => s.edgeRef(e) as { a: api.Vec3; b: api.Vec3 }) };
  }

  /**
   * Picks inside screen box `b` (boxElements), combined with the pick as `how` says: in solid shading what the depth
   * pass has in sight, in X-Ray and wireframe every element there but the hidden ones (no occlusion test).
   */
  boxPick(b: [number, number, number, number], how: 'replace' | 'add' | 'remove'): void {
    const s = this.sel;
    if (!s) return;
    const { camera, size, project } = this.camera();
    s.setMany(boxElements(s, b, project, this.inSight(s, camera, size), this.cut()).filter((i) => !this.isNear(s.mode, i)), how);
    this.facePick?.boxPick(b, how);
  }

  /** Closes the Select Similar, Merge or Dissolve menu, changing no pick. The press and its box are the view's. */
  cancelGestures(): void {
    this.menu.close();
  }

  // ---------------------------------------------------------------- keys

  /**
   * Edit mode's own key: Esc closes its open menu. Its actions (1, 2, 3, A, M, X and the rest) run from the registry
   * (edit-actions.ts). True when taken.
   */
  key(e: KeyboardEvent): boolean {
    if (!this.sel || e.code !== 'Escape' || !this.menu.open) return false;
    e.preventDefault();
    this.cancelGestures();
    return true;
  }

  /** Correct UVs on or off (the header's box, or its action); the header follows. */
  /** Show Triangles on or off (the header's box, or Mesh › Show Triangles); the header follows. */
  setShowTriangles(on: boolean): void {
    this.showTriangles = on;
    if (this.sel) this.overlay.show(this.sel.topology, this.looked(this.sel), this.sel.mode, on);
    this.o.pane.viewport.invalidate();
    this.changed();
  }

  setCorrectUvs(on: boolean): void {
    this.correctUvs = on;
    this.changed();
  }

  /** The user acted: Claude's marks go (ClaudeMarks.userActed). */
  userActed(): void {
    this.o.pane.userActed();
  }

  /** Frames the picked points. */
  frameOnPicked(): void {
    const s = this.sel!;
    const ids = s.pointIndices();
    const lo: [number, number, number] = [Infinity, Infinity, Infinity];
    const hi: [number, number, number] = [-Infinity, -Infinity, -Infinity];
    for (const i of ids) {
      const p = s.topology.points[i]!;
      for (let k = 0; k < 3; k++) {
        lo[k] = Math.min(lo[k]!, p[k]!);
        hi[k] = Math.max(hi[k]!, p[k]!);
      }
    }
    this.o.pane.frameOn({ min: lo, max: hi });
  }

  /** Select Similar at the pointer: one core call per choice (EditSelection.similar), no undo step. */
  openSimilar(): void {
    const s = this.sel!;
    const pane = this.o.pane;
    const px = pane.pointer ?? [pane.viewport.cssSize[0] / 2, pane.viewport.cssSize[1] / 2];
    this.menu.show(pane.element, px, TEXT.edit.similarTitle, similarChoices(s.mode, s.picked.length, this.o.keymap()), (c) => {
      if (this.sel !== s || !this.faces) return;
      // As loopAt: core answers in the document worker, or here when the worker's design is a step away.
      const t = s.topology;
      const faces = this.faces;
      // On a body the stored faces on the picked areas are the seeds, and an area with one that is alike is alike.
      const seeds = t.areas ? s.storedFaces() : s.seeds();
      if (!seeds.length) return;
      void this.o.host().pick(s.part, { kind: 'similar', seeds, by: c.id }).then((a) => {
        if (this.sel !== s || s.topology !== t) return;
        if (a.ok && 'faces' in a) s.takeSimilar(c.id, s.ofStored(a.faces));
        else if (t.areas) s.takeSimilar(c.id, s.ofStored(api.similarFaces(faces, seeds, c.id)));
        else s.similar(c.id, faces);
      });
    });
  }

  /** A menu of its own at the pointer, as Merge and Delete have theirs, for an action that asks which way (body-card.ts). */
  choose<C extends MenuChoice>(title: string, choices: readonly C[], pick: (c: C) => void): void {
    this.menu.show(this.o.pane.element, this.menuAt(), title, choices, pick);
  }

  /** Where a menu opens: at the pointer, or the view's middle before the pointer has been over it. */
  private menuAt(): [number, number] {
    const pane = this.o.pane;
    return pane.pointer ?? [pane.viewport.cssSize[0] / 2, pane.viewport.cssSize[1] / 2];
  }

  /**
   * Merge (M, or Mesh › Merge…) at `px`, the pointer by default: At centre, At first, At last, Collapse, By distance
   * (with its length typed in the menu, in the unit shown). Each is one undo step named as its entry; By distance runs
   * on the picked points only, as Blender's does.
   */
  openMerge(px: readonly [number, number] = this.menuAt()): void {
    const s = this.sel;
    if (!s) return;
    const refused = this.topologyRefusal();
    if (refused) return this.o.status(refused, 'problem');
    const units = this.o.units();
    this.menu.show(this.o.pane.element, px, TEXT.edit.mergeTitle, mergeChoices(s.mode, s.picked.length, s.orderKnown, units, this.o.keymap()), (c, typed) => {
      if (this.sel !== s) return;
      const elements = s.elements();
      if (!elements) return this.o.status(TEXT.edit.nothingPicked, 'problem');
      let distanceFt: number | null = null;
      if (c.id === 'distance') {
        distanceFt = parseLength(typed ?? '', units);
        if (distanceFt === null) return this.o.status(TEXT.units.notALength(typed ?? ''), 'problem');
      }
      // At centre and Collapse move the points: the merged ones stay picked, as in Blender (MoveMemory).
      const moves = c.id === 'centre' || c.id === 'collapse' ? mergeMoves(s.topology, s.pointIndices(), c.id) : [];
      if (distanceFt === null) {
        void this.stepWithPickBack(s, c.label, () => mergeEdit(s.part, elements, c.id as 'centre' | 'first' | 'last' | 'collapse', this.live(), this.links(), this.editingState), moves, this.o.status, mergedLine);
      } else {
        void this.stepWithPickBack(s, c.label, () => mergeEdit(s.part, elements, { distanceFt }, this.live(), this.links(), this.editingState), moves, byDistanceStatus(this.o.status, distanceFt, units), mergedLine);
      }
    });
  }

  /**
   * Blender's Delete menu (X or Delete) at `px`, the pointer by default: Points, Edges and Faces delete the faces using
   * the pick read as that kind (EditSelection.elementsAs), the dissolves dissolve it read the same way, and Collapse is
   * Merge's. Each is one undo step, whose undo picks again what was picked before it.
   */
  openDelete(px: readonly [number, number] = this.menuAt()): void {
    const s = this.sel;
    if (!s) return;
    const refused = this.topologyRefusal();
    if (refused) return this.o.status(refused, 'problem');
    this.menu.show(this.o.pane.element, px, TEXT.edit.deleteTitle, deleteChoices(s.mode, s.picked.length), (c) => this.deleteOrDissolve(s, c));
  }

  /** Mesh › Dissolve… at `px`, the pointer by default: the Delete menu's three dissolves, each one undo step as there. */
  openDissolve(px: readonly [number, number] = this.menuAt()): void {
    const s = this.sel;
    if (!s) return;
    const refused = this.topologyRefusal();
    if (refused) return this.o.status(refused, 'problem');
    this.menu.show(this.o.pane.element, px, TEXT.edit.dissolveTitle, dissolveChoices(s.mode, s.picked.length), (c) => this.deleteOrDissolve(s, c));
  }

  /** Mesh › Shading: faces shaded or edges marked, one undo step named as the entry. What a mark can't keep, core's warnings say. */
  shade(a: ShadingAction): void {
    const s = this.sel;
    if (!s) return;
    const refused = this.topologyRefusal();
    if (refused) return this.o.status(refused, 'problem');
    if (s.topology.ids) return this.shadeLines(s, a);
    const kind = SHADING[a][0];
    const elements = s.elementsAs(kind);
    if (!elements) return this.o.status(s.picked.length ? TEXT.edit.noWhole[kind] : TEXT.edit.nothingPicked, 'problem');
    void this.stepWithPickBack(s, TEXT.actions[a], () => shadingEdit(a, s.part, elements, this.live(), this.links(), this.editingState));
  }

  /**
   * The same on a body, where whether a line is hard is its own: the marks are the picked lines', Shade Flat makes hard what is round the picked areas, and Shade Smooth
   * softens the lines between them; those round the pick stay as they are, as with Smooth.
   */
  private shadeLines(s: EditSelection, a: ShadingAction): void {
    const t = s.topology;
    const [kind] = SHADING[a];
    let elements = s.elementsAs(kind);
    if (a === 'mesh.shadeSmooth') {
      const areas = elements && 'areas' in elements ? new Set(elements.areas) : new Set<number>();
      const beside = new Map<number, number>();
      t.areas!.forEach((id, f) => areas.has(id) && edgesOfFace(t, f).forEach((e) => beside.set(e, (beside.get(e) ?? 0) + 1)));
      const inside = [...beside].flatMap(([e, n]) => (n > 1 ? [s.edgeRef(e)] : []));
      if (elements && !inside.length) return this.o.status(TEXT.model.body.edit.softBetween, 'problem');
      elements = inside.length ? { edges: inside } : null;
    }
    if (!elements) return this.o.status(s.picked.length ? TEXT.edit.noWhole[kind] : TEXT.edit.nothingPicked, 'problem');
    const lines = elements;
    void this.stepWithPickBack(s, TEXT.actions[a], () => api.handEdits([api.setLines(s.part, lines, { hard: a === 'mesh.shadeFlat' || a === 'mesh.markSharp' })], { symmetry: this.live(), links: this.links() }));
  }

  /** Mesh › Join Faces: the picked faces made one, one undo step. Why they can't be, core says by place. */
  joinFaces(): void {
    const s = this.sel;
    if (!s) return;
    const refused = this.topologyRefusal();
    if (refused) return this.o.status(refused, 'problem');
    const elements = s.elementsAs('faces');
    if (!elements) return this.o.status(s.picked.length ? TEXT.edit.noWhole.faces : TEXT.edit.nothingPicked, 'problem');
    // Areas become one as their lines go, which is what dissolving them does.
    if (s.topology.areas) return void this.stepWithPickBack(s, TEXT.actions['mesh.joinFaces'], () => dissolveEdit(s.part, elements, this.live(), this.links(), this.editingState));
    void this.stepWithPickBack(s, TEXT.actions['mesh.joinFaces'], () => joinFacesEdits(s.part, elements, this.live(), this.links(), this.editingState), [], this.o.status, joinedLine);
  }

  /** Mesh › Join Flat Faces: every flat area of the edited part, one undo step. The pick stays. */
  joinFlat(): void {
    const s = this.sel;
    if (!s) return;
    const refused = this.topologyRefusal();
    if (refused) return this.o.status(refused, 'problem');
    void this.stepWithPickBack(s, TEXT.actions['mesh.joinFlat'], () => joinFlatEdits([s.part], this.live(), this.links(), this.editingState), [], this.o.status, joinedLine);
  }

  /** A Delete or Dissolve menu entry `c` chosen on pick `s`. */
  private deleteOrDissolve(s: EditSelection, c: { id: DeleteId; label: string }): void {
    if (this.sel !== s) return;
    if (c.id === 'collapse') {
      const elements = s.elements();
      if (!elements) return this.o.status(TEXT.edit.nothingPicked, 'problem');
      return void this.stepWithPickBack(s, c.label, () => mergeEdit(s.part, elements, 'collapse', this.live(), this.links(), this.editingState), mergeMoves(s.topology, s.pointIndices(), 'collapse'), this.o.status, mergedLine);
    }
    const [kind, del] = DELETE_KINDS[c.id];
    const elements = s.elementsAs(kind);
    if (!elements) return this.o.status(kind === 'points' ? TEXT.edit.nothingPicked : TEXT.edit.noWhole[kind], 'problem');
    if (del) void this.stepWithPickBack(s, TEXT.edit.deleteStep[kind], () => deleteEdit(s.part, elements, this.live(), this.links(), this.editingState));
    else void this.stepWithPickBack(s, c.label, () => dissolveEdit(s.part, elements, this.live(), this.links(), this.editingState));
  }

  /**
   * One hand edit on the part, named `label`, whose undo picks again what was picked before it, by position, as
   * Blender's does (MoveMemory's pickBefore). `moves`: where the step takes picked points (a merge's), so they stay
   * picked after it. `edits` builds the edits when the step is made, so a refusal while building them (api.handEdits on
   * a linked copy turned to a slant) reaches the status bar as a refusal from the step does, and changes nothing.
   * Resolves once the step is made or refused (edge extrude's confirm waits on it, edge-extrude.ts).
   */
  stepWithPickBack(
    s: EditSelection,
    label: string,
    edits: () => api.Edit[],
    moves: readonly { from: api.Vec3; to: api.Vec3 }[] = [],
    status: StatusFn = this.o.status,
    say?: (notes: readonly string[]) => string | null,
  ): Promise<void> {
    const host = this.o.host();
    const before = host.mark;
    this.moves.expect(moves, before, { oneWay: true, pickBefore: s.snapshot() });
    return this.run(label, edits, status, say).then(() => {
      // A refusal: no step came, so the record is dropped before another step from the same state could take it.
      if (host.mark === before) this.moves.drop();
    });
  }

  /** One hand edit on the part, named `label`: a refusal or core's notes reach the status bar. */
  private run(label: string, edits: api.Edit[] | (() => api.Edit[]), status: StatusFn = this.o.status, say?: (notes: readonly string[]) => string | null): Promise<void> {
    return commitEditsOrReport(this.o.host(), this.body.step(label), () => this.body.commits(typeof edits === 'function' ? edits() : edits), status, say).then(() => undefined);
  }

  // ---------------------------------------------------------------- the hull tools' side (ToolEdit)

  /** The face loop through `edge`, from the document worker; worked out here when its design is a step away. */
  private askLoop(edge: number): Promise<PickAnswer> {
    const s = this.sel;
    if (!s) return Promise.resolve({ ok: false, refused: '' });
    const ref = s.edgeRef(edge);
    const faces = this.faces;
    return this.o.host().pick(s.part, { kind: 'faceLoop', edge: ref }).then((a): PickAnswer => {
      if (a.ok || !('stale' in a) || !faces) return a;
      try {
        return { ok: true, faces: api.faceLoop(faces, ref) };
      } catch (e) {
        return { ok: false, refused: e instanceof Error ? e.message : String(e) };
      }
    });
  }

  /**
   * What loop cut would draw on a body through line `edge`, two places a stretch: the edit run on the net once for each cut, as the lines between points that are new
   * are the ring's alone then. Curves are the core's, and with live symmetry both halves are in it. None where it is refused.
   */
  private cutThrough(edge: number, cuts: LoopCuts): [api.Vec3, api.Vec3][] {
    const s = this.sel;
    const was = this.body.view;
    if (!s?.topology.ids || !was) return [];
    const [ref, had] = [s.edgeRef(edge), new Set(was.pointIds)];
    const n = Math.max(1, Math.round(cuts.count ?? 1));
    const places = cuts.at !== undefined ? [cuts.at] : Array.from({ length: n }, (_, k) => (k + 1) / (n + 1));
    const out: [api.Vec3, api.Vec3][] = [];
    const until = performance.now() + HOVER_MS;
    try {
      for (const at of places) {
        const v = api.bodyView(this.body.after(api.handEdits([api.loopCut(s.part, ref, { at })], { symmetry: this.live(), links: this.links() })));
        const t = bodyTopology(v);
        t.edges.forEach(([a, b], e) => {
          if (had.has(v.pointIds[a]!) || had.has(v.pointIds[b]!)) return;
          const c = t.curves![e]!;
          for (let k = 1; k < c.length; k++) out.push([c[k - 1]!, c[k]!]);
        });
        if (performance.now() > until) break;
      }
    } catch (err) {
      if (!(err instanceof Error && err.name === 'SohError')) throw err;
    }
    return out;
  }

  /**
   * The edge under `px` for loop cut: the side of the face under the pointer nearest it on screen (a face two tri faces
   * make counts whole), so only an edge in sight is hovered and a move costs one ray, not a depth render.
   */
  private edgeUnder(px: Px): number | null {
    const s = this.sel;
    const hit = s ? this.hitAt(px) : null;
    if (!s || !hit) return null;
    const t = s.topology;
    const edges = edgesOfFace(t, hit.face);
    const { project } = this.camera();
    let best: number | null = null;
    let most = Infinity;
    for (const e of edges) {
      const drawn = (t.curves?.[e] ?? t.edges[e]!.map((i) => t.points[i]!)).map((p) => project(p as api.Vec3));
      for (let i = 1; i < drawn.length; i++) {
        const [a, b] = [drawn[i - 1]!, drawn[i]!];
        const dx = b[0] - a[0];
        const dy = b[1] - a[1];
        const l2 = dx * dx + dy * dy;
        const k = l2 > 0 ? Math.min(1, Math.max(0, ((px[0] - a[0]) * dx + (px[1] - a[1]) * dy) / l2)) : 0;
        const d = Math.hypot(px[0] - a[0] - k * dx, px[1] - a[1] - k * dy);
        if (d < most) [most, best] = [d, e];
      }
    }
    // On the half live symmetry replaces, the edge's mirror on the kept half is the one cut; on a body the one that is pointed at.
    const sym = t.areas ? undefined : this.mirror();
    return best !== null && sym ? mirrorPick(t, 'edges', best, sym) : best;
  }

  hoverLoop(px: Px | null, cuts: LoopCuts): void {
    this.loopCuts = cuts;
    this.loopHover.over(px && this.sel ? this.edgeUnder(px) : null);
  }

  hoveredEdge(): api.EdgeRef | null {
    const e = this.loopHover.edge;
    return e === null || !this.sel ? null : this.sel.edgeRef(e);
  }

  redrawLoop(cuts: LoopCuts): void {
    this.loopCuts = cuts;
    this.loopHover.redraw();
  }

  /**
   * Where a drag on the pick measures from: the middle of its points (the part's own middle with nothing picked) on
   * screen, the way one foot along its faces' mean normal is drawn (faces mode only), and the pixels a foot covers
   * across the screen there.
   */
  dragFrame(): DragFrame | null {
    const s = this.sel;
    if (!s) return null;
    const t = s.topology;
    const ids = s.pointIndices();
    let centre: api.Vec3;
    if (ids.length) {
      const sum = ids.reduce<api.Vec3>((m, i) => [m[0] + t.points[i]![0], m[1] + t.points[i]![1], m[2] + t.points[i]![2]], [0, 0, 0]);
      centre = [sum[0] / ids.length, sum[1] / ids.length, sum[2] / ids.length];
    } else {
      const b = this.o.pane.scene.boxOf([s.part]);
      centre = b ? [0, 1, 2].map((k) => ((b.min[k] ?? 0) + (b.max[k] ?? 0)) / 2) as unknown as api.Vec3 : [0, 0, 0];
    }
    // The faces' mean normal, out of the part, a unit long; none of points and edges.
    const n: api.Vec3 = (s.mode === 'faces' ? pickNormal(t, s.mode, s.picked) : null) ?? [0, 0, 0];
    const len = Math.hypot(...n);
    const { camera, project } = this.camera();
    const c = project(centre);
    const right = new THREE.Vector3().setFromMatrixColumn(camera.matrixWorld, 0).normalize();
    const r = project([centre[0] + right.x, centre[1] + right.y, centre[2] + right.z]);
    // Faces seen nearly head-on (within about 25°): a drag up the screen moves them out along their normal. Their
    // normal drawn on screen is too short to follow by hand, and in perspective it points off the view's middle.
    const sight = new THREE.Vector3();
    camera.getWorldDirection(sight);
    const headOn = len > 0 && Math.abs((n[0] * sight.x + n[1] * sight.y + n[2] * sight.z) / len) > HEAD_ON;
    const along = len > 0 && !headOn ? project([centre[0] + n[0] / len, centre[1] + n[1] / len, centre[2] + n[2] / len]) : null;
    return { center: c, along: along ? [along[0] - c[0], along[1] - c[1]] : null, pxPerFt: Math.max(1e-6, Math.hypot(r[0] - c[0], r[1] - c[1])) };
  }

  dispose(): void {
    this.leave();
    this.bodyDrag.dispose();
    this.body.dispose();
    this.troubles.dispose();
    this.overlay.dispose();
  }
}

