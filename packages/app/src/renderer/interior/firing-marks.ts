// SPDX-License-Identifier: MIT
// Where a fire control station or console fires from, drawn in the view while it is picked: a mark there, and a line to it
// from the station.
import type * as api from '@drydock-soh/core/api';
import type { InteriorDeps } from './deps';
import { INK, Sketchpad } from './draw';

export class FiringMarks {
  private readonly pad: Sketchpad;

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'firing point');
  }

  show(station: number | null, at: api.Vec3 | null): void {
    if (station === null || at === null) return this.pad.clear();
    const box = this.d.ctx.view.scene.boxOf([station]);
    const from = box && ([0, 1, 2].map((k) => (box.min[k]! + box.max[k]!) / 2) as unknown as api.Vec3);
    this.pad.lines(from ? [{ points: [from, at], color: INK.shape, dashed: true }] : []);
    this.pad.dots([{ at, color: INK.shape }]);
  }

  dispose(): void {
    this.pad.dispose();
  }
}
