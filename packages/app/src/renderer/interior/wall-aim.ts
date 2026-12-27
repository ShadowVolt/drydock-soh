// SPDX-License-Identifier: MIT
// Pointing at a wall, for every tool that puts something in one: a door, an opening, a window, a corridor's end, a lift's
// door, an entrance. The pointer's place goes to the document worker (InteriorAsks 'doorway'), the newest one only, and
// what comes back is drawn: the outline in its wall, the room on each side by name, and the door it is in line with. A
// click asks once more for its own place, so what is made is what was clicked, however fast the pointer went.
import * as api from '@drydock-soh/core/api';
import type { Doorway, DoorwayOn, DoorwaySurface, InteriorAnswer, InWall, RoomId } from '../../shared/interior-protocol';
import { col, outlineBox, placed, times, toward } from '../../shared/joint-math';
import { TEXT } from '../../shared/text';
import * as THREE from 'three';
import { partHit } from '../view/landing';
import { bareMessage } from '../workspaces';
import type { InteriorDeps, Px } from './deps';
import { Newest } from './drag';
import { HeldKeys } from './held-keys';
import type { Tone } from './joint-form';
import { arrow, JOINT_COLOURS, outlineAt, type JointMark } from './joint-marks';
import { landOn } from './place-tool';
import { SNAP_PX } from './snaps';

/** How near a wall a click on the floor counts as the wall's, on screen, and at least and at most in feet. */
const REACH_PX = 40;
const REACH_FT = [2, 5] as const;

/** What the pointer meets, as `doorway` takes it; null: nothing. */
export function metAt(d: InteriorDeps, px: Px): Extract<DoorwayOn, { at: api.Vec3 }> | null {
  const v = d.ctx.view;
  const hit = partHit(v.scene, v.viewport.ray(px), v.shown.snapSkip());
  // A wall's foot is looked for on a floor, never in mid-air.
  const on = landOn(d, px, { inside: false });
  // With a floor shown, one that isn't drawn lies at its height: the nearer of the two is what was meant.
  if (hit && on && d.surface()) {
    const eye = v.viewport.ray(px).origin;
    const far = Math.hypot(on.at[0] - eye.x, on.at[1] - eye.y, on.at[2] - eye.z);
    if (far < hit.distance - 0.05) return { at: on.at, normal: on.on.up, part: null };
  }
  if (hit) return { at: hit.point, normal: hit.normal, part: hit.part };
  return on && { at: on.at, normal: on.on.up, part: null };
}

/** Over a floor that is pointed at, the wall before it is looked for this high; and nearer than this to where the way comes from is that place itself. */
const WALL_OVER_FT = 3;
const THERE_FT = 0.5;

/** For a way that comes from `from` outside the room that is pointed at: the wall it gets to first, in place of the far one or the floor behind it. */
export function nearWall(d: InteriorDeps, met: ReturnType<typeof metAt>, from: { readonly at: api.Vec3; readonly up: api.Vec3 }): ReturnType<typeof metAt> {
  const { part } = met ?? { part: null };
  const own = part === null || part === undefined ? undefined : d.state.view?.rooms.find((r) => r.own.includes(part))?.own;
  if (!met || !own) return met;
  const over = (p: api.Vec3): number => p[0] * from.up[0] + p[1] * from.up[1] + p[2] * from.up[2];
  const flat = Math.abs(over(met.normal)) > 0.7;
  const start = flat ? toward(met.at, from.up, over(met.normal) > 0 ? WALL_OVER_FT : -WALL_OVER_FT) : toward(met.at, met.normal, 0.05);
  const end = toward(from.at, from.up, over(start) - over(from.at));
  const way = new THREE.Vector3(end[0] - start[0], end[1] - start[1], end[2] - start[2]);
  const far = way.length();
  if (far < THERE_FT) return met;
  const v = d.ctx.view;
  const hit = partHit(v.scene, new THREE.Ray(new THREE.Vector3(...start), way.normalize()), v.shown.snapSkip());
  return hit && hit.distance < far - THERE_FT && own.includes(hit.part) ? { at: hit.point, normal: hit.normal, part: hit.part } : met;
}

export interface WallAimOptions {
  readonly kind: InWall;
  /** Standing on y = 0; round the middle for a window and an entrance. */
  outline(): readonly api.Corner[];
  /** In line with other doors of the room. */
  lineUp(): boolean;
  /** Further places to line up with: the other stops of a lift. */
  beside?(): readonly api.Vec3[];
  /** Where the way that ends in the wall comes from: the wall on that side is meant. */
  from?(): { readonly at: api.Vec3; readonly up: api.Vec3 } | null;
  /** How near in line catches, on screen; SNAP_PX and half of it when left out. */
  readonly linePx?: number;
  /** How far off a wall a click on the floor still counts, feet; left out, a little by the zoom. */
  readonly reachFt?: number;
  /** Whether to prefer walls, floor/ceiling hatches, or decide automatically. */
  surface?(): DoorwaySurface;
  /** What is under the pointer now, or null; `why`: core's refusal. */
  got(w: Doorway | null, why: string | null): void;
}

interface Ask {
  readonly on: DoorwayOn | null;
  readonly px: Px | null;
}

export class WallAim {
  now: Doorway | null = null;
  private last: Ask | null = null;
  private readonly keys = new HeldKeys(() => this.again());
  private readonly asks: Newest<Ask, InteriorAnswer<'doorway'> | null>;

  constructor(private readonly d: InteriorDeps, private readonly o: WallAimOptions) {
    this.asks = new Newest(
      (q) => this.ask(q),
      (a) => this.took(a),
      (e) => console.warn('where the joint would stand did not come', e),
    );
  }

