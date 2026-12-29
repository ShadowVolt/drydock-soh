// SPDX-License-Identifier: MIT
// Tab on a room: which part edit mode opens on (its Room part), and the net it works on there, which is the room's own (api.netOfRoom). The room stays what it is until
// the first change, which is then sent with roomToBody in front, as one step (model/body/body-state.ts, by `keptRoomOf`).
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { roomPartOf } from '../../model/body/room-net';
import type { SubjectSource } from '../../view/session-subject';
import { rowOf } from '../../view/part-rows';
import type { InteriorDeps } from '../deps';
import { staysWithHull } from '../room-edits';

/**
 * The active room's Room part, or why it has none to open. A room of a model opens the model, and one that Drydock doesn't keep yet its Room part as the part it is: both are
 * worked on by their faces. Null with no room picked, and Tab says that a part has to be picked.
 */
export function roomToEdit(d: InteriorDeps): ReturnType<SubjectSource['shape']> {
  const id = d.state.activeRoom;
  if (id === null) return null;
  const { design, companion } = d.host();
  const t = TEXT.interior.shapeRoom;
  if (isFound(id)) {
    const part = d.state.row(id)?.own.find((p) => rowOf(design, p)?.typeName === 'Room');
    return part === undefined ? { refused: t.bare } : { part };
  }
  const room = companion.rooms?.rooms[String(roomRefOf(id))];
  if (!room) return null;
  const { seen } = room;
  if (staysWithHull(room)) {
    const voidPart = room.parts.find((p) => p.job === 'walked' && p.part !== null && api.getPart(design, p.part))?.part
      ?? d.state.row(id)?.walked.find((p) => api.getPart(design, p));
    return voidPart === undefined ? { refused: t.hull } : { part: voidPart };
  }
  if (seen.kind === 'parts' || seen.kind === 'fit') {
    const model = (seen.kind === 'parts' ? seen.ids : seen.of).find((p) => api.getPart(design, p));
    return model === undefined ? { refused: t.bare } : { part: model };
  }
  const part = roomPartOf(room);
  return part === null ? { refused: t.bare } : { part };
}
