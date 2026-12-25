// SPDX-License-Identifier: MIT
// E in edit mode, as Blender's Extrude: what is picked grows and follows the pointer as G moves the pick, with the axis
// keys, typed values and Ctrl snapping of any move. A click or Enter sends one core edit as one undo step "Extrude",
// after which the pick is what grew; Esc or a right click sends nothing. The view (view-pane.ts) runs the session; this
// module holds what it asks.
//
// - **Edges** (in points mode, those between picked points) go as the pointer goes: extrudeEdges, drawn as a strip from
//   the picked edges (view/strip-preview.ts).
// - **Faces** go straight out until an axis key says another way: pushPull with `segment`, so that new sides grow at the
//   end of a box too, where Push-pull and its arrow stretch the old ones. Drawn by the document worker's preview.
//
// On a body that keeps its lines the drag draws its skin, the new areas in it, in place of both (body/body-drag.ts).
//
// Prior art: Blender's E (Extrude, then the grab follows the pointer, faces along their normal, axis keys and typed values
// working).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import type { EditMode } from './edit-mode';
import { onePerFace, pointsOfFace, type EditSelection, type ElementMode } from './edit-selection';
import type { Topology, Welded } from '../../shared/packed-topology';
import { pickNormal } from '../view/orientation';
import { pickMoves } from './tool-drag';

/** Edges as pairs of a topology's point ids. */
export type EdgePairs = readonly (readonly [number, number])[];

/** What E extrudes: edges, or faces by their numbers in the topology. */
export type Extruded = { readonly edges: EdgePairs } | { readonly faces: readonly number[] };

/** What E extrudes of the pick: its faces, its edges (or those between picked points), or why nothing. */
export function extrudable(sel: { mode: ElementMode; picked: readonly number[]; topology: Welded }): Extruded | { refused: string } {
  if (!sel.picked.length) return { refused: TEXT.edit.nothingPicked };
  if (sel.mode === 'faces') return { faces: [...sel.picked] };
  const t = sel.topology;
  if (sel.mode === 'edges') return { edges: sel.picked.map((e) => t.edges[e]!) };
  // Points: every edge with both ends picked (a face's diagonal is no edge, so never that).
  const on = new Set(sel.picked);
  const edges = t.edges.filter(([a, b]) => on.has(a) && on.has(b));
  return edges.length ? { edges } : { refused: TEXT.extrude.noEdge };
}

/**
 * The strip as the preview draws it: two triangles an edge, corners in feet. With live symmetry (`mirror`, the part's
 * plane) the strip's mirror through it follows, as the confirmed edit makes both halves.
 */
export function stripPositions(t: Welded, edges: EdgePairs, offset: api.Vec3, mirror?: api.MirrorPlane): Float32Array {
  const n = edges.length * 18;
  const out = new Float32Array(mirror ? 2 * n : n);
  let i = 0;
  const put = (p: readonly number[], o: number): void => {
    for (let k = 0; k < 3; k++) out[i++] = p[k]! + o * offset[k]!;
  };
  for (const [a, b] of edges) {
    const p = t.points[a]!, q = t.points[b]!;
    put(p, 0), put(q, 0), put(q, 1);
    put(p, 0), put(q, 1), put(p, 1);
  }
  if (mirror) {
    for (let j = 0; j < n; j += 3) {
      const m = api.mirrorPoint([out[j]!, out[j + 1]!, out[j + 2]!], mirror);
      out.set(m, n + j);
    }
  }
  return out;
}

/** Edges `edges` of view `t` as the selector core's edits take: each by its two ends' positions. */
export function edgeElements(t: Welded, edges: EdgePairs): api.MeshElements {
  return { edges: edges.map(([a, b]) => ({ a: [...t.points[a]!] as api.Vec3, b: [...t.points[b]!] as api.Vec3 })) };
}

/** The links of the design's parts, as the companion holds them. */
type Links = api.Companion['links'];

/** The one edit a confirmed extrude makes, through api.handEdits: live symmetry (`live`) and linked duplicates (`links`) follow it. */
export function extrudeEdit(part: number, elements: api.MeshElements, offset: api.Vec3, live: api.Companion['symmetry'], links: Links): api.Edit[] {
  return api.handEdits([api.extrudeEdges(part, elements, { offset })], { symmetry: live, links });
}

/**
 * Where the extrude takes the picked edges' points: each to itself moved by `offset`. Given to MoveMemory, so after the
 * step the pick is the new edges (matched by position, as EditSelection.carryTo does), and its undo picks the old ones.
 */
export function extrudeMoves(t: Welded, edges: EdgePairs, offset: api.Vec3): { from: api.Vec3; to: api.Vec3 }[] {
  const ids = [...new Set(edges.flat())];
  return ids.map((i) => {
    const p = t.points[i]!;
    return { from: [p[0], p[1], p[2]], to: [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]] };
  });
}

/** The status line after a confirmed extrude of `n` edges: the fin's line when core's notes have its note. */
export function extrudedLine(n: number): (notes: readonly string[]) => string {
  return (notes) => (notes.includes(api.EXTRUDE_FIN_NOTE) ? TEXT.extrude.madeFin(n) : TEXT.extrude.made(n));
}

/** The unit way out of faces `picked` together. Where they face all ways alike, as two sides of a box, the way out of the last one: each goes its own way out all the same. */
export function wayOut(t: Welded, picked: readonly number[]): api.Vec3 {
  return pickNormal(t, 'faces', picked) ?? pickNormal(t, 'faces', picked.slice(-1)) ?? [0, 0, 1];
}

/** A running extrude: the part, its topology when E was pressed and what is extruded of it, as the view keeps them. */
export type ExtrudeRun = { readonly part: number } & (
  | { readonly t: Welded; readonly edges: EdgePairs }
  | { readonly t: Topology; readonly faces: readonly number[]; readonly region: api.FaceSelector; readonly way: api.Vec3 }
);

