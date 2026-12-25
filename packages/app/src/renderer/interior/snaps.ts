// SPDX-License-Identifier: MIT
// Snapping: a dragged or drawn place goes to the nearest corner, wall, middle, floor or hull outline, within
// CATCH_PX on screen, and the points round it that it could go to are drawn. It never changes a size. Snap in the state turns it on,
// Ctrl does the opposite for as long as it is held, and with Shift nothing snaps.
//
// The points come from the document worker, asked for round where the pointer is and again when it leaves there; until
// they are here nothing snaps. Three ways to ask: `at` for a place in space, `onLevel` for a corner drawn on a level surface, which
// stays on it, and `along` for a side or a height that moves on a line and lines up with others.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { SNAP_KINDS, type SnapPoints } from '@drydock-soh/core-rs';
import type { InteriorAnswer } from '../../shared/interior-protocol';
import { VIEW_COLOURS } from '../theme';
import type { LevelSurface } from './level-surface';
import type { InteriorDeps, Mods } from './deps';
import { Newest } from './drag';
import { HeldKeys } from './held-keys';

/** How near the pointer has to be to a thing to take hold of it. */
export const SNAP_PX = 8;
/** A place that is dragged or drawn goes to a point this near on the screen. */
export const CATCH_PX = 14;
/** The points within this of it are drawn, the nearest so many. */
const SHOWN_PX = 110;
const MOST_SHOWN = 24;
/** How far round the pointer points are asked for, at least. */
const REACH_FT = 60;
/** A corner of the hull further than this from a floor is no target for what is drawn on it. */
const HULL_OVER_FT = 10;
/** On a line seen end on, a few px are many feet: never further than this many times CATCH_PX square to the view. */
const DEEPEST = 4;
const MARK_PX = 9;

export interface Snapped {
  readonly at: api.Vec3;
  readonly kind: api.SnapKind;
}
interface Ask {
  readonly middle: api.Vec3;
  readonly reach: number;
  readonly mark: string;
  readonly leave: readonly api.RoomRef[];
}

const POINTS: ReadonlySet<api.SnapKind> = new Set<api.SnapKind>(['corner', 'wall', 'center', 'hull']);
const LINES: Readonly<Record<'side' | 'height', ReadonlySet<api.SnapKind>>> = { side: new Set<api.SnapKind>(['corner', 'wall', 'center']), height: new Set<api.SnapKind>(['corner', 'floor']) };

