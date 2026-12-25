// SPDX-License-Identifier: MIT
// What the joints' tools and panels draw over the ship: lines, dots and short words, given whole at each change. They are
// seen through the ship, never picked, and never meet the design.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { cross, col, dot, outlineLine, placed, sub, toward, unit } from '../../shared/joint-math';
import { VIEW_COLOURS } from '../theme';
import { el } from '../systems/dom';
import type { InteriorDeps, Px } from './deps';

export const JOINT_COLOURS = {
  /** What a click would make, and what a drag leaves. */
  new: VIEW_COLOURS.preview,
  /** What can't be, and a gap. */
  bad: VIEW_COLOURS.marker,
  /** A joint that is there. */
  joint: VIEW_COLOURS.doorHelper,
  handle: VIEW_COLOURS.pointSelected,
  handleOn: VIEW_COLOURS.pointActive,
} as const;

export type JointMark =
  | { readonly line: readonly api.Vec3[]; readonly colour: number; readonly dashed?: boolean }
  | { readonly dot: api.Vec3; readonly colour: number }
  | { readonly words: string; readonly at: api.Vec3 };

const ORDER = 11;
const DOT_PX = 9;
const DASH_PX = 6;
/** Between two labels that would overlap, in pixels; and with more labels than this they stay where they are. */
const GAP_PX = 3;
const MOST_APART = 24;

/** Marks of one owner: `set` replaces what it drew. */
export class JointMarks {
  private readonly group = new THREE.Group();
  private readonly solid = new THREE.LineBasicMaterial({ vertexColors: true, depthTest: false, depthWrite: false, transparent: true });
  private readonly dashes = new THREE.LineDashedMaterial({ vertexColors: true, depthTest: false, depthWrite: false, transparent: true, dashSize: 1, gapSize: 1 });
  private readonly dots = new THREE.PointsMaterial({ vertexColors: true, size: DOT_PX, sizeAttenuation: false, depthTest: false, depthWrite: false, transparent: true });
  // The measure tool's own look for words over the view.
  private readonly layer = el('div', 'measure-labels joint-labels');
  private labels: { readonly at: api.Vec3; readonly el: HTMLElement; size: Px | null }[] = [];
  private readonly off: () => void;
  private empty = true;

  constructor(private readonly d: InteriorDeps) {
    this.group.name = 'joint marks';
    d.overlay.add(this.group);
    d.ctx.view.element.append(this.layer);
    this.off = d.ctx.view.viewport.onAfterRender(() => this.place());
  }

  set(marks: readonly JointMark[]): void {
    if (this.empty && !marks.length) return;
    this.empty = !marks.length;
    this.drop();
    const lines = marks.filter((m) => 'line' in m);
    for (const dashed of [false, true]) {
      const pos: number[] = [];
      const colour: number[] = [];
      for (const m of lines.filter((x) => (x.dashed ?? false) === dashed))
        for (let i = 0; i + 1 < m.line.length; i++) {
          pos.push(...m.line[i]!, ...m.line[i + 1]!);
          for (let k = 0; k < 2; k++) colour.push(...new THREE.Color(m.colour).toArray());
        }
      if (pos.length) {
        const o = new THREE.LineSegments(this.shape(pos, colour), dashed ? this.dashes : this.solid);
        if (dashed) o.computeLineDistances();
        this.put(o);
      }
    }
    const dots = marks.filter((m) => 'dot' in m);
    if (dots.length) this.put(new THREE.Points(this.shape(dots.flatMap((m) => [...m.dot]), dots.flatMap((m) => new THREE.Color(m.colour).toArray())), this.dots));
    this.labels = marks.filter((m) => 'words' in m).map((m) => ({ at: m.at, el: el('span', undefined, m.words), size: null }));
    this.layer.replaceChildren(...this.labels.map((l) => l.el));
    this.place();
    this.d.ctx.view.viewport.invalidate();
  }

  dispose(): void {
    this.off();
    this.drop();
    this.group.removeFromParent();
    this.layer.remove();
    for (const m of [this.solid, this.dashes, this.dots]) m.dispose();
    this.d.ctx.view.viewport.invalidate();
  }

