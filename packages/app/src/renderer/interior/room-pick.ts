// SPDX-License-Identifier: MIT
// What a click in the view picks where the hands leave it (hands/hands.ts): in Crew a room by its walls, floor or ceiling, though they are glass there or only the hull's own inside
// (hands/under.ts roomsAlong), and anywhere what isn't of a room as the part it is, nearest first. A second click in the same place picks what lies behind. While the game's parts show, walked spaces, paths and barriers are picked as parts.
import * as api from '@drydock-soh/core/api';
import type { RoomId, RoomListRow } from '../../shared/interior-protocol';
import { gameKinds } from '../view/game-parts';
import { isClick } from '../view/navigation';
import { rowOf } from '../view/part-rows';
import { hitsAt } from '../view/picking';
import { castOnce } from '../view/ship-ray';
import type { InteriorDeps, Mods, Px } from './deps';
import { roomsAlong } from './hands/under';

export type Picked = { readonly room: RoomId } | { readonly part: number };

export class RoomPick {
  /** The run of clicks in one place: where, what lies there, and which of it the last click took. */
  private run: { readonly px: Px; readonly of: string; at: number } | null = null;

  constructor(private readonly d: InteriorDeps) {}

  /** What lies under `px`, in the order clicks in place take it. */
  under(px: Px): readonly Picked[] {
    const { state, ctx } = this.d;
    if (ctx.jobs.interior.now === 'crew') return this.underCrew(px);
    const rows = state.view?.rooms ?? [];
    const own = byPart(rows, (r) => r.own);
    const host = this.d.host();
    const game = state.gameParts ? gameKinds(host.design, host.companion) : null;
    const seen = new Set<string>();
    const found: Picked[] = [];
    for (const id of hitsAt(ctx.view.scene, ctx.view.viewport.ray(px), ctx.view.shown.unpickable())) {
      const room = game?.has(id) ? undefined : own.get(id);
      const put = (key: string, what: Picked): void => {
        if (!seen.has(key)) found.push(what);
        seen.add(key);
      };
      if (room) put(`r${room.id}`, { room: room.id });
      // A Mesh a room is drawn by may be a chair in it as well as its wall: the next click in place takes it by itself.
      if (!room || rowOf(host.design, id)?.type === api.PART_TYPES.Mesh) put(`p${id}`, { part: id });
    }
    return found;
  }

  /** The same in Crew, where the rooms are glass: a room is taken by where one looks into it all the same. */
  private underCrew(px: Px): readonly Picked[] {
    const { scene, viewport, shown } = this.d.ctx.view;
    const ray = viewport.ray(px);
    const cast = castOnce(scene, ray);
    const rooms = roomsAlong(this.d, px, cast);
    const own = byPart(this.d.state.view?.rooms ?? [], (r) => r.own);
    const things = hitsAt(scene, ray, shown.unpickable(), cast).flatMap((part) => {
      if (own.has(part) && scene.gameSide(part) === null) return [];
      const h = cast().find((x) => x.object.userData.partId === part);
      // The glass outside, which is taken where nothing else is, doesn't stand before a room.
      const glass = scene.only && scene.glass(part, scene.drawnMaps(part)?.drawnToFace[h?.faceIndex ?? -1] ?? -1);
      return rooms.length && glass ? [] : [{ part, at: h?.distance ?? Infinity }];
    });
    return [...rooms, ...things].sort((a, b) => a.at - b.at).map((x) => ('room' in x ? { room: x.room } : { part: x.part }));
  }

  /** Picks at `px`: rooms into the state, parts into the Selection. False when nothing of a room is there, and the view's own pick runs. */
  pick(px: Px, mods: Mods): boolean {
    const { state, ctx } = this.d;
    const under = this.under(px);
    if (!under.some((u) => 'room' in u)) {
      this.run = null;
      // A click on nothing, or on parts alone, lets go of the rooms; the view picks the rest.
      if (!mods.shift) state.pickRooms([]);
      return false;
    }
    if (mods.shift) {
      this.run = null;
      const first = under[0]!;
      if ('room' in first) state.pickRooms([first.room], 'toggle');
      else ctx.selection.toggle(ctx.view.things.at(first.part).ids);
      return true;
    }
    const of = JSON.stringify(under);
    if (this.run && this.run.of === of && isClick(this.run.px, px)) this.run.at = (this.run.at + 1) % under.length;
    else this.run = { px, of, at: 0 };
    this.take(under[this.run.at]!);
    return true;
  }
  /** Picks one of them alone. */
  take(what: Picked): void {
    const { state, ctx } = this.d;
    if ('room' in what) return state.pickRooms([what.room]);
    // The thing it is of, as everywhere in the view: a station with its set, a group of the user's.
    ctx.selection.set(ctx.view.things.at(what.part).ids);
    ctx.view.things.clicked(what.part);
  }
}

/** The room each part is `of`. */
function byPart(rows: readonly RoomListRow[], of: (r: RoomListRow) => readonly number[]): ReadonlyMap<number, RoomListRow> {
  return new Map(rows.flatMap((r) => of(r).map((id) => [id, r] as const)));
}
