// SPDX-License-Identifier: MIT
// What a selection box takes in the Interior tab. Rooms and parts are never picked together, so a box takes one or the other: the rooms drawn
// whole inside it; else what stands in rooms there, without the walls and the floor behind it; else the rooms it touches. A box that adds or
// removes goes by what is picked already. While the game's parts show, those are taken as parts, as a click takes them.
import * as THREE from 'three';
import type { RoomId, RoomListRow } from '../../shared/interior-protocol';
import { projector } from '../view/depth-pass';
import { gameKinds } from '../view/game-parts';
import { drawnInView } from '../view/picking';
import type { InteriorDeps } from './deps';

export type Rect = readonly [number, number, number, number];
export type BoxHow = 'replace' | 'add' | 'remove';

export interface BoxAsk {
  /** The parts in the box, and those among them that only the game reads, which are taken as parts. */
  readonly ids: readonly number[];
  readonly game: ReadonlySet<number>;
  readonly rows: readonly RoomListRow[];
  /** Whether all that is drawn of a room lies in the box. Asked only of rooms it touches. */
  readonly whole: (r: RoomListRow) => boolean;
  readonly how: BoxHow;
  /** What is picked already. */
  readonly picked: 'rooms' | 'parts' | null;
}

/** The rooms a box takes, or the parts. */
export function boxTakes(a: BoxAsk): { readonly rooms: readonly RoomId[] } | { readonly parts: readonly number[] } {
  if (a.how !== 'replace' && a.picked === 'parts') return { parts: a.ids };
  const walls = new Set(a.ids.filter((id) => !a.game.has(id)));
  const rooms = a.rows.filter((r) => r.own.some((id) => walls.has(id)));
  if (!rooms.length) return { parts: a.ids };
  const names = (rs: readonly RoomListRow[]): { readonly rooms: readonly RoomId[] } => ({ rooms: rs.map((r) => r.id) });
  if (a.how !== 'replace' && a.picked === 'rooms') return names(rooms);
  const whole = rooms.filter(a.whole);
  if (whole.length) return names(whole);
  const own = new Set(a.rows.flatMap((r) => r.own));
  const within = new Set(a.rows.flatMap((r) => r.contents));
  const things = a.ids.filter((id) => a.game.has(id) || (within.has(id) && !own.has(id)));
  return things.length ? { parts: things } : names(rooms);
}

/** A box let go over parts `ids`: picks the rooms it takes and answers null, or the parts the view is to pick. */
export function boxRooms(d: InteriorDeps, ids: readonly number[], rect: Rect, how: BoxHow): readonly number[] | null {
  const { state, ctx } = d;
  const { design, companion } = d.host();
  const takes = boxTakes({
    ids,
    game: state.gameParts ? new Set(gameKinds(design, companion).keys()) : new Set(),
    rows: state.view?.rooms ?? [],
    whole: (r) => drawnInside(d, r.own, rect),
    how,
    picked: state.rooms.length ? 'rooms' : ctx.selection.ids.length ? 'parts' : null,
  });
  if ('parts' in takes) {
    if (how === 'replace') state.pickRooms([]);
    // Rooms are picked: a box that touches none adds nothing to them, and takes nothing away.
    return how !== 'replace' && state.rooms.length ? null : takes.parts;
  }
  if (how === 'remove') state.pickRooms(state.rooms.filter((r) => !takes.rooms.includes(r)));
  else state.pickRooms(takes.rooms, how === 'add' ? 'add' : 'only');
  return null;
}

/** Whether every corner drawn of parts `ids` falls in `rect`: those the floor's cut, the height cut or the clipping box take away don't count. */
function drawnInside(d: InteriorDeps, ids: readonly number[], rect: Rect): boolean {
  const { scene, viewport } = d.ctx.view;
  const camera = viewport.placedCamera();
  const px = projector(camera, viewport.cssSize);
  const [x0, x1] = [Math.min(rect[0], rect[2]), Math.max(rect[0], rect[2])];
  const [y0, y1] = [Math.min(rect[1], rect[3]), Math.max(rect[1], rect[3])];
  const planes = scene.clipPlanes();
  const v = new THREE.Vector3();
  let any = false;
  for (const id of ids) {
    const mesh = scene.object(id);
    if (!(mesh instanceof THREE.Mesh) || !drawnInView(mesh)) continue;
    const at = (mesh.geometry as THREE.BufferGeometry).getAttribute('position');
    for (let i = 0; i < at.count; i++) {
      v.fromBufferAttribute(at, i).applyMatrix4(mesh.matrixWorld);
      if (planes.some((q) => q.distanceToPoint(v) < 0)) continue;
      const [x, y, along] = px([v.x, v.y, v.z]);
      if (along <= 0 || x < x0 || x > x1 || y < y0 || y > y1) return false;
      any = true;
    }
  }
  return any;
}
