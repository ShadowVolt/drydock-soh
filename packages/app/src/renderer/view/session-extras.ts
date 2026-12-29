// SPDX-License-Identifier: MIT
// What a running move, turn or resize has beside its matrix, for the view (view-pane.ts), which starts, draws and ends it: what a
// move snaps to and the mark on it, the slide a move of points or edges can turn into, how far a proportional one reaches, their
// marks in the view and their words in the status line. TransformSession holds the state; nothing here outlives a session but
// the objects drawn. DETAIL.md has the rules.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { offered } from '../../shared/detail-tools';
import { withKeys, type ModalExtra } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { extrudedPoints, type ExtrudeRun } from '../model/edge-extrude';
import type { EditMode } from '../model/edit-mode';
import { topologyOfPart } from '../model/edit-selection';
import { isCutter, wayBetween } from '../model/body/body-topology';
import { reachBy } from '../model/proportional';
import { formatLength } from '../units';
import { reportRefusal, type WorkspaceContext } from '../workspaces';
import type { Topology } from '../../shared/packed-topology';
import { DragMarks } from './drag-marks';
import type { ElementDrag } from './element-drag';
import type { LandingView } from './landing';
import { LockLines } from './lock-lines';
import { isHullOrMeshLike } from './part-capabilities';
import { rowOf } from './part-rows';
import { SnapMark, SnapTargets, type SnapMoving } from './snap-targets';
import { lockLines, type MoveSnap, type TransformSession, type TransformStart } from './transform';
import { movedAlong } from './turret-piece';

export interface SessionView {
  readonly ctx: Pick<WorkspaceContext, 'choices' | 'keymap' | 'units' | 'status'>;
  readonly element: HTMLElement;
  readonly edit: EditMode;
  landing(): LandingView;
  companion(): api.Companion;
  /** The running session, and what it does to edit mode's pick; null without one. */
  session(): TransformSession | null;
  elements(): ElementDrag | null;
  /** Draws the session as it stands. */
  redraw(): void;
}

/** What starts: the parts, the pivot, and what of them moves. */
export interface Moved {
  readonly ids: readonly number[];
  readonly pivot: api.Vec3;
  readonly more: Pick<TransformStart, 'piece' | 'carried'>;
  /** What of a part is being extruded. */
  readonly extruding: ExtrudeRun | null;
  /** Copies move, and the parts stay. */
  readonly copies: boolean;
}

export class SessionExtras {
  /** Drawn over the ship: add it to the scene's overlays. */
  readonly group = new THREE.Group();
  readonly mark = new SnapMark(new THREE.Group());
  private readonly marks = new DragMarks();
  private readonly locks = new LockLines();
  /** What the session can snap to, from its first look for a target. */
  private targets: SnapTargets | null = null;
  /** The rails drawn now: made again only when the slide takes others. */
  private rails: { run: unknown; side: unknown } | null = null;

  constructor(private readonly v: SessionView) {
    this.group.add(this.locks.group, this.marks.group, this.mark.group);
  }

  /** What the pointer can snap to while `moving` moves, for one session (a move, or the knife on part `only`); dispose it at the end. */
  targetsFor(moving: SnapMoving, only?: number): SnapTargets {
    const hidden = (): { part: number; faces: readonly number[] } | null => {
      const s = this.v.edit.selection;
      return s?.hiddenFaces.length && !isCutter(s.topology) ? { part: s.part, faces: s.hiddenFaces } : null;
    };
    const body = (id: number): Topology | null => {
      const s = this.v.edit.selection;
      return s?.part === id && s.topology.areas && !isCutter(s.topology) ? s.topology : null;
    };
    return new SnapTargets({ view: () => this.v.landing(), moving, hidden, body, ...(only === undefined ? {} : { only }) });
  }

  /** What a session of `mode` is given for `m` (TransformStart). */
  begin(mode: TransformStart['mode'], m: Moved): Pick<TransformStart, 'snap' | 'says'> {
    return { ...(mode === 'move' ? { snap: this.snapOf(m) } : {}), says: () => this.notes() };
  }