/** The extrude of `what` of the pick `s`. */
export function extrudeRun(s: Pick<EditSelection, 'part' | 'topology' | 'elements'>, what: Extruded): ExtrudeRun {
  const { part, topology: t } = s;
  return 'edges' in what ? { part, t, edges: what.edges } : { part, t, faces: what.faces, region: s.elements() as api.FaceSelector, way: wayOut(t, what.faces) };
}

/** The points that go, where they were at the start: what a snap puts on its target. */
export function extrudedPoints(run: ExtrudeRun): api.Vec3[] {
  const { t } = run;
  const ids = 'edges' in run ? run.edges.flat() : onePerFace(run.t, run.faces).flatMap((f) => pointsOfFace(run.t, f));
  return [...new Set(ids)].map((i) => t.points[i]! as api.Vec3);
}

/** How far the session has taken it. `out`: no axis is chosen, so faces go straight out, each by its own way. */
export interface Pulled {
  readonly offset: api.Vec3;
  readonly out: boolean;
}

/** The session as it stands (view/transform.ts), a move. */
export const pulledBy = (s: { matrix(): api.Mat4; readonly resting: boolean }): Pulled => ({ offset: api.applyPoint(s.matrix(), [0, 0, 0]), out: s.resting });

const still = ({ offset }: Pulled): boolean => offset.every((x) => x === 0);

/** Push-pull's options for faces that go `by`. */
function pullOptions(way: api.Vec3, { offset: o, out }: Pulled): { distance: number; direction?: api.Vec3 } {
  if (out) return { distance: o[0] * way[0] + o[1] * way[1] + o[2] * way[2] };
  const distance = Math.hypot(...o);
  return { distance, direction: [o[0] / distance, o[1] / distance, o[2] / distance] };
}

/** The edits that a confirmed extrude makes, through api.handEdits: live symmetry (`live`) and linked duplicates (`links`) follow it. */
export function extrudeEdits(run: ExtrudeRun, by: Pulled, live: api.Companion['symmetry'], links: Links): api.Edit[] {
  if ('edges' in run) return extrudeEdit(run.part, edgeElements(run.t, run.edges), by.offset, live, links);
  return api.handEdits([api.pushPull(run.part, run.region, { ...pullOptions(run.way, by), segment: true })], { symmetry: live, links });
}

/** Where its points go, so that the pick goes along; none on a body, whose areas keep their ids. */
function movesOf(run: ExtrudeRun, by: Pulled): readonly { from: api.Vec3; to: api.Vec3 }[] {
  if ('edges' in run) return extrudeMoves(run.t, run.edges, by.offset);
  if (run.t.areas) return [];
  const { distance, direction } = pullOptions(run.way, by);
  return pickMoves('pushPull', run.t, run.faces, new Map<string, unknown>([['opts.distance', distance], ['opts.direction', direction]]));
}

/** What a confirmed extrude needs of edit mode. */
export type ExtrudeEditMode = Pick<EditMode, 'selection' | 'live' | 'links' | 'stepWithPickBack'> & Partial<Pick<EditMode, 'body'>>;

/** What draws the running extrude on a part of plain faces: the strip of edges, or the part as the worker says the edit leaves it. A body is drawn by the drag of its skin. */
type Shown = Pick<EditMode, 'live' | 'links' | 'mirror' | 'bodyDrag'>;
export interface ExtrudeDrawn {
  readonly strip: { set(positions: Float32Array | null): void };
  readonly ahead: { to(edits: () => readonly api.Edit[]): void; end(): void };
}

/** Draws the extrude of `run` as it stands. */
export function showExtrude(edit: Shown, run: ExtrudeRun, by: Pulled, drawn: ExtrudeDrawn): void {
  const edits = (): api.Edit[] => (still(by) ? [] : extrudeEdits(run, by, edit.live(), edit.links()));
  if (edit.bodyDrag.on) edit.bodyDrag.to(edits);
  else if ('edges' in run) drawn.strip.set(stripPositions(run.t, run.edges, by.offset, edit.mirror()));
  else if (still(by)) drawn.ahead.end();
  else drawn.ahead.to(edits);
}

/** Nothing of it is drawn any more. */
export function endExtrude(edit: Pick<EditMode, 'bodyDrag'>, run: ExtrudeRun, drawn: ExtrudeDrawn): void {
  if ('edges' in run) drawn.strip.set(null);
  else drawn.ahead.end();
  edit.bodyDrag.end();
}

/**
 * Sends the extrude of `run` as one undo step "Extrude", the pick following to what grew; a refusal reaches the status
 * bar and changes nothing. No offset at all sends nothing, as a move that moves nothing.
 */
export function confirmExtrude(edit: ExtrudeEditMode, run: ExtrudeRun, by: Pulled, status: StatusFn): Promise<void> {
  const s = edit.selection;
  if (!s || s.part !== run.part || still(by)) return Promise.resolve();
  // Another step came meanwhile, so the numbers of the faces may be others' now.
  if ('faces' in run && s.topology !== run.t) return Promise.resolve(status(TEXT.extrude.changed, 'problem'));
  const edits = (): api.Edit[] => extrudeEdits(run, by, edit.live(), edit.links());
  const said = 'edges' in run ? extrudedLine(run.edges.length) : (): string => TEXT.extrude.madeFaces(onePerFace(run.t, run.faces).length);
  // The drag it ends is a body's where one is worked on, and then a refusal says that all is back.
  return edit.stepWithPickBack(s, TEXT.extrude.step, edits, movesOf(run, by), edit.body?.putBack(status) ?? status, said);
}
