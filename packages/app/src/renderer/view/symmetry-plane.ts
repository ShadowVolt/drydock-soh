// SPDX-License-Identifier: MIT
// The live symmetry planes drawn in the 3D view: a translucent rectangle in the axis colour at 12% with its outline at
// 60%, one for each selected or edited part with symmetry on (planeQuad gives the corners). Seen from both sides, drawn
// after the ship and writing no depth, so the ship shows through it and it never hides a pick.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { PLANE_ALPHA } from '../model/symmetry-switch';

export interface DrawnPlane {
  quad: readonly [api.Vec3, api.Vec3, api.Vec3, api.Vec3];
  colour: number;
}

export class SymmetryPlanes {
  readonly group = new THREE.Group();
  /** What is drawn now, as text, so an unchanged list rebuilds nothing. */
  private shown = '';

  constructor() {
    this.group.name = 'symmetry planes';
    this.group.renderOrder = 3;
  }

  /** Draws `planes`, replacing what was drawn; an empty list clears them. */
  show(planes: readonly DrawnPlane[]): void {
    const key = JSON.stringify(planes);
    if (key === this.shown) return;
    this.shown = key;
    this.clear();
    for (const p of planes) {
      const pos = new Float32Array(p.quad.flatMap((c) => [c[0], c[1], c[2]]));
      const fillGeo = new THREE.BufferGeometry();
      fillGeo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
      fillGeo.setIndex([0, 1, 2, 0, 2, 3]);
      const fill = new THREE.Mesh(
        fillGeo,
        new THREE.MeshBasicMaterial({ color: p.colour, transparent: true, opacity: PLANE_ALPHA.fill, side: THREE.DoubleSide, forceSinglePass: true, depthWrite: false }),
      );
      const lineGeo = new THREE.BufferGeometry();
      lineGeo.setAttribute('position', new THREE.BufferAttribute(pos.slice(), 3));
      const outline = new THREE.LineLoop(lineGeo, new THREE.LineBasicMaterial({ color: p.colour, transparent: true, opacity: PLANE_ALPHA.outline, depthWrite: false }));
      fill.renderOrder = outline.renderOrder = 3;
      this.group.add(fill, outline);
    }
  }

  /** How many planes are drawn (read by the smoke test through the view's data). */
  get count(): number {
    return this.group.children.length / 2;
  }

  private clear(): void {
    for (const c of this.group.children) {
      const m = c as THREE.Mesh | THREE.LineLoop;
      m.geometry.dispose();
      (m.material as THREE.Material).dispose();
    }
    this.group.clear();
  }

  dispose(): void {
    this.clear();
    this.shown = '';
  }
}
