// SPDX-License-Identifier: MIT
// A turret's marks in the view: the line the base turns about, the line the gun tilts about, the barrel, a dot at each of
// their points, a ring round the base to turn it by and an arc at the gun to tilt it by, and a dashed line from the gun to
// its gunner. The geometry is turretMarks, with no DOM and no scene; TurretMarks draws it over the faces in every display
// mode, clipped as the ship is, as the gear's marks are (axis-marks.ts). Nothing here makes a step.
//
// Turns follow the turret's own rule (rust/src/build/TURRET.md): `turn` is right-handed about the base axis and `tilt`
// right-handed about the gun axis, where the base has carried it. The turret is drawn at turn 0 and tilt 0.
//
// Prior art: Blender's rotate gizmo (a ring about the axis it turns round, its knob dragged); an Unreal turret plugin's
// yaw pivot, pitch pivot and muzzle, marked on the model.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';
import type { Segment } from './axis-drag';
import { dotTexture, type MarkScene } from './door-marks';

/** What can be taken hold of: a point of the turret, or the knob on the ring or the arc. */
export type TurretDot = 'basePivot' | 'gunPivot' | 'muzzle' | 'sight' | 'turn' | 'tilt';

export interface TurretShape {
  readonly points: api.TurretPoints;
  /** Whether the turret is made: only a made one has a ring and an arc. */
  readonly made: boolean;
  /** Where the gunner is; null for none. */
  readonly gunner: api.Vec3 | null;
  /**
   * The gunner screen, outlined: the view draws the stored state's faces alone, and a turret with firing frames is stored
   * in another one, so its screen shows here or not at all.
   */
  readonly screen?: api.TurretInfo['screen'];
  /** The turn and tilt shown, radians. */
  readonly turn: number;
  readonly tilt: number;
}

export interface TurretDrawing {
  readonly lines: { readonly base: readonly Segment[]; readonly gun: readonly Segment[]; readonly link: readonly Segment[]; readonly screen: readonly Segment[] };
  readonly dots: readonly { readonly id: TurretDot; readonly at: api.Vec3 }[];
  /** The ring's and the arc's points by degrees of turn and of tilt; null where there is none. */
  readonly ring: ((deg: number) => api.Vec3) | null;
  readonly arc: ((deg: number) => api.Vec3) | null;
}

/** The degrees one stretch of the ring or the arc covers. */
const ARC_STEP_DEG = 4;
/** The least radius of the ring and of the arc, ft. */
const LEAST_RING_FT = 2;
const LEAST_ARC_FT = 1.5;
/** An arrow head, ft. */
const HEAD_FT = 0.4;

type V3 = [number, number, number];
const vec = (p: api.Vec3): THREE.Vector3 => new THREE.Vector3(p[0], p[1], p[2]);
const arr = (v: THREE.Vector3): V3 => [v.x, v.y, v.z];

/** `p` turned by `rad` about the line through `at` along `axis`, right-handed. */
export function turnedAbout(p: api.Vec3, at: api.Vec3, axis: api.Vec3, rad: number): V3 {
  return arr(vec(p).sub(vec(at)).applyAxisAngle(vec(axis).normalize(), rad).add(vec(at)));
}

/** Where the gun's points are once the base has turned `turn` and the gun tilted `tilt`; `gunAxis` null as in `points`. */
export function carried(points: api.TurretPoints, turn: number, tilt: number): { gunPivot: V3; gunAxis: V3 | null; dir: V3; muzzle: V3 } {
  const { basePivot, baseAxis, barrel } = points;
  const none: api.Vec3 = [0, 0, 0];
  const gunPivot = turnedAbout(points.gunPivot, basePivot, baseAxis, turn);
  const gunAxis = points.gunAxis === null ? null : turnedAbout(points.gunAxis, none, baseAxis, turn);
  let dir = turnedAbout(barrel.dir, none, baseAxis, turn);
  let muzzle = turnedAbout(barrel.muzzle, basePivot, baseAxis, turn);
  if (gunAxis) {
    dir = turnedAbout(dir, none, gunAxis, tilt);
    muzzle = turnedAbout(muzzle, gunPivot, gunAxis, tilt);
  }
  return { gunPivot, gunAxis, dir, muzzle };
}

/** What of `v` is square to the unit `axis`. */
const offAxis = (v: THREE.Vector3, axis: THREE.Vector3): THREE.Vector3 => v.addScaledVector(axis, -v.dot(axis));

