// SPDX-License-Identifier: MIT
// A room's name typed where the room stands: a field over its floor in the view, with the name in it, for F2 with a room picked there.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { projector } from '../../view/depth-pass';
import { FloatingMenu } from '../../view/floating-menu';
import type { InteriorDeps, Px } from '../deps';
import { renameRoom } from '../room-names';

const menu = new FloatingMenu();

/** Where the middle of a room is on the screen; the pointer, or the view's middle, for one that is behind the viewer or has no floor. */
function placeOf(d: InteriorDeps, room: RoomId): Px {
  const { view } = d.ctx;
  const [w, h] = view.viewport.cssSize;
  const box = view.scene.boxOf(d.state.row(room)?.own ?? []);
  if (box) {
    const mid = [0, 1, 2].map((k) => (box.min[k]! + box.max[k]!) / 2) as unknown as api.Vec3;
    const [x, y, along] = projector(view.viewport.placedCamera(), [w, h])(mid);
    if (along > 0 && x >= 0 && y >= 0 && x <= w && y <= h) return [x, y];
  }
  return view.pointer ?? [w / 2, h / 2];
}

/** Opens the field for `room`. A name that can't be used is said in the status bar, and nothing changes. */
export function nameInView(d: InteriorDeps, room: RoomId): void {
  const name = d.state.row(room)?.name;
  if (name === undefined) return;
  const t = TEXT.interior.rooms;
  menu.show(d.ctx.view.element, placeOf(d, room), name, [{ id: 'name', label: t.label.name, enabled: true, field: { value: name, tip: TEXT.interior.room.name } }], (_c, typed) => {
    const why = typed === undefined ? null : renameRoom(d, room, typed, () => undefined);
    if (why !== null) d.ctx.status(why, 'problem');
  });
}
