// SPDX-License-Identifier: MIT
// What Extrude (model/edge-extrude.ts) draws on a part of plain faces while E runs. Nothing it draws is stored.
//
// - **Edges:** the strip they would grow, in the tool preview's accent, see-through, from both sides (its winding is core's
//   to choose), in the view's overlays.
// - **Faces:** the part as the document worker says the edit leaves it, in the tool preview, as Push-pull's drags draw it.
import * as THREE from 'three';
import { overlayDepthTest, type DisplayState } from '../../shared/display-state';
import type { ExtrudeDrawn } from '../model/edge-extrude';
import { LiveAsk } from '../model/tool-drag';
import { VIEW_ALPHA, VIEW_COLOURS } from '../theme';
import type { ToolPreview } from './tool-preview';

export class StripPreview {
  readonly object: THREE.Object3D;
  private readonly mesh: THREE.Mesh;
  private readonly mat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.preview, transparent: true, opacity: VIEW_ALPHA.preview, depthWrite: false, side: THREE.DoubleSide, forceSinglePass: true });

  constructor() {
    this.mesh = new THREE.Mesh(new THREE.BufferGeometry(), this.mat);
    this.mesh.name = 'extrude strip';
    this.mesh.visible = false;
    this.mesh.frustumCulled = false;
    this.object = this.mesh;
    // In X-Ray and wireframe the ship's faces hide nothing, so the strip draws over everything, as the tool preview does.
    this.object.userData.onDisplay = (s: DisplayState): void => {
      const on = overlayDepthTest(s);
      if (this.mat.depthTest === on) return;
      this.mat.depthTest = on;
      this.mat.needsUpdate = true;
    };
  }

  /**
   * Draws the strip's triangles (stripPositions' corners, in feet); null or none hides it. A strip of the same size as
   * the one drawn (every pointer move of one session) refills the same buffer instead of making a new geometry.
   */
  set(positions: Float32Array | null): void {
    const on = !!positions && positions.length > 0;
    this.mesh.visible = on;
    if (!on) return;
    const geo = this.mesh.geometry;
    const attr = geo.getAttribute('position') as THREE.BufferAttribute | undefined;
    if (attr && attr.array.length === positions.length) {
      (attr.array as Float32Array).set(positions);
      attr.needsUpdate = true;
      return;
    }
    const next = new THREE.BufferGeometry();
    next.setAttribute('position', new THREE.BufferAttribute(positions.slice(), 3));
    this.mesh.geometry = next;
    geo.dispose();
  }

  dispose(): void {
    this.mesh.geometry.dispose();
    this.mat.dispose();
  }
}

/** What draws an extrude on a part of plain faces: `ask` is the worker's preview, which `shape` draws in place of the part. */
export function extrudeDrawn(ask: ConstructorParameters<typeof LiveAsk>[0], shape: Pick<ToolPreview, 'show'>): ExtrudeDrawn & { readonly strip: StripPreview } {
  const live = new LiveAsk(ask, (a) => shape.show(a));
  return {
    strip: new StripPreview(),
    ahead: {
      to: (edits) => live.to(edits),
      end: () => {
        live.stop();
        shape.show(null);
      },
    },
  };
}
