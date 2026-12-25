// SPDX-License-Identifier: MIT
// The view's side of the turret panel (model/turret-panel.ts): its marks (turret-marks.ts), what is dragged and picked on
// them, and the turret drawn turned. A dot is dragged in the plane that faces the camera through it, with the marks drawn
// from core's changedTurretPoints meanwhile and the step made at the release. The ring and the arc only show: core's
// turretPose places the faces in the scene's own buffers, and the design doesn't change. A line is picked on an edge or a
// round end as a gear's hinge is (core's gearHinge), and the gunner is placed by a click on any surface.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { TEXT } from '../../shared/text';
import { questions } from '../../shared/questions';
import type { WorkspaceContext } from '../workspaces';
import { angleNear, edgeElements, Outlines, snapAngle } from './axis-drag';
import { handleNear } from './axis-marks';
import { partHit } from './landing';
import { hitsAt } from './picking';
import { placedRuns, type StateDrawing } from './ship-scene';
import { TurretMarks, type TurretDot, type TurretShape } from './turret-marks';

type Px = readonly [number, number];
type Mods = { ctrl: boolean; shift: boolean };

export interface TurretShown extends Omit<TurretShape, 'made'> {
  /** The turret, or null before it is made. */
  readonly id: number | null;
  /** The parts it is being made of, for the picks before it is made. */
  readonly parts: { readonly base: readonly number[]; readonly gun: readonly number[] };
}

/** What the panel takes back from the view. */
export interface TurretTaken {
  /** A dot let go, or a line or muzzle picked: the change of the points. */
  changed(change: api.TurretPointsChange): void;
  /** The ring or the arc is at `turn` and `tilt`, radians. */
  posed(turn: number, tilt: number): void;
}

export type TurretPickKind = 'base' | 'gun' | 'muzzle';

/** What the view does for the panel. Without it the panel works by its fields alone. */
export interface TurretView {
  show(shown: TurretShown, taken: TurretTaken): void;
  clear(): void;
  /** The next click names the base's line, the gun's line or the muzzle; `done` is called when the pick ends. */
  pick(what: TurretPickKind, done: () => void): () => void;
  /** The next click on the ship is where the gunner goes; null when called off. */
  place(done: (at: api.Vec3 | null) => void): () => void;
}

/** The way of `axis` or its opposite that is nearer `to`. */
export function nearerWay(axis: api.Vec3, to: api.Vec3): api.Vec3 {
  return axis[0] * to[0] + axis[1] * to[1] + axis[2] * to[2] >= 0 ? axis : [-axis[0] || 0, -axis[1] || 0, -axis[2] || 0];
}

/** The change a dot dragged to `at` makes; null for the ring's and the arc's, which change nothing. */
export function dotChange(dot: TurretDot, at: api.Vec3): api.TurretPointsChange | null {
  if (dot === 'muzzle') return { barrel: { muzzle: at } };
  return dot === 'turn' || dot === 'tilt' ? null : { [dot]: at };
}

/**
 * The change a picked line makes. `hinge` is what gearHinge read (its axis has no sense), `loop` whether it was read off
 * a round end or outline and not one edge, and `points` what they were.
 */
export function pickChange(what: TurretPickKind, hinge: api.GearHinge, loop: boolean, points: api.TurretPoints): api.TurretPointsChange {
  if (what === 'base') return { basePivot: hinge.at, baseAxis: nearerWay(hinge.axis, points.baseAxis) };
  if (what === 'gun') return { gunPivot: hinge.at, gunAxis: hinge.axis };
  // A round end faces away from the gun's pivot. One edge gives the place alone.
  const out: api.Vec3 = [hinge.at[0] - points.gunPivot[0], hinge.at[1] - points.gunPivot[1], hinge.at[2] - points.gunPivot[2]];
  return { barrel: loop ? { muzzle: hinge.at, dir: nearerWay(hinge.axis, out) } : { muzzle: hinge.at } };
}

