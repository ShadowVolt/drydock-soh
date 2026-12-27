// SPDX-License-Identifier: MIT
// Where a fire control station or console fires from, drawn in the view while it is picked: a mark there, and a line to it
// from the station.
import type * as api from '@drydock-soh/core/api';
import type { InteriorDeps } from './deps';
import { INK, Sketchpad, type Stroke } from './draw';

/** The line from the middle of a station to where it fires from; none for a station that isn't drawn. */
export function firingLine(d: InteriorDeps, station: number, at: api.Vec3, color: number): readonly Stroke[] {
  const box = d.ctx.view.scene.boxOf([station]);
  return box ? [{ points: [[0, 1, 2].map((k) => (box.min[k]! + box.max[k]!) / 2) as unknown as api.Vec3, at], color, dashed: true }] : [];
}

export class FiringMarks {
  private readonly pad: Sketchpad;

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'firing point');
  }

  show(station: number | null, at: api.Vec3 | null): void {
    if (station === null || at === null) return this.pad.clear();
    this.pad.lines(firingLine(this.d, station, at, INK.shape));
    this.pad.dots([{ at, color: INK.shape }]);
  }

  dispose(): void {
    this.pad.dispose();
  }
}