  hover(px: Px): void {
    this.asks.want((this.last = { on: null, px }));
  }
  /** The place of the parts that are the door already. */
  parts(ids: readonly number[]): void {
    this.asks.want((this.last = { on: { parts: ids }, px: null }));
  }
  /** Asks again for the same place: its size, or the design, changed. */
  again(): void {
    if (this.last) this.asks.want(this.last);
  }
  /** Points at nothing. */
  clear(): void {
    this.last = null;
    this.asks.forget();
    this.took(null);
  }
  /** The place at `px`, for a click. Null: none, and `got` has been told. */
  async at(px: Px): Promise<Doorway | null> {
    this.asks.forget();
    const a = await this.ask((this.last = { on: null, px }));
    // A step was on its way: once more, for the design it left.
    const b = a && !a.ok && 'stale' in a ? await this.ask({ on: null, px }) : a;
    this.took(b);
    return b?.ok ? b.found : null;
  }
  dispose(): void {
    this.keys.dispose();
    this.asks.stop();
  }

  private async ask(q: Ask): Promise<InteriorAnswer<'doorway'> | null> {
    const met = q.on ?? (q.px && metAt(this.d, q.px));
    const from = this.o.from?.();
    const on = met && from && 'at' in met ? nearWall(this.d, met, from) : met;
    if (!on) return null;
    const perPx = 'at' in on ? this.d.ctx.view.viewport.feetPerPixelAt(on.at) : 0;
    const beside = this.o.beside?.();
    const surface = this.o.surface?.();
    return this.d.host().interior<'doorway'>({
      kind: 'doorway',
      of: this.o.kind,
      on,
      outline: this.o.outline(),
      reachFt: this.o.reachFt ?? Math.min(REACH_FT[1], Math.max(REACH_FT[0], perPx * REACH_PX)),
      lineUpFt: this.o.lineUp() && this.keys.snaps(this.d.state) ? perPx * (this.o.linePx ?? SNAP_PX * 1.5) : null,
      ...(beside?.length ? { beside } : {}),
      ...(surface ? { surface } : {}),
    });
  }
  private took(a: InteriorAnswer<'doorway'> | null): void {
    if (a && !a.ok && 'stale' in a) return;
    this.now = a?.ok && this.last ? a.found : null;
    this.o.got(this.now, a && !a.ok && 'refused' in a ? bareMessage(a.refused) : null);
  }
}

// ------------------------------------------------------------------ what is drawn and said of a place

const T = TEXT.interior.links;

/** The name of the other side. */
export const beyondName = (w: Doorway): string => (w.to === 'outside' ? T.outside : (w.names[1] ?? T.solid));

/** A place in a wall as it is drawn: the outline on both faces, red where a wall can't be cut, the two sides by name, and the line to the door it is in line with. */
export function doorwayMarks(w: Doorway, o: { readonly names?: boolean; readonly bad?: boolean } = {}): JointMark[] {
  const colour = o.bad || w.walls.some((x) => !x.canCut) ? JOINT_COLOURS.bad : JOINT_COLOURS.new;
  const { min, max } = outlineBox(w.outline);
  const middle = placed(w.at, [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, 0]);
  const z = col(w.at, 2);
  const out: JointMark[] = [
    { line: outlineAt(w.at, w.outline), colour },
    ...arrow(middle, toward(middle, z, 2), col(w.at, 1)).map((line) => ({ line, colour })),
    ...arrow(middle, toward(middle, z, -2), col(w.at, 1)).map((line) => ({ line, colour })),
  ];
  if (w.line) out.push({ line: w.line, colour: JOINT_COLOURS.new, dashed: true });
  if (o.names !== false) {
    out.push({ words: w.names[0] ?? T.noRoom, at: toward(middle, z, 2.5) }, { words: beyondName(w), at: toward(middle, z, -2.5) });
  }
  return out;
}

/** What the walls say of it, in lines for a tool's panel. */
export function doorwayLines(w: Doorway): [string, Tone][] {
  const out: [string, Tone][] = [[T.between(w.names[0] ?? T.noRoom, beyondName(w)), 'plain']];
  if (w.line) out.push([w.middle ? T.inMiddle : T.inLine, 'good']);
  const no = w.walls.filter((x) => !x.canCut);
  if (no.length) out.push([T.cantCut(sentence(no[0]!.whyNot ?? '')), 'warning']);
  else out.push(w.walls.length ? [T.canCut, 'good'] : [T.noWall, 'plain']);
  return out;
}

/** Core's reason as a sentence of its own, without what it ends a refusal with. */
export function sentence(why: string): string {
  const s = bareMessage(why).replace(/\s*Nothing was changed\.?$/, '').trim();
  return s === '' ? '' : `${s[0]!.toUpperCase()}${s.slice(1)}${/[.!?]$/.test(s) ? '' : '.'}`;
}

/** The rooms a joint in this place changes. */
export const roomsAt = (w: Doorway): RoomId[] => [w.from, w.to === 'outside' ? null : w.to].filter((r) => r !== null);

/** A lift's car for its door in this place: its floor's middle behind the wall, +z up and +x out of the door. */
export function carBehind(w: Pick<Doorway, 'at'>, depthFt: number): api.Mat4 {
  const [x, z] = [col(w.at, 2), col(w.at, 1)];
  const y = times(col(w.at, 0), 1);
  const at = toward(col(w.at, 3), x, -depthFt / 2);
  return [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0, 0, 0, 1];
}
