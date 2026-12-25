// SPDX-License-Identifier: MIT
// A person drawn over the ship in one flat color with a dark edge, so that they stand out from any wall: round limbs, a
// head and a see-through spot on the floor. The edge is the same shape a little thicker, drawn first and dark.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { InteriorDeps } from './deps';
import { INK } from './draw';

/** A line of round thickness; one point alone is a ball. */
export interface Limb {
  readonly points: readonly api.Vec3[];
  readonly r: number;
  readonly color: number;
}
const EDGE_PX = 1.6;
const SIDES = 8;
const BALL = new THREE.IcosahedronGeometry(1, 2).getAttribute('position');
const noPick = (): void => undefined;

export class Figure {
  private readonly group = new THREE.Group();
  private readonly edge: THREE.Mesh;
  private readonly body: THREE.Mesh;
  private readonly spot: THREE.Mesh;

  constructor(private readonly d: InteriorDeps) {
    const over = { depthTest: false, depthWrite: false, transparent: true, side: THREE.DoubleSide, forceSinglePass: true } as const;
    this.group.name = 'operator figure';
    this.spot = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ ...over, opacity: 0.3 }));
    this.edge = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ ...over, color: INK.gripEdge }));
    this.body = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ ...over, vertexColors: true }));
    [this.spot, this.edge, this.body].forEach((m, i) => {
      // Under the handles, which the tab's drawings have from 6 up.
      m.renderOrder = 5.1 + i / 10;
      m.frustumCulled = false;
      m.raycast = noPick;
      this.group.add(m);
    });
    this.group.visible = false;
    d.overlay.add(this.group);
  }

  /** `disc`: the spot's rim, filled in `color`; `ft`: a pixel there, in feet. */
  show(limbs: readonly Limb[], disc: readonly api.Vec3[], color: number, ft: number): void {
    const [at, colors, edge]: [number[], number[], number[]] = [[], [], []];
    for (const l of limbs) {
      const from = at.length;
      limb(at, l.points, l.r);
      limb(edge, l.points, l.r + EDGE_PX * ft);
      const c = new THREE.Color(l.color);
      for (let i = from; i < at.length; i += 3) colors.push(c.r, c.g, c.b);
    }
    this.fill(this.body, at, colors);
    this.fill(this.edge, edge);
    this.fill(this.spot, disc.slice(2).flatMap((p, i) => [...disc[0]!, ...disc[i + 1]!, ...p]));
    (this.spot.material as THREE.MeshBasicMaterial).color.set(color);
    this.group.visible = true;
    this.d.ctx.view.viewport.invalidate();
  }
  hide(): void {
    if (!this.group.visible) return;
    this.group.visible = false;
    this.d.ctx.view.viewport.invalidate();
  }
  dispose(): void {
    this.group.removeFromParent();
    for (const m of [this.edge, this.body, this.spot]) {
      m.geometry.dispose();
      (m.material as THREE.Material).dispose();
    }
    this.d.ctx.view.viewport.invalidate();
  }

  private fill(m: THREE.Mesh, at: readonly number[], colors?: readonly number[]): void {
    m.geometry.dispose();
    m.geometry = new THREE.BufferGeometry();
    m.geometry.setAttribute('position', new THREE.Float32BufferAttribute(at, 3));
    if (colors) m.geometry.setAttribute('color', new THREE.Float32BufferAttribute(colors, 3));
  }
}

/** The triangles of a limb: a tube along each stretch and a ball at each point. */
function limb(out: number[], points: readonly api.Vec3[], r: number): void {
  for (const p of points) for (let i = 0; i < BALL.count; i++) out.push(p[0] + BALL.getX(i) * r, p[1] + BALL.getY(i) * r, p[2] + BALL.getZ(i) * r);
  for (let i = 1; i < points.length; i++) {
    const [a, b] = [new THREE.Vector3(...points[i - 1]!), new THREE.Vector3(...points[i]!)];
    const along = b.clone().sub(a);
    if (along.lengthSq() < 1e-12) continue;
    const x = new THREE.Vector3(Math.abs(along.x) < Math.abs(along.z) ? 1 : 0, 0, Math.abs(along.x) < Math.abs(along.z) ? 0 : 1).cross(along).setLength(r);
    const y = along.clone().cross(x).setLength(r);
    const rim = (k: number, at: THREE.Vector3): number[] => {
      const t = (2 * Math.PI * k) / SIDES;
      return at.clone().addScaledVector(x, Math.cos(t)).addScaledVector(y, Math.sin(t)).toArray();
    };
    for (let k = 0; k < SIDES; k++) out.push(...rim(k, a), ...rim(k + 1, a), ...rim(k, b), ...rim(k + 1, a), ...rim(k + 1, b), ...rim(k, b));
  }
}
