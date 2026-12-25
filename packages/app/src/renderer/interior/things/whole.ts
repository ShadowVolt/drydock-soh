// SPDX-License-Identifier: MIT
// Where a saved room or a prop with a door goes that hangs at the pointer: upright by the up there is there, on the floor that was clicked or the one under a clicked wall. A door
// goes into the wall that was clicked, its front to the room one looks from. It is one edit with the place in it (api.placeProps), as Add > Prop sends it: a room brings walls and
// walked space, and a door has a room on each side, so neither is put onto a surface as a chair is.
import * as api from '@drydock-soh/core/api';
import { noAnswer } from '../../core-log';
import { isFurniture } from '../../props/prop-panel';
import type { InteriorDeps } from '../deps';
import { column, cross, dot, plus, size } from '../draw';
import { floorBelow, type Landing } from './at-pointer';
import type { Piece } from './library';
import { surfaceFrame } from './snug';

const DEG = 180 / Math.PI;

/** The way a door prop's front looks, in the prop's own frame: by what the door was made from, else across the thin side of its box. */
export function frontOf(lib: api.LibraryInput, piece: api.PropListing): api.Vec3 {
  const door = piece.partIds.map((id) => lib.companion.doors[String(id)]).find((r) => r?.normal);
  const f = api.libraryOf(lib.companion)?.props[piece.key]?.frame;
  if (door?.normal && f) {
    const n = door.normal;
    const own = [0, 1, 2].map((k) => dot(column(f, k as 0 | 1 | 2), n)) as unknown as api.Vec3;
    // A hatch in a floor has no front to turn to a wall.
    if (Math.hypot(own[0], own[1]) > 0.5) return own;
  }
  const { min, max } = piece.bounds;
  return max[0] - min[0] < max[1] - min[1] ? [1, 0, 0] : [0, 1, 0];
}

/** From the prop's frame to the ship, for a click on `l`. `front`: a door's; null for a room. `turnDeg`: how far it is turned; in a wall a door is only turned about. */
export function wholeAt(d: InteriorDeps, l: Landing, piece: Pick<api.PropListing, 'bounds'>, front: api.Vec3 | null, turnDeg: number): api.Mat4 {
  const floor = l.on === 'wall' || l.on === 'ceiling' ? floorBelow(d, l) : null;
  const up = floor?.up ?? l.up;
  // On a hull with no floor under the place it goes to the place itself.
  const at = floor?.at ?? l.at;
  const base = surfaceFrame(d, { room: l.room, on: 'floor', at, normal: up, up });
  const [x, y] = [column(base, 0), column(base, 1)];
  let turn = turnDeg;
  const inWall = front !== null && l.on === 'wall' && size(cross(l.normal, up)) > 0.1;
  if (inWall) {
    const to = Math.atan2(dot(l.normal, y), dot(l.normal, x));
    turn = (to - Math.atan2(front[1], front[0])) * DEG + (turnDeg >= 90 && turnDeg < 270 ? 180 : 0);
  }
  const { min, max } = piece.bounds;
  const foot = api.translation([-(min[0] + max[0]) / 2, -(min[1] + max[1]) / 2, -min[2]]);
  // The floor under a wall is met a little off it: the door goes back into the wall.
  const stand = inWall ? plus(at, l.normal, dot(l.normal, plus(l.at, at, -1))) : at;
  const axes = [x[0], y[0], up[0], stand[0], x[1], y[1], up[1], stand[1], x[2], y[2], up[2], stand[2], 0, 0, 0, 1] as unknown as api.Mat4;
  return api.multiply(axes, api.multiply(api.rotation([0, 0, 1], turn), foot));
}

/** The edit that puts it there, with the rooms it is of on each side as the core finds them. */
export function wholeEdit(d: Pick<InteriorDeps, 'host'>, lib: api.LibraryInput, piece: Piece, matrix: api.Mat4): api.Edit {
  const { design, companion } = d.host();
  let rooms: Pick<api.PlacedRooms, 'room' | 'back'> = { room: null, back: null };
  try {
    if (piece.whole === 'door') rooms = api.placedRooms(design, lib, piece.key, matrix, companion);
  } catch (err) {
    noAnswer('the rooms beside a door', err);
  }
  return api.placeProps(lib, [{ prop: piece.key, matrix, roomGroup: rooms.room, ...(piece.whole === 'door' ? { backGroup: rooms.back } : {}) }], !isFurniture(lib));
}