/** Where the ray meets the plane through `through` square to `toward`; null when it runs along it. */
export function onPlane(ray: THREE.Ray, through: api.Vec3, toward: THREE.Vector3): api.Vec3 | null {
  const plane = new THREE.Plane().setFromNormalAndCoplanarPoint(toward.clone().normalize(), new THREE.Vector3(through[0], through[1], through[2]));
  return ray.intersectPlane(plane, new THREE.Vector3())?.toArray() ?? null;
}

/**
 * Where a gunner clicked in goes: the floor below the clicked surface, so that a wall or a seat's top means the floor there. A face that
 * looks down is taken as it is (the floor of a room with its gravity turned over), and so is a place no room holds.
 */
export function floorBelow(d: api.Design, point: api.Vec3, normal: api.Vec3): api.Vec3 {
  if (normal[2] < -0.7) return point;
  // A hair off the face, on the side it was seen from, so that the fall starts in the room.
  const off: api.Vec3 = [point[0] + 0.05 * normal[0], point[1] + 0.05 * normal[1], point[2] + 0.05 * normal[2]];
  const height = api.heightAboveFloor(d, off);
  return height > 0 ? [off[0], off[1], off[2] - height] : point;
}

/** An angle in degrees brought into (-180, 180]. */
export const wrapDeg = (deg: number): number => deg - 360 * Math.ceil((deg - 180) / 360);

interface Drag {
  readonly dot: TurretDot;
  readonly shown: TurretShown;
  /** The dot's place, or the ring's or arc's points, as the drag found them. */
  readonly from: api.Vec3;
  readonly circle: ((deg: number) => api.Vec3) | null;
  value: number;
  change: api.TurretPointsChange | null;
}

type Pick = { kind: TurretPickKind; done: () => void } | { kind: 'place'; done: (at: api.Vec3 | null) => void };

export class TurretInView implements TurretView {
  private readonly marks: TurretMarks;
  private panel: { shown: TurretShown; taken: TurretTaken } | null = null;
  private picking: Pick | null = null;
  private drag: Drag | null = null;
  private hot: TurretDot | null = null;
  private waiting = false;
  private offKey: (() => void) | null = null;
  /** The turret drawn turned now. */
  private posed: number | null = null;
  /** A part's drawing and its outlines, read once a design. */
  private read: { design: api.Design; drawings: Map<number, StateDrawing>; outlines: Map<number, Outlines> } | null = null;

  constructor(private readonly ctx: WorkspaceContext) {
    this.marks = new TurretMarks(ctx.view.scene, () => {
      ctx.view.viewport.invalidate();
      // Read by the smoke test: what is marked.
      ctx.view.element.dataset.turretMarks = JSON.stringify(this.marks.group.children.map((c) => c.name));
    });
  }

  show(shown: TurretShown, taken: TurretTaken): void {
    this.panel = { shown, taken };
    this.arm();
    this.redraw();
  }

  clear(): void {
    this.cancelPick();
    if (this.drag) this.end(false);
    this.panel = null;
    this.hot = null;
    this.unpose();
    this.arm();
    this.marks.show(null);
  }

  pick(what: TurretPickKind, done: () => void): () => void {
    return this.startPick({ kind: what, done }, what === 'base' ? TEXT.turret.hintBase : what === 'gun' ? TEXT.turret.hintGun : TEXT.turret.hintMuzzle);
  }

  place(done: (at: api.Vec3 | null) => void): () => void {
    return this.startPick({ kind: 'place', done }, TEXT.turret.placeHint);
  }

  // ------------------------------------------------------------------ picks

