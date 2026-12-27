// SPDX-License-Identifier: MIT
// The plane gizmo the hull tools set a plane or an axis with (slice, cut, deform, array, symmetrize): a square in the
// plane, whose outline and center handle slide it within itself (a press inside it goes on to the view); an arrow
// along its normal, which moves it along that; and two rings, one for each of the angles it stands at (plane-angles.ts:
// how far it is tilted and turned from straight), which stop at straight by themselves. A ring seen edge-on is a line,
// and is dragged along it. An axis shows its line (which moves its point), one ring about its square direction nearest
// the line of sight (facing the view, a circle on screen, which tilts it toward the pointer), and for deform its from
// and to marks, which slide along it. The arrow form (an array's step) shows the arrow and its center handle alone.
// What a drag has reached stands at the pointer and can be typed (drag-number.ts). Shift gives fine steps as in G, R and
// S; with Ctrl a ring turns in 15° steps and the square and the arrow move in whole steps, and Ctrl over a face or a
// reference picture snaps the plane onto it. A drag only changes the panel's row, which previews: it never makes an
// undo step. Also here: the plane through a line drawn across the view, which comes out straight when it nearly is.
//
// The layout, the hit test and the drag's sums need no page, so the tests run them in Node.
//
// Prior art: Blender's Bisect tool (draw a line, then adjust the plane with its gizmo: an arrow to move it, a dial to
// turn it), and Blender's snapping with Align Rotation to Target (the plane takes the face's normal).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { Units } from '../../shared/ipc';
import { actionFor, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { otherButtonHeld, selectButton } from '../mouse-map';
import { VIEW_COLOURS } from '../theme';
import { formatLength, fromDisplay } from '../units';
import type { DragNumber } from './drag-number';
import { HIT_PX, MIN_AXIS_PX, ringWidth, toSegment } from './handles';
import { isClick } from './navigation';
import { drawnInView } from './picking';
import { normalOf, settledAngle, turnAxes, turnOf, wayOf, type PlaneTurn, type PlaneWay } from './plane-angles';
import type { ReferencePlanes } from './reference-planes';
import type { ShipScene } from './ship-scene';
import { TransformSession } from './transform';

type Px = readonly [number, number];
type Basis = { right: api.Vec3; up: api.Vec3; toward: api.Vec3 };
export type Plane = { point: api.Vec3; normal: api.Vec3 };
/** 'tilt' and 'swing': a plane's two rings, for the two angles of plane-angles.ts; 'turn': an axis's one ring. */
export type GizmoHit = 'move' | 'along' | 'turn' | 'tilt' | 'swing' | 'from' | 'to';
export type GizmoMode = 'plane' | 'axis' | 'arrow';
/** Two places along an axis from its point, in feet (deform's from and to), drawn as marks on it. */
export type Marks = readonly [number, number];
/**
 * What the gizmo shows: a plane or an axis, how large, and an axis's marks. `way`: the way that a plane's angles count from (the nearest when left out); `from`: the place
 * that its place along the arrow is counted from, for the number at the pointer (left out: from where the drag began).
 */
export type GizmoShown = Plane & { size: number; marks?: Marks; way?: PlaneWay; from?: api.Vec3 };
/** What Ctrl snaps onto: the face under the pointer (a point on it and its normal), or a reference picture. */
export type SnapTarget = { face?: Plane; reference?: api.ReferencePlane };

/** What the gizmo needs of the view: where a point falls on screen, the line of sight through a pixel, the camera's axes, and the scale at a point. */
export interface GizmoView {
  project(p: api.Vec3): Px;
  ray(px: Px): THREE.Ray;
  basis(): Basis;
  feetPerPixelAt(p: api.Vec3): number;
}

/**
 * What a drag in the live view needs besides: the pointer on the canvas, the units, a redraw, Ctrl's target, and the
 * effective keymap, whose transform.cancel calls the drag off.
 */
export interface GizmoLive {
  at(e: MouseEvent): Px;
  units(): Units;
  /** The snap step Ctrl moves by, in feet. */
  snapFt(): number;
  invalidate(): void;
  snapAt(px: Px): SnapTarget | null;
  keymap(): readonly Binding[];
  /** The number at the pointer; left out, a drag shows none. */
  number?(): DragNumber;
}

// Sizes as shares of the gizmo's size (feet): the square's side is the size.
export const ARROW_LEN = 0.6;
/** The least gap, in feet, a dragged from or to mark leaves to the other, so from stays below to. */
const MARK_GAP = 0.05;
const RING = 0.4;
const RING_POINTS = 48;
const SHAFT_R = 0.006;
const CONE_LEN = 0.06;
const CONE_R = 0.02;
const RING_TUBE = 0.005;
// Drawn after the ship, over everything, as the drag handles are.
const RENDER_ORDER = 5;
const ALPHA = { fill: 0.12, line: 0.75, hover: 1 } as const;
// A normal closer than this to square to the line of sight (its sine) has the ring turn about the screen's right.
const FACING = 0.1;
// A plane within 15° of facing the view (the cosine) would show its ring edge-on, so the ring is drawn as a circle on
// screen instead, and dragging it tilts the plane toward the pointer's travel, as a trackball: a ring's radius of travel
// tilts it a radian. Ctrl steps the tilt by 15°.
const FACES_VIEW = Math.cos((15 * Math.PI) / 180);
const TILT_STEP = 15;
// A plane's ring whose axis is nearer than this to square to the line of sight (its cosine) is seen nearly edge-on: it is dragged along the line that it looks like.
const EDGE_ON = 0.3;
/** A drawn line this near a straight direction becomes straight, in degrees. */
export const LINE_STRAIGHT_WITHIN = 5;
/** A ship's axis drawn shorter than this share of its length says no direction for a line to go straight in. */
const AXIS_SEEN = 0.3;
// The view looks along a ship's axis when it is within this of it: the plane of a line drawn straight holds that axis then, and not the line of sight.
const LOOKS_ALONG = Math.cos((25 * Math.PI) / 180);
// The square is grabbed by its outline, within this of an edge (a band twice as wide), or by its center handle, a dot
// this wide on screen; a press inside it otherwise goes on to the view (a click, a tweak, a box), as Blender's gizmos.
const OUTLINE_PX = 4;
const CENTER_PX = 6;
// The center handle's reach: its dot and 2 px; the arrow's grab starts just past it, so the base of the arrow is the arrow's.
const CENTER_HIT_PX = 5;
// An axis's from and to marks: dots this wide on screen in the accent, so they read apart from the white axis they sit
// on, grabbed within HIT_PX of their middle.
const MARK_PX = 14;

// ------------------------------------------------------------------ vectors

const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const plus = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const minus = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const times = (a: api.Vec3, k: number): api.Vec3 => [a[0] * k, a[1] * k, a[2] * k];
const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const length = (a: api.Vec3): number => Math.hypot(a[0], a[1], a[2]);
/** -0 made 0, so a plane reads the same however it was reached. */
const clean = (a: api.Vec3): api.Vec3 => [a[0] + 0, a[1] + 0, a[2] + 0];
const unit = (a: api.Vec3): api.Vec3 => clean(times(a, 1 / length(a)));
const vec = (v: THREE.Vector3): api.Vec3 => [v.x, v.y, v.z];

/** `a` with its part along unit `n` taken out. */
const across = (a: api.Vec3, n: api.Vec3): api.Vec3 => minus(a, times(n, dot(a, n)));

/** `v` turned by `deg` degrees, right-handed, about unit `axis` (Rodrigues). */
function turned(v: api.Vec3, axis: api.Vec3, deg: number): api.Vec3 {
  const t = (deg * Math.PI) / 180;
  const c = Math.cos(t);
  const s = Math.sin(t);
  return plus(plus(times(v, c), times(cross(axis, v), s)), times(axis, dot(axis, v) * (1 - c)));
}

/** Two unit directions in the plane square to unit `n`, square to each other, with u × v = n. */
function inPlane(n: api.Vec3): { u: api.Vec3; v: api.Vec3 } {
  // The world axis least along n, made square to it.
  const k = [0, 1, 2].reduce((best, i) => (Math.abs(n[i]!) < Math.abs(n[best]!) ? i : best), 0);
  const axis: api.Vec3 = [k === 0 ? 1 : 0, k === 1 ? 1 : 0, k === 2 ? 1 : 0];
  const u = unit(across(axis, n));
  return { u, v: unit(cross(n, u)) };
}

/**
 * The axis the ring turns the plane about: the direction in the plane nearest the line of sight, so the normal sweeps
 * across the screen as the pointer goes round; looking straight along the normal, the screen's right laid in the plane.
 */
export function turnAxis(normal: api.Vec3, b: Basis): api.Vec3 {
  const n = unit(normal);
  const a = across(b.toward, n);
  if (length(a) >= FACING) return unit(a);
  const r = across(b.right, n);
  return unit(length(r) > 1e-9 ? r : across(b.up, n));
}

/** Whether a plane (or an axis) along unit `n` faces the view so nearly that its ring is a circle on screen. */
const facesView = (n: api.Vec3, b: Basis): boolean => Math.abs(dot(n, b.toward)) >= FACES_VIEW;

// ------------------------------------------------------------------ a plane from a line, and Ctrl's snap

const AXES: readonly api.Vec3[] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

/**
 * The line drawn from `a` to `b`, straight, when it is within LINE_STRAIGHT_WITHIN degrees of it: its end `b` moved, and which of the ship's axes it follows as that is
 * drawn at `at`, or null for one level or upright on the screen. An axis comes before the screen. Null when it is as crooked as it was meant to be.
 */
export function straightLine(a: Px, b: Px, view: Pick<GizmoView, 'project' | 'feetPerPixelAt'>, at: api.Vec3): { b: Px; axis: 0 | 1 | 2 | null } | null {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const long = Math.hypot(dx, dy);
  if (long < 1e-6) return null;
  const least = Math.cos((LINE_STRAIGHT_WITHIN * Math.PI) / 180);
  let best: { dir: Px; axis: 0 | 1 | 2 | null; cos: number } | null = null;
  const offer = (x: number, y: number, axis: 0 | 1 | 2 | null): void => {
    const l = Math.hypot(x, y);
    const cos = (dx * x + dy * y) / (l * long);
    if (Math.abs(cos) >= least - 1e-12 && (!best || Math.abs(cos) > best.cos)) best = { dir: [(Math.sign(cos) * x) / l, (Math.sign(cos) * y) / l], axis, cos: Math.abs(cos) };
  };
  const [o, ft] = [view.project(at), 20 * view.feetPerPixelAt(at)];
  AXES.forEach((e, i) => {
    const p = view.project(plus(at, times(e, ft)));
    if (Math.hypot(p[0] - o[0], p[1] - o[1]) >= AXIS_SEEN * 20) offer(p[0] - o[0], p[1] - o[1], i as 0 | 1 | 2);
  });
  if (!best) {
    offer(1, 0, null);
    offer(0, 1, null);
  }
  const found = best as { dir: Px; axis: 0 | 1 | 2 | null } | null;
  return found && { b: [a[0] + found.dir[0] * long, a[1] + found.dir[1] * long], axis: found.axis };
}

/**
 * The plane of a line drawn across the view, as planeFromLine gives it, but straight where the line nearly is (straightLine): a line along one of the ship's axes gives a
 * plane that holds that axis, and where the view looks along another axis, that one too, so that it comes out level or square and not slanted by the perspective. `free`
 * (Ctrl): as drawn. Straight, it leaves the lines of sight, so in a perspective view it meets the line at one depth only: at `seen`, where the line's middle lies on the part.
 */
export function planeDrawn(a: Px, b: Px, view: Pick<GizmoView, 'project' | 'feetPerPixelAt' | 'ray'>, near: api.Vec3 = [0, 0, 0], free = false, seen: api.Vec3 | null = null): Plane {
  const s = free ? null : straightLine(a, b, view, near);
  if (!s) return planeFromLine(a, b, view, near);
  const p = planeFromLine(a, s.b, view, near);
  if (s.axis === null) return p;
  const sight = unit(vec(view.ray([(a[0] + s.b[0]) / 2, (a[1] + s.b[1]) / 2]).direction));
  const other = AXES.find((e, i) => i !== s.axis && Math.abs(dot(e, sight)) >= LOOKS_ALONG);
  const n = unit(cross(AXES[s.axis]!, other ?? sight));
  const point = seen ? clean(plus(p.point, times(n, dot(minus(seen, p.point), n)))) : p.point;
  return { point, normal: clean(dot(n, p.normal) < 0 ? times(n, -1) : n) };
}

/**
 * The plane through the line drawn from `a` to `b` on the view and the view's direction, as Blender's Bisect makes
 * one: it holds the line of sight through each end. Its normal points to the left of the line as drawn (anticlockwise
 * on screen); its point is on the line of sight through the line's middle, nearest `near` (the origin by default).
 */
export function planeFromLine(a: Px, b: Px, view: { ray(px: Px): THREE.Ray }, near: api.Vec3 = [0, 0, 0]): Plane {
  const ra = view.ray(a);
  const rb = view.ray(b);
  const da = vec(ra.direction.clone().normalize());
  const db = vec(rb.direction.clone().normalize());
  // A point a foot along each ray: in a perspective view the two share the eye, in an orthographic one the direction.
  const edge = minus(plus(vec(rb.origin), db), plus(vec(ra.origin), da));
  const dir = unit(plus(da, db));
  let n = cross(edge, dir);
  if (length(n) < 1e-12) n = inPlane(dir).u; // no line drawn: any plane holding the line of sight
  const o = times(plus(vec(ra.origin), vec(rb.origin)), 0.5);
  return { point: clean(plus(o, times(dir, dot(minus(near, o), dir)))), normal: unit(n) };
}

/** The plane snapped with Ctrl: onto the face under the pointer, else a picture's plane (its centre, facing as it faces), else as it was. */
export function snapPlane(p: Plane, target: { face?: Plane; reference?: api.ReferencePlane }): Plane {
  if (target.face) return { point: clean([...target.face.point] as api.Vec3), normal: unit(target.face.normal) };
  const r = target.reference;
  if (r) return { point: clean([...r.origin] as api.Vec3), normal: unit(cross(r.u as api.Vec3, r.v as api.Vec3)) };
  return p;
}

/**
 * What Ctrl snaps onto under the pointer's `ray`: the nearest drawn face of the ship or of `also` (the tool's preview),
 * a face whose image is fully clear left out as a click leaves it, or the nearest shown picture, whichever is nearer.
 */
export function snapTargetAt(ray: THREE.Ray, o: { scene: ShipScene; also: readonly THREE.Object3D[]; planes: ReferencePlanes }): SnapTarget | null {
  const caster = new THREE.Raycaster();
  caster.ray.copy(ray);
  const roots = [o.scene.root, ...o.also];
  for (const r of roots) r.updateMatrixWorld(true);
  const hit = caster.intersectObjects(roots, true).find((h) => {
    if (!h.face || !(h.object instanceof THREE.Mesh) || !drawnInView(h.object)) return false;
    const id = h.object.userData.partId;
    return typeof id !== 'number' || !o.scene.seesThrough(id, h.face.materialIndex);
  });
  const seen = new Map<string, api.ReferencePlane>();
  const pic = o.planes.hit(ray, (p) => {
    seen.set(p.id, p);
    return p.shown;
  });
  const reference = pic ? seen.get(pic.id) : undefined;
  if (pic && reference && (!hit || pic.distance < hit.distance)) return { reference };
  if (!hit?.face) return null;
  const n = hit.face.normal.clone().applyMatrix3(new THREE.Matrix3().getNormalMatrix(hit.object.matrixWorld)).normalize();
  return { face: { point: vec(hit.point), normal: vec(n) } };
}

// ------------------------------------------------------------------ the layout and the hit test

export interface GizmoLayout {
  /** The square's corners on screen (plane mode). */
  square: readonly Px[] | null;
  /** The square's center handle on screen (plane mode). */
  center: Px | null;
  /** The arrow, from the point to its tip (plane mode). */
  arrow: readonly [Px, Px] | null;
  /** The axis's line through its point (axis mode). */
  line: readonly [Px, Px] | null;
  /** The axis's from and to marks on screen (axis mode, when it has them). */
  marks: readonly [Px, Px] | null;
  /** An axis's ring; empty in the other forms, which have none. */
  ring: readonly Px[];
  /** A plane's two rings; null in the other forms. */
  rings: { readonly tilt: readonly Px[]; readonly swing: readonly Px[] } | null;
}

/** Two directions square to unit `axis` and to each other, x, y and the axis right-handed. */
function roundAxis(axis: api.Vec3): readonly [api.Vec3, api.Vec3] {
  const { u, v } = inPlane(axis);
  return [u, v];
}

/** Where the gizmo of plane `p` falls on screen, in `mode`; `circle` fixes an axis's ring's form (a circle on screen or the 3D ring) where its facing would pick it. */
export function layoutGizmo(p: GizmoShown, mode: GizmoMode, view: Pick<GizmoView, 'project' | 'basis'>, circle?: boolean): GizmoLayout {
  const n = unit(p.normal);
  const at = (d: api.Vec3, k: number): Px => view.project(plus(p.point, times(d, k * p.size)));
  const { u, v } = inPlane(n);
  const h = 0.5;
  const square = mode === 'plane' ? [view.project(plus(p.point, times(plus(u, v), h * p.size))), view.project(plus(p.point, times(minus(v, u), h * p.size))), view.project(plus(p.point, times(plus(u, v), -h * p.size))), view.project(plus(p.point, times(minus(u, v), h * p.size)))] : null;
  const b = view.basis();
  const drawn = ([x, y]: readonly api.Vec3[]): Px[] =>
    Array.from({ length: RING_POINTS }, (_, i) => {
      const t = (2 * Math.PI * i) / RING_POINTS;
      return view.project(plus(p.point, plus(times(x!, Math.cos(t) * RING * p.size), times(y!, Math.sin(t) * RING * p.size))));
    });
  const axes = mode === 'plane' ? turnAxes(turnOf(n, p.way)) : null;
  return {
    square,
    center: mode !== 'axis' ? view.project(p.point) : null,
    arrow: mode !== 'axis' ? [view.project(p.point), at(n, ARROW_LEN)] : null,
    line: mode === 'axis' ? [at(n, -0.5), at(n, 0.5)] : null,
    marks: mode === 'axis' && p.marks ? [view.project(plus(p.point, times(n, p.marks[0]))), view.project(plus(p.point, times(n, p.marks[1])))] : null,
    // An axis's ring lies along it, about its turn axis; facing the view, a circle on screen.
    ring: mode !== 'axis' ? [] : drawn((circle ?? facesView(n, b)) ? [b.right, b.up] : [n, cross(turnAxis(n, b), n)]),
    rings: axes && { tilt: drawn(roundAxis(axes.tilt)), swing: drawn(roundAxis(axes.turn)) },
  };
}

const longEnough = (s: readonly [Px, Px]): boolean => Math.hypot(s[1][0] - s[0][0], s[1][1] - s[0][1]) >= MIN_AXIS_PX;

/** The distance from `px` to the nearest side of the closed outline `q`. */
function toOutline(px: Px, q: readonly Px[]): number {
  let d = Infinity;
  for (let i = 0; i < q.length; i++) d = Math.min(d, toSegment(px, q[i]!, q[(i + 1) % q.length]!));
  return d;
}

/**
 * What a press at `px` takes, in order: an axis's from and to marks (the nearer), within HIT_PX of their middle; the
 * square's center handle (a slide in the plane), within HIT_PX; the arrow
 * (along the normal) or an axis's line (its point moves), within HIT_PX; a ring, within HIT_PX of its outline, the
 * nearer of a plane's two; the square's outline (a slide), within OUTLINE_PX. Inside the square a press takes nothing,
 * so it goes on to the view. An arrow or line drawn shorter than MIN_AXIS_PX (pointing at the camera) and an axis's ring
 * thinner than it (edge-on) are not offered; a plane's ring always is, as the line that it looks like then.
 */
export function gizmoAt(px: Px, l: GizmoLayout): GizmoHit | null {
  if (l.marks) {
    const d = l.marks.map((m) => Math.hypot(px[0] - m[0], px[1] - m[1]));
    const k = d[1]! < d[0]! ? 1 : 0;
    if (d[k]! <= HIT_PX) return k === 0 ? 'from' : 'to';
  }
  if (l.center && Math.hypot(px[0] - l.center[0], px[1] - l.center[1]) <= CENTER_HIT_PX) return 'move';
  if (l.arrow && longEnough(l.arrow)) {
    // The arrow's grab starts just past the center handle's reach.
    const [a, z] = l.arrow;
    const len = Math.hypot(z[0] - a[0], z[1] - a[1]);
    const from: Px = [a[0] + ((z[0] - a[0]) / len) * CENTER_HIT_PX, a[1] + ((z[1] - a[1]) / len) * CENTER_HIT_PX];
    if (toSegment(px, from, z) <= HIT_PX) return 'along';
  }
  if (l.line && longEnough(l.line) && toSegment(px, l.line[0], l.line[1]) <= HIT_PX) return 'move';
  if (l.ring.length > 0 && ringWidth(l.ring) >= MIN_AXIS_PX && toOutline(px, l.ring) <= HIT_PX) return 'turn';
  if (l.rings) {
    const d = [toOutline(px, l.rings.tilt), toOutline(px, l.rings.swing)] as const;
    if (Math.min(...d) <= HIT_PX) return d[1] < d[0] ? 'swing' : 'tilt';
  }
  if (l.square && toOutline(px, l.square) <= OUTLINE_PX) return 'move';
  return null;
}

// ------------------------------------------------------------------ a drag

/**
 * How far one of a plane's rings has been dragged round its axis, in degrees: where the pointer's line of sight meets the ring's plane, so that the place that was grabbed
 * stays under it; for a ring seen nearly edge-on, along the line it looks like, a radian for its radius. Counted from move to move, so it goes round more than once, and
 * Shift counts a tenth.
 */
class RingTurn {
  private counted = 0;
  private last: number;
  private readonly x: api.Vec3;
  private readonly y: api.Vec3;
  /** On screen, the way that the ring's near side goes as it turns on, over its radius; null for a ring that is seen as one. */
  private readonly line: Px | null;

  constructor(private readonly o: { readonly view: GizmoView; readonly at: api.Vec3; readonly axis: api.Vec3; readonly radiusFt: number; readonly press: Px }) {
    [this.x, this.y] = roundAxis(o.axis);
    const b = o.view.basis();
    const near = across(b.toward, o.axis);
    if (Math.abs(dot(o.axis, b.toward)) >= EDGE_ON || length(near) < 1e-9) this.line = null;
    else {
      const way = cross(o.axis, unit(near));
      const px = Math.max(MIN_AXIS_PX, o.radiusFt / o.view.feetPerPixelAt(o.at));
      this.line = [dot(way, b.right) / px, -dot(way, b.up) / px];
    }
    this.last = this.angle(o.press) ?? 0;
  }

  /** Where `px` is round the ring, in radians; null where its line of sight doesn't meet the ring's plane. */
  private angle(px: Px): number | null {
    const { view, at, axis } = this.o;
    if (this.line) return (px[0] - this.o.press[0]) * this.line[0] + (px[1] - this.o.press[1]) * this.line[1];
    const r = view.ray(px);
    const [from, dir] = [vec(r.origin), vec(r.direction)];
    const toward = dot(dir, axis);
    if (Math.abs(toward) < 1e-9 * length(dir)) return null;
    const t = dot(minus(at, from), axis) / toward;
    const p = minus(plus(from, times(dir, t)), at);
    return t < 0 || length(p) < 1e-9 ? null : Math.atan2(dot(p, this.y), dot(p, this.x));
  }

  to(px: Px, fine: boolean): number {
    const now = this.angle(px);
    if (now !== null) {
      const by = this.line ? now - this.last : now - this.last - 2 * Math.PI * Math.round((now - this.last) / (2 * Math.PI));
      this.counted += by * (fine ? 0.1 : 1);
      this.last = now;
    }
    return (this.counted * 180) / Math.PI;
  }
}

/**
 * One drag of the gizmo, from the plane it started at: a transform session about the plane's point does the pointer's
 * sums (Shift's fine steps, Ctrl's 15° turns), and the move, the travel or the turn is laid onto the plane. A plane's
 * two rings turn one of its angles each (RingTurn).
 */
export class PlaneDrag {
  readonly start: Plane;
  private readonly kind: GizmoHit;
  private readonly session: TransformSession;
  private readonly b: Basis;
  private readonly axis: api.Vec3;
  private readonly step: number;
  private readonly view: GizmoView;
  private readonly press: Px;
  private readonly ftPerPx: number;
  /** A ring drag of a plane facing the view: a tilt toward the pointer's travel, a radian per ring's radius of it. */
  private readonly tilt: { radiusPx: number } | null;
  /** A drag of one of a plane's two rings: which angle, the angles it began at, and what they are now. */
  private readonly ring: { readonly of: 'tilt' | 'turn'; readonly from: PlaneTurn; readonly round: RingTurn; now: number } | null;
  /** How far the arrow has moved the plane, in feet. */
  private went = 0;

  /** `ringFt`: the radius of a plane's rings; `way`: the way its angles count from. */
  constructor(o: { kind: GizmoHit; start: Plane; press: Px; view: GizmoView; units: Units; snapFt: number; ringFt?: number; way?: PlaneWay }) {
    this.kind = o.kind;
    this.view = o.view;
    this.press = o.press;
    this.ftPerPx = o.view.feetPerPixelAt(o.start.point);
    const pivotPx = o.view.project(o.start.point);
    this.tilt = o.kind === 'turn' && facesView(unit(o.start.normal), o.view.basis()) ? { radiusPx: Math.max(MIN_AXIS_PX, Math.hypot(o.press[0] - pivotPx[0], o.press[1] - pivotPx[1])) } : null;
    this.start = { point: [...o.start.point] as api.Vec3, normal: unit(o.start.normal) };
    const from = turnOf(this.start.normal, o.way ?? wayOf(this.start.normal));
    const of = o.kind === 'swing' ? 'turn' : 'tilt';
    this.ring = o.kind !== 'tilt' && o.kind !== 'swing' ? null : { of, from, round: new RingTurn({ view: o.view, at: this.start.point, axis: turnAxes(from)[of], radiusFt: o.ringFt ?? 1, press: o.press }), now: from[of] };
    this.b = o.view.basis();
    this.axis = turnAxis(this.start.normal, this.b);
    // Ctrl with nothing to snap onto: the arrow and the square move by the snap step, as G does.
    this.step = o.snapFt;
    this.session = new TransformSession({
      mode: o.kind === 'turn' && !facesView(this.start.normal, this.b) ? 'rotate' : 'move',
      ids: [],
      pivot: this.start.point,
      viewRight: this.b.right,
      viewUp: this.b.up,
      viewToward: this.b.toward,
      ftPerPx: this.ftPerPx,
      pivotPx: o.view.project(this.start.point),
      startPx: o.press,
      units: o.units,
      snapFt: o.snapFt,
    });
  }

  /** What stands at the pointer: the angle its ring is at, or how far its arrow went, in feet; null for a drag that has no one number. */
  get value(): { readonly deg: number } | { readonly ft: number } | null {
    return this.ring ? { deg: this.ring.now } : this.kind === 'along' ? { ft: this.went } : null;
  }

  /** The plane with that number typed: the ring's angle, or how far the arrow goes from where it began, in feet. */
  typed(value: number): Plane {
    const { point, normal } = this.start;
    if (this.ring) {
      this.ring.now = value;
      return { point, normal: normalOf({ ...this.ring.from, [this.ring.of]: value }) };
    }
    this.went = value;
    return { point: clean(plus(point, times(normal, value))), normal };
  }

  /** The pointer at `px`: the plane now. With Ctrl and a target under the pointer, the plane snapped onto it. */
  pointer(px: Px, mods: { ctrl: boolean; shift: boolean }, snap?: SnapTarget | null): Plane {
    if (this.ring && !(mods.ctrl && snap && (snap.face || snap.reference))) {
      return this.typed(settledAngle(this.ring.from[this.ring.of] + this.ring.round.to(px, mods.shift), { steps: mods.ctrl, fine: mods.shift }));
    }
    const onto = mods.ctrl && snap && (snap.face || snap.reference);
    // The session follows the pointer either way, so letting Ctrl go carries on from where the pointer is.
    this.session.pointer(px, { ctrl: this.kind === 'turn' && !this.tilt && mods.ctrl && !onto, shift: mods.shift });
    if (onto) {
      const p = snapPlane(this.start, snap);
      if (this.ring) this.ring.now = turnOf(p.normal, this.ring.from.way)[this.ring.of];
      return p;
    }
    const n = this.start.normal;
    if (this.tilt) {
      // The pointer's travel (as the session counts it, with Shift's fine steps), laid on the view: the normal tips
      // toward it, about the in-plane direction square to it.
      const m = this.session.matrix();
      const w: api.Vec3 = [m[3]!, m[7]!, m[11]!];
      const travel = length(w) / this.ftPerPx;
      if (travel < 1e-9) return { point: this.start.point, normal: n };
      let deg = (travel / this.tilt.radiusPx) * (180 / Math.PI);
      if (mods.ctrl) deg = Math.round(deg / TILT_STEP) * TILT_STEP;
      // About the side facing the viewer, so a drag toward a side tips that side toward the pointer whichever way n points.
      const f = dot(n, this.b.toward) < 0 ? times(n, -1) : n;
      return { point: this.start.point, normal: unit(turned(n, unit(cross(f, w)), deg)) };
    }
    if (this.kind === 'turn') return { point: this.start.point, normal: unit(turned(n, this.axis, -this.session.degrees)) };
    const m = this.session.matrix();
    const d: api.Vec3 = [m[3]!, m[7]!, m[11]!]; // the pointer's travel on the view plane through the point, in feet
    if (this.kind === 'along') return this.typed(this.travel(mods.ctrl));
    // A slide in the plane: the grabbed point goes where the pointer's line of sight meets the plane, so it stays under
    // the pointer in a perspective view as in an orthographic one; seen edge-on, the travel along it. The pointer is
    // the one the session counts (Shift's fine steps), back in pixels.
    const at: Px = [this.press[0] + dot(d, this.b.right) / this.ftPerPx, this.press[1] - dot(d, this.b.up) / this.ftPerPx];
    const from = Math.abs(dot(n, this.b.toward)) >= FACING ? this.onPlane(this.press) : null;
    const to = from ? this.onPlane(at) : null;
    let moved = from && to ? minus(to, from) : across(d, n);
    if (mods.ctrl) {
      // Ctrl with nothing to snap onto: whole steps along the square's two sides, as the arrow and G step.
      const { u, v } = inPlane(n);
      const round = (k: number): number => Math.round(k / this.step) * this.step;
      moved = plus(times(u, round(dot(moved, u))), times(v, round(dot(moved, v))));
    }
    return { point: clean(plus(this.start.point, moved)), normal: n };
  }

  /** A mark's drag (from or to on an axis): the pointer's travel along the axis as drawn, in feet, as the arrow's. */
  along(px: Px, mods: { ctrl: boolean; shift: boolean }): number {
    this.session.pointer(px, { ctrl: false, shift: mods.shift });
    return this.travel(mods.ctrl);
  }

  /**
   * The pointer's travel (as the session counts it) along the normal as drawn on screen, as an axis-locked G measures
   * it; facing the viewer, the travel up. Ctrl: whole steps.
   */
  private travel(ctrl: boolean): number {
    const n = this.start.normal;
    const m = this.session.matrix();
    const d: api.Vec3 = [m[3]!, m[7]!, m[11]!];
    const sx = dot(n, this.b.right);
    const sy = dot(n, this.b.up);
    const drawn2 = sx * sx + sy * sy;
    const dx = dot(d, this.b.right);
    const dy = dot(d, this.b.up);
    const k = drawn2 < FACING * FACING ? dy : (dx * sx + dy * sy) / drawn2;
    return ctrl ? Math.round(k / this.step) * this.step : k;
  }

  /** Where the line of sight through `px` meets the plane the drag started from; null when it runs along it or away. */
  private onPlane(px: Px): api.Vec3 | null {
    const r = this.view.ray(px);
    const n = this.start.normal;
    const dir = vec(r.direction);
    const toward = dot(dir, n);
    if (Math.abs(toward) < 1e-9 * length(dir)) return null;
    const t = dot(minus(this.start.point, vec(r.origin)), n) / toward;
    return t < 0 ? null : plus(vec(r.origin), times(dir, t));
  }
}

// ------------------------------------------------------------------ drawing, and the drag in the live view

/** An angle as it stands at the pointer and in the panel: '12.5', '0'. */
export const degreesText = (deg: number): string => String(Number(deg.toFixed(1)) + 0);

/** The gizmo drawn in the view (a group for ShipScene.overlays), its hit test, and its drag. */
export class PlaneGizmo {
  readonly group = new THREE.Group();
  private shown: GizmoShown | null = null;
  private mode: GizmoMode = 'plane';
  private hovered: GizmoHit | null = null;
  /** During a drag, the ring's form as the press found it (a circle on screen or the 3D ring), so it doesn't switch mid-tilt. */
  private circle: boolean | null = null;
  private changed: ((p: Plane, marks?: Marks) => void) | null = null;
  private stop: (() => void) | null = null;
  private readonly frame = new THREE.Group();
  private readonly fill: THREE.Mesh;
  private readonly outline: THREE.LineLoop;
  private readonly arrow: THREE.Group;
  private readonly line: THREE.Group;
  private readonly ring: THREE.Mesh;
  /** A plane's two. */
  private readonly rings: Readonly<Record<'tilt' | 'swing', THREE.Mesh>>;
  private readonly center: THREE.Mesh;
  private readonly marks: readonly [THREE.Mesh, THREE.Mesh];
  private readonly mats = { fill: this.mat(ALPHA.fill), move: this.mat(ALPHA.line), along: this.mat(ALPHA.line), turn: this.mat(ALPHA.line), tilt: this.mat(ALPHA.line), swing: this.mat(ALPHA.line), from: this.mat(ALPHA.line, VIEW_COLOURS.preview), to: this.mat(ALPHA.line, VIEW_COLOURS.preview) };
  private readonly outlineMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.measure, transparent: true, opacity: ALPHA.line, depthTest: false, depthWrite: false });
  private readonly geometries: THREE.BufferGeometry[] = [];

  constructor(
    private readonly view: GizmoView,
    private readonly live?: GizmoLive,
  ) {
    this.group.name = 'plane gizmo';
    this.group.visible = false;
    // Built in the frame (u, v, n), at a size of 1; the group carries the point and the size.
    this.fill = new THREE.Mesh(this.keep(new THREE.PlaneGeometry(1, 1)), this.mats.fill);
    const corners = new Float32Array([0.5, 0.5, 0, -0.5, 0.5, 0, -0.5, -0.5, 0, 0.5, -0.5, 0]);
    this.outline = new THREE.LineLoop(this.keep(new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(corners, 3))), this.outlineMat);
    // Along +Z: three's cylinders and cones are built along +Y and turned.
    const shaft = (from: number, to: number, m: THREE.Material): THREE.Mesh =>
      new THREE.Mesh(this.keep(new THREE.CylinderGeometry(SHAFT_R, SHAFT_R, to - from, 8).translate(0, (from + to) / 2, 0).rotateX(Math.PI / 2)), m);
    const cone = (at: number, m: THREE.Material): THREE.Mesh => new THREE.Mesh(this.keep(new THREE.ConeGeometry(CONE_R, CONE_LEN, 12).translate(0, at - CONE_LEN / 2, 0).rotateX(Math.PI / 2)), m);
    this.arrow = new THREE.Group().add(shaft(0, ARROW_LEN - CONE_LEN, this.mats.along), cone(ARROW_LEN, this.mats.along));
    this.line = new THREE.Group().add(shaft(-0.5, 0.5 - CONE_LEN, this.mats.move), cone(0.5, this.mats.move));
    this.frame.add(this.fill, this.outline, this.arrow, this.line);
    const torus = this.keep(new THREE.TorusGeometry(RING, RING_TUBE, 6, 96));
    this.ring = new THREE.Mesh(torus, this.mats.turn);
    this.rings = { tilt: new THREE.Mesh(torus, this.mats.tilt), swing: new THREE.Mesh(torus, this.mats.swing) };
    // The center handle: a dot facing the camera, CENTER_PX across whatever the zoom (place sizes it).
    this.center = new THREE.Mesh(this.keep(new THREE.CircleGeometry(0.5, 16)), this.mats.move);
    // An axis's from and to marks: dots facing the camera, MARK_PX across, placed along the axis by place().
    const markGeo = this.keep(new THREE.CircleGeometry(0.5, 20));
    this.marks = [new THREE.Mesh(markGeo, this.mats.from), new THREE.Mesh(markGeo, this.mats.to)];
    this.group.add(this.frame, this.ring, this.rings.tilt, this.rings.swing, this.center, ...this.marks);
    this.group.traverse((o) => (o.renderOrder = RENDER_ORDER));
    // The marks over the axis they sit on.
    for (const m of this.marks) m.renderOrder = RENDER_ORDER + 1;
  }

  /** Whether a drag of it is under way. */
  get dragging(): boolean {
    return this.stop !== null;
  }

  /**
   * Shows the gizmo for plane `p` (its square `size` feet across), for an axis through `p.point` along `p.normal`
   * (`mode` 'axis', with its from and to `marks` when given), or for the arrow alone (`mode` 'arrow'); null hides it.
   */
  show(p: GizmoShown | null, mode: GizmoMode): void {
    // In a drag its rings stay the ones that were grabbed, whatever way the plane is nearest to meanwhile.
    const way = this.dragging ? this.shown?.way : p?.way;
    this.shown = p && length(p.normal) > 0 && p.size > 0
      ? { point: [...p.point] as api.Vec3, normal: unit(p.normal), size: p.size, ...(p.marks ? { marks: [p.marks[0], p.marks[1]] as const } : {}), ...(way ? { way } : {}), ...(p.from ? { from: [...p.from] as api.Vec3 } : {}) }
      : null;
    this.mode = mode;
    this.place();
  }

  /** What a press at `px` takes: the square, the arrow or the ring; null for none, or nothing shown. */
  hit(px: Px): GizmoHit | null {
    return this.shown ? gizmoAt(px, layoutGizmo(this.shown, this.mode, this.view, this.circle ?? undefined)) : null;
  }

  /** Whether a press at `px` would take the gizmo now (press does, when it is not already dragging). */
  takes(px: Px): boolean {
    return !!this.live && !!this.shown && !!this.changed && !this.dragging && this.hit(px) !== null;
  }

  /** Who is told each plane a drag reaches, and the marks with it when it has them (the tool panel's row), or null for none. */
  use(changed: ((p: Plane, marks?: Marks) => void) | null): void {
    this.changed = changed;
    if (!changed) this.stop?.();
  }

  /** The pointer at rest at `px` (null: off the view): the part under it brightens. True when that changed. */
  hover(px: Px | null): boolean {
    const h = px && !this.dragging ? this.hit(px) : this.hovered;
    if (h === this.hovered) return false;
    this.hovered = h;
    this.place();
    return true;
  }

  /** Lays the gizmo out for this draw (the ring faces the camera as it is now). */
  place(): void {
    const p = this.shown;
    this.group.visible = p !== null;
    if (!p) return;
    const n = new THREE.Vector3(...p.normal);
    const { u, v } = inPlane(p.normal);
    this.group.position.set(...p.point);
    this.group.scale.setScalar(p.size);
    this.frame.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(new THREE.Vector3(...u), new THREE.Vector3(...v), n));
    const b = this.view.basis();
    const a = turnAxis(p.normal, b);
    const ring = (this.circle ?? facesView(p.normal, b)) ? [b.right, b.up, b.toward] : [p.normal, cross(a, p.normal), a];
    this.ring.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(...(ring.map((x) => new THREE.Vector3(...x)) as [THREE.Vector3, THREE.Vector3, THREE.Vector3])));
    this.center.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(new THREE.Vector3(...b.right), new THREE.Vector3(...b.up), new THREE.Vector3(...b.toward)));
    this.center.scale.setScalar((CENTER_PX * this.view.feetPerPixelAt(p.point)) / p.size);
    const plane = this.mode === 'plane';
    this.fill.visible = this.outline.visible = plane;
    this.arrow.visible = this.center.visible = this.mode !== 'axis';
    this.line.visible = this.mode === 'axis';
    this.ring.visible = this.mode === 'axis';
    this.rings.tilt.visible = this.rings.swing.visible = plane;
    if (plane) {
      const axes = turnAxes(turnOf(p.normal, p.way));
      for (const [m, axis] of [[this.rings.tilt, axes.tilt], [this.rings.swing, axes.turn]] as const) {
        const [x, y] = roundAxis(axis);
        m.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(new THREE.Vector3(...x), new THREE.Vector3(...y), new THREE.Vector3(...axis)));
      }
    }
    this.marks.forEach((m, i) => {
      const at = p.marks?.[i];
      m.visible = this.mode === 'axis' && at !== undefined;
      if (at === undefined) return;
      // In the group's frame: along the normal by the mark's feet over the size the group is scaled by.
      m.position.copy(n.clone().multiplyScalar(at / p.size));
      m.quaternion.copy(this.center.quaternion);
      m.scale.setScalar((MARK_PX * this.view.feetPerPixelAt(plus(p.point, times(p.normal, at)))) / p.size);
    });
    for (const k of ['move', 'along', 'turn', 'tilt', 'swing', 'from', 'to'] as const) this.mats[k].opacity = this.hovered === k ? ALPHA.hover : ALPHA.line;
    this.outlineMat.opacity = this.hovered === 'move' ? ALPHA.hover : ALPHA.line;
    this.group.updateMatrixWorld(true);
  }

  /**
   * A press of the select button at `px`: when it lands on the gizmo, the drag starts and the window takes the pointer
   * until that button's release (true); another button's press or transform.cancel's key (Esc by default) puts the plane back, and other keys but
   * Ctrl and Shift are swallowed till then.
   * Each move past a click's 3 px tells `use`'s caller (with `dragging` true; the plane put back, false).
   */
  press(px: Px): boolean {
    const live = this.live;
    const start = this.shown;
    const kind = this.hit(px);
    if (!live || !start || !kind || !this.changed || this.dragging) return false;
    const size = start.size;
    this.circle = facesView(start.normal, this.view.basis());
    const way = start.way ?? wayOf(start.normal);
    const drag = new PlaneDrag({ kind, start, press: px, view: this.view, units: live.units(), snapFt: live.snapFt(), ringFt: RING * size, way });
    const number = live.number?.() ?? null;
    // The number at the pointer: the ring's angle, or the plane's place along its arrow, counted from where the caller counts it.
    const from = start.from;
    const placeOf = (p: Plane): number => dot(minus(p.point, from ?? drag.start.point), p.normal);
    let at: Px = px;
    let over = false;
    const say = (p: Plane): void => {
      const v = drag.value;
      if (moved && !over && v) number?.show(at, 'deg' in v ? TEXT.toolPanel.handles.angle(degreesText(v.deg)) : formatLength(placeOf(p), live.units(), live.units() === 'm' ? 2 : 3));
    };
    // The select button holds the drag (the left one by default); any other button calls it off.
    const sel = selectButton(live.keymap());
    const marks = start.marks;
    let moved = false;
    const tell = (p: Plane, m: Marks | undefined = marks): void => {
      this.shown = { ...p, size, ...(m ? { marks: m } : {}), ...(this.mode === 'plane' ? { way } : {}), ...(from ? { from } : {}) };
      this.place();
      say(p);
      live.invalidate();
      if (m) this.changed?.(p, m);
      else this.changed?.(p);
    };
    const eat = (e: Event): void => {
      e.preventDefault();
      e.stopPropagation();
    };
    const end = (keep: boolean): void => {
      over = true;
      number?.typed(null);
      number?.entered(null);
      number?.hide();
      off();
      if (!keep && moved) tell(drag.start);
    };
    const move = (e: Event): void => {
      const pe = e as PointerEvent;
      eat(e);
      if (otherButtonHeld(pe.buttons, sel)) return end(false);
      at = live.at(pe);
      if (!moved && isClick(px, at)) return;
      if (!moved) {
        moved = true;
        // What is typed takes the place of what the pointer says, until it is taken back.
        number?.typed((v) => tell(v === null ? drag.pointer(at, { ctrl: false, shift: false }) : drag.typed(drag.value && 'deg' in drag.value ? v : fromDisplay(v, live.units()) - placeOf(drag.start))));
        number?.entered(() => end(true));
      }
      // Only the number goes along with the pointer then.
      if (number?.typing && this.shown) return say(this.shown);
      const mods = { ctrl: pe.ctrlKey || pe.metaKey, shift: pe.shiftKey };
      if ((kind === 'from' || kind === 'to') && marks) {
        // A mark slides along the axis, which stays where it is.
        const raw = marks[kind === 'from' ? 0 : 1] + drag.along(at, mods);
        const k = Math.round((kind === 'from' ? Math.min(raw, marks[1] - MARK_GAP) : Math.max(raw, marks[0] + MARK_GAP)) * 1e9) / 1e9 + 0;
        return tell(drag.start, kind === 'from' ? [k, marks[1]] : [marks[0], k]);
      }
      tell(drag.pointer(at, mods, mods.ctrl ? live.snapAt(at) : null));
    };
    const down = (e: Event): void => {
      eat(e);
      if ((e as PointerEvent).button !== sel) end(false);
    };
    const up = (e: Event): void => {
      eat(e);
      end((e as PointerEvent).button === sel);
    };
    // The number at the pointer has the digits. Other keys wait for the release: cancel's key puts the plane back, as it calls off a move; Ctrl and Shift (and the Mac's
    // Cmd) reach the drag through the pointer's next move, and any other (G, X, Delete) is swallowed so it can't start
    // something mid-drag.
    const key = (e: Event): void => {
      const k = e as KeyboardEvent;
      if (/^(Control|Shift|Meta)/.test(k.code)) return;
      eat(e);
      const mods = { ctrl: !!(k.ctrlKey || k.metaKey), shift: !!k.shiftKey, alt: !!k.altKey };
      if (actionFor({ code: k.code, ...mods }, ['transform'], live.keymap()) === 'transform.cancel') end(false);
    };
    const lost = (): void => end(false);
    const opts = { capture: true };
    const listeners: [string, (e: Event) => void][] = [['pointermove', move], ['pointerdown', down], ['pointerup', up], ['pointercancel', lost], ['keydown', key]];
    for (const [t, fn] of listeners) window.addEventListener(t, fn, opts);
    const off = (): void => {
      for (const [t, fn] of listeners) window.removeEventListener(t, fn, opts);
      this.stop = null;
      this.circle = null;
      this.place();
    };
    this.stop = () => end(false);
    return true;
  }

  dispose(): void {
    this.stop?.();
    this.group.removeFromParent();
    for (const g of this.geometries) g.dispose();
    for (const m of Object.values(this.mats)) m.dispose();
    this.outlineMat.dispose();
  }

  private mat(opacity: number, color: number = VIEW_COLOURS.measure): THREE.MeshBasicMaterial {
    return new THREE.MeshBasicMaterial({ color, transparent: true, opacity, side: THREE.DoubleSide, forceSinglePass: true, depthTest: false, depthWrite: false });
  }

  private keep<G extends THREE.BufferGeometry>(g: G): G {
    this.geometries.push(g);
    return g;
  }
}
