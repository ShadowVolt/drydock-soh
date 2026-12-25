// SPDX-License-Identifier: MIT
// The line a locked move, turn or resize draws through its pivot, as Blender's constraint lines do: long, in the
// axis color, along the lock's axis in the lock's orientation. View-only: nothing here is saved, picked or snapped to.
// One line per axis, drawn over the model (no depth test), so it shows from inside the hull too. WebGL draws every
// plain line one pixel wide, so these are three's Line2 (a screen-space quad strip) at LOCK_LINE_PX, wider and
// brighter than the ground's own axis lines, which it often lies on. Line2 reads the render viewport's size each
// time it draws, so a resized view needs nothing from here.
import * as THREE from 'three';
import { Line2 } from 'three/examples/jsm/lines/Line2.js';
import { LineGeometry } from 'three/examples/jsm/lines/LineGeometry.js';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import * as api from '@drydock-soh/core/api';
import { LOCK_COLOURS } from '../theme';

/** How far the line runs each way from the pivot, in feet. */
export const LOCK_LINE_FT = 10_000;

/** The line's width on screen, in CSS pixels (the ground's axis lines are 1). */
export const LOCK_LINE_PX = 3;

/** Drawn over the ship and the grid, and under edit mode's points (4), the handles (5) and the snap mark (12). */
const LOCK_ORDER = 3.5;

export class LockLines {
  readonly group = new THREE.Group();
  private readonly materials = LOCK_COLOURS.map((c) => new LineMaterial({ color: c, linewidth: LOCK_LINE_PX, depthTest: false, depthWrite: false, transparent: true }));
  private readonly geometry = new LineGeometry().setPositions([-LOCK_LINE_FT, 0, 0, LOCK_LINE_FT, 0, 0]);

  constructor() {
    this.group.name = 'lock-lines';
  }

  /** Draws `lines` through `pivot`, each 2 × LOCK_LINE_FT long in AXIS_COLOURS[axis], over the model; [] hides them. */
  set(pivot: api.Vec3, lines: readonly { axis: 0 | 1 | 2; dir: api.Vec3 }[]): void {
    this.group.clear();
    for (const { axis, dir } of lines) {
      const line = new Line2(this.geometry, this.materials[axis]!);
      line.position.set(pivot[0], pivot[1], pivot[2]);
      line.quaternion.setFromUnitVectors(new THREE.Vector3(1, 0, 0), new THREE.Vector3(dir[0], dir[1], dir[2]).normalize());
      line.renderOrder = LOCK_ORDER;
      line.frustumCulled = false; // its bounding sphere is huge and wrong once the camera sits inside it
      line.raycast = () => undefined; // never picked, never snapped to
      this.group.add(line);
    }
  }

  /** The axes drawn, as '0,1' (X then Y): read by the smoke test. */
  get axes(): string {
    return this.group.children.map((c) => this.materials.indexOf((c as Line2).material as LineMaterial)).join(',');
  }

  dispose(): void {
    this.group.clear();
    this.geometry.dispose();
    for (const m of this.materials) m.dispose();
  }
}
