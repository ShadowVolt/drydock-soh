// SPDX-License-Identifier: MIT
// A slide while it runs: which way along the rails the pointer goes, how far, and where that puts each point. The rails are the
// core's (questions.slide), asked once when it starts; the places follow the formula core's slideElements uses (DETAIL.md, "Slide";
// core-rs/rust/src/build/hull/slide.rs). TransformSession holds one while G, G or Shift+V slides. No DOM, no call into core.
//
// Prior art: Blender's Edge Slide and Slide Vertices (Even, Flipped, Clamp).
import type * as api from '@drydock-soh/core/api';
import type { SlideShown } from '@drydock-soh/core-rs';
import { TEXT } from '../../shared/text';
import type { EditSelection } from './edit-selection';

type Px = readonly [number, number];
type V3 = readonly [number, number, number];

export interface SlideStart {
  readonly rails: SlideShown;
  /** What slides, as the edit names it: the element nearest the pointer first, by which `even` measures and the pointer goes. */
  readonly elements: api.MeshElements;
  /** The part's welded points, before the slide. */
  readonly points: readonly (readonly number[])[];
  /** Edges: which way factors above 0 go, as the rails were asked for. A point's side is the way of its rail. */
  readonly side: api.Vec3;
  /** Where a place is drawn, in CSS pixels (on the far half, for a slide dragged there); null behind the eye. */
  px(p: api.Vec3): Px | null;
  /** Where the pointer's travel is measured from. */
  readonly startPx: Px;
}

export type SlideKey = 'even' | 'flip' | 'clamp';

/** How far the pointer goes before it chooses another of a point's edges. */
const CHOOSE_PX = 4;
/** A rail drawn shorter than this (seen end on) is dragged as if it were this long. */
const SHORT_PX = 24;
/** Ctrl's steps, as a resize's: tenths. */
const STEPS = 10;
const NUMBER = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/;

const minus = (a: ArrayLike<number>, b: ArrayLike<number>): [number, number, number] => [a[0]! - b[0]!, a[1]! - b[1]!, a[2]! - b[2]!];
const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const length = (a: V3): number => Math.sqrt(dot(a, a));
const unit = (a: V3): [number, number, number] => {
  const l = length(a);
  return l > 0 ? [a[0] / l, a[1] / l, a[2] / l] : [0, 0, 0];
};
const lerp = (a: V3, b: V3, t: number): [number, number, number] => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];

export class SlideRun {
  even = false;
  flip = false;
  clamp = true;
  private side: api.Vec3;
  private pulled = 0;
  private stepped = false;
  private text = '';
  /** The rails of the point the pointer goes by, as drawn: each from the point. */
  private readonly drawn: readonly Px[];
  private made: { key: string; places: ReadonlyMap<number, [number, number, number]>; ended: boolean } | null = null;

  constructor(readonly o: SlideStart) {
    const from = o.px(this.own(o.rails.first));
    this.drawn = this.railsOf(o.rails.first).map((to) => {
      const at = from && o.px(to);
      return at ? [at[0] - from[0], at[1] - from[1]] : [0, 0];
    });
    this.side = o.side;
    if (!o.rails.edges) this.side = unit(minus(this.railsOf(o.rails.first)[0] ?? [0, 0, 0], this.own(o.rails.first)));
  }

  private own(k: number): api.Vec3 {
    const p = this.o.points[this.o.rails.points[k]!]!;
    return [p[0]!, p[1]!, p[2]!];
  }

  /** Where the rails of the k-th point end. */
  private railsOf(k: number): api.Vec3[] {
    const { starts, to } = this.o.rails;
    return Array.from({ length: starts[k + 1]! - starts[k]! }, (_, i) => {
      const at = 3 * (starts[k]! + i);
      return [to[at]!, to[at + 1]!, to[at + 2]!];
    });
  }

  /** Of the k-th point's rails, by place among them: the one it takes above 0, and the one below (-1: none). */
  private taken(k: number): [number, number] {
    if (this.o.rails.edges) return [0, 1];
    const from = this.own(k);
    let best = -1;
    let most = -Infinity;
    this.railsOf(k).forEach((to, i) => {
      const d = dot(unit(minus(to, from)), this.side);
      if (d > most) [best, most] = [i, d];
    });
    return [best, -1];
  }

