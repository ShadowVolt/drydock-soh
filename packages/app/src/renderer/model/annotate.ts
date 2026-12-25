// SPDX-License-Identifier: MIT
// The Annotate tool, as Blender's: a drag draws a stroke over the shown reference picture under the pointer (in the
// picture's own frame, so it moves, turns and scales with it), else on the plane through the orbit target facing the
// camera (Blender's placement "View"). The stroke is simplified with Ramer-Douglas-Peucker at 1 px on screen and joins
// the last shown sketch on the same picture (or in the view), or starts a sketch of its own: one setSketch, one undo
// step. A drag with Ctrl held, or with the Eraser, takes out every stroke it crosses, as one step. Locked and hidden
// sketches keep their strokes, as Grease Pencil's locked and hidden layers do; core refuses a stroke on a locked one.
// No DOM or three.js here: the view pane says where the pointer lands and where a point shows.
//
// Prior art: Blender's Annotate tool and Grease Pencil layers (hide, lock); Ramer-Douglas-Peucker polyline
// simplification (Ramer 1972; Douglas and Peucker 1973).
import * as api from '@drydock-soh/core/api';
import { isClick } from '../view/navigation';

export type Px = readonly [number, number];
type Point = readonly number[];

/** How far a drawn point may lie from the simplified line, in screen pixels. */
export const SIMPLIFY_PX = 1;
/** How near the eraser's path must come to a stroke to take it, in screen pixels. */
export const ERASE_PX = 4;
/** Feet are kept to this step (a ten-thousandth of a foot), so the companion file stays short. */
const KEEP = 1e4;

/**
 * The indices of `points` that Ramer-Douglas-Peucker keeps at `tolerance` px: the first and last always, then
 * recursively the point farthest from the line between the ends of each run when it is farther than `tolerance`.
 * Worked on an explicit stack, so a long drag can't overflow the call stack.
 */
export function simplify(points: readonly Px[], tolerance = SIMPLIFY_PX): number[] {
  const n = points.length;
  if (n <= 2) return points.map((_, i) => i);
  const keep = new Uint8Array(n);
  keep[0] = 1;
  keep[n - 1] = 1;
  const stack: [number, number][] = [[0, n - 1]];
  while (stack.length) {
    const [a, b] = stack.pop()!;
    let far = -1;
    let at = -1;
    for (let i = a + 1; i < b; i++) {
      const d = toSegment(points[i]!, points[a]!, points[b]!);
      if (d > far) {
        far = d;
        at = i;
      }
    }
    if (at >= 0 && far > tolerance) {
      keep[at] = 1;
      stack.push([a, at], [at, b]);
    }
  }
  const out: number[] = [];
  keep.forEach((k, i) => k && out.push(i));
  return out;
}

/** The distance from `p` to the segment a-b (to `a` when the two ends meet). */
function toSegment(p: Px, a: Px, b: Px): number {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const len2 = dx * dx + dy * dy;
  const t = len2 === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2));
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
}

/** Whether segments a-b and c-d cross or touch. */
function crosses(a: Px, b: Px, c: Px, d: Px): boolean {
  const side = (p: Px, q: Px, r: Px): number => (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
  const d1 = side(c, d, a);
  const d2 = side(c, d, b);
  const d3 = side(a, b, c);
  const d4 = side(a, b, d);
  return ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0));
}

/** The least distance between segments a-b and c-d: 0 where they cross. */
function segmentGap(a: Px, b: Px, c: Px, d: Px): number {
  if (crosses(a, b, c, d)) return 0;
  return Math.min(toSegment(a, c, d), toSegment(b, c, d), toSegment(c, a, b), toSegment(d, a, b));
}

/**
 * For each stroke (its points on screen, null for a point behind the camera), whether the eraser's `path` crosses it
 * or comes within `radius` px of one of its segments. A path of one point (a press in place) takes what is within
 * `radius` of it.
 */
export function crossedStrokes(path: readonly Px[], strokes: readonly (readonly (Px | null)[])[], radius = ERASE_PX): boolean[] {
  const legs: [Px, Px][] = path.length === 1 ? [[path[0]!, path[0]!]] : path.slice(1).map((p, i) => [path[i]!, p]);
  return strokes.map((st) => {
    for (let i = 1; i < st.length; i++) {
      const a = st[i - 1];
      const b = st[i];
      if (!a || !b) continue;
      if (legs.some(([c, d]) => segmentGap(a, b, c, d) <= radius)) return true;
    }
    return false;
  });
}

/** Where a drag draws: what the sketch is on, and the point under a pointer position there (null where it can't land). */
export interface AnnotateTarget {
  readonly on: api.Sketch['on'];
  at(px: Px): Point | null;
}

const kept = (p: Point): number[] => p.map((x) => Math.round(x * KEEP) / KEEP + 0);
const sameOn = (a: api.Sketch['on'], b: api.Sketch['on']): boolean => (a === 'world' || b === 'world' ? a === b : a.reference === b.reference);

/**
 * The edit a stroke makes: added to the last shown sketch on the same target, or a new sketch with the next id. A
 * locked sketch is kept as the target, so core refuses the stroke and says why, as Blender refuses one on a locked layer.
 */
