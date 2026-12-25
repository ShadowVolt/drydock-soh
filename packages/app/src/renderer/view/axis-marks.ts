// SPDX-License-Identifier: MIT
// The marks of an axis with limits, drawn on the shape it moves; landing gear is one user of them (gear-marks.ts).
//
// - A hinge: its line, as long as the moved shape is along it, the arc that the farthest corner travels, the two radii
//   that bound it, and a dot at the arc's end.
// - A slide: an arrow from the shape's middle, as long as the slide, and a dot at its tip.
//
// An item marked faint shows dimly and offers no dot; the others' dots are what a drag takes. The marks draw over the
// faces in every display mode, as a hinge line lies inside its shape more often than not. They are in the scene's
// overlays, so picking and the offscreen passes never meet them, and they are clipped as the ship is. Nothing here makes
// a step.
//
// Prior art: Onshape draws a revolute mate's axis and limits on the parts; Blender's gizmos draw over everything.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';
import { AXIS_HIT_PX, type AxisLimit, type Project, type Segment } from './axis-drag';
import { dotTexture, type MarkScene } from './door-marks';

/** An end's dot, px across. */
const DOT_PX = 9;
/** The degrees one stretch of an arc covers. */
const ARC_STEP_DEG = 4;
/** The least half length of a hinge line, and the radius of an arc whose shape lies on its own line, ft. */
const LEAST_HALF_FT = 0.5;
const BARE_RADIUS_FT = 1;
/** A corner nearer the line than this has no arc to speak of, ft. */
const LEAST_RADIUS_FT = 0.3;
/** An arrow head, as a share of the arrow and at most, ft. */
const HEAD_SHARE = 0.15;
const HEAD_FT = 0.6;
/** How strongly a faint item shows. */
const FAINT = 0.35;
const MARK_ORDER = 7;

/** The dot of one axis: where it is, and for a hinge the circle it travels, by degrees. */
export interface AxisHandle {
  readonly id: string;
  readonly at: api.Vec3;
  readonly circle?: (deg: number) => api.Vec3;
  /** A slide's direction as drawn, of length 1. */
  readonly along?: api.Vec3;
}

/** One axis to mark: `points` are the corners it moves, in the axis's own frame, and `place` takes that frame into the ship. */
export interface AxisItem {
  readonly id: string;
  readonly limit: AxisLimit;
  readonly points: readonly api.Vec3[];
  readonly place: THREE.Matrix4;
  readonly faint?: boolean;
}

export interface AxisDrawing {
  readonly lines: readonly Segment[];
  readonly handle: AxisHandle;
}

export const applyTo = (m: THREE.Matrix4, p: api.Vec3): [number, number, number] => new THREE.Vector3(...(p as [number, number, number])).applyMatrix4(m).toArray();

/** The mean of `points`, or the origin of none. */
function middle(points: readonly api.Vec3[]): [number, number, number] {
  let [x, y, z] = [0, 0, 0];
  for (const p of points) {
    x += p[0] / points.length;
    y += p[1] / points.length;
    z += p[2] / points.length;
  }
  return [x, y, z];
}