  /** The pointer is at `px`; `ctrl` moves in tenths. */
  pointer(px: Px, ctrl: boolean): void {
    this.stepped = ctrl;
    const v: Px = [px[0] - this.o.startPx[0], px[1] - this.o.startPx[1]];
    const way = (r: Px): number => (v[0] * r[0] + v[1] * r[1]) / (Math.hypot(r[0], r[1]) || 1);
    const pull = (r: Px): number => {
      const l = Math.hypot(r[0], r[1]);
      return l > 0 ? Math.max(0, way(r)) / Math.max(l, SHORT_PX) : 0;
    };
    const { rails } = this.o;
    if (rails.edges) {
      const a: Px = this.drawn[0] ?? [0, 0];
      const b: Px = this.drawn[1] ?? [0, 0];
      this.pulled = way(a) >= way(b) ? pull(a) : -pull(b);
      return;
    }
    if (Math.hypot(v[0], v[1]) >= CHOOSE_PX) {
      let best = -1;
      this.drawn.forEach((r, i) => {
        if (Math.hypot(r[0], r[1]) > 0.5 && (best < 0 || way(r) > way(this.drawn[best]!))) best = i;
      });
      if (best >= 0 && best !== this.taken(rails.first)[0]) this.side = unit(minus(this.railsOf(rails.first)[best]!, this.own(rails.first)));
    }
    this.pulled = pull(this.drawn[this.taken(rails.first)[0]] ?? [0, 0]);
  }

  /** What is typed stands for the pointer; '' gives it back. */
  typed(text: string): void {
    this.text = text;
  }

  /** E, F or C. Flip is a way of being even, so F asks for both. */
  key(k: SlideKey): void {
    if (k !== 'flip') this[k] = !this[k];
    else if (this.even) this.flip = !this.flip;
    else this.even = this.flip = true;
  }

  get factor(): number {
    let f = this.text !== '' ? (NUMBER.test(this.text) ? Number(this.text) : 0) : this.stepped ? Math.round(this.pulled * STEPS) / STEPS : this.pulled;
    if (this.clamp) f = Math.min(1, Math.max(-1, f));
    return f === 0 ? 0 : f;
  }

  /** What slideElements takes. `side` is one object as long as the same rails are taken. */
  get options(): api.SlideOptions {
    return { factor: this.factor, side: this.side, even: this.even, flip: this.even && this.flip, clamp: this.clamp };
  }

  /** Where each point that slides goes, by its number: slide.rs `slid`, line for line. */
  get places(): ReadonlyMap<number, [number, number, number]> {
    return this.slid().places;
  }

  /** Whether a point stands at the end of its way on another point of the part, which it then becomes one with. */
  get merges(): boolean {
    return this.slid().ended;
  }

  /** Whether nothing goes anywhere. (Not the same as a factor of 0: evenly, the others may still move.) */
  get still(): boolean {
    return [...this.places].every(([p, q]) => q.every((x, i) => x === this.o.points[p]![i]));
  }

  private slid(): { places: ReadonlyMap<number, [number, number, number]>; ended: boolean } {
    const { rails } = this.o;
    const { factor: f, even, flip, clamp } = this.options;
    const key = [f, even, flip, clamp, ...this.side].join();
    if (this.made?.key === key) return this.made;
    const n = rails.points.length;
    const taken = Array.from({ length: n }, (_, k) => this.taken(k));
    const ends = taken.map(([a, b], k): [V3, V3] => {
      const all = this.railsOf(k);
      return [all[a] ?? this.own(k), all[b] ?? this.own(k)];
    });
    const long = ends.map((e, k) => e.map((x) => length(minus(x, this.own(k)))) as [number, number]);
    const byFactor = (k: number): number => f * long[k]![f < 0 && rails.edges ? 1 : 0]!;
    const first = byFactor(rails.first);
    const [firstA, firstB] = long[rails.first]!;
    const places = new Map<number, [number, number, number]>();
    let ended = false;
    for (let k = 0; k < n; k++) {
      const [a, b] = long[k]!;
      let x = !even ? byFactor(k) : !flip && !rails.edges ? first : flip && rails.edges ? first + firstB - b : a - (firstA - first);
      if (clamp) x = Math.min(a, Math.max(-b, x));
      const [ahead, behind] = ends[k]!;
      const here = this.own(k);
      const at = (rail: number): boolean => rail >= 0 && rails.ends[rails.starts[k]! + rail]! >= 0;
      let to: V3;
      if (x === a) {
        to = ahead;
        ended ||= a > 0 && at(taken[k]![0]);
      } else if (x < 0 && rails.edges) {
        to = x === -b ? behind : b > 0 ? lerp(here, behind, -x / b) : here;
        ended ||= x === -b && b > 0 && at(taken[k]![1]);
      } else to = a > 0 ? lerp(here, ahead, x / a) : here;
      places.set(rails.points[k]!, [to[0], to[1], to[2]]);
    }
    this.made = { key, places, ended };
    return this.made;
  }

