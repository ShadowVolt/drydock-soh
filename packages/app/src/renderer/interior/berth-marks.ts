// SPDX-License-Identifier: MIT
// Who starts at the berths and posts of the rooms being worked on, drawn as a station's operator is: lying on a berth, standing
// at a post. The parts themselves are the game's side, out of sight unless View › Show Game Parts is on, so without this a
// berth just placed would leave nothing to see. Those of the picked rooms and of the floor shown are drawn, in Furnish, and those
// of a room while something is placed in it.
import * as api from '@drydock-soh/core/api';
import { rowOf } from '../view/part-rows';
import type { InteriorDeps, InteriorDrawing } from './deps';
import { dot, INK, minus, plus, size } from './draw';
import { Figure, type Limb } from './operator-figure';
import type { InteriorChange } from './state';
import { upIn } from './things/at-pointer';
import type { RoomId } from '../../shared/interior-protocol';

const P = api.PART_TYPES;
const isBerth = (type: number): boolean => type >= P.BerthCapt && type <= P.BerthTroop;
const isPost = (type: number): boolean => type === P.TroopPost || type === P.CitizenPost || type === P.LivestockPost;
/** Half a body's length, and how thick its trunk and its head are, in feet. */
const HALF_FT = 2.6;
const TRUNK_FT = 0.45;
const HEAD_FT = 0.42;

/**
 * A body about the box a berth or a post has: along the longer side of a berth, upright on a post, at the box's middle, where the game puts them however the part is turned.
 * Where up isn't the ship's, `up` and the way its head goes, `head`, say how it lies.
 */
export function restingAt(box: { readonly min: api.Vec3; readonly max: api.Vec3 }, lies: boolean, color: number, up: api.Vec3 = [0, 0, 1], head: api.Vec3 | null = null): Limb[] {
  const mid = box.min.map((x, i) => (x + box.max[i]!) / 2) as unknown as api.Vec3;
  return bodyAt(mid, up, head ?? (box.max[0] - box.min[0] > box.max[1] - box.min[1] ? [1, 0, 0] : [0, 1, 0]), lies, color);
}
/** A body on a place of a floor: standing, or lying with its head along `head`. */
export function bodyAt(foot: api.Vec3, up: api.Vec3, head: api.Vec3, lies: boolean, color: number): Limb[] {
  const flat = plus(head, up, -dot(head, up));
  const long = size(flat);
  const way: api.Vec3 = long > 1e-6 ? [flat[0] / long, flat[1] / long, flat[2] / long] : up;
  const p = (along: number): api.Vec3 => (lies ? plus(plus(foot, up, TRUNK_FT), way, along) : plus(foot, up, HALF_FT + along));
  return [{ points: [p(-HALF_FT), p(HALF_FT - 1.1)], r: TRUNK_FT, color }, { points: [p(HALF_FT - HEAD_FT)], r: HEAD_FT, color }];
}

/** The way a flat part's top edge lies from its foot: where the head goes of who lies on it. */
function headOf(d: api.Design, id: number): api.Vec3 | null {
  const [low, high] = api.facesOf(d, id)[0]?.tris[0]?.map((v) => v.pos) ?? [];
  return low && high ? minus(high, low) : null;
}

export class BerthMarks implements InteriorDrawing {
  private readonly figure: Figure;
  private readonly offs: (() => void)[];

  constructor(private readonly d: InteriorDeps) {
    this.figure = new Figure(d);
    this.offs = [d.ctx.jobs.interior.onChange(() => this.draw())];
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('floor') || what.has('view') || what.has('game') || what.has('tool')) this.draw();
  }
  dispose(): void {
    for (const off of this.offs) off();
    this.figure.dispose();
  }

  private draw(): void {
    const { state, ctx } = this.d;
    const { design } = this.d.host();
    const places = state.tool === 'attach' && state.toolWith.use !== undefined;
    if (state.gameParts || !state.view || (ctx.jobs.interior.now !== 'furnish' && !places)) return this.figure.hide();
    const rows = state.view.rooms.filter((r) => state.rooms.includes(r.id) || (state.floor !== null ? state.atFloor(r.id) : places && !state.rooms.length));
    const lies = new Map<number, boolean>();
    const roomOf = new Map<number, RoomId>();
    for (const r of rows) {
      for (const id of r.contents) {
        const type = rowOf(design, id)?.type ?? -1;
        if (!isBerth(type) && !isPost(type)) continue;
        lies.set(id, isBerth(type));
        roomOf.set(id, r.id);
      }
    }
    if (!lies.size) return this.figure.hide();
    const limbs = [...ctx.view.scene.boxesOf(lies.keys())].flatMap(([id, box]) => {
      const mid = box.min.map((x, i) => (x + box.max[i]!) / 2) as unknown as api.Vec3;
      const up = upIn(this.d, roomOf.get(id) ?? null, mid, [0, 0, 0]);
      return up[2] > 0.999 ? restingAt(box, lies.get(id)!, INK.shape) : restingAt(box, lies.get(id)!, INK.shape, up, headOf(design, id));
    });
    const [first] = limbs;
    if (!first) return this.figure.hide();
    this.figure.show(limbs, [], INK.shape, ctx.view.viewport.feetPerPixelAt(first.points[0]!));
  }
}
