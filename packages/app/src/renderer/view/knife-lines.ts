// SPDX-License-Identifier: MIT
// The knife's lines over the part: those clicked, as they run over the surface (`draw.knife`), the one that follows the pointer, and
// the place where a line can't go on; the guide that a line holds to, thin; the point that a press would drag, larger; and a ring round the first
// point where a click closes the outline. View only: nothing here is picked, saved or snapped to. Drawn over the part (no depth test),
// as Blender draws its knife lines, so none sinks into the face it lies on.
import * as THREE from 'three';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import { LineSegments2 } from 'three/examples/jsm/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/examples/jsm/lines/LineSegmentsGeometry.js';
import type * as api from '@drydock-soh/core/api';
import type { KnifeShown } from '@drydock-soh/core-rs';
import { VIEW_COLOURS } from '../theme';

/** Over the lock lines (11), under the snap mark (12). */
const ON_TOP = 11.5;
const LINE_PX = 2;
const DOT_PX = 6;
const STOP_PX = 17;
const GRAB_PX = 12;
const RING_PX = 21;
const GUIDE_PX = 1;
const CLICKED = VIEW_COLOURS.knifeClicked;
const NEXT = VIEW_COLOURS.light;
const STOP = VIEW_COLOURS.knifeStop;
/** How much a loose end shows, and a guide. */
const FAINT = 0.4;

/** What stands by the lines: see the top. */
export interface KnifeMarks {
  readonly guides?: readonly (readonly [api.Vec3, api.Vec3])[];
  readonly grab?: api.Vec3 | null;
  readonly closes?: api.Vec3 | null;
}

const over = { depthTest: false, depthWrite: false, transparent: true } as const;

/** A white mark `n` pixels across, drawn where `on` says. */
function mark(n: number, on: (x: number, y: number) => boolean): THREE.DataTexture {
  const data = new Uint8Array(n * n * 4);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) data.set([255, 255, 255, on(x, y) ? 255 : 0], (y * n + x) * 4);
  const t = new THREE.DataTexture(data, n, n);
  t.needsUpdate = true;
  return t;
}

export class KnifeLines {
  readonly group = new THREE.Group();
  /** A diagonal cross where a line stops, a ring round the first point, and a round dot. */
  private readonly marks = {
    cross: mark(STOP_PX, (x, y) => Math.abs(x - y) <= 1 || Math.abs(x + y - (STOP_PX - 1)) <= 1),
    ring: mark(RING_PX, (x, y) => Math.abs(Math.hypot(x - (RING_PX - 1) / 2, y - (RING_PX - 1) / 2) - (RING_PX / 2 - 2)) <= 1.2),
    dot: mark(GRAB_PX, (x, y) => Math.hypot(x - (GRAB_PX - 1) / 2, y - (GRAB_PX - 1) / 2) <= GRAB_PX / 2),
  };
  private readonly materials = {
    clicked: new LineMaterial({ color: CLICKED, linewidth: LINE_PX, ...over }),
    clickedLoose: new LineMaterial({ color: CLICKED, linewidth: LINE_PX, opacity: FAINT, ...over }),
    next: new LineMaterial({ color: NEXT, linewidth: LINE_PX, ...over }),
    nextLoose: new LineMaterial({ color: NEXT, linewidth: LINE_PX, opacity: FAINT, ...over }),
    dots: new THREE.PointsMaterial({ color: CLICKED, size: DOT_PX, sizeAttenuation: false, ...over }),
    stop: new THREE.PointsMaterial({ color: STOP, size: STOP_PX, sizeAttenuation: false, map: this.marks.cross, alphaTest: 0.5, ...over }),
    guide: new LineMaterial({ color: NEXT, linewidth: GUIDE_PX, opacity: FAINT, ...over }),
    grab: new THREE.PointsMaterial({ color: CLICKED, size: GRAB_PX, sizeAttenuation: false, map: this.marks.dot, alphaTest: 0.5, ...over }),
    closes: new THREE.PointsMaterial({ color: CLICKED, size: RING_PX, sizeAttenuation: false, map: this.marks.ring, alphaTest: 0.5, ...over }),
  };

  constructor() {
    this.group.name = 'knife-lines';
  }

  /** `cut`: the lines clicked so far; `next`: the one to the pointer. A loose end (`cuts` 0) is drawn fainter, a `stop` as a mark. */
  show(cut: KnifeShown | null, next: KnifeShown | null, by: KnifeMarks = {}): void {
    this.clear();
    const m = this.materials;
    if (by.guides?.length) this.add(new LineSegments2(new LineSegmentsGeometry().setPositions(by.guides.flatMap(([a, b]) => [...a, ...b])), m.guide));
    if (cut) {
      this.lines(cut, m.clicked, m.clickedLoose);
      this.points(cut.places, m.dots);
    }
    if (next) this.lines(next, m.next, m.nextLoose);
    for (const s of [cut, next]) if (s?.stop) this.points(s.stop.at, m.stop);
    if (by.grab) this.points(by.grab, m.grab);
    if (by.closes) this.points(by.closes, m.closes);
  }

  dispose(): void {
    this.clear();
    for (const m of Object.values(this.materials)) m.dispose();
    for (const t of Object.values(this.marks)) t.dispose();
  }

  private clear(): void {
    for (const c of this.group.children) (c as THREE.Points).geometry.dispose();
    this.group.clear();
  }

  private lines(s: KnifeShown, whole: LineMaterial, loose: LineMaterial): void {
    const all = s.places.length / 3;
    const parts: [number[], number[]] = [[], []];
    for (let k = 0; k < s.starts.length; k++) {
      const end = s.starts[k + 1] ?? all;
      for (let i = s.starts[k]!; i + 1 < end; i++) parts[s.cuts[i] ? 0 : 1].push(...s.places.subarray(3 * i, 3 * i + 6));
    }
    for (const [j, material] of [whole, loose].entries()) {
      if (parts[j]!.length) this.add(new LineSegments2(new LineSegmentsGeometry().setPositions(parts[j]!), material));
    }
  }

  private points(places: ArrayLike<number>, material: THREE.PointsMaterial): void {
    if (!places.length) return;
    const g = new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(Array.from(places), 3));
    this.add(new THREE.Points(g, material));
  }

  private add(o: THREE.Object3D): void {
    o.renderOrder = ON_TOP;
    o.frustumCulled = false;
    o.raycast = () => undefined;
    this.group.add(o);
  }
}