  /** The rails to draw, two places each: those taken now, and the others the pointer's own point could take. */
  lines(): { taken: [api.Vec3, api.Vec3][]; others: [api.Vec3, api.Vec3][] } {
    const out = { taken: [] as [api.Vec3, api.Vec3][], others: [] as [api.Vec3, api.Vec3][] };
    for (let k = 0; k < this.o.rails.points.length; k++) {
      const now = this.taken(k);
      this.railsOf(k).forEach((to, i) => {
        if (now.includes(i)) out.taken.push([this.own(k), to]);
        else if (k === this.o.rails.first) out.others.push([this.own(k), to]);
      });
    }
    return out;
  }

  /** The status line while it runs: how far, and how it goes. The keys are the view's to add. */
  status(): string {
    return TEXT.slide.status(this.text !== '' ? this.text : this.factor.toFixed(2));
  }

  notes(): string[] {
    const t = TEXT.slide;
    return [...(this.even ? [this.flip ? t.flipped : t.even] : []), ...(this.clamp ? [] : [t.unclamped]), ...(this.merges ? [t.merges] : [])];
  }
}

/** How far `p` is from the line between two places on screen. */
function toLine(p: Px, a: Px, b: Px): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const l2 = dx * dx + dy * dy;
  const k = l2 > 0 ? Math.min(1, Math.max(0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)) : 0;
  return Math.hypot(a[0] + k * dx - p[0], a[1] + k * dy - p[1]);
}

/**
 * The picked points or edges as a slide names them, the one drawn nearest the pointer first and an edge from its nearer end, so
 * that what is under the pointer follows it. Null with faces picked, or nothing.
 */
export function slideOrder(sel: Pick<EditSelection, 'mode' | 'picked' | 'topology'>, pointer: Px, px: (p: api.Vec3) => Px | null): api.MeshElements | null {
  const { topology: t, mode, picked } = sel;
  if (mode === 'faces' || !picked.length) return null;
  const at = (i: number): api.Vec3 => {
    const p = t.points[i]!;
    return [p[0]!, p[1]!, p[2]!];
  };
  const far = (i: number): number => {
    const q = px(at(i));
    return q ? Math.hypot(q[0] - pointer[0], q[1] - pointer[1]) : Infinity;
  };
  const firstBy = (of: (x: number) => number): number[] => {
    let best = 0;
    let least = Infinity;
    picked.forEach((x, k) => {
      const d = of(x);
      if (d < least) [best, least] = [k, d];
    });
    return [picked[best]!, ...picked.filter((_, k) => k !== best)];
  };
  if (mode === 'points') return { points: firstBy(far).map(at) };
  const edges = firstBy((e) => {
    const [a, b] = t.edges[e]!.map((i) => px(at(i)));
    return a && b ? toLine(pointer, a, b) : Infinity;
  });
  return {
    edges: edges.map((e) => {
      const [i, j] = t.edges[e]!;
      return far(j) < far(i) ? { a: at(j), b: at(i) } : { a: at(i), b: at(j) };
    }),
  };
}

/** The direction that tells the two sides of the first point of `rails` apart, for the edit and for the rails asked with it. */
export function slideSide(rails: SlideShown, points: readonly (readonly number[])[]): api.Vec3 {
  const from = points[rails.points[rails.first]!]!;
  const s = 3 * rails.starts[rails.first]!;
  const [a, b] = [unit(minus(rails.to.subarray(s, s + 3), from)), unit(minus(rails.to.subarray(s + 3, s + 6), from))];
  const side = unit(minus(a, b));
  return length(side) > 0 ? side : length(a) > 0 ? a : [0, 0, 1];
}
