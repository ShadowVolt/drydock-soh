// SPDX-License-Identifier: MIT
// What a running session does to edit mode's pick, in one of four ways, asked afresh at each move of the pointer: a slide while
// the session has one (TransformSession.slide); a proportional move while the header's switch is on; each island about its own
// center (Individual Origins); or the plain move, turn or resize. `now` gives the way to draw, `confirmed` the edit that does the
// same: both read the one answer of `kind`, so what is drawn is what is made. The view (view-pane.ts) draws it. No DOM.
//
// On a body that keeps its lines the view draws the edit itself (EditMode.bodyDrag), so of `now` it takes nothing. The questions for a slide and
// for a proportional move are asked of the body's own points there (model/body/coarse-part.ts).
import * as api from '@drydock-soh/core/api';
import type { FoldsShown, SlideShown } from '@drydock-soh/core-rs';
import type { Topology } from '../../shared/packed-topology';
import { questions } from '../../shared/questions';
import { noAnswer } from '../core-log';
import { drawnPlaces, isCutter } from '../model/body/body-topology';
import { coarsePart } from '../model/body/coarse-part';
import type { EditMode } from '../model/edit-mode';
import { insideFace, pointsOfFace, withInside, type EditSelection } from '../model/edit-selection';
import { elementEdit, ElementPreview, islandWay, keptHalfMove, slideEdit, wayOf, type Way } from '../model/element-transform';
import { Partly, shareAt } from '../model/proportional';
import { slideOrder, SlideRun, slideSide } from '../model/slide-run';
import { islandEdits, islandGroups, type Island } from './pivot';
import type { SnapMoving } from './snap-targets';
import type { TransformSession } from './transform';
import type { ProportionalChoice } from './transform-choices';

export interface ElementDragStart {
  readonly part: number;
  readonly t: Topology;
  readonly elements: api.MeshElements;
  /** The picked points (EditSelection.pointIndices). */
  readonly points: readonly number[];
  /** The plane a drag on the far half is mirrored back through (tweakSide), or null. */
  readonly flip: api.MirrorPlane | null;
  readonly islands: Island[] | null;
  readonly edit: Pick<EditMode, 'clip' | 'mirror' | 'foldsAhead' | 'live' | 'links' | 'correctUvs'>;
  /** The header's proportional choice, read as the move goes. */
  proportional(): ProportionalChoice;
  /** The design the core is asked about. */
  on(): { design: api.Design; companion: api.Companion };
}

/** A proportional move's points. */
interface Reached {
  readonly of: ProportionalChoice;
  /** By welded point, how much of the move it takes. */
  readonly shares: Float64Array;
  /** How many points it moves, those inside faces left out. */
  readonly count: number;
  readonly preview: ElementPreview;
  readonly folds: FoldsShown | null;
}

export interface ElementNow {
  readonly preview: ElementPreview;
  readonly way: Way;
  readonly folds: FoldsShown | null;
}

export class ElementDrag {
  /** The picked points alone (and those inside them), which every way moves and the pick follows. */
  private readonly plain: ElementPreview;
  private readonly plainFolds: FoldsShown | null;
  private reachedNow: Reached | null = null;
  /** The choice `reachedNow` was worked out for, and each measure's distances, asked once. */
  private reachedFor: ProportionalChoice | null = null;
  private readonly far = new Map<boolean, Float64Array | null>();
  private movingNow: { of: ElementPreview; moving: SnapMoving } | null = null;
  private inside: Map<number, readonly number[]> | null = null;
  private readonly places: readonly api.Vec3[];

  constructor(readonly o: ElementDragStart) {
    this.plain = this.previewOf(withInside(o.t, o.points));
    this.plainFolds = o.edit.foldsAhead(this.plain.movedPoints());
    this.places = o.points.map((i) => {
      const p = o.t.points[i]! as api.Vec3;
      return o.flip ? api.mirrorPoint(p, o.flip) : p;
    });
  }

  private previewOf(points: readonly number[]): ElementPreview {
    return new ElementPreview(this.o.t, points, this.o.edit.clip(), this.o.edit.mirror());
  }

  /** The points a proportional move reaches now, worked out again when the choice changed; null for none (off, sliding, a path's ends). */
  reached(s: TransformSession): Reached | null {
    const c = this.o.proportional();
    if (s.slide) return null;
    if (!c.on) {
      if (this.reachedFor) s.aimAgain();
      this.reachedFor = null;
      return null;
    }
    if (c === this.reachedFor) return this.reachedNow;
    this.reachedFor = c;
    s.aimAgain(); // other points move, so others are targets
    const far = this.distances(c.connected);
    if (!far) return (this.reachedNow = null);
    const shares = Float64Array.from(far, (d) => shareAt(c.shape, d, c.reachFt));
    const points = [...shares.keys()].filter((i) => shares[i]! > 0);
    const preview = this.previewOf(points);
    const count = points.filter((i) => !insideFace(this.o.t, i)).length;
    return (this.reachedNow = { of: c, shares, count, preview, folds: this.o.edit.foldsAhead(preview.movedPoints()) });
  }

  private distances(connected: boolean): Float64Array | null {
    let far = this.far.get(connected);
    if (far === undefined) {
      try {
        far = this.o.t.areas ? this.reachOnBody(connected) : questions.reach(this.o.on(), this.o.part, this.o.elements, connected);
      } catch (err) {
        noAnswer("a proportional move's distances", err);
        far = null;
      }
      this.far.set(connected, far);
    }
    return far;
  }

