// SPDX-License-Identifier: MIT
// The sides of a corner being drawn or dragged, for every tool that has corners: it puts the corner where side-angles.ts
// says, draws a thin line where an angle holds and each side's length and angle by the pointer, and takes the typed figures.
//
// Points, walls and the hull come first: the tool asks its Snapper, and then only shows the place here (`show`); with
// nothing near, `fit` looks for angles. Digits type a length, Tab goes on to the angle, and round again; a corner between
// two sides has both of them in turn, and the one being typed for is lit. The last two figures typed hold.
import type * as api from '@drydock-soh/core/api';
import { typedOf } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { formatLength, parseLength } from '../units';
import type { InteriorDeps } from './deps';
import type { LevelSurface } from './level-surface';
import { JOINT_COLOURS, JointMarks, type JointMark } from './joint-marks';
import { figuresOf, fitCorner, type Side, type SidePlace, type Typed } from './side-angles';
import { SNAP_PX } from './snaps';

type V2 = api.Vec2;
/** How far from the corner a side's figures stand, along the side, and how far past the corner a guide line goes. */
const LABEL_PX = 80;
const PAST_PX = 120;
/** A side shorter than this has nothing to say yet. */
const LEAST_FT = 0.02;
/** Nothing is typed for the first field where the tool has a use of its own for digits. */
const OWN = -1;

export class SideGuide {
  private readonly marks: JointMarks;
  /** What is typed, by field: a side's length and its angle, then the next side's. */
  private texts = new Map<number, string>();
  /** The fields typed in, the last one last. */
  private order: readonly number[] = [];
  private field: number;
  private count = 1;
  /** The figures of the side being typed for. */
  private now: { readonly ft: number; readonly deg: number } | null = null;
  private failed = false;
  /** The last `fit` holds an angle. */
  held = false;

  /** `again`: what is typed changed, so the corner is to be worked out again. `lengths` false: digits before Tab are the tool's own, and only angles are typed here. */
  constructor(private readonly d: InteriorDeps, private readonly again: () => void, private readonly o: { readonly lengths?: boolean } = {}) {
    this.marks = new JointMarks(d);
    this.field = this.first;
  }

  /** Whether something is typed, which then holds in place of points and walls. */
  get typing(): boolean {
    return this.order.length > 0;
  }

  /** The corner for a pointer at `uv`; null where what is typed has no place in common, and the bar says so. */
  fit(on: LevelSurface, uv: V2, sides: readonly SidePlace[], o: { readonly snap: boolean; readonly level?: V2 | undefined }): V2 | null {
    const flat = sidesIn(sides);
    const near = this.d.ctx.view.viewport.feetPerPixelAt(on.toShip(uv)) * SNAP_PX;
    this.count = Math.max(1, sides.length);
    const got = fitCorner(uv, flat, { near, snap: o.snap, typed: this.typed(flat), level: o.level });
    this.failed = got === null;
    this.held = got !== null && got.held.length > 0;
    if (!got) {
      this.d.ctx.status(TEXT.interior.sides.noMeet, 'warning');
      return null;
    }
    const at: V2 = got.held.length || this.typing ? [got.at[0], got.at[1]] : uv;
    this.draw(on, at, sides, got.held, got.level ? (o.level ?? null) : null);
    return at;
  }
  /** Shows the sides with their corner at `uv`, a place that something else gave. */
  show(on: LevelSurface, uv: V2, sides: readonly SidePlace[]): void {
    this.count = Math.max(1, sides.length);
    this.failed = false;
    this.draw(on, uv, sides, [], null);
  }
  /** Nothing is drawn or dragged now. What is typed stays. */
  hide(): void {
    this.now = null;
    this.marks.set([]);
  }
  /** Forgets what was typed: the corner is made, or called off. */
  reset(): void {
    this.texts.clear();
    this.order = [];
    this.field = this.first;
    this.count = 1;
    this.failed = false;
  }

  /** A digit, a point, Backspace on something typed, or Tab: true when it was taken. */
  key(e: KeyboardEvent): boolean {
    if (e.ctrlKey || e.altKey || e.metaKey) return false;
    if (e.code === 'Tab') {
      this.field = this.next(e.shiftKey ? -1 : 1);
      this.changed();
      return true;
    }
    const c = typedOf(e.code);
    if (c === 'Backspace') {
      if (!this.typing) return false;
      if (!this.texts.get(this.field)) this.field = this.order.at(-1)!;
      this.put(this.texts.get(this.field)!.slice(0, -1));
      return true;
    }
    const text = this.texts.get(this.field) ?? '';
    if (this.field === OWN || c === null || !/^[\d.]$/.test(c) || (c === '.' && text.includes('.'))) return false;
    this.put(text + c);
    return true;
  }