/** The points of an arc about `center`: `arm` turned by `deg` about `axis`. */
const circleOf = (center: api.Vec3, axis: api.Vec3, arm: THREE.Vector3) => (deg: number): V3 =>
  arr(arm.clone().applyAxisAngle(vec(axis).normalize(), THREE.MathUtils.degToRad(deg)).add(vec(center)));

const strip = (of: (deg: number) => api.Vec3, from: number, to: number): Segment[] => {
  const steps = Math.ceil((to - from) / ARC_STEP_DEG);
  const points = Array.from({ length: steps + 1 }, (_, k) => of(from + ((to - from) * k) / steps));
  return points.slice(1).map((p, i) => [points[i]!, p]);
};

/** A line from `a` to `b` with a head at `b`. */
function arrow(a: api.Vec3, b: api.Vec3): Segment[] {
  const d = vec(b).sub(vec(a));
  if (d.lengthSq() < 1e-9) return [];
  d.normalize();
  const side = new THREE.Vector3(0, 0, 1).cross(d);
  if (side.lengthSq() < 1e-6) side.set(1, 0, 0);
  side.normalize().multiplyScalar(HEAD_FT / 2);
  const back = vec(b).addScaledVector(d, -HEAD_FT);
  return [[a, b], [b, arr(back.clone().add(side))], [b, arr(back.sub(side))]];
}

/** The four sides of a gunner screen: its width is level where its picture looks along a floor. */
function outlineOf({ at, facing, size }: NonNullable<api.TurretInfo['screen']>): Segment[] {
  const out = vec(facing).normalize();
  const side = new THREE.Vector3(0, 0, 1).cross(out);
  if (side.lengthSq() < 1e-6) side.set(1, 0, 0);
  side.normalize();
  const up = out.clone().cross(side).normalize();
  const corner = (w: number, h: number): V3 => arr(vec(at).addScaledVector(side, (w * size[0]) / 2).addScaledVector(up, (h * size[1]) / 2));
  const c = [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)];
  return c.map((p, i) => [p, c[(i + 1) % 4]!]);
}

/** The lines, dots, ring and arc of `shape`. */
export function turretMarks(shape: TurretShape): TurretDrawing {
  const { points, turn, tilt } = shape;
  const at = carried(points, turn, tilt);
  const axis = vec(points.baseAxis).normalize();
  const reach = offAxis(vec(points.barrel.muzzle).sub(vec(points.basePivot)), axis).length();
  const pivotReach = offAxis(vec(points.gunPivot).sub(vec(points.basePivot)), axis).length();
  const half = Math.max(1.5, reach * 0.4);
  const along = (p: api.Vec3, d: api.Vec3, k: number): V3 => arr(vec(p).addScaledVector(vec(d).normalize(), k));

  const base: Segment[] = [...arrow(along(points.basePivot, points.baseAxis, -half / 2), along(points.basePivot, points.baseAxis, half * 1.5))];
  const gun: Segment[] = [...arrow(at.muzzle, along(at.muzzle, at.dir, half)), [at.gunPivot, at.muzzle]];
  if (at.gunAxis) gun.push([along(at.gunPivot, at.gunAxis, -half), along(at.gunPivot, at.gunAxis, half)]);
  const link: Segment[] = shape.gunner ? [[at.gunPivot, shape.gunner]] : [];
  const screen: Segment[] = shape.screen ? outlineOf(shape.screen) : [];

  // The points are dragged as drawn: turned, they are not where the file has them.
  const dots: { id: TurretDot; at: api.Vec3 }[] =
    turn === 0 && tilt === 0
      ? [
          { id: 'basePivot', at: points.basePivot },
          { id: 'gunPivot', at: points.gunPivot },
          { id: 'muzzle', at: points.barrel.muzzle },
          ...(points.sight ? [{ id: 'sight' as const, at: points.sight }] : []),
        ]
      : [];

  let ring: TurretDrawing['ring'] = null;
  let arc: TurretDrawing['arc'] = null;
  if (shape.made) {
    let ahead = offAxis(vec(points.barrel.dir), axis);
    if (ahead.lengthSq() < 1e-6) ahead = offAxis(new THREE.Vector3(Math.abs(axis.y) < 0.9 ? 0 : 1, Math.abs(axis.y) < 0.9 ? 1 : 0, 0), axis);
    ahead.normalize().multiplyScalar(Math.max(LEAST_RING_FT, reach * 1.15, pivotReach + 1));
    ring = circleOf(points.basePivot, points.baseAxis, ahead);
    base.push(...strip(ring, 0, 360));
    dots.push({ id: 'turn', at: ring(THREE.MathUtils.radToDeg(turn)) });
    if (at.gunAxis) {
      const barrel = vec(turnedAbout(points.barrel.dir, [0, 0, 0], points.baseAxis, turn)).normalize();
      barrel.multiplyScalar(Math.max(LEAST_ARC_FT, vec(points.barrel.muzzle).distanceTo(vec(points.gunPivot)) + 1));
      arc = circleOf(at.gunPivot, at.gunAxis, barrel);
      gun.push(...strip(arc, -90, 90));
      dots.push({ id: 'tilt', at: arc(THREE.MathUtils.radToDeg(tilt)) });
    }
  }
  return { lines: { base, gun, link, screen }, dots, ring, arc };
}

