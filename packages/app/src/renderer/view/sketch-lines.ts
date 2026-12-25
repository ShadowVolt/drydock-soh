// SPDX-License-Identifier: MIT
// The sketches in the 3D view, as Blender draws its annotations: each shown sketch's strokes as thin lines over
// everything (no depth test, so a stroke traced over a picture behind the hull stays in sight), and the stroke being
// drawn. A picture's sketches sit in a group of their own, so a drag of the picture (its preview matrix) takes them
// along before the edit lands. Nothing here changes the companion.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';

/** Drawn after the ship and the pictures, so the lines lie on top. */
const ON_TOP = 10;

export class SketchLines {
  readonly group = new THREE.Group();
  /** The strokes by what they are on: 'world', or a picture's id. */
  private readonly byTarget = new Map<string, THREE.Group>();
  private readonly material = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.sketch, depthTest: false, depthWrite: false, transparent: true });
  private live: THREE.Line | null = null;
  private strokes = 0;

  constructor() {
    this.group.name = 'sketches';
  }

  /** How many strokes are drawn, the one being drawn left out (read by the smoke test). */
  get count(): number {
    return this.strokes;
  }

  /**
   * Draws the shown sketches of `sketches`, those on a picture where `references` has it shown (none when it is gone
   * or hidden: a sketch hides with its picture, api.sketchShown).
   */
  sync(sketches: readonly api.Sketch[], references: readonly api.ReferencePlane[]): void {
    for (const g of this.byTarget.values()) this.dropGroup(g);
    this.byTarget.clear();
    this.strokes = 0;
    for (const s of sketches) {
      if (!api.sketchShown(s, references)) continue;
      const key = s.on === 'world' ? 'world' : s.on.reference;
      let g = this.byTarget.get(key);
      for (const st of api.sketchStrokesWorld(s, references)) {
        if (!g) {
          g = new THREE.Group();
          g.matrixAutoUpdate = false;
          this.byTarget.set(key, g);
          this.group.add(g);
        }
        g.add(this.line(st));
        this.strokes++;
      }
    }
  }

  /** Draws picture `id`'s sketches moved by `m` with it (a drag's preview), or where the companion has them with null. */
  setPreview(id: string, m: api.Mat4 | null): void {
    const g = this.byTarget.get(id);
    if (!g) return;
    if (m === null) g.matrix.identity();
    else g.matrix.set(...(m as unknown as Parameters<THREE.Matrix4['set']>));
    g.matrixWorldNeedsUpdate = true;
  }

  /** The stroke being drawn, its points in world feet; null takes it away. */
  showLive(points: readonly api.Vec3[] | null): void {
    if (this.live) {
      this.live.removeFromParent();
      this.live.geometry.dispose();
      this.live = null;
    }
    if (points && points.length >= 2) {
      this.live = this.line(points);
      this.group.add(this.live);
    }
  }

  private line(points: readonly api.Vec3[]): THREE.Line {
    const geo = new THREE.BufferGeometry().setFromPoints(points.map((p) => new THREE.Vector3(p[0], p[1], p[2])));
    const l = new THREE.Line(geo, this.material);
    l.renderOrder = ON_TOP;
    l.frustumCulled = false;
    return l;
  }

  private dropGroup(g: THREE.Group): void {
    for (const c of g.children) (c as THREE.Line).geometry.dispose();
    g.removeFromParent();
  }

  dispose(): void {
    this.showLive(null);
    for (const g of this.byTarget.values()) this.dropGroup(g);
    this.byTarget.clear();
    this.material.dispose();
  }
}