  /** What a move snaps to, and by which of its places. */
  private snapOf({ ids, pivot, more, extruding: ex, copies }: Moved): MoveSnap {
    const { v } = this;
    const el = v.elements();
    const { design: d, scene } = v.landing();
    // A body that made a cut is none of the ship's points, so it becomes one with none.
    const own = el && isCutter(el.o.t) ? undefined : (el?.o.part ?? ex?.part);
    // Copies and what is extruded leave what they come from where it is: that is a target too.
    const along = more.piece ? movedAlong(d, v.companion(), more.piece.id, more.piece.piece) : [];
    const parts: SnapMoving = el || ex || copies ? null : { parts: new Set([...ids, ...(more.carried?.keys() ?? []), ...along]) };
    const moving = (): SnapMoving => {
      const s = v.session();
      return el && s ? el.moving(s) : parts;
    };
    // A part with no mesh surface of its own goes by its box, taken now, before it is drawn moved.
    const meshed = (id: number): boolean => {
      const part = rowOf(d, id);
      return part !== null && isHullOrMeshLike(part.type);
    };
    const boxed = el || ex || more.piece ? [] : [...scene.boxesOf(ids.filter((id) => !meshed(id))).values()];
    const find = (): readonly api.Vec3[] => {
      if (el) return el.sources;
      if (ex) return extrudedPoints(ex);
      if (more.piece) return [];
      const corners = boxed.flatMap(({ min, max }) => Array.from({ length: 8 }, (_, i): api.Vec3 => [(i & 1 ? max : min)[0], (i & 2 ? max : min)[1], (i & 4 ? max : min)[2]]));
      const points = ids.filter(meshed).flatMap((id) => topologyOfPart(d, id, api.facesOf(d, id)).points as readonly api.Vec3[]);
      return [...points, ...corners];
    };
    let places: readonly api.Vec3[] | null = null;
    const byPivot = (): boolean => v.ctx.choices.snap.with === 'pivot';
    return {
      choice: () => v.ctx.choices.snap,
      target: (px, kinds) => {
        this.targets ??= this.targetsFor(moving());
        this.targets.leave(moving());
        return this.targets.find(px, kinds);
      },
      source: (at, by) => (byPivot() ? pivot : nearest((places ??= find()), [at[0] - by[0], at[1] - by[1], at[2] - by[2]], pivot)),
      merges: (from, hit) => {
        if (hit.kind !== 'point' || hit.part !== own || byPivot() || (ex && 'faces' in ex)) return false;
        // A point on the symmetry plane stays on it, and so gets to no point beside it.
        const plane = v.edit.mirror();
        return !plane || api.sideOfPlane(from, plane) !== 0 || api.sideOfPlane(hit.at, plane) === 0;
      },
    };
  }

  /**
   * Turns the running move of picked points or edges into a slide. Null when it is one; else what tells the user why it can't be,
   * the move going on as it was.
   */
  slide(): (() => void) | null {
    const { status } = this.v.ctx;
    const [s, el, sel] = [this.v.session(), this.v.elements(), this.v.edit.selection];
    if (!s || !el || !sel || s.mode !== 'move') return () => undefined;
    if (sel.mode === 'faces') return () => status(TEXT.slide.faces, 'problem');
    const { viewport } = this.v.landing();
    try {
      const run = el.slideOf(sel, s.startPx, (p) => (viewport.inFront(p) ? viewport.project(p) : null));
      if (!run) return () => status(TEXT.slide.nowhere, 'problem');
      s.slideBy(run);
      return null;
    } catch (err) {
      return () => reportRefusal(err, status);
    }
  }

  /** A key of a running session beyond its own (transformKeyRoute): G turns a move into a slide and back; E, F and C are the slide's; Page Up and Page Down the reach. */
  key(a: ModalExtra): void {
    const s = this.v.session();
    if (!s) return;
    if (a === 'transform.reachUp' || a === 'transform.reachDown') return this.farther(a === 'transform.reachUp' ? 1 : -1);
    if (a === 'slide.start') {
      // Refused, the reason stays in the status bar until the pointer moves.
      const refused = s.slide ? s.slideBy(null) : this.slide();
      if (refused) return refused();
    } else if (s.slide) s.slide.key(a === 'slide.even' ? 'even' : a === 'slide.flip' ? 'flip' : 'clamp');
    this.v.redraw();
  }