export class Snapper {
  private leave: readonly api.RoomRef[] = [];
  private asked: Ask | null = null;
  private here: { readonly ask: Ask; readonly points: SnapPoints } | null = null;
  private readonly keys: HeldKeys;
  private readonly asks: Newest<Ask, InteriorAnswer<'snaps'>>;
  private readonly mark: THREE.Points;
  /** The points round the pointer that it could go to: small and gray, as they are no handles. */
  private readonly near = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial({ color: VIEW_COLOURS.part, size: 4, sizeAttenuation: false, depthTest: false, depthWrite: false, transparent: true, opacity: 0.8 }));
  private readonly material = new THREE.PointsMaterial({ color: VIEW_COLOURS.pointActive, size: MARK_PX, sizeAttenuation: false, depthTest: false, depthWrite: false, transparent: true });
  /** `again`: called when what `at` answers may have changed with the pointer at rest: points came, or Ctrl or Shift went down or up. Call dispose at the end. */
  constructor(private readonly d: InteriorDeps, private readonly again?: () => void) {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(3), 3));
    this.mark = new THREE.Points(g, this.material);
    this.mark.name = 'snap mark';
    this.mark.renderOrder = 12;
    this.mark.frustumCulled = false;
    this.mark.visible = false;
    this.mark.raycast = () => undefined;
    this.near.name = 'snap points';
    this.near.renderOrder = 11;
    this.near.frustumCulled = false;
    this.near.visible = false;
    this.near.raycast = () => undefined;
    d.overlay.add(this.near, this.mark);
    this.asks = new Newest(
      (q) => d.host().interior<'snaps'>({ kind: 'snaps', near: { min: moved(q.middle, -q.reach), max: moved(q.middle, q.reach) }, leave: q.leave }),
      (a, q) => {
        if (q !== this.asked) return;
        if (a.ok) {
          this.here = { ask: q, points: a.found };
          this.again?.();
        } else if ('stale' in a) this.asked = null; // a step is on its way: the next place asks again
      },
      (e) => console.warn('the points to snap to did not come', e),
    );
    this.keys = new HeldKeys(() => this.again?.());
  }

  /** Whether it snaps with these keys held. A click and a pointer at rest carry no Ctrl of their own, so the key itself is asked too. */
  on(mods?: Partial<Mods>): boolean {
    return this.keys.snaps(this.d.state, mods);
  }

  /** Asks for the points to snap to round `near` ahead of time. `leave`: rooms that move, whose own points are no targets from here on. */
  look(near: api.Box, leave: readonly api.RoomRef[] = []): void {
    this.leave = leave;
    const middle: api.Vec3 = [(near.min[0] + near.max[0]) / 2, (near.min[1] + near.max[1]) / 2, (near.min[2] + near.max[2]) / 2];
    this.cover(middle, REACH_FT + Math.max(...near.max.map((x, i) => (x - near.min[i]!) / 2)));
  }

  /** `p` snapped to a point in space, and to what; null: nothing near. A mark is drawn there. */
  at(p: api.Vec3, mods?: Partial<Mods>): Snapped | null {
    return this.nearest(p, mods, (q) => q);
  }

  /**
   * A place on a level surface snapped, still on it: corners and walls of rooms over or under it count by where they stand
   * on it, the hull's by those near it.
   */
  onLevel(on: LevelSurface, uv: api.Vec2, mods?: Partial<Mods>): (Snapped & { readonly uv: api.Vec2 }) | null {
    const p = on.toShip(uv);
    const { up } = on;
    const wide = this.d.ctx.view.viewport.feetPerPixelAt(p) * CATCH_PX * DEEPEST * 2;
    let best: api.Vec2 | null = null;
    const found = this.nearest(p, mods, (q, kind, least) => {
      // Most are nowhere near: left out before the surface is asked.
      const d: api.Vec3 = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
      const over = dot(d, up);
      if (dot(d, d) - over * over > wide * wide || (kind === 'hull' && Math.abs(over) > HULL_OVER_FT)) return null;
      const foot = on.toLevel(q).uv;
      const at = on.toShip(foot);
      if (!least(at)) return null;
      best = foot;
      return at;
    });
    return found && best ? { ...found, uv: best } : null;
  }

  /**
   * How far `p` goes along the unit direction `dir` to line up with something, over 0 along it; null for nothing within
   * CATCH_PX. 'side': a wall that moves, with other rooms' corners, walls and middles. 'height': a floor, ceiling or room that goes up
   * and down, with floors.
   */
  along(p: api.Vec3, dir: api.Vec3, what: 'side' | 'height', mods?: Partial<Mods>): { readonly byFt: number; readonly kind: api.SnapKind } | null {
    const points = this.points(p, mods);
    this.around(points, p);
    if (!points) return this.put(null);
    const v = this.d.ctx.view.viewport;
    const from = v.project(p);
    const most = v.feetPerPixelAt(p) * CATCH_PX * DEEPEST;
    let best: { byFt: number; kind: api.SnapKind } | null = null;
    let at: api.Vec3 = p;
    each(points, (q, kind) => {
      if (!LINES[what].has(kind)) return;
      const byFt = dot([q[0] - p[0], q[1] - p[1], q[2] - p[2]], dir);
      if (Math.abs(byFt) > most || (best && Math.abs(byFt) >= Math.abs(best.byFt))) return;
      const there: api.Vec3 = [p[0] + dir[0] * byFt, p[1] + dir[1] * byFt, p[2] + dir[2] * byFt];
      const px = v.project(there);
      if (Math.hypot(px[0] - from[0], px[1] - from[1]) > CATCH_PX) return;
      best = { byFt, kind };
      at = kind === 'floor' ? there : q;
    });
    this.put(best ? at : null);
    return best;
  }

  /** Takes the mark away and forgets the points. */
  clear(): void {
    this.asked = this.here = null;
    this.leave = [];
    this.asks.forget();
    this.around(null, [0, 0, 0]);
    this.put(null);
  }
  dispose(): void {
    this.asks.stop();
    this.keys.dispose();
    this.mark.removeFromParent();
    this.near.removeFromParent();
    this.near.geometry.dispose();
    (this.near.material as THREE.Material).dispose();
    this.mark.geometry.dispose();
    this.material.dispose();
  }

  /** The point nearest `p` on screen, where `to` puts it (null: not at all). `least` says whether a place would be the nearest yet. */
  private nearest(p: api.Vec3, mods: Partial<Mods> | undefined, to: (q: api.Vec3, kind: api.SnapKind, least: (at: api.Vec3) => boolean) => api.Vec3 | null): Snapped | null {
    const points = this.points(p, mods);
    this.around(points, p);
    if (!points) return this.put(null);
    const v = this.d.ctx.view.viewport;
    const from = v.project(p);
    let far = CATCH_PX;
    const pxTo = (at: api.Vec3): number => {
      if (!v.inFront(at)) return Infinity;
      const px = v.project(at);
      return Math.hypot(px[0] - from[0], px[1] - from[1]);
    };
    let best: Snapped | null = null;
    each(points, (q, kind) => {
      if (!POINTS.has(kind)) return;
      const at = to(q, kind, (x) => pxTo(x) < far);
      const d = at ? pxTo(at) : Infinity;
      if (!at || d >= far) return;
      far = d;
      best = { at, kind };
    });
    this.put((best as Snapped | null)?.at ?? null);
    return best;
  }

  /** The points round `p` when it snaps and they are here; asks for them when `p` has left what was asked for. */
  private points(p: api.Vec3, mods?: Partial<Mods>): SnapPoints | null {
    if (!this.on(mods)) return null;
    this.cover(p, REACH_FT);
    const h = this.here;
    return h && h.ask.mark === this.d.host().mark && h.ask.leave === this.leave ? h.points : null;
  }
  private cover(p: api.Vec3, reach: number): void {
    const a = this.asked;
    const mark = this.d.host().mark;
    if (a && a.mark === mark && a.leave === this.leave && Math.max(...p.map((x, i) => Math.abs(x - a.middle[i]!))) < a.reach / 2) return;
    this.asks.want((this.asked = { middle: p, reach, mark, leave: this.leave }));
  }

  /** Draws the points round `p`, those of one place on the screen once. */
  private around(points: SnapPoints | null, p: api.Vec3): void {
    const v = this.d.ctx.view.viewport;
    const from = v.project(p);
    const seen = new Map<string, { readonly at: api.Vec3; readonly px: number }>();
    if (points) {
      each(points, (q, kind) => {
        if (!POINTS.has(kind) || !v.inFront(q)) return;
        const at = v.project(q);
        const px = Math.hypot(at[0] - from[0], at[1] - from[1]);
        if (px < SHOWN_PX) seen.set(`${Math.round(at[0] / 4)},${Math.round(at[1] / 4)}`, { at: q, px });
      });
    }
    const all = [...seen.values()].sort((a, b) => a.px - b.px).slice(0, MOST_SHOWN);
    if (all.length) this.near.geometry.setAttribute('position', new THREE.BufferAttribute(new Float32Array(all.flatMap((q) => [...q.at])), 3));
    if (all.length || this.near.visible) v.invalidate();
    this.near.visible = all.length > 0;
  }

  private put(at: api.Vec3 | null): null {
    if (at) {
      this.mark.geometry.getAttribute('position').setXYZ(0, at[0], at[1], at[2]);
      this.mark.geometry.getAttribute('position').needsUpdate = true;
    }
    if (at || this.mark.visible) this.d.ctx.view.viewport.invalidate();
    this.mark.visible = at !== null;
    return null;
  }
}

const dot = (a: readonly number[], b: readonly number[]): number => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!;
const moved = (p: api.Vec3, by: number): api.Vec3 => [p[0] + by, p[1] + by, p[2] + by];
function each(p: SnapPoints, fn: (q: api.Vec3, kind: api.SnapKind) => void): void {
  for (let i = 0; i < p.kind.length; i++) fn([p.at[3 * i]!, p.at[3 * i + 1]!, p.at[3 * i + 2]!], SNAP_KINDS[p.kind[i]!]!);
}
