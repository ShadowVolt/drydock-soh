// SPDX-License-Identifier: MIT
// The window's pivot point and orientation for G, R, S, the handles and the hull tools that take a center, as Blender's
// header keeps them. One per window, starting at Median and Global, never saved (as the display modes). A session reads
// them when it starts, so a choice made during a move counts from the next one. What a move snaps to and proportional editing are
// kept here too, the same way; a running move reads those two as they change (DETAIL.md).
//
// Prior art: Blender's Transform Pivot Point and Transform Orientation menus in the 3D view's header.
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../core-root';

/** The reach proportional editing starts with: a meter, as Blender's. */
const START_REACH_FT = FEET_PER_METER;

/** Where a turn or a resize goes about: the selection's center, each part's (or island's) own, the 3D cursor, the active one. */
export type PivotKind = 'median' | 'individual' | 'cursor' | 'active';
/** Which axes X, Y and Z name: the world's, a part's own, or the pick's normal. */
export type OrientationKind = 'global' | 'local' | 'normal';

/** What a move can snap to: the snap step, or the geometry in sight. */
export type SnapTo = 'grid' | 'point' | 'edge' | 'face';
/** Which place of the selection is put on the target: its point nearest the target, or the pivot. */
export type SnapWith = 'closest' | 'pivot';
export interface SnapChoice {
  /** Off, a move snaps only while Ctrl is held; on, only while it isn't. */
  readonly on: boolean;
  /** Never empty. The grid step alone at first, so Ctrl does what it always did. */
  readonly to: ReadonlySet<SnapTo>;
  readonly with: SnapWith;
}
/** Proportional editing, in edit mode alone. */
export interface ProportionalChoice {
  readonly on: boolean;
  readonly connected: boolean;
  readonly shape: api.FalloffShape;
  /** How far it reaches, in feet; more than 0. Kept from one move to the next. */
  readonly reachFt: number;
}

/** What snapping and proportional editing start as. */
const PLAIN_SNAP: SnapChoice = Object.freeze({ on: false, to: new Set<SnapTo>(['grid']), with: 'closest' });
const NO_REACH: ProportionalChoice = Object.freeze({ on: false, connected: false, shape: 'smooth', reachFt: START_REACH_FT });

export class TransformChoices {
  private p: PivotKind = 'median';
  private o: OrientationKind = 'global';
  private s = PLAIN_SNAP;
  private f = NO_REACH;
  private readonly listeners = new Set<() => void>();

  get pivot(): PivotKind {
    return this.p;
  }

  get orientation(): OrientationKind {
    return this.o;
  }

  /** Sets either or both; listeners are told when something changed. */
  set(c: { pivot?: PivotKind; orientation?: OrientationKind }): void {
    const p = c.pivot ?? this.p;
    const o = c.orientation ?? this.o;
    if (p === this.p && o === this.o) return;
    this.p = p;
    this.o = o;
    this.tell();
  }

  get snap(): SnapChoice {
    return this.s;
  }

  get proportional(): ProportionalChoice {
    return this.f;
  }

  setSnap(c: Partial<Pick<SnapChoice, 'on' | 'with'>>): void {
    this.s = { ...this.s, ...c };
    this.tell();
  }

  /** Adds `to` to what a move snaps to, or takes it away; the last one can't be taken away. */
  toggleSnapTo(to: SnapTo): void {
    const next = new Set(this.s.to);
    if (!next.delete(to)) next.add(to);
    if (next.size === 0) return;
    this.s = { ...this.s, to: next };
    this.tell();
  }

  setProportional(c: Partial<ProportionalChoice>): void {
    this.f = { ...this.f, ...c };
    this.tell();
  }

  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
}