/** A dot's size on screen, px. */
const DOT_PX = 9;
const MARK_ORDER = 7;

export class TurretMarks {
  /** Named 'turret marks'; its children 'turret base', 'turret gun', 'turret screen', 'turret link' and 'dot <id>'. */
  readonly group = new THREE.Group();
  /** What is drawn now; null for nothing. */
  drawn: TurretDrawing | null = null;
  private readonly dot = dotTexture(false);
  private readonly baseMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.doorHelper, depthTest: false, transparent: true });
  private readonly gunMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.marker, depthTest: false, transparent: true });
  private readonly linkMat = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.marker, depthTest: false, transparent: true, dashSize: 0.6, gapSize: 0.35 });
  private readonly pickMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.light, depthTest: false, transparent: true });
  private readonly dotMat = this.dotMaterial(VIEW_COLOURS.doorHelper);
  private readonly hotMat = this.dotMaterial(VIEW_COLOURS.light);
  private readonly materials: THREE.Material[] = [this.baseMat, this.gunMat, this.linkMat, this.pickMat, this.dotMat, this.hotMat];
  private picked: THREE.LineSegments | null = null;

  constructor(
    private readonly scene: MarkScene,
    private readonly invalidate: () => void,
  ) {
    this.group.name = 'turret marks';
    this.group.userData.onClip = (planes: readonly THREE.Plane[]): void => this.setClip(planes);
  }

  /** Draws `shape`, or takes the marks away for null; `hot` is the dot under the pointer. */
  show(shape: TurretShape | null, hot: TurretDot | null = null): void {
    this.clear();
    this.drawn = shape && turretMarks(shape);
    if (this.drawn) {
      const { lines, dots } = this.drawn;
      this.add(this.segments(lines.base, this.baseMat), 'turret base');
      this.add(this.segments(lines.gun, this.gunMat), 'turret gun');
      if (lines.screen.length) this.add(this.segments(lines.screen, this.gunMat), 'turret screen');
      if (lines.link.length) this.add(this.segments(lines.link, this.linkMat).computeLineDistances(), 'turret link');
      for (const d of dots) {
        const g = new THREE.BufferGeometry();
        g.setAttribute('position', new THREE.Float32BufferAttribute([...d.at], 3));
        this.add(new THREE.Points(g, d.id === hot ? this.hotMat : this.dotMat), `dot ${d.id}`);
      }
    }
    this.attach();
  }

  /** The edges a click would take for a line, drawn bright; null takes them away. */
  offer(edges: readonly Segment[] | null): void {
    if (this.picked) {
      this.picked.removeFromParent();
      this.picked.geometry.dispose();
      this.picked = null;
    }
    if (edges) {
      this.picked = this.segments(edges, this.pickMat);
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

  private dotMaterial(color: number): THREE.PointsMaterial {
    return new THREE.PointsMaterial({ color, map: this.dot, size: DOT_PX, sizeAttenuation: false, alphaTest: 0.1, transparent: true, depthTest: false });
  }

  private segments(segments: readonly Segment[], material: THREE.LineBasicMaterial | THREE.LineDashedMaterial): THREE.LineSegments {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(segments.flatMap(([a, b]) => [...a, ...b]), 3));
    return new THREE.LineSegments(g, material);
  }

  private add(o: THREE.Object3D, name: string): void {
    o.name = name;
    o.renderOrder = MARK_ORDER;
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
    this.drawn = null;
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
