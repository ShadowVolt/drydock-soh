// SPDX-License-Identifier: MIT
// The drag handles drawn at the selection's pivot, as Blender's gizmos: arrows to move along an axis, rings to turn
// about one, boxes on the arrow ends to resize along one, and round the scale boxes a white circle that resizes evenly
// (Shift held on a box resizes the other two axes). The layout and the hit test work in screen pixels and need no
// page, so the tests run them in Node; HandleGizmo draws them in the view, the same size on screen at any zoom. They
// point along the header's orientation (orientation.ts): the world's axes, or a turned frame's.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { Lock } from './transform';
import { GLOBAL_FRAME, type Frame } from './orientation';
import { AXIS_COLOURS, VIEW_COLOURS } from '../theme';

export type HandleTool = 'select' | 'move' | 'rotate' | 'scale';

/** An arrow's length and a ring's radius on screen, the distance a press may be from one, and the shortest axis offered. */
export const HANDLE_PX = 90;
export const RING_PX = 80;
export const HIT_PX = 8;
export const MIN_AXIS_PX = 12;
/** The scale tool's outer circle: its radius on screen, past the boxes on the arrow ends. */
export const EVEN_PX = HANDLE_PX + 18;
const RING_POINTS = 48;

/** A handle: an axis's arrow, ring or box, or the scale tool's outer circle ('even'). */
export type HandleHit = 0 | 1 | 2 | 'even';

/**
 * The lock a scale handle's drag starts with: none for the outer circle (every axis evenly); for a box, its axis, or
 * with Shift held the plane square to it, so the other two axes scale (as Shift+X in S).
 */
export function handleLock(hit: HandleHit, shift: boolean): Lock | undefined {
  if (hit === 'even') return undefined;
  return shift ? { kind: 'plane', normal: hit } : { kind: 'axis', axis: hit };
}

type Px = readonly [number, number];

export interface HandleLayout {
  pivotPx: Px;
  ends: readonly Px[];
  rings: readonly (readonly Px[])[];
}

/**
 * Where the handles fall on screen. ends[a]: the point HANDLE_PX·ftPerPx feet along `frame`'s axis a from the pivot
 * (the world's axes by default); rings[a]: 48 points of the circle of radius RING_PX·ftPerPx about axis a.
 */
export function layoutHandles(pivot: api.Vec3, project: (p: api.Vec3) => Px, ftPerPx: number, frame: Frame = GLOBAL_FRAME): HandleLayout {
  const at = (axis: api.Vec3, k: number): api.Vec3 => [pivot[0] + axis[0] * k, pivot[1] + axis[1] * k, pivot[2] + axis[2] * k];
  const len = HANDLE_PX * ftPerPx;
  const r = RING_PX * ftPerPx;
  const ends = frame.map((u) => project(at(u, len)));
  const rings = [0, 1, 2].map((a) => {
    // The two axes square to `a`, in turn.
    const u = frame[(a + 1) % 3]!;
    const v = frame[(a + 2) % 3]!;
    const pts: Px[] = [];
    for (let i = 0; i < RING_POINTS; i++) {
      const t = (2 * Math.PI * i) / RING_POINTS;
      const c = Math.cos(t) * r;
      const s = Math.sin(t) * r;
      pts.push(project([pivot[0] + u[0] * c + v[0] * s, pivot[1] + u[1] * c + v[1] * s, pivot[2] + u[2] * c + v[2] * s]));
    }
    return pts;
  });
  return { pivotPx: project(pivot), ends, rings };
}

/** The distance from `p` to the segment a–b. */
export function toSegment(p: Px, a: Px, b: Px): number {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const l2 = dx * dx + dy * dy;
  const t = l2 === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2));
  return Math.hypot(p[0] - (a[0] + t * dx), p[1] - (a[1] + t * dy));
}

/**
 * The width of a ring's ellipse on screen across its narrow way: from the spread of its points, whose variance along an
 * ellipse's semi-axis b is b²/2 for evenly spaced points. A ring seen edge-on is a line, of width 0.
 */