  /** The wheel during a session: away from the user reaches farther. */
  wheel(e: Pick<WheelEvent, 'deltaY' | 'deltaMode'>): void {
    if (e.deltaY) this.farther(e.deltaMode === 0 ? Math.max(-3, Math.min(3, -e.deltaY / 100)) : -Math.sign(e.deltaY));
  }

  /** A proportional move reaches `notches` farther. The choice draws the session again (TransformChoices.onChange). */
  private farther(notches: number): void {
    const { choices } = this.v.ctx;
    const s = this.v.session();
    if (s && this.v.elements()?.reached(s)) choices.setProportional({ reachFt: reachBy(choices.proportional.reachFt, notches) });
  }

  /** What the status line says beside the session's own words: how far it reaches, and the keys that count now. */
  private notes(): string[] {
    const { ctx, edit } = this.v;
    const [s, el, sel] = [this.v.session(), this.v.elements(), edit.selection];
    if (!s || !el || !sel) return [];
    if (s.slide) return [withKeys(TEXT.slide.keys, ctx.keymap())];
    const r = el.reached(s);
    if (r) return [TEXT.proportional.reach(formatLength(r.of.reachFt, ctx.units()), r.count), ...(el.o.islands ? [TEXT.proportional.median] : [])];
    return s.mode === 'move' && sel.mode !== 'faces' && offered('mesh.slide') && !edit.onEnds ? [withKeys(TEXT.slide.hint, ctx.keymap())] : [];
  }

  /** Draws the lines of the lock, the mark on the target, the circle a proportional move reaches to, and the rails a slide goes by (on both halves with live symmetry). */
  show(s: TransformSession): void {
    this.locks.set(s.pivot, s.slide || s.resting ? [] : lockLines(s.lock));
    this.v.element.dataset.lockLines = this.locks.axes; // read by the smoke test
    this.mark.show(s.hit);
    this.v.element.dataset.snap = s.hit?.kind ?? ''; // read by the smoke test
    const reach = this.v.elements()?.reached(s) ?? null;
    this.marks.reach(reach && s.pivot, reach?.of.reachFt);
    const run = s.slide;
    const side = run?.options.side;
    if (this.rails?.run === run && this.rails?.side === side) return;
    this.rails = run && { run, side };
    const plane = this.v.edit.mirror();
    type Lines = readonly (readonly [api.Vec3, api.Vec3])[];
    const both = (l: Lines): Lines => (plane ? [...l, ...l.map(([a, b]) => [api.mirrorPoint(a, plane), api.mirrorPoint(b, plane)] as const)] : l);
    const lines = run?.lines();
    // On a body a rail is the line it runs along, which is a curve.
    const t = this.v.elements()?.o.t;
    const drawn = (l: Lines): Lines => (t?.curves ? l.flatMap(([a, b]) => wayBetween(t, a, b)) : l);
    this.marks.slide(both(drawn(lines?.taken ?? [])), both(drawn(lines?.others ?? [])));
  }

  /** Turns what faces the camera, before each draw. */
  face(camera: THREE.Quaternion): void {
    this.marks.face(camera);
  }

  end(): void {
    this.locks.set([0, 0, 0], []);
    this.v.element.dataset.lockLines = '';
    this.targets?.dispose();
    this.targets = null;
    this.rails = null;
    this.mark.show(null);
    this.marks.clear();
    this.v.element.dataset.snap = '';
  }

  dispose(): void {
    this.locks.dispose();
    this.mark.dispose();
    this.marks.dispose();
    this.group.removeFromParent();
  }
}

/** Of `places`, the one nearest `at`; `or` with none. */
function nearest(places: readonly api.Vec3[], at: api.Vec3, or: api.Vec3): api.Vec3 {
  let best = or;
  let least = Infinity;
  for (const p of places) {
    const far = (p[0] - at[0]) ** 2 + (p[1] - at[1]) ** 2 + (p[2] - at[2]) ** 2;
    if (far < least) [best, least] = [p, far];
  }
  return best;
}
