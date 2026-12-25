// SPDX-License-Identifier: MIT
// A picked thing is dragged from surface to surface: from the floor onto a wall it turns with its back to it, and stands upright again on the next floor. It catches on its
// neighbors without a key (snug.ts), Ctrl sets it free, and what belongs to it comes along. The drag is the edit on a trial (api.placeOn), one step at the release.
//
// Prior art: level editors' placement on the surface under the pointer.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import { partHit } from '../../view/landing';
import { rowOf } from '../../view/part-rows';
import { keepsTurn } from '../arrange-tool';
import { pickedThings } from '../contents';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from '../deps';
import { EditDrag, type ActiveDrag, type GripSource, type Press } from '../drag';
import { plus } from '../draw';
import { isManned } from '../operator-place';
import { Snapper } from '../snaps';
import type { InteriorChange } from '../state';
import type { AtPointer, Landing } from './at-pointer';
import { landingAt } from './at-pointer';
import type { Caught } from './neighbors';
import { boxIn, pointsOf, Snug, surfaceFrame } from './snug';

/** What the bar says of how people meet some things: nothing for parts nobody meets. */
export function meets(d: Pick<InteriorDeps, 'host'>, ids: readonly number[]): string {
  const { design, companion } = d.host();
  const things = ids.filter((id) => rowOf(design, id)?.type === api.PART_TYPES.Mesh);
  if (!things.length) return '';
  try {
    return TEXT.interior.things.walk[things.every((id) => api.solidityOf(design, companion, id) === 'through') ? 'through' : 'solid'];
  } catch (err) {
    noAnswer('how people meet a thing', err);
    return '';
  }
}
/** What it caught on, in words. */
export const caughtWords = (c: Caught | null): string => [...new Set(c?.how ?? [])].map((h) => TEXT.interior.things.caught[h]).join(', ');
/** Sentences for the bar, without those that say nothing. */
export const sentences = (...l: readonly string[]): string => l.filter(Boolean).map((x) => (/[.!?]$/.test(x) ? x : `${x[0]!.toUpperCase()}${x.slice(1)}.`)).join(' ');

export class ThingGrips implements GripSource, InteriorDrawing {
  private readonly snug: Snug;

  constructor(protected readonly d: InteriorDeps, protected readonly at: AtPointer) {
    this.snug = new Snug(d);
  }

  takes(px: Px, how: Press = {}): boolean {
    const { d } = this;
    if (how.rest || how.box || d.state.tool !== null || d.state.rooms.length) return false;
    const ids = pickedThings(d);
    if (!ids.length) return false;
    const v = d.ctx.view;
    const hit = partHit(v.scene, v.viewport.ray(px as [number, number]), v.shown.unpickable());
    return hit !== null && ids.includes(hit.part);
  }

  start(_from: Px): ActiveDrag | null {
    const { d, snug } = this;
    const { design, companion } = d.host();
    const ids = [...pickedThings(d)];
    if (!ids.length) return null;
    const attached = Object.values(companion.rooms?.rooms ?? {}).flatMap((r) => r.uses).filter((u) => ids.includes(u.to)).map((u) => u.part);
    const all = [...new Set([...ids, ...attached])];
    const worked = all.find((id) => isManned(rowOf(design, id)?.type ?? -1));
    const opts: api.PlaceOnOptions = keepsTurn() ? { keepTurn: true } : {};
    const points = pointsOf(d, ids);
    /** The box of the things as they come to be on a surface, from the place they are put at: the same wherever on one that faces so. */
    let sized: { readonly key: string; readonly box: api.Box | null } | null = null;
    const boxOn = (l: Landing): api.Box | null => {
      const key = [l.on, ...l.normal, ...l.up].map((x) => (typeof x === 'number' ? x.toFixed(4) : x)).join(' ');
      if (sized?.key !== key) sized = { key, box: this.boxOn(ids, points, l, opts) };
      return sized.box;
    };
    const how = meets(d, ids);
    let last: { readonly px: Px; readonly mods: Mods } | null = null;
    let caught: Caught | null = null;
    const move = (px: Px, mods: Mods): void => {
      last = { px, mods };
      const l = landingAt(d, px, all);
      if (!l) {
        caught = null;
        snug.clear();
        return drag.to(null);
      }
      const on = snapper.on(mods);
      const s = snug.settle(l, boxOn(l), all, on);
      caught = s.caught;
      // With no neighbor near, the middle of the base goes to a point of the rooms: also of those that Drydock doesn't keep.
      const point = caught ? null : snapper.at(l.at, mods);
      drag.to(point ? { ...l.surface, at: along(l, point.at) } : s.surface);
    };
    // Points come from the worker after the first ask, and Ctrl goes down and up: the place is worked out again.
    const snapper = new Snapper(d, () => void (last && drag.live && move(last.px, last.mods)));
    const drag = new EditDrag<api.ContentsSurface | null>(d, {
      rooms: [],
      label: () => TEXT.interior.things.label.drag,
      edits: (on) => (on ? [api.placeOn(ids, on, opts)] : null),
      ...(worked === undefined ? {} : { want: { operator: worked } }),
      says: () => sentences(caughtWords(caught), how, TEXT.interior.contents.dragging),
      ended: () => {
        snapper.dispose();
        snug.clear();
      },
    });
    return {
      move,
      key: (e) => drag.key(e),
      release: () => {
        snapper.clear();
        void drag.release();
      },
      cancel: () => drag.cancel(),
    };
  }

  update(_what: ReadonlySet<InteriorChange>): void {}
  dispose(): void {
    this.snug.dispose();
  }

  private boxOn(ids: readonly number[], points: readonly number[], l: Landing, opts: api.PlaceOnOptions): api.Box | null {
    const { design, companion } = this.d.host();
    try {
      const c = api.contactOn(design, companion, ids, l.surface, opts);
      if (!c) return null;
      const m = c.matrix;
      const there: number[] = [];
      for (let i = 0; i + 2 < points.length; i += 3) for (let k = 0; k < 3; k++) there.push(m[4 * k]! * points[i]! + m[4 * k + 1]! * points[i + 1]! + m[4 * k + 2]! * points[i + 2]! + m[4 * k + 3]!);
      return boxFrom(this.d, l, there);
    } catch (err) {
      // What placeOn refuses here the preview says in words.
      noAnswer('where a thing would stand', err);
      return null;
    }
  }
}

/** The box of some points in the axes of a surface, from the place on it. */
export function boxFrom(d: InteriorDeps, l: Landing, points: ArrayLike<number>): api.Box | null {
  const f = surfaceFrame(d, l);
  return boxIn([f[0]!, f[1]!, f[2]!, l.at[0], f[4]!, f[5]!, f[6]!, l.at[1], f[8]!, f[9]!, f[10]!, l.at[2], 0, 0, 0, 1], points);
}

/** `p` brought onto the plane of a surface: a thing stays on what is under the pointer. */
function along(l: Landing, p: api.Vec3): api.Vec3 {
  const at = l.surface.at ?? l.at;
  const by: api.Vec3 = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
  const out = by[0] * l.normal[0] + by[1] * l.normal[1] + by[2] * l.normal[2];
  return plus(plus(at, by), l.normal, -out);
}
