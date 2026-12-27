// SPDX-License-Identifier: MIT
// White lines over the ship for what is pointed at in the column: the direction of One Way on the picked areas, a handle of the picked line. Looking only: nothing here
// is picked. Drawn over the part, as the knife's lines are, so that none sinks into the skin it lies on.
import * as THREE from 'three';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import { LineSegments2 } from 'three/examples/jsm/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/examples/jsm/lines/LineSegmentsGeometry.js';
import type { ViewPane } from '../../view/view-pane';
import type { Piece } from './one-way';
import { VIEW_COLOURS } from '../../theme';

/** With the knife's lines, under the snap mark (view/knife-lines.ts). */
const ON_TOP = 11.5;
const LINE_PX = 2;
const POINTED_AT = VIEW_COLOURS.light;

export class ShownLines {
  private lines: LineSegments2 | null = null;
  private readonly material = new LineMaterial({ color: POINTED_AT, linewidth: LINE_PX, depthTest: false, depthWrite: false, transparent: true });

  constructor(private readonly view: () => Pick<ViewPane, 'scene' | 'viewport'>) {}

  /** Draws `pieces` in place of those before; an empty list clears them. */
  show(pieces: readonly Piece[]): void {
    if (!pieces.length && !this.lines) return;
    this.clear();
    if (pieces.length) {
      const lines = new LineSegments2(new LineSegmentsGeometry().setPositions(pieces.flat(2) as number[]), this.material);
      lines.name = 'pointed-at';
      lines.renderOrder = ON_TOP;
      lines.frustumCulled = false;
      lines.raycast = () => undefined;
      this.view().scene.overlays.add(lines);
      this.lines = lines;
    }
    this.view().viewport.invalidate();
  }

  private clear(): void {
    this.lines?.removeFromParent();
    this.lines?.geometry.dispose();
    this.lines = null;
  }

  dispose(): void {
    this.show([]);
    this.material.dispose();
  }
}