  private startPick(p: Pick, hint: string): () => void {
    this.cancelPick();
    this.picking = p;
    this.ctx.status(hint, 'note');
    const key = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      this.cancelPick();
    };
    window.addEventListener('keydown', key, true);
    this.offKey = () => window.removeEventListener('keydown', key, true);
    this.arm();
    this.redraw();
    return () => {
      if (this.picking === p) this.cancelPick();
    };
  }

  private cancelPick(): void {
    const p = this.endPick();
    if (!p) return;
    if (p.kind === 'place') p.done(null);
    else p.done();
  }

  private endPick(): Pick | null {
    const p = this.picking;
    if (!p) return null;
    this.picking = null;
    this.offKey?.();
    this.offKey = null;
    this.marks.offer(null);
    this.ctx.status('');
    this.arm();
    this.redraw();
    return p;
  }

  private cache(): NonNullable<TurretInView['read']> {
    const { design } = this.ctx.session.host;
    if (this.read?.design !== design) this.read = { design, drawings: new Map(), outlines: new Map() };
    return this.read;
  }

  /** The whole part as the view draws it, as drawn: turn 0, tilt 0. */
  private drawing(id: number): StateDrawing | null {
    const c = this.cache();
    let d = c.drawings.get(id);
    if (!d) {
      const { design, companion } = this.ctx.session.host;
      const drawn = questions.drawPart({ design, companion }, id);
      if (!drawn) return null;
      c.drawings.set(id, (d = drawn));
    }
    return d;
  }

  /** The part under `px` that the pick reads, its outlines, and the edges a click there would take. */
  private edgesAt(what: TurretPickKind, px: Px): { part: number; edges: ReturnType<Outlines['at']> } | null {
    const shown = this.panel?.shown;
    if (!shown) return null;
    const { base, gun } = shown.parts;
    const read = shown.id !== null ? [shown.id] : what === 'base' ? base : what === 'gun' || gun.length ? gun : base;
    const ray = this.ctx.view.viewport.ray(px);
    const part = hitsAt(this.ctx.view.scene, ray).find((id) => read.includes(id)) ?? (read.length === 1 ? read[0]! : null);
    if (part === null) return null;
    const c = this.cache();
    let outlines = c.outlines.get(part);
    if (!outlines) {
      const drawing = this.drawing(part);
      if (!drawing) return null;
      c.outlines.set(part, (outlines = new Outlines(drawing)));
    }
    return { part, edges: outlines.at(ray, this.project, px) };
  }

  private clickPick(p: Pick, px: Px): void {
    const shown = this.panel?.shown;
    if (!shown) return;
    const under = () => {
      const skip = new Set(this.ctx.view.shown.snapSkip());
      // The gunner never goes on their own turret.
      if (p.kind === 'place' && shown.id !== null) skip.add(shown.id);
      return partHit(this.ctx.view.scene, this.ctx.view.viewport.ray(px), skip);
    };
    if (p.kind === 'place') {
      const found = under();
      if (!found) return this.ctx.status(TEXT.turret.noPlace, 'problem');
      this.endPick();
      p.done(floorBelow(this.ctx.session.host.design, found.point, found.normal));
      return;
    }
    const found = this.edgesAt(p.kind, px);
    let hinge: api.GearHinge | null = null;
    try {
      hinge = found?.edges ? api.gearHinge(this.ctx.session.host.design, found.part, edgeElements(found.edges)) : null;
    } catch (err) {
      return this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
    }
    let change: api.TurretPointsChange;
    if (hinge) change = pickChange(p.kind, hinge, found!.edges!.length > 2, shown.points);
    else {
      const at = p.kind === 'muzzle' ? (under()?.point ?? null) : null;
      if (!at) return this.ctx.status(p.kind === 'muzzle' ? TEXT.turret.nothingThere : TEXT.turret.noLine, 'problem');
      change = { barrel: { muzzle: at } };
    }
    this.endPick();
    p.done();
    this.panel?.taken.changed(change);
  }

  // ------------------------------------------------------------------ the pointer

  private readonly project = (p: api.Vec3): [number, number] => this.ctx.view.viewport.project(p);

  /** Takes the view's left press and pointer while a panel is open, and gives them back. */
  private arm(): void {
    const want = this.panel !== null || this.picking !== null;
    if (want === this.waiting) return;
    this.waiting = want;
    this.ctx.view.toolPointer.wait(want ? this.wait() : null);
  }

  private wait(): NonNullable<Parameters<WorkspaceContext['view']['toolPointer']['wait']>[0]> {
    return {
      hover: (px) => this.hover(px),
      left: () => this.hover(null),
      click: (px) => {
        const p = this.picking;
        if (p) {
          this.clickPick(p, px);
          return true;
        }
        // A click on a dot is the dot's; any other selects as ever.
        return this.dotAt(px) !== null;
      },
      drag: {
        takes: (px) => this.dotAt(px) !== null,
        first: (px) => this.dotAt(px) !== null,
        move: (a, b, mods) => this.move(a, b, mods),
        end: (keep) => this.end(keep),
      },
    };
  }

  private dotAt(px: Px): TurretDot | null {
    if (this.picking || !this.marks.drawn) return null;
    return (handleNear(this.marks.drawn.dots, this.project, px)?.id as TurretDot | undefined) ?? null;
  }

  private hover(px: Px | null): void {
    const p = this.picking;
    if (p) {
      if (p.kind !== 'place') this.marks.offer((px && this.edgesAt(p.kind, px)?.edges) || null);
      return;
    }
    const hot = px ? this.dotAt(px) : null;
    if (hot === this.hot) return;
    this.hot = hot;
    this.ctx.status(hot ? TEXT.turret.dots[hot] : '');
    this.redraw();
  }

  private move(a: Px, b: Px, mods: Mods): void {
    let drag = this.drag;
    if (!drag) {
      const dot = this.dotAt(a);
      const drawn = this.marks.drawn;
      const shown = this.panel?.shown;
      if (!dot || !drawn || !shown) return;
      const circle = dot === 'turn' ? drawn.ring : dot === 'tilt' ? drawn.arc : null;
      const from = drawn.dots.find((d) => d.id === dot)!.at;
      const value = THREE.MathUtils.radToDeg(dot === 'tilt' ? shown.tilt : shown.turn);
      drag = this.drag = { dot, shown, from, circle, value, change: null };
    }
    const { dot, shown, circle } = drag;
    if (circle) {
      drag.value = angleNear(circle, this.project, b, drag.value);
      if (dot === 'tilt') drag.value = Math.min(90, Math.max(-90, drag.value));
      const rad = THREE.MathUtils.degToRad(wrapDeg(snapAngle(drag.value, mods)));
      const next = dot === 'turn' ? { ...shown, turn: rad } : { ...shown, tilt: rad };
      if (this.panel) this.panel.shown = next;
      this.redraw();
      this.panel?.taken.posed(next.turn, next.tilt);
      return;
    }
    const viewport = this.ctx.view.viewport;
    let at = onPlane(viewport.ray(b), drag.from, new THREE.Vector3(...(viewport.basis().toward as [number, number, number])));
    if (!at) return;
    const grid = this.ctx.gridSnap().gridFt;
    if (mods.ctrl) at = at.map((v) => Math.round(v / grid) * grid) as unknown as api.Vec3;
    drag.change = dotChange(dot, at);
    if (!drag.change) return;
    try {
      this.marks.show({ ...shown, made: shown.id !== null, points: api.changedTurretPoints(shown.points, drag.change) }, dot);
    } catch (err) {
      this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
    }
  }

  private end(keep: boolean): void {
    const drag = this.drag;
    if (!drag) return;
    this.drag = null;
    this.ctx.status('');
    if (keep && drag.change) this.panel?.taken.changed(drag.change);
    this.redraw();
  }

  // ------------------------------------------------------------------ drawing

  private redraw(): void {
    const shown = this.panel?.shown;
    // A dot under a drag has its marks from the move itself.
    if (!shown || (this.drag && !this.drag.circle)) return;
    this.pose(shown);
    this.marks.show({ ...shown, made: shown.id !== null }, this.hot);
  }

  /** The turret drawn turned and tilted as shown, or as the design has it at 0 and 0. */
  private pose(shown: TurretShown): void {
    const { id, turn, tilt } = shown;
    if (id === null || (turn === 0 && tilt === 0)) return this.unpose();
    const drawing = this.drawing(id);
    if (!drawing) return this.unpose();
    try {
      const pose = api.turretPose(this.ctx.session.host.design, id, { turn, tilt });
      this.ctx.view.scene.setStatePreview(id, placedRuns(drawing, pose.starts, pose.matrices), 'turret');
      this.posed = id;
    } catch (err) {
      this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
    }
    this.ctx.view.viewport.invalidate();
  }

  private unpose(): void {
    if (this.posed === null) return;
    this.ctx.view.scene.setStatePreview(this.posed, null, 'turret');
    this.posed = null;
    this.ctx.view.viewport.invalidate();
  }
}