  /** The bar's words: what is typed and for which figure, or the side as it is. '' with no side. */
  says(): string {
    const t = TEXT.interior.sides;
    if (this.failed) return t.noMeet;
    const text = this.texts.get(this.field) ?? '';
    const two = this.count > 1;
    if (this.field !== OWN && this.field % 2) return `${t.angle(text || '…', two)} ${this.o.lengths === false ? '' : t.tabLength}`.trim();
    if (this.field !== OWN && (text || (two && this.typing))) return `${t.length(text || '…', two)} ${t.tabAngle}`;
    return this.now ? `${t.side(formatLength(this.now.ft, this.d.ctx.units()), degrees(this.now.deg))} ${t.tabAngle}` : '';
  }

  dispose(): void {
    this.marks.dispose();
  }

  private get first(): number {
    return this.o.lengths === false ? OWN : 0;
  }
  private next(by: 1 | -1): number {
    const all = Array.from({ length: 2 * this.count }, (_, i) => i).filter((i) => this.o.lengths !== false || i % 2);
    const list = this.o.lengths === false ? [OWN, ...all] : all;
    return list[(Math.max(0, list.indexOf(this.field)) + by + list.length) % list.length]!;
  }
  private put(text: string): void {
    this.texts.set(this.field, text);
    const rest = this.order.filter((i) => i !== this.field);
    // Two figures say where a corner is: a third takes the place of the first.
    this.order = text ? [...rest, this.field].slice(-2) : rest;
    for (const k of [...this.texts.keys()]) if (!this.order.includes(k)) this.texts.delete(k);
    this.changed();
  }
  private changed(): void {
    this.again();
    const says = this.says();
    if (says) this.d.ctx.status(says, this.failed ? 'warning' : undefined);
  }
  private typed(sides: readonly Side[]): Typed[] {
    return this.order.flatMap((k): Typed[] => {
      const side = k >> 1;
      const text = this.texts.get(k) ?? '';
      const value = k % 2 ? Number(text) : parseLength(text, this.d.ctx.units());
      // Half typed, or a side back along its neighbor.
      if (value === null || !Number.isFinite(value) || (value === 0 && (k % 2 === 0 || sides[side]?.next !== null))) return [];
      return [{ side, of: k % 2 ? 'angle' : 'length', value }];
    });
  }

  private draw(on: LevelSurface, uv: V2, places: readonly SidePlace[], held: readonly number[], level: V2 | null): void {
    const sides = sidesIn(places);
    const p = uv;
    const px = this.d.ctx.view.viewport.feetPerPixelAt(on.toShip(uv));
    /** The place `ft` feet from the corner toward a side's end; under 0 past the corner. */
    const from = (s: Side, ft: number, long: number): V2 => {
      const k = ft / long;
      return [p[0] + (s.at[0] - p[0]) * k, p[1] + (s.at[1] - p[1]) * k];
    };
    const marks: JointMark[] = [];
    this.now = null;
    const line = (a: V2, b: V2): readonly api.Vec3[] => on.trace([{ at: a }, { at: b }], false);
    sides.forEach((s, i) => {
      const its = figuresOf(s, p);
      if (its.ft < LEAST_FT) return;
      const place = places[i]!;
      const active = this.field === OWN ? i === 0 : i === this.field >> 1;
      if (active) this.now = its;
      if (held.includes(i)) marks.push({ line: line(from(s, its.ft + PAST_PX * px, its.ft), from(s, -PAST_PX * px, its.ft)), colour: JOINT_COLOURS.joint, dashed: true });
      if (active && sides.length > 1 && (this.typing || this.field > 0)) marks.push({ line: line(place.at, uv), colour: JOINT_COLOURS.handleOn });
      if (place.loose && !held.includes(i) && !this.typing) return;
      marks.push({ words: TEXT.interior.sides.figures(formatLength(its.ft, this.d.ctx.units()), degrees(its.deg)), at: on.toShip(from(s, Math.min(its.ft / 2, LABEL_PX * px), its.ft)) });
    });
    if (level) marks.push({ line: line(level, uv), colour: JOINT_COLOURS.joint, dashed: true });
    this.marks.set(marks);
  }
}

const degrees = (deg: number): string => String(Number(deg.toFixed(1)));

function sidesIn(places: readonly SidePlace[]): Side[] {
  return places.map((s) => {
    const { at, next: n } = s;
    const way: V2 | null = n && [n[0] - at[0], n[1] - at[1]];
    return { at, next: way && Math.hypot(way[0], way[1]) > 1e-6 ? Math.atan2(way[1], way[0]) : null, ...(s.refs ? { refs: s.refs } : {}), ...(s.step ? { step: s.step } : {}) };
  });
}