  /** The distances by a body's own points. */
  private reachOnBody(connected: boolean): Float64Array | null {
    const { t, points } = this.o;
    const c = coarsePart(t);
    const far = questions.reach(c.on, c.part, { points: points.map((i) => [...t.points[i]!] as api.Vec3) }, connected);
    if (!far) return null;
    const out = new Float64Array(t.points.length).fill(Infinity);
    c.points.forEach((p, i) => p >= 0 && (out[p] = far[i]!));
    return out;
  }

  /** The way of the session as it stands, and the edits that take it. */
  private kind(s: TransformSession): ElementNow & { edits(): api.Edit[] } {
    const { part, t, elements, flip, islands, edit } = this.o;
    const [live, links] = [edit.live(), edit.links()];
    const uv = edit.correctUvs ? 'correct' : 'keep';
    const { plain: preview, plainFolds: folds } = this;
    if (s.slide) {
      const run = s.slide;
      return { preview, folds, way: this.slideWay(run), edits: () => slideEdit(part, run.o.elements, run.options, live, links) };
    }
    const r = this.reached(s);
    const m = keptHalfMove(s.matrix(), flip);
    if (r) {
      const partly = new Partly(m);
      const { reachFt: reach, shape, connected } = r.of;
      return { preview: r.preview, folds: r.folds, way: (i, p) => partly.place(p, r.shares[i]!), edits: () => elementEdit(part, elements, m, live, uv, links, { reach, shape, connected }) };
    }
    const groups = islands && islandGroups(islands, s, flip);
    if (groups) return { preview, folds, way: islandWay(groups), edits: () => islandEdits(part, t, groups, live, uv, links) };
    return { preview, folds, way: wayOf(m), edits: () => elementEdit(part, elements, m, live, uv, links, undefined, preview.partnerPoints()) };
  }

  /** What to draw now. */
  now(s: TransformSession): ElementNow {
    return this.kind(s);
  }

  /** The edit the session makes, built when asked (it can refuse), and where the picked points go by it. */
  confirmed(s: TransformSession): { edits: () => api.Edit[]; moves: { from: api.Vec3; to: api.Vec3 }[] } {
    const k = this.kind(s);
    return { edits: k.edits, moves: this.plain.movesTo(k.way) };
  }

  /** What moves now, which nothing snaps to; the same object as long as it is the same. */
  moving(s: TransformSession): SnapMoving {
    const of = this.reached(s)?.preview ?? this.plain;
    if (this.movingNow?.of !== of) this.movingNow = { of, moving: this.leaving(of) };
    return this.movingNow.moving;
  }

  private leaving(of: ElementPreview): SnapMoving {
    const { part, t } = this.o;
    // Nothing of the ship moves with a body that made a cut before it is let go.
    if (isCutter(t)) return null;
    const points = new Set(of.movedPoints());
    const drawn = drawnPlaces(t);
    // A body's lines go with either end, along the whole of their curves.
    if (drawn) t.edges.forEach(([a, b], e) => {
      if (points.has(a) || points.has(b)) for (let k = drawn.from[e]!; k < drawn.from[e + 1]!; k++) points.add(k);
    });
    return { part, points };
  }

  /** Where the picked points were at the start, on the half that is dragged. */
  get sources(): readonly api.Vec3[] {
    return this.places;
  }

  /**
   * The slide of picked points or edges `sel` for a session whose pointer began at `startPx`; null for a part with no faces.
   * Throws the core's refusal (a fork, say). `px`: where a place is drawn, null behind the eye.
   */
  slideOf(sel: Pick<EditSelection, 'mode' | 'picked' | 'topology'>, startPx: readonly [number, number], px: (p: api.Vec3) => readonly [number, number] | null): SlideRun | null {
    const { part, t, flip } = this.o;
    const seen = (p: api.Vec3): readonly [number, number] | null => px(flip ? api.mirrorPoint(p, flip) : p);
    const elements = slideOrder(sel, startPx, seen);
    const c = t.areas ? coarsePart(t) : null;
    const ask = (side?: api.Vec3): SlideShown | null => {
      if (!elements) return null;
      if (!c) return questions.slide(this.o.on(), part, elements, side);
      const got = questions.slide(c.on, c.part, elements, side);
      return got && { ...got, points: got.points.map((i) => c.points[i]!) };
    };
    const rails = ask();
    if (!elements || !rails) return null;
    const start = { elements, points: t.points, px: seen, startPx };
    if (!rails.edges) return new SlideRun({ ...start, rails, side: [0, 0, 1] });
    // Asked again with the direction the edit is given, so that both have the same side above 0.
    const side = slideSide(rails, t.points);
    return new SlideRun({ ...start, side, rails: ask(side) ?? rails });
  }

  private slideWay(run: SlideRun): Way {
    const { places } = run;
    return (i, p) => places.get(i) ?? this.within(i, p, places);
  }

  /** Where a point inside a face whose whole outline slides goes: as far as the outline does on average (the core weighs it by nearness). */
  private within(i: number, p: api.Vec3, places: ReadonlyMap<number, readonly [number, number, number]>): [number, number, number] | null {
    const { t } = this.o;
    if (!this.inside) {
      this.inside = new Map();
      for (const [f, corners] of t.faces.entries()) for (const c of corners) if (insideFace(t, c)) this.inside.set(c, pointsOfFace(t, f));
    }
    const outline = (this.inside.get(i) ?? []).filter((q) => places.has(q));
    if (!outline.length) return null;
    return [0, 1, 2].map((k) => p[k]! + outline.reduce((sum, q) => sum + places.get(q)![k]! - t.points[q]![k]!, 0) / outline.length) as [number, number, number];
  }
}
