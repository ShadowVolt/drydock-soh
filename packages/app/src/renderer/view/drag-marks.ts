// SPDX-License-Identifier: MIT
// What a running session draws beside what moves: the circle a proportional move reaches to, and the rails of a slide. View only:
// nothing here is saved, picked or snapped to. White with a dark edge, as the 3D cursor, so that they read on any hull; drawn with
// the lock lines, under edit mode's points and the handles.
import * as THREE from 'three';
import { Line2 } from 'three/examples/jsm/lines/Line2.js';
import { LineGeometry } from 'three/examples/jsm/lines/LineGeometry.js';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import { LineSegments2 } from 'three/examples/jsm/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/examples/jsm/lines/LineSegmentsGeometry.js';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';

const EDGE_ORDER = 3.4;
const LINE_ORDER = 3.5;
const LINE_PX = 1.5;
const EDGE_PX = 3.5;
/** The rails a point could take and doesn't. */
const OTHER_ALPHA = 0.35;
const SIDES = 96;

type Lines = readonly (readonly [api.Vec3, api.Vec3])[];

export class DragMarks {
  readonly group = new THREE.Group();
  private readonly ring = new THREE.Group();
  private readonly rails = new THREE.Group();
  private readonly light = material(VIEW_COLOURS.cursor, LINE_PX, 1);
  private readonly dim = material(VIEW_COLOURS.cursor, LINE_PX, OTHER_ALPHA);
  private readonly dark = material(VIEW_COLOURS.cursorEdge, EDGE_PX, 0.6);
  private readonly circle = new LineGeometry().setPositions(Array.from({ length: SIDES + 1 }, (_, i) => (i / SIDES) * 2 * Math.PI).flatMap((a) => [Math.cos(a), Math.sin(a), 0]));

  constructor() {
    this.group.name = 'drag-marks';
    this.ring.visible = false;
    this.ring.add(still(new Line2(this.circle, this.dark), EDGE_ORDER), still(new Line2(this.circle, this.light), LINE_ORDER));
    this.group.add(this.ring, this.rails);
  }

  /** The circle of radius `ft` round `at`; null takes it away. */
  reach(at: api.Vec3 | null, ft = 0): void {
    this.ring.visible = at !== null;
    if (!at) return;
    this.ring.position.set(at[0], at[1], at[2]);
    this.ring.scale.setScalar(ft);
  }

  /** Turns the circle to the camera, before each draw. */
  face(camera: THREE.Quaternion): void {
    this.ring.quaternion.copy(camera);
  }

  /** The rails that are taken, and the others there are; two empty lists take them away. */
  slide(taken: Lines, others: Lines): void {
    for (const c of this.rails.children) (c as LineSegments2).geometry.dispose();
    this.rails.clear();
    for (const [lines, m] of [[taken, this.light], [others, this.dim]] as const) {
      const at = lines.flatMap(([a, b]) => (a.every((x, i) => x === b[i]) ? [] : [...a, ...b]));
      if (!at.length) continue;
      const g = new LineSegmentsGeometry().setPositions(at);
      if (m === this.light) this.rails.add(still(new LineSegments2(g, this.dark), EDGE_ORDER));
      this.rails.add(still(new LineSegments2(g, m), LINE_ORDER));
    }
  }

  clear(): void {
    this.reach(null);
    this.slide([], []);
  }

  dispose(): void {
    this.clear();
    this.group.removeFromParent();
    this.circle.dispose();
    for (const m of [this.light, this.dim, this.dark]) m.dispose();
  }
}

function material(color: number, linewidth: number, opacity: number): LineMaterial {
  return new LineMaterial({ color, linewidth, opacity, depthTest: false, depthWrite: false, transparent: true });
}

/** `o` drawn in its order, never culled and never picked. */
function still<O extends THREE.Object3D>(o: O, order: number): O {
  o.renderOrder = order;
  o.frustumCulled = false;
  o.raycast = () => undefined;
  return o;
}