  private shape(pos: readonly number[], colour: readonly number[]): THREE.BufferGeometry {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
    g.setAttribute('color', new THREE.Float32BufferAttribute(colour, 3));
    return g;
  }
  private put(o: THREE.LineSegments | THREE.Points): void {
    o.renderOrder = ORDER;
    o.frustumCulled = false;
    o.raycast = () => undefined;
    this.group.add(o);
  }
  private drop(): void {
    for (const o of [...this.group.children] as (THREE.LineSegments | THREE.Points)[]) {
      o.geometry.dispose();
      this.group.remove(o);
    }
    this.labels = [];
    this.layer.replaceChildren();
  }
  private place(): void {
    const v = this.d.ctx.view.viewport;
    const k = v.feetPerPixelAt(v.orbit.target);
    this.dashes.dashSize = this.dashes.gapSize = DASH_PX * k;
    const shown: { readonly l: { readonly el: HTMLElement }; readonly at: [number, number]; readonly size: Px }[] = [];
    for (const l of this.labels) {
      l.el.hidden = !v.inFront(l.at);
      if (l.el.hidden) continue;
      if (!l.size?.[0]) l.size = [l.el.offsetWidth, l.el.offsetHeight];
      shown.push({ l, at: [...v.project(l.at)] as [number, number], size: l.size });
    }
    // The names on both sides of a wall stand a few pixels apart from far off: each gives way to its own side.
    if (shown.length <= MOST_APART)
      shown.forEach((a, i) => {
        for (const b of shown.slice(0, i)) {
          const [dx, dy] = [a.at[0] - b.at[0], a.at[1] - b.at[1]];
          const [ox, oy] = [(a.size[0] + b.size[0]) / 2 + GAP_PX - Math.abs(dx), (a.size[1] + b.size[1]) / 2 + GAP_PX - Math.abs(dy)];
          if (ox <= 0 || oy <= 0) continue;
          const k = Math.abs(dx) > Math.abs(dy) ? 0 : 1;
          const by = ((k ? oy : ox) / 2) * ((k ? dy : dx) < 0 ? -1 : 1);
          a.at[k] += by;
          b.at[k] -= by;
        }
      });
    for (const { l, at } of shown) l.el.style.transform = `translate(${Math.round(at[0])}px, ${Math.round(at[1])}px) translate(-50%, -150%)`;
  }
}

// ------------------------------------------------------------------ what is drawn of things

/** An outline in its place, as a closed line `z` feet along the opening's axis. */
export function outlineAt(at: api.Mat4, outline: readonly api.Corner[], z = 0): api.Vec3[] {
  const l = outlineLine(outline).map((p) => placed(at, [p[0], p[1], z]));
  return l.length ? [...l, l[0]!] : [];
}

/** A box's twelve lines, from `lo` to `hi` in the frame `at`. */
export function boxLines(at: api.Mat4, lo: api.Vec3, hi: api.Vec3): api.Vec3[][] {
  const p = (x: 0 | 1, y: 0 | 1, z: 0 | 1): api.Vec3 => placed(at, [x ? hi[0] : lo[0], y ? hi[1] : lo[1], z ? hi[2] : lo[2]]);
  const ring = (z: 0 | 1): api.Vec3[] => [p(0, 0, z), p(1, 0, z), p(1, 1, z), p(0, 1, z), p(0, 0, z)];
  return [ring(0), ring(1), ...([[0, 0], [1, 0], [1, 1], [0, 1]] as const).map(([x, y]) => [p(x, y, 0), p(x, y, 1)])];
}

/** An arrow from `a` to `b`, its head lying square to `up`. */
export function arrow(a: api.Vec3, b: api.Vec3, up: api.Vec3): api.Vec3[][] {
  const way = unit(sub(b, a));
  const side = way && unit(cross(up, way));
  if (!way || !side) return [[a, b]];
  const back = toward(b, way, -0.6);
  return [[a, b], [toward(back, side, 0.35), b, toward(back, side, -0.35)]];
}

// ------------------------------------------------------------------ the pointer

/** Whether `p` is within `reach` px of the pointer, and how far. */
export function pxOff(d: InteriorDeps, p: api.Vec3, px: Px, reach = 10): number | null {
  const v = d.ctx.view.viewport;
  if (!v.inFront(p)) return null;
  const q = v.project(p);
  const off = Math.hypot(q[0] - px[0], q[1] - px[1]);
  return off <= reach ? off : null;
}
/** Where the pointer's ray meets the plane through `at` square to the unit `n`; null when it runs along it or away. */
export function onPlane(d: InteriorDeps, px: Px, at: api.Vec3, n: api.Vec3): api.Vec3 | null {
  const ray = d.ctx.view.viewport.ray(px);
  const [o, w] = [ray.origin.toArray() as api.Vec3, ray.direction.toArray() as api.Vec3];
  const down = dot(w, n);
  const t = dot(sub(at, o), n) / down;
  return Math.abs(down) > 1e-3 && t > 0 ? toward(o, w, t) : null;
}
/** How far along the line through `at` in the unit direction `way` the pointer is: its place nearest the pointer's ray. */
export function alongLine(d: InteriorDeps, px: Px, at: api.Vec3, way: api.Vec3): number | null {
  const ray = d.ctx.view.viewport.ray(px);
  const [o, w] = [ray.origin.toArray() as api.Vec3, ray.direction.toArray() as api.Vec3];
  const b = dot(way, w);
  const den = 1 - b * b;
  if (den < 1e-4) return null; // looking along it
  const r = sub(at, o);
  return (b * dot(r, w) - dot(r, way)) / den;
}
export const upOf = (at: api.Mat4): api.Vec3 => col(at, 1);