const sub = (a: api.Vec3, b: api.Vec3): THREE.Vector3 => new THREE.Vector3(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
const along = (a: api.Vec3, d: THREE.Vector3, k: number): [number, number, number] => [a[0] + d.x * k, a[1] + d.y * k, a[2] + d.z * k];
const strip = (points: readonly api.Vec3[]): Segment[] => points.slice(1).map((p, i) => [points[i]!, p]);

/** The lines and the dot of `item`. */
export function drawAxis(item: AxisItem): AxisDrawing {
  const { id, limit: m, points } = item;
  const out = (p: api.Vec3): [number, number, number] => applyTo(item.place, p);
  if (m.kind === 'slide') {
    const from = middle(points);
    const dir = sub(m.by, [0, 0, 0]).normalize();
    const length = Math.hypot(...m.by);
    const tip = along(from, dir, length);
    const side = new THREE.Vector3(0, 0, 1).cross(dir);
    if (side.lengthSq() < 1e-6) side.set(1, 0, 0);
    side.normalize();
    const head = Math.min(HEAD_FT, length * HEAD_SHARE);
    const back = along(tip, dir, -head);
    const lines: Segment[] = [
      [out(from), out(tip)],
      [out(tip), out(along(back, side, head / 2))],
      [out(tip), out(along(back, side, -head / 2))],
    ];
    const world = new THREE.Vector3(...out(tip)).sub(new THREE.Vector3(...out(from))).normalize();
    return { lines, handle: { id, at: out(tip), along: world.toArray() } };
  }

  const axis = sub(m.axis, [0, 0, 0]).normalize();
  let lo = -LEAST_HALF_FT;
  let hi = LEAST_HALF_FT;
  let far: api.Vec3 | null = null;
  let radius = LEAST_RADIUS_FT;
  for (const p of points) {
    const r = sub(p, m.at);
    const t = r.dot(axis);
    lo = Math.min(lo, t);
    hi = Math.max(hi, t);
    const off = r.addScaledVector(axis, -t).length();
    if (off > radius) {
      radius = off;
      far = p;
    }
  }
  if (!far) {
    const square = new THREE.Vector3(0, 0, -1).cross(axis);
    if (square.lengthSq() < 1e-6) square.set(0, 1, 0);
    far = along(m.at, square.normalize(), BARE_RADIUS_FT);
  }
  const t = sub(far, m.at).dot(axis);
  const foot = along(m.at, axis, t);
  const arm = sub(far, foot);
  const circle = (deg: number): api.Vec3 => {
    const v = arm.clone().applyAxisAngle(axis, THREE.MathUtils.degToRad(deg));
    return out([foot[0] + v.x, foot[1] + v.y, foot[2] + v.z]);
  };
  const steps = Math.max(2, Math.ceil(m.angleDeg / ARC_STEP_DEG));
  const arc = Array.from({ length: steps + 1 }, (_, k) => circle((m.angleDeg * k) / steps));
  const lines: Segment[] = [[out(along(m.at, axis, lo)), out(along(m.at, axis, hi))], [out(foot), arc[0]!], [out(foot), arc[arc.length - 1]!], ...strip(arc)];
  return { lines, handle: { id, at: arc[arc.length - 1]!, circle } };
}

/** The dot of `handles` within AXIS_HIT_PX of `px` on screen, the nearest; null for none. */
export function handleNear(handles: readonly AxisHandle[], project: Project, px: readonly [number, number]): AxisHandle | null {
  let best: AxisHandle | null = null;
  let bestD = AXIS_HIT_PX;
  for (const h of handles) {
    const q = project(h.at);
    const d = Math.hypot(q[0] - px[0], q[1] - px[1]);
    if (d <= bestD) {
      best = h;
      bestD = d;
    }
  }
  return best;
}

export class AxisMarks {
  /** Named 'axis marks'; its children 'axis <id>', 'end <id>' and 'pick'. */
  readonly group = new THREE.Group();
  private drawn: AxisHandle[] = [];
  private readonly dot = dotTexture(false);
  private readonly lineMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.doorHelper, depthTest: false, transparent: true });
  private readonly faintMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.doorHelper, depthTest: false, transparent: true, opacity: FAINT });
  private readonly pickMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.light, depthTest: false, transparent: true });
  private readonly endMat = this.dotMaterial(VIEW_COLOURS.doorHelper, 1);
  private readonly faintEndMat = this.dotMaterial(VIEW_COLOURS.doorHelper, FAINT);
  private readonly hotMat = this.dotMaterial(VIEW_COLOURS.light, 1);
  private readonly materials: THREE.Material[] = [this.lineMat, this.faintMat, this.pickMat, this.endMat, this.faintEndMat, this.hotMat];
  private picked: THREE.LineSegments | null = null;

  constructor(
    private readonly scene: MarkScene,
    private readonly invalidate: () => void,
  ) {
    this.group.name = 'axis marks';
    this.group.userData.onClip = (planes: readonly THREE.Plane[]): void => this.setClip(planes);
  }

  /** The dots drawn, those of faint items left out: what a drag can take. */
  get handles(): readonly AxisHandle[] {
    return this.drawn;
  }

  /** Draws `items`; `hot` is the id of the dot under the pointer. An empty list takes them away. */
  show(items: readonly AxisItem[], hot: string | null = null): void {
    this.clear();
    for (const item of items) {
      const d = drawAxis(item);
      this.add(this.lines(d.lines, item.faint ? this.faintMat : this.lineMat), `axis ${item.id}`);
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.Float32BufferAttribute([...d.handle.at], 3));
      this.add(new THREE.Points(g, item.id === hot ? this.hotMat : item.faint ? this.faintEndMat : this.endMat), `end ${item.id}`);
      if (!item.faint) this.drawn.push(d.handle);
    }
    this.attach();
  }

  /** The edges a click would take for a hinge, drawn bright; null takes them away. */
  offer(edges: readonly Segment[] | null): void {
    if (this.picked) {
      this.picked.removeFromParent();
      this.picked.geometry.dispose();
      this.picked = null;
    }
    if (edges) {
      this.picked = this.lines(edges, this.pickMat);
      this.add(this.picked, 'pick');
    }
    this.attach();
  }

  dispose(): void {
    this.offer(null);
    this.clear();
    this.group.removeFromParent();
    for (const m of this.materials) m.dispose();
    this.dot.dispose();
  }

  private dotMaterial(color: number, opacity: number): THREE.PointsMaterial {
    return new THREE.PointsMaterial({ color, map: this.dot, size: DOT_PX, sizeAttenuation: false, alphaTest: 0.1, transparent: true, opacity, depthTest: false });
  }

  private lines(segments: readonly Segment[], material: THREE.LineBasicMaterial): THREE.LineSegments {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(segments.flatMap(([a, b]) => [...a, ...b]), 3));
    return new THREE.LineSegments(g, material);
  }

  private add(o: THREE.Object3D, name: string): void {
    o.name = name;
    o.renderOrder = MARK_ORDER;
    // Dots move every frame of a drag, so their bounds are never worth keeping.
    o.frustumCulled = false;
    this.group.add(o);
  }

  private attach(): void {
    if (this.group.children.length) {
      this.setClip(this.scene.clipPlanes());
      this.scene.overlays.add(this.group);
    } else this.group.removeFromParent();
    this.invalidate();
  }

  private clear(): void {
    this.drawn = [];
    for (const c of [...this.group.children]) {
      if (c === this.picked) continue;
      c.removeFromParent();
      (c as THREE.Line).geometry.dispose();
    }
  }

  private setClip(planes: readonly THREE.Plane[]): void {
    for (const m of this.materials) {
      if ((m.clippingPlanes?.length ?? 0) !== planes.length) m.needsUpdate = true;
      m.clippingPlanes = planes.length ? [...planes] : null;
    }
  }
}
