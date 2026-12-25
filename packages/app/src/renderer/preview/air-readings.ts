// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The readings of the Life Support displays: a tile of LifeSupportStatusIndicators.png over the whole of each, its light added to the display's own picture (OpenShoresMain@063e763
// src/lib/atom/entities/vehicles/dasc.cpp:9694-9790). Which tile is the core's to say (rust: preview/panels/lower.rs Reading). All displays are one drawing.
import * as THREE from 'three';

export const READINGS_PICTURE = 'LifeSupportStatusIndicators.png';
/** The picture's height in pixels, for the half pixel the game leaves out above and below a tile. */
const HIGH = 100;
/** Where the corners of a quad's two triangles lie on the tile, as the core draws a display (rust: api/ops/draw.rs `arrays`): lower left, upper right, upper left; upper right, lower left, lower right. */
const CORNERS: readonly (readonly [number, number])[] = [[0, 0], [1, 1], [0, 1], [1, 1], [0, 0], [1, 0]];

/** The part of the picture a tile takes: left, right, bottom, top. A `column` of 1 goes through the first four of the working ones in each second. */
export function tileOf(column: number, row: number, now: number): readonly [number, number, number, number] {
  const at = column === 1 ? 1 + Math.floor(((now % 1_000) * 4) / 1_000) : column;
  return [at / 6, (at + 1) / 6, (row * 20 + 0.5) / HIGH, ((row + 1) * 20 - 0.5) / HIGH];
}

export class AirReadings {
  readonly mesh: THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>;
  private shown = '';

  /** `readings`: display, column and row, three numbers each. `quad`: the six corners of a display as it is drawn, null for one that isn't a quad. */
  constructor(private readings: Uint32Array, quad: (display: number) => ArrayLike<number> | null) {
    const at = new Float32Array((readings.length / 3) * 18);
    for (let i = 0; i < readings.length; i += 3) {
      const q = quad(readings[i]!);
      // One without its corners stays a point, and shows nothing.
      if (q?.length === 18) at.set(q, i * 6);
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(at, 3));
    g.setAttribute('uv', new THREE.BufferAttribute(new Float32Array(readings.length * 4), 2));
    const m = new THREE.MeshBasicMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, depthFunc: THREE.LessEqualDepth, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: 0 });
    this.mesh = new THREE.Mesh(g, m);
    this.mesh.visible = false;
  }

  /** The same displays, and what they show from now on. */
  take(readings: Uint32Array): void {
    this.readings = readings;
    this.shown = '';
  }

  /** At `now` of the ship's time, with the picture of the tiles, null until it is here. */
  follow(now: number, picture: THREE.Texture | null): void {
    const { mesh, readings } = this;
    mesh.visible = picture !== null;
    if (!picture) return;
    if (mesh.material.map !== picture) {
      mesh.material.map = picture;
      mesh.material.needsUpdate = true;
    }
    const quarter = String(Math.floor((now % 1_000) / 250));
    if (this.shown === quarter) return;
    this.shown = quarter;
    const uv = mesh.geometry.getAttribute('uv') as THREE.BufferAttribute;
    for (let i = 0; i < readings.length; i += 3) {
      const [left, right, bottom, top] = tileOf(readings[i + 1]!, readings[i + 2]!, now);
      CORNERS.forEach(([x, y], k) => uv.setXY(i * 2 + k, x ? right : left, y ? top : bottom));
    }
    uv.needsUpdate = true;
  }

  dispose(): void {
    this.mesh.removeFromParent();
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
  }
}
