// SPDX-License-Identifier: MIT
// What the measure tool and Set scale… draw over the view: the picked points, a dashed line through them in the
// measure colour, and the readout at the first leg's middle and the angle at the corner. Drawn over everything, like
// Blender's ruler, and gone when the tool clears it. The words are kept out of the axis gizmo's corner.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';

/** The dashes, in screen pixels at the line's depth. */
const DASH_PX = { dash: 6, gap: 4 };

/** A label's spot moved out of `keepOut` (the gizmo's box, CSS pixels): straight up past its top when it falls inside. */
function clearOf(at: readonly [number, number], keepOut: { x: number; y: number; w: number; h: number } | null, halfH = 10): [number, number] {
  if (!keepOut) return [at[0], at[1]];
  const inside = at[0] >= keepOut.x && at[0] <= keepOut.x + keepOut.w && at[1] + halfH >= keepOut.y && at[1] - halfH <= keepOut.y + keepOut.h;
  return inside ? [at[0], keepOut.y - halfH - 2] : [at[0], at[1]];
}

export class MeasureOverlay {
  readonly group = new THREE.Group();
  readonly element: HTMLElement;
  private readonly lineMat = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.measure, depthTest: false, transparent: true, dashSize: 1, gapSize: 1 });
  private readonly dotMat = new THREE.PointsMaterial({ color: VIEW_COLOURS.measure, size: 6, sizeAttenuation: false, depthTest: false, transparent: true });
  private line: THREE.Line | null = null;
  private dots: THREE.Points | null = null;
  private points: readonly api.Vec3[] = [];
  private words: { distance: string | null; angle: string | null } = { distance: null, angle: null };
  private readonly distanceEl: HTMLElement;
  private readonly angleEl: HTMLElement;

  constructor() {
    this.group.name = 'measure';
    this.group.renderOrder = 5;
    this.element = document.createElement('div');
    this.element.className = 'measure-labels';
    this.distanceEl = document.createElement('span');
    this.distanceEl.dataset.label = 'distance';
    this.angleEl = document.createElement('span');
    this.angleEl.dataset.label = 'angle';
    this.element.append(this.distanceEl, this.angleEl);
    this.show([], { distance: null, angle: null });
  }

  /** Draws `points` joined in order, with the readout words (null: none). An empty list draws nothing. */
  show(points: readonly api.Vec3[], words: { distance: string | null; angle: string | null }): void {
    this.points = points.map((p) => [p[0], p[1], p[2]] as api.Vec3);
    this.words = words;
    for (const o of [this.line, this.dots]) {
      if (!o) continue;
      this.group.remove(o);
      o.geometry.dispose();
    }
    this.line = null;
    this.dots = null;
    if (points.length) {
      const v = points.map((p) => new THREE.Vector3(p[0], p[1], p[2]));
      this.dots = new THREE.Points(new THREE.BufferGeometry().setFromPoints(v), this.dotMat);
      this.dots.renderOrder = 5;
      this.group.add(this.dots);
      if (points.length > 1) {
        this.line = new THREE.Line(new THREE.BufferGeometry().setFromPoints(v), this.lineMat);
        this.line.computeLineDistances();
        this.line.renderOrder = 5;
        this.group.add(this.line);
      }
    }
    this.distanceEl.textContent = words.distance ?? '';
    this.angleEl.textContent = words.angle ?? '';
    this.distanceEl.hidden = words.distance === null;
    this.angleEl.hidden = words.angle === null;
  }

  get shown(): number {
    return this.points.length;
  }

  /** Places the words and sizes the dashes for this draw: `project` puts a world point on the canvas. */
  place(project: (p: api.Vec3) => [number, number], inFront: (p: api.Vec3) => boolean, ftPerPx: (p: api.Vec3) => number, keepOut: { x: number; y: number; w: number; h: number } | null): void {
    const [a, b, c] = this.points;
    if (a && b) {
      const k = ftPerPx(a);
      this.lineMat.dashSize = DASH_PX.dash * k;
      this.lineMat.gapSize = DASH_PX.gap * k;
    }
    const put = (el: HTMLElement, p: api.Vec3 | null, words: string | null): void => {
      if (!p || words === null || !inFront(p)) {
        el.hidden = true;
        return;
      }
      el.hidden = false;
      const [x, y] = clearOf(project(p), keepOut);
      el.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px) translate(-50%, -150%)`;
    };
    const mid: api.Vec3 | null = a && b ? [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2] : null;
    put(this.distanceEl, mid, this.words.distance);
    put(this.angleEl, c ? b! : null, this.words.angle);
  }

  dispose(): void {
    this.show([], { distance: null, angle: null });
    this.lineMat.dispose();
    this.dotMat.dispose();
    this.element.remove();
    this.group.removeFromParent();
  }
}