export function strokeEdit(c: api.Companion, on: api.Sketch['on'], stroke: readonly Point[]): api.CompanionEdit {
  const last = [...c.sketches].reverse().find((s) => !s.hidden && sameOn(s.on, on));
  const strokes = [stroke.map(kept)] as unknown as api.Sketch['strokes'];
  if (last) return api.setSketch({ ...last, strokes: [...last.strokes, ...strokes] as unknown as api.Sketch['strokes'] });
  return api.setSketch({ id: api.newSketchId(c), on, strokes, hidden: false, locked: false });
}

/**
 * What an erase drag along `path` (screen pixels) takes out: every stroke of a shown, unlocked sketch it crosses
 * (crossedStrokes; a sketch on a hidden picture is hidden with it), as one edit (setSketch for one sketch, setSketches
 * for several), or none when it crosses nothing. `erased` counts the strokes taken; `lockedKept` says a locked
 * sketch's stroke was crossed and kept.
 */
export function eraseEdit(c: api.Companion, path: readonly Px[], project: (p: api.Vec3) => Px | null): { edit: api.CompanionEdit | null; erased: number; lockedKept: boolean } {
  const changed: api.Sketch[] = [];
  let erased = 0;
  let lockedKept = false;
  for (const s of c.sketches) {
    // A hidden sketch, or one on a hidden picture, isn't drawn, so it isn't erased (api.sketchShown).
    if (!api.sketchShown(s, c.references) || s.strokes.length === 0) continue;
    const onScreen = api.sketchStrokesWorld(s, c.references).map((st) => st.map(project));
    const hit = crossedStrokes(path, onScreen);
    const n = hit.filter(Boolean).length;
    if (n === 0) continue;
    if (s.locked) {
      lockedKept = true;
      continue;
    }
    erased += n;
    changed.push({ ...s, strokes: s.strokes.filter((_, i) => !hit[i]) as unknown as api.Sketch['strokes'] });
  }
  const edit = changed.length === 0 ? null : changed.length === 1 ? api.setSketch(changed[0]!) : api.setSketches(changed);
  return { edit, erased, lockedKept };
}

/** A drag under way: drawing on a target (its points on screen and where they land), or erasing along a path. */
type Drag =
  | { kind: 'draw'; target: AnnotateTarget; px: Px[]; points: Point[] }
  | { kind: 'erase'; px: Px[] };

/**
 * One drag of the Annotate tool or the Eraser at a time: begin at the press (with a target to draw on, or none to
 * erase), move with the pointer, end at the release with the edit to send (none for a press in place, a stroke with
 * fewer than two points landed, or an erase that crossed nothing), or cancel.
 */
export class AnnotateTool {
  private drag: Drag | null = null;

  /** Whether a drag is under way. */
  get busy(): boolean {
    return this.drag !== null;
  }

  /** The stroke drawn so far, in its target's coordinates, for the view to show; null while none is drawn. */
  get live(): { on: api.Sketch['on']; points: readonly Point[] } | null {
    const d = this.drag;
    return d?.kind === 'draw' ? { on: d.target.on, points: d.points } : null;
  }

  /** The eraser's path so far, on screen; null while no erase runs. */
  get erasePath(): readonly Px[] | null {
    return this.drag?.kind === 'erase' ? this.drag.px : null;
  }

  /** A press at `px`: a stroke on `target`, or with null an erase. */
  begin(px: Px, target: AnnotateTarget | null): void {
    if (target === null) {
      this.drag = { kind: 'erase', px: [px] };
      return;
    }
    this.drag = { kind: 'draw', target, px: [], points: [] };
    this.add(px);
  }

  /** The pointer moved to `px` with the button held. */
  move(px: Px): void {
    const d = this.drag;
    if (!d) return;
    if (d.kind === 'erase') {
      const last = d.px[d.px.length - 1]!;
      if (last[0] !== px[0] || last[1] !== px[1]) d.px.push(px);
      return;
    }
    this.add(px);
  }

  private add(px: Px): void {
    const d = this.drag;
    if (d?.kind !== 'draw') return;
    const last = d.px[d.px.length - 1];
    if (last && last[0] === px[0] && last[1] === px[1]) return;
    const p = d.target.at(px);
    if (!p || !p.every(Number.isFinite)) return;
    d.px.push(px);
    d.points.push(p);
  }

  /**
   * The release: the edit to send, or null. A draw within a click's few pixels of its press draws nothing; an erase
   * takes what its path crosses (eraseEdit, with `project` placing a world point on screen).
   */
  end(c: api.Companion, project: (p: api.Vec3) => Px | null = () => null): { edit: api.CompanionEdit | null; erased: number; lockedKept: boolean } {
    const d = this.drag;
    this.drag = null;
    const none = { edit: null, erased: 0, lockedKept: false };
    if (!d) return none;
    if (d.kind === 'erase') return eraseEdit(c, d.px, project);
    if (d.px.length < 2 || d.px.every((p) => isClick(d.px[0]!, p))) return none;
    const stroke = simplify(d.px).map((i) => d.points[i]!);
    return { edit: strokeEdit(c, d.target.on, stroke), erased: 0, lockedKept: false };
  }

  cancel(): void {
    this.drag = null;
  }
}