export function ringWidth(pts: readonly Px[]): number {
  const n = pts.length;
  let mx = 0;
  let my = 0;
  for (const p of pts) {
    mx += p[0] / n;
    my += p[1] / n;
  }
  let xx = 0;
  let yy = 0;
  let xy = 0;
  for (const p of pts) {
    const x = p[0] - mx;
    const y = p[1] - my;
    xx += (x * x) / n;
    yy += (y * y) / n;
    xy += (x * y) / n;
  }
  const half = (xx + yy) / 2;
  const least = half - Math.sqrt(Math.max(0, ((xx - yy) / 2) ** 2 + xy * xy));
  return 2 * Math.sqrt(Math.max(0, 2 * least));
}

/**
 * The handle under `px`, or null. Move and scale: the axis whose pivot-to-end segment is within HIT_PX, the nearest
 * winning; an axis drawn shorter than MIN_AXIS_PX (pointing at the camera) is not offered. Scale then: the outer
 * circle, EVEN_PX round the pivot on screen, within HIT_PX ('even'). Rotate: the ring whose outline is within HIT_PX,
 * the nearest winning; a ring thinner than MIN_AXIS_PX (seen edge-on) is not offered. Select offers none.
 */
export function handleAt(tool: HandleTool, px: Px, l: HandleLayout): HandleHit | null {
  if (tool === 'select') return null;
  const axis = axisAt(tool, px, l);
  if (axis !== null || tool !== 'scale') return axis;
  return Math.abs(Math.hypot(px[0] - l.pivotPx[0], px[1] - l.pivotPx[1]) - EVEN_PX) <= HIT_PX ? 'even' : null;
}

function axisAt(tool: Exclude<HandleTool, 'select'>, px: Px, l: HandleLayout): 0 | 1 | 2 | null {
  let best: 0 | 1 | 2 | null = null;
  let bestD = HIT_PX;
  for (const a of [0, 1, 2] as const) {
    let d: number;
    if (tool === 'rotate') {
      const ring = l.rings[a]!;
      if (ringWidth(ring) < MIN_AXIS_PX) continue;
      d = Infinity;
      for (let i = 0; i < ring.length; i++) d = Math.min(d, toSegment(px, ring[i]!, ring[(i + 1) % ring.length]!));
    } else {
      const end = l.ends[a]!;
      if (Math.hypot(end[0] - l.pivotPx[0], end[1] - l.pivotPx[1]) < MIN_AXIS_PX) continue;
      d = toSegment(px, l.pivotPx, end);
    }
    if (d <= bestD && (best === null || d < bestD)) {
      best = a;
      bestD = d;
    }
  }
  return best;
}

// ------------------------------------------------------------ drawing

// Sizes in screen pixels; the group is scaled by feet per pixel at the pivot.
const SHAFT_R = 1.25;
const CONE_LEN = 14;
const CONE_R = 4.5;
const BOX_PX = 9;
const RING_TUBE = 1.5;
// The handles draw after the ship and its outlines, over everything.
const RENDER_ORDER = 5;
/** The outer circle's strength until the pointer is on it, as Blender draws its white circle a little dim. */
const EVEN_ALPHA = 0.6;

