// SPDX-License-Identifier: MIT
// A room's typed sizes: which can be typed, and the edits one gives. A straight room moves the side that is furthest that way, a round one stays round, a model is scaled.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomView } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { staysWithHull } from '../room-edits';

type Axis = 0 | 1 | 2;

/** Why a size of the room can't be typed, by width, length and height; null where it can. */
export function sizeLocks(room: Pick<RoomView, 'seen' | 'walked'>): readonly [string | null, string | null, string | null] {
  const t = TEXT.interior.room;
  if (staysWithHull(room)) return [t.hullSize, t.hullSize, t.hullSize];
  return room.seen.kind === 'run' ? [null, t.corridorLength, null] : [null, null, null];
}

/** The edits a typed size gives: resizeRoom on the side that moves, or scaleRoom for a modeled room. */
export function sizeEdits(room: RoomView, size: api.Vec3): readonly api.Edit[] {
  const ref = roomRefOf(room.id);
  const by = size.map((x, i) => x - room.size[i as Axis]);
  const changed = by.map((x) => Math.abs(x) > 1e-6);
  if (!changed.some(Boolean)) return [];
  const ratio = (use: readonly boolean[]): api.Vec3 => {
    const of = (i: Axis): number => (use[i] && room.size[i] > 0 ? size[i] / room.size[i] : 1);
    return [of(0), of(1), of(2)];
  };
  const { seen } = room;
  if (staysWithHull(room)) return [];
  if (seen.kind === 'run') {
    const out: api.Edit[] = [];
    if (changed[0]) out.push(api.editCorridor(ref, { ...seen.run, width: size[0] }));
    if (changed[2]) out.push(api.resizeRoom(ref, 'ceiling', by[2]!));
    return out;
  }
  if (seen.kind !== 'pieces') return [api.scaleRoom(ref, ratio(changed))];
  const out: api.Edit[] = [];
  // A round room stays round, or becomes a longer one with round ends: its outline is drawn anew about its middle.
  const round = changed[0] || changed[1] ? roundOutline(seen.pieces, size[0], size[1]) : null;
  if (round) out.push(api.reshapeRoom(ref, { seen: { kind: 'pieces', pieces: round } }));
  else {
    const left = [false, false, false];
    for (const axis of [0, 1] as const) {
      if (!changed[axis]) continue;
      const side = sideToward(seen.pieces, axis);
      if (side === null) left[axis] = true;
      else out.push(api.resizeRoom(ref, side, by[axis]!));
    }
    // No straight side faces that way: the outline is stretched, and what stands in the room keeps its size.
    if (left.some(Boolean)) out.push(api.scaleRoom(ref, ratio(left)));
  }
  if (changed[2]) out.push(api.resizeRoom(ref, 'ceiling', by[2]!));
  return out;
}

/** The straight side furthest along an axis and square to it, as resizeRoom names it: the far one, else the near one. */
function sideToward(pieces: readonly api.Piece[], axis: 0 | 1): string | null {
  const reach = pieces.flatMap((p) => p.outline.map((c) => c.at[axis]));
  for (const way of [1, -1] as const) {
    const end = way * reach.reduce((m, x) => Math.max(m, way * x), -Infinity);
    for (const p of pieces) {
      const i = p.outline.findIndex((c, k) => {
        const next = p.outline[(k + 1) % p.outline.length]!;
        const long = Math.abs(next.at[1 - axis]! - c.at[1 - axis]!);
        return !c.bulge && long > 0.01 && Math.abs(c.at[axis] - end) < 0.01 && Math.abs(next.at[axis] - end) < 0.01;
      });
      if (i >= 0) return `${p.id}.${i}`;
    }
  }
  return null;
}

/** The one round piece of a room at another width and length, as the Round starter draws it; null for any other shape. */
function roundOutline(pieces: readonly api.Piece[], width: number, length: number): readonly api.Piece[] | null {
  const p = pieces[0];
  if (pieces.length !== 1 || !p || p.outline.length !== 4) return null;
  const quarter = Math.SQRT2 - 1;
  const bulges = p.outline.map((c) => c.bulge ?? 0);
  const circle = bulges.every((b) => Math.abs(b - quarter) < 1e-6);
  const long = [0, 1].some((k) => bulges.every((b, i) => Math.abs(b - (i % 2 === k ? 1 : 0)) < 1e-6));
  if (!circle && !long) return null;
  const mid = (k: 0 | 1): number => p.outline.reduce((s, c) => s + c.at[k], 0) / 4;
  const [cx, cy, x, y] = [mid(0), mid(1), width / 2, length / 2];
  const at = (dx: number, dy: number, bulge?: number): api.Corner => ({ at: [cx + dx, cy + dy], ...(bulge === undefined ? {} : { bulge }) });
  const outline =
    Math.abs(x - y) < 1e-6
      ? [at(x, 0, quarter), at(0, y, quarter), at(-x, 0, quarter), at(0, -y, quarter)]
      : x > y
        ? [at(y - x, -y), at(x - y, -y, 1), at(x - y, y), at(y - x, y, 1)]
        : [at(x, x - y), at(x, y - x, 1), at(-x, y - x), at(-x, x - y, 1)];
  return [{ ...p, outline }];
}