/** The handles of every tool, drawn at a pivot in a group meant for ShipScene.overlays. */
export class HandleGizmo {
  readonly group = new THREE.Group();
  private readonly parts: Record<Exclude<HandleTool, 'select'>, THREE.Object3D[]> = { move: [], rotate: [], scale: [] };
  private readonly materials: THREE.MeshBasicMaterial[] = [];
  private readonly geometries: THREE.BufferGeometry[] = [];
  private hover: HandleHit | null = null;
  /** The scale tool's outer circle, turned each draw to face the camera. */
  private readonly even: THREE.Mesh;
  private readonly evenMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.light, depthTest: false, depthWrite: false, transparent: true, opacity: EVEN_ALPHA });

  constructor() {
    this.group.name = 'handles';
    this.group.visible = false;
    for (const a of [0, 1, 2] as const) {
      const mat = new THREE.MeshBasicMaterial({ color: AXIS_COLOURS[a], depthTest: false, depthWrite: false, transparent: true });
      this.materials.push(mat);
      // Built along +Y (three's cylinders and cones), then turned onto the axis.
      const shaft = (len: number): THREE.BufferGeometry => this.keep(new THREE.CylinderGeometry(SHAFT_R, SHAFT_R, len, 8).translate(0, len / 2, 0));
      const arrow = this.axisGroup(a, [
        new THREE.Mesh(shaft(HANDLE_PX - CONE_LEN), mat),
        new THREE.Mesh(this.keep(new THREE.ConeGeometry(CONE_R, CONE_LEN, 12).translate(0, HANDLE_PX - CONE_LEN / 2, 0)), mat),
      ]);
      const scale = this.axisGroup(a, [
        new THREE.Mesh(shaft(HANDLE_PX - BOX_PX / 2), mat),
        new THREE.Mesh(this.keep(new THREE.BoxGeometry(BOX_PX, BOX_PX, BOX_PX).translate(0, HANDLE_PX, 0)), mat),
      ]);
      // Three's torus lies square to +Z; turned so it lies square to axis a.
      const ring = new THREE.Mesh(this.keep(new THREE.TorusGeometry(RING_PX, RING_TUBE, 6, 96)), mat);
      if (a === 0) ring.rotation.y = Math.PI / 2;
      if (a === 1) ring.rotation.x = Math.PI / 2;
      ring.renderOrder = RENDER_ORDER;
      this.parts.move.push(arrow);
      this.parts.scale.push(scale);
      this.parts.rotate.push(ring);
      this.group.add(arrow, scale, ring);
    }
    this.even = new THREE.Mesh(this.keep(new THREE.TorusGeometry(EVEN_PX, RING_TUBE, 6, 96)), this.evenMat);
    this.even.renderOrder = RENDER_ORDER;
    this.group.add(this.even);
  }

  /**
   * Shows the handles of `tool` at `pivot`, sized for `ftPerPx` feet per screen pixel, turned to `frame` (the world's
   * axes when left out); with `only`, just that axis's (the one being dragged). Null hides them.
   */
  show(at: { tool: HandleTool; pivot: api.Vec3; ftPerPx: number; only: HandleHit | null; facing?: THREE.Quaternion; frame?: Frame } | null): void {
    if (!at || at.tool === 'select') {
      this.group.visible = false;
      return;
    }
    this.group.visible = true;
    this.group.position.set(at.pivot[0], at.pivot[1], at.pivot[2]);
    this.group.scale.setScalar(at.ftPerPx);
    const [x, y, z] = at.frame ?? GLOBAL_FRAME;
    this.group.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(new THREE.Vector3(...x), new THREE.Vector3(...y), new THREE.Vector3(...z)));
    for (const [tool, objs] of Object.entries(this.parts)) {
      objs.forEach((o, a) => (o.visible = tool === at.tool && (at.only === null || at.only === a)));
    }
    // The circle lies in the screen's plane, round the boxes, while the scale tool's handles all show or it is dragged.
    this.even.visible = at.tool === 'scale' && (at.only === null || at.only === 'even');
    // The circle faces the camera whatever the group's turn: the turn is taken back out of the camera's.
    if (at.facing) this.even.quaternion.copy(this.group.quaternion).invert().multiply(at.facing);
    this.group.updateMatrixWorld(true);
  }

  /** Brightens handle `a` (the one under the pointer); null brightens none. True when it changed. */
  setHover(a: HandleHit | null): boolean {
    if (a === this.hover) return false;
    this.hover = a;
    this.materials.forEach((m, i) => m.color.set(AXIS_COLOURS[i]!).lerp(new THREE.Color(VIEW_COLOURS.light), i === a ? 0.45 : 0));
    this.evenMat.opacity = a === 'even' ? 1 : EVEN_ALPHA;
    return true;
  }

  dispose(): void {
    this.group.removeFromParent();
    for (const g of this.geometries) g.dispose();
    for (const m of this.materials) m.dispose();
    this.evenMat.dispose();
  }

  private keep<G extends THREE.BufferGeometry>(g: G): G {
    this.geometries.push(g);
    return g;
  }

  /** Meshes built along +Y, turned onto axis `a`. */
  private axisGroup(a: 0 | 1 | 2, meshes: THREE.Mesh[]): THREE.Group {
    const g = new THREE.Group();
    for (const m of meshes) {
      m.renderOrder = RENDER_ORDER;
      g.add(m);
    }
    if (a === 0) g.rotation.z = -Math.PI / 2;
    if (a === 2) g.rotation.x = Math.PI / 2;
    return g;
  }
}
